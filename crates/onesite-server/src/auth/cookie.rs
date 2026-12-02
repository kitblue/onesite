//! 会话 Cookie 的读写。
//!
//! 统一使用 `HttpOnly + SameSite=Lax + Path=/`，可选 `Secure`（由配置控制，
//! 反向代理启用 HTTPS 后打开）。

use axum::http::{header, HeaderMap};
use onesite_core::config::Config;

/// 默认 Cookie 名（配置缺省时使用）。
pub const DEFAULT_COOKIE_NAME: &str = "onesite_sid";

/// 构造登录成功后下发的 `Set-Cookie` 值。
///
/// 有效期与 `Secure` 由调用方传入生效值（后台设置可覆盖启动配置）。
pub fn set_cookie(token: &str, config: &Config, ttl_secs: i64, secure: bool) -> String {
    let mut cookie = format!(
        "{}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={ttl_secs}",
        config.auth.cookie_name
    );
    if secure {
        cookie.push_str("; Secure");
    }
    cookie
}

/// 构造清除 Cookie 的 `Set-Cookie` 值（登出 / 会话失效）。
pub fn clear_cookie_named(name: &str) -> String {
    format!("{name}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0")
}

/// 使用默认 Cookie 名清除（错误响应里拿不到配置时使用）。
pub fn clear_cookie() -> String {
    clear_cookie_named(DEFAULT_COOKIE_NAME)
}

/// 从请求头解析会话令牌。
pub fn extract(headers: &HeaderMap, config: &Config) -> Option<String> {
    let name = if config.auth.cookie_name.is_empty() {
        DEFAULT_COOKIE_NAME
    } else {
        config.auth.cookie_name.as_str()
    };

    for value in headers.get_all(header::COOKIE) {
        let Ok(raw) = value.to_str() else { continue };
        for pair in raw.split(';') {
            let mut parts = pair.splitn(2, '=');
            let key = parts.next().unwrap_or("").trim();
            let val = parts.next().unwrap_or("").trim();
            if key == name && !val.is_empty() {
                return Some(val.to_owned());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn config() -> Config {
        Config::default()
    }

    #[test]
    fn set_cookie_has_security_attributes() {
        let config = config();
        let cookie = set_cookie("abc123", &config, config.session_ttl_secs(), false);
        assert!(cookie.starts_with("onesite_sid=abc123"));
        assert!(cookie.contains("HttpOnly"));
        assert!(cookie.contains("SameSite=Lax"));
        assert!(cookie.contains("Path=/"));
        assert!(!cookie.contains("Secure"));
        assert!(cookie.contains(&format!("Max-Age={}", config.session_ttl_secs())));
    }

    #[test]
    fn secure_flag_follows_argument() {
        let config = config();
        assert!(set_cookie("abc", &config, 60, true).contains("Secure"));
        assert!(!set_cookie("abc", &config, 60, false).contains("Secure"));
    }

    #[test]
    fn extract_reads_target_cookie() {
        let mut headers = HeaderMap::new();
        headers.append(
            header::COOKIE,
            HeaderValue::from_static("other=1; onesite_sid=token-1"),
        );
        assert_eq!(extract(&headers, &config()).as_deref(), Some("token-1"));
    }

    #[test]
    fn extract_ignores_missing_or_empty() {
        let mut headers = HeaderMap::new();
        headers.append(header::COOKIE, HeaderValue::from_static("onesite_sid="));
        assert_eq!(extract(&headers, &config()), None);

        let empty = HeaderMap::new();
        assert_eq!(extract(&empty, &config()), None);
    }

    #[test]
    fn clear_cookie_expires_immediately() {
        let cookie = clear_cookie_named("onesite_sid");
        assert!(cookie.contains("Max-Age=0"));
        assert!(cookie.contains("HttpOnly"));
    }
}
