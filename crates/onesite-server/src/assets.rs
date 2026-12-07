//! 静态资源：编译期嵌入二进制（`rust-embed`），运行时零磁盘依赖。
//!
//! 目录 `crates/onesite-server/assets/` 即前端产物目录；
//! 3.0 前端迁移完成后把构建产物放进去即可，无需改动本模块。

use axum::http::{header, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rust_embed::RustEmbed;
use serde_json::json;

/// 编译期嵌入的资源集合。
#[derive(RustEmbed)]
#[folder = "assets/"]
struct Asset;

/// 打赏收款码的内置默认图（后端未上传自有图片时使用）。
///
/// 放在 `static/`（不会被前端构建同步清空），编译期嵌入二进制，
/// 因此默认图也不需要落盘到数据目录。
pub const DONATION_QR_DEFAULT: &[u8] = include_bytes!("../static/donation_qr.webp");

/// 内置默认图的 MIME。
pub const DONATION_QR_DEFAULT_MIME: &str = "image/webp";

/// 按扩展名推断 Content-Type（避免引入额外依赖）。
fn content_type(path: &str) -> &'static str {
    match path
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "wasm" => "application/wasm",
        "txt" | "map" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// 读取并封装一个嵌入文件；不存在返回统一 JSON 404。
fn serve(path: &str) -> Response {
    let Some(file) = Asset::get(path) else {
        return not_found();
    };
    let body = file.data.into_owned();
    // `assets/` 下的文件名带内容哈希，可长期缓存；入口 HTML 必须每次协商。
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type(path)),
            (header::CACHE_CONTROL, cache),
        ],
        body,
    )
        .into_response()
}

fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({
            "ok": false,
            "error": {"code": "not_found", "message": "资源不存在"}
        })),
    )
        .into_response()
}

/// 首页。
pub async fn index() -> Response {
    serve("index.html")
}

/// 客户端源码运行时资源：`/runtime/source-runtime.js` 与 `/runtime/esbuild.wasm`。
///
/// 未构建的前端源码站点在浏览器里跑构建时，需要这两个文件；它们不属于任何站点目录，
/// 由服务端以只读方式提供，内容在编译期嵌入，运行时不需要额外磁盘文件。
/// 只放行白名单文件名，避免被拿来遍历其它嵌入资源。
pub async fn runtime(axum::extract::Path(name): axum::extract::Path<String>) -> Response {
    if !matches!(name.as_str(), "source-runtime.js" | "esbuild.wasm") {
        return not_found();
    }
    let rel = format!("runtime/{name}");
    let Some(file) = Asset::get(&rel) else {
        return not_found();
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type(&rel)),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        file.data.into_owned(),
    )
        .into_response()
}

/// 管理页：与首页共用同一份 SPA 入口，具体视图由前端路由按 `location.pathname` 渲染。
pub async fn admin() -> Response {
    serve("index.html")
}

/// 独立打赏页：同样复用 SPA 入口，由前端 `/donate` 路由渲染独立页面。
pub async fn donate() -> Response {
    serve("index.html")
}

/// 兜底：`/api/*` 返回 JSON 404，其余按静态资源路径查找，找不到回落首页（SPA 路由）。
pub async fn fallback(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');

    if path.starts_with("api/") {
        return not_found();
    }
    if path.is_empty() {
        return serve("index.html");
    }
    if Asset::get(path).is_some() {
        return serve(path);
    }
    // 非资源请求（无扩展名）视为前端路由，回落到首页。
    if !path.rsplit('/').next().unwrap_or("").contains('.') {
        return serve("index.html");
    }
    not_found()
}
