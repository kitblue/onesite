//! 站点托管的纯逻辑：路径安全、MIME、ETag/Range、资源路径改写。
//!
//! 这里刻意不碰网络与数据库，全部是可用单元测试覆盖的纯函数；
//! HTTP 层在 [`crate::api::hosting`] 里组装。

use std::path::{Component, Path, PathBuf};

use crate::archive::looks_like_asset_path;

/// 托管过程中的失败原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostingError {
    /// 请求路径含越权片段（`..`、盘符、反斜杠等）。
    Traversal,
    /// 目标不存在（含目录缺少索引文件）。
    NotFound,
    /// 其它 IO 错误。
    Io(String),
}

impl std::fmt::Display for HostingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HostingError::Traversal => f.write_str("请求路径越权"),
            HostingError::NotFound => f.write_str("资源不存在"),
            HostingError::Io(message) => write!(f, "读取资源失败：{message}"),
        }
    }
}

impl std::error::Error for HostingError {}

/// 按扩展名给出 Content-Type；未知类型按二进制流处理。
pub fn content_type_for(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" | "cjs" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "jsonc" => "application/json; charset=utf-8",
        // 地图 / 数据可视化站点的主力数据格式，给正确类型省去前端猜。
        "geojson" => "application/geo+json",
        "topojson" => "application/topo+json",
        "map" => "application/json; charset=utf-8",
        "txt" => "text/plain; charset=utf-8",
        // 源码、脚本、锁文件按纯文本提供：可读但绝不被浏览器当脚本执行。
        "ts" | "tsx" | "jsx" | "py" | "sh" | "ps1" | "bat" | "ipynb" | "lock" | "sample" => {
            "text/plain; charset=utf-8"
        }
        "xml" => "application/xml; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "bmp" => "image/bmp",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "eot" => "application/vnd.ms-fontobject",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "pdf" => "application/pdf",
        "wasm" => "application/wasm",
        "zip" => "application/zip",
        // H5 游戏 / 3D 站点常见资源：Unity WebGL、Godot、Cocos、three.js 等
        "data" | "mem" | "pck" | "unityweb" | "bin" | "drc" | "basis" => "application/octet-stream",
        "glb" => "model/gltf-binary",
        "gltf" => "model/gltf+json",
        "ktx2" => "image/ktx2",
        "astc" => "image/astc",
        "webmanifest" => "application/manifest+json",
        "vtt" => "text/vtt; charset=utf-8",
        "atlas" | "fnt" | "csv" | "md" => "text/plain; charset=utf-8",
        "hdr" => "image/vnd.radiance",
        "exr" => "image/x-exr",
        "tif" | "tiff" => "image/tiff",
        "jxl" => "image/jxl",
        "apng" => "image/apng",
        "pvr" | "pkm" => "application/octet-stream",
        "aac" => "audio/aac",
        "m4a" => "audio/mp4",
        "flac" => "audio/flac",
        "opus" => "audio/opus",
        "oga" => "audio/ogg",
        "m3u8" => "application/vnd.apple.mpegurl",
        "m2ts" => "video/mp2t",
        "ttc" => "font/collection",
        "yaml" | "yml" => "application/yaml; charset=utf-8",
        "toml" => "application/toml; charset=utf-8",
        "glsl" | "vert" | "frag" | "wgsl" => "text/plain; charset=utf-8",
        "usdz" => "model/vnd.usdz+zip",
        "proto" => "text/plain; charset=utf-8",
        // 数据可视化静态站：MapLibre / deck.gl / DuckDB-WASM / 浏览器内推理模型
        "pmtiles" => "application/octet-stream",
        "pbf" => "application/x-protobuf",
        "parquet" => "application/vnd.apache.parquet",
        "arrow" | "feather" => "application/vnd.apache.arrow.file",
        "duckdb" | "onnx" | "tflite" | "safetensors" | "gguf" => "application/octet-stream",
        "jsonl" | "ndjson" => "application/x-ndjson",
        // 游戏 / 3D 资源：纹理、模型、预压缩流、字幕
        "dds" => "image/vnd-ms.dds",
        "ktx" => "image/ktx",
        "tga" => "image/x-tga",
        "stl" => "model/stl",
        "obj" => "text/plain; charset=utf-8",
        "fbx" | "ply" => "application/octet-stream",
        "br" | "gz" | "zst" | "lz4" => "application/octet-stream",
        "srt" | "lrc" | "ass" | "ssa" => "text/plain; charset=utf-8",
        "mov" => "video/quicktime",
        "m4v" => "video/x-m4v",
        _ => "application/octet-stream",
    }
}

/// 判断该文件是否需要做根绝对路径改写（只有文本类才需要）。
pub fn needs_rewrite(path: &Path) -> bool {
    matches!(
        content_type_for(path),
        "text/html; charset=utf-8" | "text/css; charset=utf-8" | "text/javascript; charset=utf-8"
    )
}

/// 百分号解码；非法转义原样保留。
pub fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let high = (bytes[i + 1] as char).to_digit(16);
            let low = (bytes[i + 2] as char).to_digit(16);
            if let (Some(high), Some(low)) = (high, low) {
                out.push((high * 16 + low) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 把 URL 里的相对路径片段转成安全的相对路径。
///
/// 拒绝：`..`、根、盘符前缀、反斜杠、含 `:` 的片段、以及空字节。
pub fn safe_relative(raw: &str) -> Result<PathBuf, HostingError> {
    let raw = raw.trim_matches('/');
    if raw.is_empty() {
        return Ok(PathBuf::new());
    }
    if raw.contains('\0') {
        return Err(HostingError::Traversal);
    }

    let mut out = PathBuf::new();
    for segment in raw.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        // Windows 下 `\` 也是分隔符，先拦掉再交给 Path 解析。
        if segment.contains('\\') || segment.contains(':') || segment == ".." {
            return Err(HostingError::Traversal);
        }
        out.push(segment);
    }

    // 双保险：任何非 Normal 组件都视为越权。
    for component in out.components() {
        match component {
            Component::Normal(_) => {}
            _ => return Err(HostingError::Traversal),
        }
    }
    Ok(out)
}

/// 在已规范化的站点根目录下解析出真实文件路径，并校验未逃出根目录。
///
/// * `relative` 为空或指向目录时，回退到 `index_file`；
/// * 目标必须是常规文件；
/// * 解析后必须以 `root` 为前缀（防符号链接逃逸）。
pub fn resolve_file(
    root: &Path,
    relative: &Path,
    index_file: &str,
) -> Result<PathBuf, HostingError> {
    let candidate = if relative.as_os_str().is_empty() {
        root.join(index_file)
    } else {
        root.join(relative)
    };

    let canonical = std::fs::canonicalize(&candidate).map_err(|err| match err.kind() {
        std::io::ErrorKind::NotFound => HostingError::NotFound,
        std::io::ErrorKind::PermissionDenied => HostingError::NotFound,
        _ => HostingError::Io(err.to_string()),
    })?;

    let mut resolved = canonical;
    if resolved.is_dir() {
        let index = resolved.join(index_file);
        resolved = std::fs::canonicalize(&index).map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound => HostingError::NotFound,
            _ => HostingError::Io(err.to_string()),
        })?;
        if resolved.is_dir() {
            return Err(HostingError::NotFound);
        }
    }

    if !resolved.starts_with(root) {
        return Err(HostingError::Traversal);
    }
    let meta = std::fs::metadata(&resolved).map_err(|err| HostingError::Io(err.to_string()))?;
    if !meta.is_file() {
        return Err(HostingError::NotFound);
    }
    // 托管文件一律流式读取（见 api::hosting::Prepared::Stream），不再限制单文件大小；
    // 只有需要引用改写的文本才会整文件读入，且另有 4MB 阈值。
    Ok(resolved)
}

/// 依据文件元信息生成强 ETag（长度 + 最后修改时间，纳秒精度）。
pub fn file_etag(meta: &std::fs::Metadata) -> String {
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("\"{:x}-{:x}\"", meta.len(), modified)
}

/// ETag 比较：容忍 `W/` 前缀与 `*`。
pub fn etag_matches(if_none_match: &str, etag: &str) -> bool {
    if if_none_match.trim() == "*" {
        return true;
    }
    if_none_match.split(',').any(|item| {
        let item = item.trim();
        let item = item.strip_prefix("W/").unwrap_or(item);
        item == etag
    })
}

/// 解析单段 `Range: bytes=...`，返回闭区间 `(start, end)`。
///
/// 不合法、跨段、或起点越界时返回 `None`（调用方回退成 200 全量）。
pub fn parse_range(header: &str, len: u64) -> Option<(u64, u64)> {
    if len == 0 {
        return None;
    }
    let spec = header.trim().strip_prefix("bytes=")?;
    if spec.contains(',') {
        // 多段请求自行降级为全量，避免实现 multipart/byteranges。
        return None;
    }
    let (start, end) = spec.split_once('-')?;
    let (start, end) = (start.trim(), end.trim());

    if start.is_empty() {
        // 后缀区间：bytes=-500
        let suffix: u64 = end.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = len.saturating_sub(suffix);
        return Some((start, len - 1));
    }

    let start: u64 = start.parse().ok()?;
    if start >= len {
        return None;
    }
    if end.is_empty() {
        // 开区间：bytes=5-
        return Some((start, len - 1));
    }
    let parsed_end: u64 = end.parse().ok()?;
    let end = parsed_end.min(len - 1);
    if end < start {
        return None;
    }
    Some((start, end))
}

/// 把 HTML / CSS / JS 里「根绝对路径」引用改写到站点前缀下。
///
/// * 相对路径（`a/b.png`）原样保留：托管 URL 与文件目录结构一致，浏览器本身就能解析；
/// * 以 `//` 开头的协议相对地址保留；
/// * `/api/...` 属于平台接口，保留，避免站点内部改写后打到错误位置；
/// * 已经带前缀的引用不重复改写。
pub fn rewrite_paths(body: &str, prefix: &str) -> String {
    rewrite_paths_typed(body, prefix, RewriteKind::Markup)
}

/// 引用的载体类型：同一段路径在 HTML、CSS、JS 里的可信度并不相同。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RewriteKind {
    /// HTML / SVG 属性：`href="/"`、`src="/img/a.png"` 都是真实站点路径。
    Markup,
    /// CSS：`url(/x)` 里的根路径就是资源路径。
    Css,
    /// JS 字符串：裸 `"/"` 多半是分隔符或路由键（`path.split("/")`、`case "/"`）。
    Script,
}

impl RewriteKind {
    /// 按文件路径推断载体类型。
    pub fn for_path(path: &Path) -> Self {
        match content_type_for(path) {
            value if value.starts_with("text/css") => Self::Css,
            value if value.starts_with("text/javascript") => Self::Script,
            _ => Self::Markup,
        }
    }
}

/// 带载体类型的改写入口：托管响应按真实文件类型选择策略。
pub fn rewrite_paths_typed(body: &str, prefix: &str, kind: RewriteKind) -> String {
    let prefix = prefix.trim_end_matches('/');
    // 存储层（上传解包）写的是部署无关的 `/s/{slug}`；挂到子路径后 prefix 会多出部署前缀，
    // 这时文件里已带 `/s/{slug}` 的引用还要再补上部署前缀，不能按“已改写”跳过。
    let stored = without_base_prefix(prefix);
    let bytes = body.as_bytes();
    let mut out = String::with_capacity(body.len() + 32);
    let mut i = 0usize;

    while i < bytes.len() {
        let current = bytes[i];

        // 1) 引号包裹的取值：href="/x"、src='/x'、fetch("/x")
        if current == b'"' || current == b'\'' {
            let quote = current;
            let mut end = i + 1;
            while end < bytes.len() && bytes[end] != quote {
                end += 1;
            }
            if end >= bytes.len() {
                out.push_str(&body[i..]);
                break;
            }
            out.push(quote as char);
            out.push_str(&rewrite_value(&body[i + 1..end], prefix, &stored, kind));
            out.push(quote as char);
            i = end + 1;
            continue;
        }

        // 2) CSS 里不带引号的 url(/x)
        if (current == b'u' || current == b'U')
            && bytes.len() >= i + 4
            && bytes[i..i + 4].eq_ignore_ascii_case(b"url(")
        {
            out.push_str(&body[i..i + 4]);
            i += 4;
            let mut value_start = i;
            while value_start < bytes.len()
                && (bytes[value_start] == b' ' || bytes[value_start] == b'\t')
            {
                value_start += 1;
            }
            out.push_str(&body[i..value_start]);
            if value_start < bytes.len() && bytes[value_start] == b'/' {
                let mut value_end = value_start;
                while value_end < bytes.len()
                    && bytes[value_end] != b')'
                    && bytes[value_end] != b' '
                    && bytes[value_end] != b'\n'
                    && bytes[value_end] != b'\r'
                {
                    value_end += 1;
                }
                out.push_str(&rewrite_value(&body[value_start..value_end], prefix, &stored, kind));
                i = value_end;
            } else {
                i = value_start;
            }
            continue;
        }

        // 3) 其余按 UTF-8 字符整体搬运，避免切断多字节字符。
        let width = utf8_width(current);
        let end = (i + width).min(bytes.len());
        out.push_str(&body[i..end]);
        i = end;
    }

    out
}

fn utf8_width(byte: u8) -> usize {
    if byte < 0x80 {
        1
    } else if byte >> 5 == 0b110 {
        2
    } else if byte >> 4 == 0b1110 {
        3
    } else {
        4
    }
}

/// 去掉部署前缀，还原出存储层使用的站点前缀：`/app/onesite/s/a` → `/s/a`。
fn without_base_prefix(prefix: &str) -> String {
    let base = crate::base_path::get();
    if base.is_empty() {
        return prefix.to_owned();
    }
    match prefix.strip_prefix(base) {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => rest.to_owned(),
        _ => prefix.to_owned(),
    }
}

fn rewrite_value(value: &str, prefix: &str, stored: &str, kind: RewriteKind) -> String {
    if !value.starts_with('/') {
        return value.to_owned();
    }
    if value.starts_with("//") {
        return value.to_owned();
    }
    if value == "/api" || value.starts_with("/api/") {
        return value.to_owned();
    }
    if value == prefix || value.starts_with(&format!("{prefix}/")) {
        return value.to_owned();
    }
    // 存储层写下的 `/s/{slug}` 引用：只补部署前缀，其余部分原样保留。
    if stored != prefix {
        if value == stored {
            return prefix.to_owned();
        }
        if let Some(rest) = value.strip_prefix(&format!("{stored}/")) {
            return format!("{prefix}/{rest}");
        }
    }
    if value.contains("..") {
        return value.to_owned();
    }
    if value.contains(' ') {
        return value.to_owned();
    }
    // 脚本里的 `"/"`、`"/docs/"` 是字符串处理逻辑而不是资源地址，改写会改坏功能；
    // 只有带资源扩展名的路径才按资源引用看待。
    if kind == RewriteKind::Script
        && (value == "/" || value.ends_with('/') || !looks_like_asset_path(&value[1..]))
    {
        return value.to_owned();
    }
    format!("{prefix}{value}")
}

/// 按资源类型给出缓存策略：站点是可整体更新的，所以只给「不会随内容迭代频繁变化」的
/// 二进制资源长缓存，文档与数据一律 `no-cache`（靠 ETag / Last-Modified 走协商缓存）。
pub fn cache_control_for(content_type: &str) -> &'static str {
    if content_type.starts_with("text/html")
        || content_type.starts_with("application/json")
        || content_type.starts_with("application/manifest+json")
        || content_type.starts_with("application/xml")
        || content_type.starts_with("application/yaml")
        || content_type.starts_with("application/toml")
        || content_type.starts_with("text/plain")
        || content_type.starts_with("text/vtt")
        || content_type.starts_with("text/xml")
    {
        return "no-cache";
    }
    if content_type.starts_with("text/javascript")
        || content_type.starts_with("text/css")
        || content_type == "application/wasm"
        || content_type == "application/octet-stream"
    {
        return "public, max-age=3600";
    }
    "public, max-age=604800"
}

/// 运行时二次拦截敏感路径：即使压缩包里夹带了版本库、私钥、环境变量文件，
/// 也不对外分发（解压阶段已经跳过，这里再兜一层）。
pub fn is_blocked_relative(relative: &Path) -> bool {
    relative.components().any(|component| match component {
        Component::Normal(segment) => segment
            .to_str()
            .map(|segment| {
                let lower = segment.to_ascii_lowercase();
                lower == ".git"
                    || lower == ".svn"
                    || lower == ".hg"
                    || lower == ".env"
                    || lower.starts_with(".env.")
                    || lower == ".htaccess"
                    || lower == ".htpasswd"
                    || lower == ".user.ini"
                    || lower == "web.config"
                    || lower == "id_rsa"
                    || lower == "id_ed25519"
                    || lower.ends_with(".pem")
                    || lower.ends_with(".key")
            })
            .unwrap_or(false),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write(root: &Path, name: &str, body: &str) -> PathBuf {
        let path = root.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("创建目录");
        }
        let mut file = std::fs::File::create(&path).expect("创建文件");
        file.write_all(body.as_bytes()).expect("写入文件");
        path
    }

    #[test]
    fn content_type_covers_web_assets() {
        assert_eq!(
            content_type_for(Path::new("a/index.html")),
            "text/html; charset=utf-8"
        );
        assert_eq!(
            content_type_for(Path::new("a/app.JS")),
            "text/javascript; charset=utf-8"
        );
        assert_eq!(content_type_for(Path::new("a/logo.webp")), "image/webp");
        assert_eq!(
            content_type_for(Path::new("a/blob.unknown")),
            "application/octet-stream"
        );
    }

    #[test]
    fn percent_decode_handles_escapes() {
        assert_eq!(percent_decode("caf%C3%A9"), "café");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }

    #[test]
    fn safe_relative_rejects_traversal() {
        assert_eq!(safe_relative("../etc/passwd"), Err(HostingError::Traversal));
        assert_eq!(safe_relative("a/../../b"), Err(HostingError::Traversal));
        assert_eq!(safe_relative(r"..\windows"), Err(HostingError::Traversal));
        assert_eq!(safe_relative("C:/windows"), Err(HostingError::Traversal));
        assert_eq!(safe_relative("a/%00"), Ok(PathBuf::from("a/%00")));
        assert_eq!(
            safe_relative("assets/app.js"),
            Ok(PathBuf::from("assets/app.js"))
        );
        assert_eq!(safe_relative("/"), Ok(PathBuf::new()));
    }

    #[test]
    fn resolve_file_blocks_escape() {
        let dir = tempfile::tempdir().expect("临时目录");
        let root = dir.path().join("demo");
        std::fs::create_dir_all(&root).expect("建站点目录");
        write(&root, "index.html", "<h1>hi</h1>");
        write(&root, "assets/app.css", "body{}");
        write(dir.path(), "secret.txt", "top-secret");

        let root = std::fs::canonicalize(&root).expect("规范化");

        assert!(resolve_file(&root, Path::new(""), "index.html").is_ok());
        assert!(resolve_file(&root, Path::new("assets/app.css"), "index.html").is_ok());
        assert!(resolve_file(&root, Path::new("assets"), "index.html").is_err());
        assert_eq!(
            resolve_file(&root, Path::new("../secret.txt"), "index.html"),
            Err(HostingError::Traversal)
        );
        assert!(matches!(
            resolve_file(&root, Path::new("nope.html"), "index.html"),
            Err(HostingError::NotFound)
        ));
    }

    #[test]
    fn directory_index_fallback() {
        let dir = tempfile::tempdir().expect("临时目录");
        let root = dir.path().join("demo");
        write(&root, "index.html", "root");
        write(&root, "blog/index.html", "blog");
        let root = std::fs::canonicalize(&root).expect("规范化");

        let file = resolve_file(&root, Path::new("blog"), "index.html").expect("回退 index");
        assert!(file.ends_with("blog/index.html"));
    }

    #[test]
    fn etag_and_range() {
        assert!(etag_matches("\"abc\"", "\"abc\""));
        assert!(etag_matches("W/\"abc\", \"other\"", "\"abc\""));
        assert!(etag_matches("*", "\"abc\""));
        assert!(!etag_matches("\"other\"", "\"abc\""));

        assert_eq!(parse_range("bytes=0-3", 10), Some((0, 3)));
        assert_eq!(parse_range("bytes=5-", 10), Some((5, 9)));
        assert_eq!(parse_range("bytes=-4", 10), Some((6, 9)));
        assert_eq!(parse_range("bytes=0-100", 10), Some((0, 9)));
        assert_eq!(parse_range("bytes=0-3,5-6", 10), None);
        assert_eq!(parse_range("bytes=20-30", 10), None);
        assert_eq!(parse_range("items=0-3", 10), None);
        assert_eq!(parse_range("bytes=3-1", 10), None);
    }

    #[test]
    fn rewrite_root_absolute_only() {
        let html = r#"<link href="/style.css"><img src='/img/a.png'><a href="rel/page.html">x</a><a href="//cdn.x/y.js">c</a>"#;
        let out = rewrite_paths(html, "/s/demo");
        assert!(out.contains(r#"href="/s/demo/style.css""#));
        assert!(out.contains(r#"src='/s/demo/img/a.png'"#));
        assert!(out.contains(r#"href="rel/page.html""#));
        assert!(out.contains(r#"href="//cdn.x/y.js""#));

        let css = "body{background:url(/bg.png)} .a{background:url( '/x/y.png' )}";
        let out = rewrite_paths(css, "/s/demo");
        assert!(out.contains("url(/s/demo/bg.png)"));
        assert!(out.contains("url( '/s/demo/x/y.png' )"));

        let js = "fetch('/api/data').then(()=>location.assign(\"/page/2\"))";
        let out = rewrite_paths(js, "/s/demo");
        assert!(out.contains("fetch('/api/data')"));
        assert!(out.contains(r#"location.assign("/s/demo/page/2")"#));

        // 已带前缀时不重复改写
        let again = rewrite_paths(r#"<a href="/s/demo/x">"#, "/s/demo");
        assert!(again.contains(r#"href="/s/demo/x""#));
    }

    #[test]
    fn rewrite_keeps_utf8_intact() {
        let html = r#"<p>中文说明</p><img src="/图/标.png">"#;
        let out = rewrite_paths(html, "/s/demo");
        assert!(out.contains("中文说明"));
        assert!(out.contains(r#"src="/s/demo/图/标.png""#));
    }
    #[test]
    fn script_kind_keeps_routes_and_rewrites_assets() {
        let js = r#"const a="/assets/app.js"; const b="/"; const c="/topics/"; const d="/a b.png"; const e="/page/2";"#;
        let out = rewrite_paths_typed(js, "/s/demo", RewriteKind::Script);
        assert!(out.contains(r#""/s/demo/assets/app.js""#), "{out}");
        assert!(out.contains(r#""/""#), "{out}");
        assert!(out.contains(r#""/topics/""#), "{out}");
        assert!(out.contains(r#""/a b.png""#), "{out}");
        assert!(out.contains(r#""/page/2""#), "{out}");
    }

    #[test]
    fn markup_kind_still_rewrites_bare_root() {
        let html = r#"<a href="/">home</a><img src="/img/a.png">"#;
        let out = rewrite_paths_typed(html, "/s/demo", RewriteKind::Markup);
        assert!(out.contains(r#"href="/s/demo/""#), "{out}");
        assert!(out.contains(r#"src="/s/demo/img/a.png""#), "{out}");
    }
}
