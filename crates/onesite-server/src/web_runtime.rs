//! 客户端源码运行时（source-runtime）的入口改写。
//!
//! 目标：上传的站点是「未构建的前端源码工程」（Vite / TS / JSX）时，
//! 不再要求使用者先本地 `npm run build`，也不要求服务器安装 Node / npm / esbuild。
//! 服务端只做一件事——把入口 HTML 里指向源码的 `<script type="module" src="...">`
//! 换成运行时引导脚本，真正的转译、依赖解析与打包全部在访问者的浏览器里完成。
//!
//! 服务端在这里不读、不解压、不编译任何源码文件，只做字符串替换，因此「计算由客户端进行」。

/// 前端源码入口的扩展名：命中这些扩展名就认为该 script 指向源码而非构建产物。
const SOURCE_EXTS: [&str; 6] = [".ts", ".tsx", ".jsx", ".vue", ".mts", ".svelte"];

/// 浏览器端运行时脚本在服务器根的固定路径（不属于站点目录，不受站点路径改写影响）。
pub const RUNTIME_SCRIPT: &str = "/runtime/source-runtime.js";

/// 与 `web/scripts/copy-runtime.mjs` 同步的 esbuild-wasm 版本。
const ESBUILD_VERSION: &str = "0.24.2";

/// 默认依赖 CDN：裸模块（react / three …）由浏览器从这里取。
const DEFAULT_CDN: &str = "https://esm.sh";

/// 运行时 CDN 可用环境变量覆盖，便于换自建镜像或离线内网部署。
const CDN_ENV: &str = "ONESITE_RUNTIME_CDN";

fn cdn_base() -> String {
    match std::env::var(CDN_ENV) {
        Ok(value) if !value.trim().is_empty() => value.trim().trim_end_matches('/').to_owned(),
        _ => DEFAULT_CDN.to_owned(),
    }
}

/// 改写结果：告诉调用方是否发生了替换（发生替换才需要走 Inline 分支）。
pub struct Rewritten {
    /// 改写后的完整 HTML。
    pub html: String,
    /// 被打包的源码入口（已含站点前缀，供前端运行时直接 fetch）。
    pub entry: String,
}

/// 判断 src 是否指向前端源码而不是构建产物。
fn is_source_src(src: &str) -> bool {
    let lower = src.to_ascii_lowercase();
    let path = lower.split(['?', '#']).next().unwrap_or_default();
    if SOURCE_EXTS.iter().any(|ext| path.ends_with(ext)) {
        return true;
    }
    // 兜底：构建产物不会放在 src/ 目录下。
    path.contains("/src/") && (path.ends_with(".js") || path.ends_with(".mjs"))
}

/// 从 `<script ...>` 的属性串里取 src。
fn attr_src(attrs: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let key = format!("src={quote}");
        let lower = attrs.to_ascii_lowercase();
        if let Some(pos) = lower.find(&key) {
            let rest = &attrs[pos + key.len()..];
            if let Some(end) = rest.find(quote) {
                return Some(rest[..end].to_owned());
            }
        }
    }
    None
}

fn is_module_script(attrs: &str) -> bool {
    let lower = attrs.to_ascii_lowercase();
    let compact = lower.replace(' ', "");
    compact.contains("type=\"module\"")
        || compact.contains("type='module'")
        || compact.contains("type=module")
}

/// 找到第一个指向源码的 module script，返回 (标签起点, 标签终点, src)。
fn find_source_script(html: &str) -> Option<(usize, usize, String)> {
    let lower = html.to_ascii_lowercase();
    let mut cursor = 0usize;
    while let Some(rel) = lower[cursor..].find("<script") {
        let start = cursor + rel;
        let open_end = start + lower[start..].find('>')?;
        let attrs = &html[start + "<script".len()..open_end];
        let self_closing = attrs.trim_end().ends_with('/');
        let mut end = open_end + 1;
        if !self_closing {
            if let Some(close) = lower[end..].find("</script>") {
                end += close + "</script>".len();
            }
        }
        if is_module_script(attrs) {
            if let Some(src) = attr_src(attrs) {
                if is_source_src(&src) {
                    return Some((start, end, src));
                }
            }
        }
        cursor = end;
    }
    None
}

fn json_escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

/// 生成注入片段：运行时配置 + 引导脚本 + 首屏占位。
fn build_injection(entry: &str, prefix: &str) -> String {
    let base = if prefix.is_empty() {
        "/".to_owned()
    } else {
        format!("{prefix}/")
    };
    let root = base.clone();
    // 运行时脚本与 esbuild wasm 都挂在应用根上；统一网关下必须带上部署前缀。
    let runtime_script = crate::base_path::join(RUNTIME_SCRIPT);
    let wasm = crate::base_path::join("/runtime/esbuild.wasm");
    let config = format!(
        "{{\"entry\":\"{}\",\"root\":\"{}\",\"base\":\"{}\",\"cdn\":\"{}\",\"wasm\":\"{}\",\"esbuild\":\"{}\"}}",
        json_escape(entry),
        json_escape(&root),
        json_escape(&base),
        json_escape(&cdn_base()),
        json_escape(&wasm),
        ESBUILD_VERSION
    );
    format!(
        "<script id=\"onesite-source\" type=\"application/json\">{config}</script>\
         <script type=\"module\" src=\"{runtime_script}\"></script>\
         <div id=\"onesite-source-boot\" style=\"font:13px/1.6 ui-monospace,Consolas,monospace;\
color:#8b93a3;padding:16px\">正在浏览器内转译并打包站点源码…</div>"
    )
}

/// 把入口 HTML 改写成「浏览器端构建」版本。
///
/// * `html`：已完成站点路径改写的入口 HTML；
/// * `prefix`：站点访问前缀，例如 `/s/my-site`（用于推导 root / base）。
///
/// 没有找到源码入口时返回 `None`，调用方按原样输出，不影响普通静态站点。
pub fn rewrite_entry(html: &str, prefix: &str) -> Option<Rewritten> {
    let (start, end, src) = find_source_script(html)?;
    let injected = build_injection(&src, prefix);

    let mut out = String::with_capacity(html.len() + injected.len() + 64);
    out.push_str(&html[..start]);
    out.push_str(&html[end..]);

    // 注入点优先 </head>，其次 </body>，都没有就放最前面。
    let lower = out.to_ascii_lowercase();
    let insertion = lower
        .find("</head>")
        .or_else(|| lower.find("</body>"))
        .unwrap_or(0);
    out.insert_str(insertion, &injected);

    Some(Rewritten {
        html: out,
        entry: src,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_vite_entry() {
        let html = "<!doctype html><html><head><script type=\"module\" src=\"/s/demo/src/main.ts\"></script></head><body><div id=\"app\"></div></body></html>";
        let out = rewrite_entry(html, "/s/demo").expect("应当命中源码入口");
        assert_eq!(out.entry, "/s/demo/src/main.ts");
        assert!(out.html.contains("onesite-source"));
        assert!(out.html.contains(RUNTIME_SCRIPT));
        assert!(!out
            .html
            .contains("type=\"module\" src=\"/s/demo/src/main.ts\""));
        assert!(out.html.contains("<div id=\"app\"></div>"));
    }

    #[test]
    fn keeps_built_site_untouched() {
        let html = "<html><head><script type=\"module\" src=\"/s/demo/assets/index-abc.js\"></script></head></html>";
        assert!(rewrite_entry(html, "/s/demo").is_none());
    }

    #[test]
    fn detects_jsx_entry() {
        let html = "<head><script src='/s/x/src/App.jsx' type='module'></script></head>";
        let out = rewrite_entry(html, "/s/x").unwrap();
        assert_eq!(out.entry, "/s/x/src/App.jsx");
    }
}
