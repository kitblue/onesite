//! 网址站点的预检：抓取目标页面自带的标题、描述与图标，供后台「新增站点」自动回填。
//!
//! 只发一次 GET，超时、体积与跳转次数都有硬上限；私网地址一律拒绝，
//! 避免后台被当成访问内网的跳板（SSRF）。

use std::net::IpAddr;
use std::time::Duration;

use serde_json::{json, Value};

use crate::naming;

/// 连接超时：站点打不开时后台宁可留空，也不要让表单一直转圈。
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// 整个请求（含读 body）的上限。
const TOTAL_TIMEOUT: Duration = Duration::from_secs(8);
/// 只解析 `<head>` 需要的部分，超出直接截断，避免拉整站大文件。
const MAX_BYTES: usize = 256 * 1024;
/// 最多跟随的跳转次数。
const MAX_REDIRECTS: usize = 5;
/// 与常见浏览器一致的 UA：不少站点对匿名请求直接给 403 或空壳页。
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

/// 预检结果：任一项抓不到就留空，由用户手填。
#[derive(Debug, Default)]
pub struct LinkPreview {
    /// 跟随跳转后的最终地址。
    pub url: String,
    pub title: String,
    pub description: String,
    pub icon_url: String,
}

impl LinkPreview {
    pub fn to_json(&self) -> Value {
        json!({
            "url": self.url,
            "title": self.title,
            "description": self.description,
            "icon_url": self.icon_url,
        })
    }
}

/// 预检一个网址：解析并校验地址 → 抓首页 → 提取标题/描述/图标。
pub async fn probe(raw: &str) -> Result<LinkPreview, String> {
    let target = Target::parse(raw)?;
    target.ensure_public().await?;

    let client = reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(TOTAL_TIMEOUT)
        .user_agent(USER_AGENT)
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                return attempt.stop();
            }
            match attempt.url().host_str() {
                Some(host) if !is_blocked_literal(host) => attempt.follow(),
                _ => attempt.stop(),
            }
        }))
        .build()
        .map_err(|err| format!("初始化请求失败：{err}"))?;

    let resp = client
        .get(target.url())
        .send()
        .await
        .map_err(|err| format!("访问站点失败：{err}"))?;
    let status = resp.status();
    let final_url = resp.url().to_string();
    if !status.is_success() {
        return Err(format!("站点返回 HTTP {}", status.as_u16()));
    }

    let html = read_body(resp).await?;
    let title = naming::extract_title(&html)
        .and_then(|raw| naming::sanitize_title(&raw))
        .unwrap_or_default();
    let description = naming::extract_meta_description(&html)
        .and_then(|raw| naming::sanitize_description(&raw))
        .unwrap_or_default();
    let icon_url = find_icon(&client, &final_url, &html).await.unwrap_or_default();

    Ok(LinkPreview {
        url: final_url,
        title,
        description,
        icon_url,
    })
}

/* ------------------------------ 地址校验 ------------------------------ */

struct Target {
    scheme: String,
    host: String,
    port: u16,
    path: String,
}

impl Target {
    fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("请先填写站点地址".to_string());
        }
        let (scheme, rest) = split_scheme(trimmed)
            .ok_or_else(|| "只支持 http:// 或 https:// 开头的网址".to_string())?;
        let default_port = if scheme == "https" { 443 } else { 80 };

        let mut authority = rest;
        let mut path = "/";
        if let Some(idx) = rest.find(['/', '?', '#']) {
            authority = &rest[..idx];
            path = if rest[idx..].starts_with('/') { &rest[idx..] } else { "/" };
        }
        // 去掉 user:pass@ 前缀
        let authority = authority.rsplit('@').next().unwrap_or(authority);
        if authority.is_empty() {
            return Err("网址缺少域名".to_string());
        }

        let (host, port) = if let Some(after) = authority.strip_prefix('[') {
            // IPv6 字面量：[::1]:8080
            let end = after
                .find(']')
                .ok_or_else(|| "IPv6 地址格式不正确".to_string())?;
            let host = after[..end].to_string();
            let port = after[end + 1..]
                .strip_prefix(':')
                .and_then(|p| p.parse::<u16>().ok())
                .unwrap_or(default_port);
            (host, port)
        } else {
            match authority.rsplit_once(':') {
                Some((host, port)) => (
                    host.to_string(),
                    port.parse::<u16>()
                        .map_err(|_| format!("端口不合法：{port}"))?,
                ),
                None => (authority.to_string(), default_port),
            }
        };

        if host.is_empty() || host.chars().any(|ch| ch.is_whitespace()) {
            return Err("网址里的域名不合法".to_string());
        }
        Ok(Self {
            scheme: scheme.to_string(),
            host,
            port,
            path: path.to_string(),
        })
    }

    fn url(&self) -> String {
        format!("{}://{}{}", self.scheme, self.authority(), self.path)
    }

    fn authority(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let default_port = if self.scheme == "https" { 443 } else { 80 };
        if self.port == default_port {
            host
        } else {
            format!("{host}:{}", self.port)
        }
    }

    /// 目标必须是公网地址：内网、回环、链路本地等一律拒绝。
    async fn ensure_public(&self) -> Result<(), String> {
        if let Ok(ip) = self.host.parse::<IpAddr>() {
            return if blocked(ip) {
                Err(format!("不允许访问内网地址 {ip}"))
            } else {
                Ok(())
            };
        }
        let addrs = tokio::net::lookup_host((self.host.as_str(), self.port))
            .await
            .map_err(|err| format!("域名解析失败：{err}"))?;
        let mut resolved = false;
        for addr in addrs {
            resolved = true;
            if blocked(addr.ip()) {
                return Err(format!("该域名指向内网地址 {}", addr.ip()));
            }
        }
        if !resolved {
            return Err("域名没有可用的解析记录".to_string());
        }
        Ok(())
    }
}

/// 拆出 scheme 与其余部分，只认 http / https。
fn split_scheme(raw: &str) -> Option<(&'static str, &str)> {
    let lower_prefix = raw
        .get(..8)
        .map(|head| head.to_ascii_lowercase())
        .unwrap_or_default();
    if lower_prefix.starts_with("https://") {
        return Some(("https", &raw[8..]));
    }
    if lower_prefix.starts_with("http://") {
        return Some(("http", &raw[7..]));
    }
    None
}

/// 主机名是 IP 字面量且属于内网时返回 true（跳转校验用，域名交给初始校验）。
fn is_blocked_literal(host: &str) -> bool {
    match host.parse::<IpAddr>() {
        Ok(ip) => blocked(ip),
        Err(_) => false,
    }
}

/// 不允许访问的地址段：回环、私网、链路本地、组播、保留与云厂商元数据网段。
fn blocked(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                || a == 0
                || (a == 100 && (64..128).contains(&b))
                || (a == 169 && b == 254)
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() {
                return true;
            }
            // IPv4 映射地址按内嵌的 v4 判断
            if let Some(v4) = v6.to_ipv4_mapped() {
                return blocked(IpAddr::V4(v4));
            }
            let segments = v6.segments();
            (segments[0] & 0xfe00) == 0xfc00 // fc00::/7 唯一本地地址
                || (segments[0] & 0xffc0) == 0xfe80 // fe80::/10 链路本地
        }
    }
}

/* ------------------------------ 页面解析 ------------------------------ */

/// 读取响应体，超过上限即截断，并按页面声明的字符集解码（国内站点多为 GBK）。
async fn read_body(mut resp: reqwest::Response) -> Result<String, String> {
    let mut buf: Vec<u8> = Vec::with_capacity(8 * 1024);
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|err| format!("读取页面失败：{err}"))?
    {
        buf.extend_from_slice(&chunk);
        if buf.len() >= MAX_BYTES {
            break;
        }
    }
    buf.truncate(MAX_BYTES);
    Ok(decode(&buf))
}

fn decode(bytes: &[u8]) -> String {
    let head_len = bytes.len().min(4096);
    let head = String::from_utf8_lossy(&bytes[..head_len]).to_ascii_lowercase();
    let encoding = match sniff_charset(&head).as_deref() {
        Some("gb2312") | Some("gbk") | Some("gb18030") => encoding_rs::GBK,
        Some("big5") => encoding_rs::BIG5,
        _ => encoding_rs::UTF_8,
    };
    let (text, _, _) = encoding.decode(bytes);
    text.into_owned()
}

/// 从头部嗅探 charset，兼容 `charset=gbk`、`charset="gbk"`、`charset = 'gbk'` 等写法。
fn sniff_charset(head: &str) -> Option<String> {
    let mut rest = head;
    while let Some(idx) = rest.find("charset") {
        rest = &rest[idx + "charset".len()..];
        let name: String = rest
            .trim_start_matches(|ch: char| ch == '=' || ch == '"' || ch == '\'' || ch.is_whitespace())
            .chars()
            .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
            .collect();
        if !name.is_empty() {
            return Some(name);
        }
    }
    None
}

/// 图标：页面 `<link rel="icon">` 优先，其次探测根目录 favicon.ico。
async fn find_icon(client: &reqwest::Client, base: &str, html: &str) -> Option<String> {
    for href in naming::html_icon_hrefs(html) {
        if let Some(url) = absolute_url(base, &href) {
            return Some(url);
        }
    }
    let fallback = absolute_url(base, "/favicon.ico")?;
    let resp = client.head(&fallback).send().await.ok()?;
    if resp.status().is_success() {
        Some(fallback)
    } else {
        None
    }
}

/// 把页面里的图标引用补成绝对地址。
fn absolute_url(base: &str, href: &str) -> Option<String> {
    let href = href.trim();
    if href.is_empty() || href.starts_with("data:") {
        return None;
    }
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(href.to_string());
    }
    let (scheme, rest) = split_scheme(base)?;
    if let Some(rest) = href.strip_prefix("//") {
        return Some(format!("{scheme}://{rest}"));
    }
    let origin_end = rest.find('/').unwrap_or(rest.len());
    let origin = format!("{scheme}://{}", &rest[..origin_end]);
    if href.starts_with('/') {
        return Some(format!("{origin}{href}"));
    }
    let path = &rest[origin_end..];
    let dir = match path.rfind('/') {
        Some(idx) => &path[..=idx],
        None => "/",
    };
    Some(format!("{origin}{dir}{href}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_url() {
        let target = Target::parse("https://example.com").expect("应能解析");
        assert_eq!(target.host, "example.com");
        assert_eq!(target.port, 443);
        assert_eq!(target.url(), "https://example.com/");
    }

    #[test]
    fn keeps_custom_port_and_path() {
        let target = Target::parse("http://example.com:8080/docs?a=1").expect("应能解析");
        assert_eq!(target.port, 8080);
        assert_eq!(target.url(), "http://example.com:8080/docs?a=1");
    }

    #[test]
    fn rejects_non_http_scheme() {
        assert!(Target::parse("ftp://example.com").is_err());
        assert!(Target::parse("example.com").is_err());
    }

    #[test]
    fn blocks_private_addresses() {
        assert!(blocked("127.0.0.1".parse().expect("v4")));
        assert!(blocked("192.168.1.10".parse().expect("v4")));
        assert!(blocked("169.254.169.254".parse().expect("v4")));
        assert!(blocked("::1".parse().expect("v6")));
        assert!(!blocked("1.1.1.1".parse().expect("v4")));
    }

    #[test]
    fn resolves_relative_icon() {
        assert_eq!(
            absolute_url("https://a.com/x/y", "logo.png").as_deref(),
            Some("https://a.com/x/logo.png")
        );
        assert_eq!(
            absolute_url("https://a.com/x/y", "/i.png").as_deref(),
            Some("https://a.com/i.png")
        );
        assert_eq!(
            absolute_url("https://a.com/x/y", "//cdn.a.com/i.png").as_deref(),
            Some("https://cdn.a.com/i.png")
        );
    }

    /// 真实联网用例：默认跳过，改抓取逻辑时用 `cargo test -- --ignored` 手动验证。
    #[tokio::test]
    #[ignore]
    async fn fetches_real_site() {
        let preview = probe("https://www.rust-lang.org").await.expect("应能抓取");
        assert!(preview.title.to_lowercase().contains("rust"), "标题：{}", preview.title);
        assert!(!preview.icon_url.is_empty(), "图标应能取到");
        assert!(
            preview.icon_url.starts_with("http"),
            "图标应为绝对地址：{}",
            preview.icon_url
        );
    }

    #[test]
    fn sniffs_charset_variants() {
        assert_eq!(sniff_charset("<meta charset=\"gbk\">").as_deref(), Some("gbk"));
        assert_eq!(sniff_charset("<meta charset=gb2312>").as_deref(), Some("gb2312"));
        assert_eq!(
            sniff_charset("<meta http-equiv=\"content-type\" content=\"text/html; charset=utf-8\">")
                .as_deref(),
            Some("utf-8")
        );
        assert_eq!(sniff_charset("<meta charset='big5'>").as_deref(), Some("big5"));
        assert_eq!(sniff_charset("<title>hello</title>").as_deref(), None);
    }

    #[test]
    fn decodes_gbk_page() {
        // 整页按 GBK 编码，头部声明 charset=gbk，标题为「中文」
        let mut bytes = b"<meta charset=\"gbk\"><title>".to_vec();
        bytes.extend_from_slice(&[0xd6u8, 0xd0, 0xce, 0xc4]);
        bytes.extend_from_slice(b"</title>");
        let html = decode(&bytes);
        assert!(html.contains("中文"));
    }
}
