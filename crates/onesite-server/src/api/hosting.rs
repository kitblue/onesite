//! 站点托管 HTTP 层：`/s/{slug}/` 及其子路径。
//!
//! 只服务「可见」站点，隐藏站点与不存在的站点一律 404，避免枚举探测。
//! 文件读取 + 路径校验放在阻塞线程池里执行，不占 async 运行时。

use std::io::SeekFrom;
use std::path::{Path as StdPath, PathBuf};

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

use onesite_core::validate;

use crate::hosting::{
    cache_control_for, content_type_for, etag_matches, file_etag, is_blocked_relative,
    needs_rewrite, parse_range, percent_decode, resolve_file, rewrite_paths_typed, HostingError,
    RewriteKind,
};
use crate::state::AppState;
use crate::store::{settings, sites};

/// 只有需要改写包内引用的小文本文件才整文件读入内存，
/// 其余文件一律走流式读取，避免大图/大视频把进程内存撑爆。
/// 阈值与解压阶段 `archive::MAX_REWRITE_SIZE` 保持一致。
const MAX_INLINE_REWRITE: u64 = 4 * 1024 * 1024;

/// 阻塞线程里准备好的文件内容。
enum Prepared {
    /// 需要改写引用路径的小文本文件：已在内存里完成改写。
    Inline {
        bytes: Vec<u8>,
        etag: String,
        content_type: &'static str,
        modified: Option<std::time::SystemTime>,
    },
    /// 其余文件：只记录路径与长度，响应时按 Range 流式读取。
    Stream {
        path: PathBuf,
        len: u64,
        etag: String,
        content_type: &'static str,
        modified: Option<std::time::SystemTime>,
    },
}

impl Prepared {
    fn modified(&self) -> Option<std::time::SystemTime> {
        match self {
            Self::Inline { modified, .. } | Self::Stream { modified, .. } => *modified,
        }
    }

    fn len(&self) -> u64 {
        match self {
            Prepared::Inline { bytes, .. } => bytes.len() as u64,
            Prepared::Stream { len, .. } => *len,
        }
    }

    fn etag(&self) -> &str {
        match self {
            Prepared::Inline { etag, .. } | Prepared::Stream { etag, .. } => etag,
        }
    }

    fn content_type(&self) -> &'static str {
        match self {
            Prepared::Inline { content_type, .. } | Prepared::Stream { content_type, .. } => {
                content_type
            }
        }
    }

    /// 取 `[start, start + length)` 区间的内容；流式分支不会把整个文件读进内存。
    async fn slice(&self, start: u64, length: u64) -> Result<Body, HostingError> {
        match self {
            Prepared::Inline { bytes, .. } => {
                let begin = usize::try_from(start)
                    .unwrap_or(usize::MAX)
                    .min(bytes.len());
                let want = usize::try_from(length).unwrap_or(usize::MAX);
                let end = begin.saturating_add(want).min(bytes.len());
                Ok(Body::from(bytes[begin..end].to_vec()))
            }
            Prepared::Stream { path, .. } => {
                let mut file = tokio::fs::File::open(path)
                    .await
                    .map_err(|err| HostingError::Io(err.to_string()))?;
                if start > 0 {
                    file.seek(SeekFrom::Start(start))
                        .await
                        .map_err(|err| HostingError::Io(err.to_string()))?;
                }
                let reader = file.take(length);
                Ok(Body::from_stream(ReaderStream::new(reader)))
            }
        }
    }
}

fn prepare(root: &StdPath, relative: &StdPath, index_file: &str) -> Result<Prepared, HostingError> {
    let path = resolve_file(root, relative, index_file)?;
    let meta = std::fs::metadata(&path).map_err(|err| HostingError::Io(err.to_string()))?;
    let etag = file_etag(&meta);
    let content_type = content_type_for(&path);

    if needs_rewrite(&path) && meta.len() <= MAX_INLINE_REWRITE {
        let bytes = std::fs::read(&path).map_err(|err| HostingError::Io(err.to_string()))?;
        let prefix = format!("/s/{}", root_slug(root).unwrap_or_default());
        let bytes = match std::str::from_utf8(&bytes) {
            Ok(text) => {
                let rewritten = rewrite_paths_typed(text, &prefix, RewriteKind::for_path(&path));
                // 未构建的前端源码站点：把指向源码的入口 script 换成浏览器端运行时。
                // 转译 / 依赖解析 / 打包全部由访问者的浏览器完成，服务器不做任何计算。
                let rewritten = if content_type.starts_with("text/html") {
                    match crate::web_runtime::rewrite_entry(&rewritten, &prefix) {
                        Some(patch) => patch.html,
                        None => rewritten,
                    }
                } else {
                    rewritten
                };
                rewritten.into_bytes()
            }
            Err(_) => bytes,
        };
        return Ok(Prepared::Inline {
            bytes,
            etag,
            content_type,
            modified: meta.modified().ok(),
        });
    }

    Ok(Prepared::Stream {
        path,
        len: meta.len(),
        etag,
        content_type,
        modified: meta.modified().ok(),
    })
}

fn root_slug(root: &StdPath) -> Option<String> {
    root.file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.to_owned())
}

fn not_found() -> Response {
    let body = "<!doctype html><meta charset=\"utf-8\"><title>404</title>\
                <h1>404</h1><p>站点或页面不存在。</p>";
    (
        StatusCode::NOT_FOUND,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

fn error_response(err: HostingError) -> Response {
    match err {
        HostingError::Traversal => (
            StatusCode::BAD_REQUEST,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            "非法的资源路径\n",
        )
            .into_response(),
        HostingError::TooLarge => (
            StatusCode::PAYLOAD_TOO_LARGE,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            "文件过大，无法预览\n",
        )
            .into_response(),
        HostingError::NotFound => not_found(),
        HostingError::Io(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            "读取站点资源失败\n",
        )
            .into_response(),
    }
}

/// `/s/{slug}` 与 `/s/{slug}/` 入口（等价于请求站点根）。
pub async fn serve_root(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    serve(&state, &headers, slug, String::new()).await
}

/// `/s/{slug}/{*rest}` 子路径入口。
pub async fn serve_path(
    State(state): State<AppState>,
    Path((slug, rest)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    serve(&state, &headers, slug, rest).await
}

async fn serve(state: &AppState, headers: &HeaderMap, slug: String, rest: String) -> Response {
    // slug 非法直接当不存在处理，不给出额外信息。
    if validate::normalize_slug(&slug).is_err() {
        return not_found();
    }

    let site = match sites::find_visible_by_slug(&state.db, &slug).await {
        Ok(Some(site)) => site,
        Ok(None) => return not_found(),
        Err(_) => return error_response(HostingError::Io("查询站点失败".to_owned())),
    };
    let _ = site;

    let flat = match settings::load(&state.db).await {
        Ok(flat) => flat,
        Err(_) => return error_response(HostingError::Io("读取设置失败".to_owned())),
    };
    let index_file = flat
        .get("hosting.index_file")
        .filter(|value| !value.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| "index.html".to_owned());
    let spa_fallback = flat
        .get("hosting.spa_fallback")
        .map(|value| value == "true")
        .unwrap_or(false);

    // 跨域隔离：开启后输出 COOP/COEP，WASM 版仿真才能拿到 SharedArrayBuffer。
    let isolation = flat
        .get("hosting.cross_origin_isolation")
        .map(|value| value == "true")
        .unwrap_or(false);

    let root = crate::paths::resolve(state).await.sites_dir.join(&slug);
    let decoded = percent_decode(rest.trim_start_matches('/'));
    let relative = match crate::hosting::safe_relative(&decoded) {
        Ok(relative) => relative,
        Err(err) => return error_response(err),
    };
    if is_blocked_relative(&relative) {
        return not_found();
    }

    let index_file_clone = index_file.clone();
    let relative_clone = relative.clone();
    let root_clone = root.clone();
    let mut result = tokio::task::spawn_blocking(move || {
        let canonical_root =
            std::fs::canonicalize(&root_clone).map_err(|_| HostingError::NotFound)?;
        prepare(&canonical_root, &relative_clone, &index_file_clone)
    })
    .await;

    if let Ok(Err(HostingError::NotFound)) = result {
        // SPA 回退：无扩展名的前端路由一律交给 index.html，由前端自己处理。
        let has_extension = relative
            .extension()
            .and_then(|value| value.to_str())
            .is_some();
        if spa_fallback && !has_extension {
            let root_clone = root.clone();
            let index_file_clone = index_file.clone();
            result = tokio::task::spawn_blocking(move || {
                let canonical_root =
                    std::fs::canonicalize(&root_clone).map_err(|_| HostingError::NotFound)?;
                prepare(&canonical_root, StdPath::new(""), &index_file_clone)
            })
            .await;
        }
    }

    let prepared = match result {
        Ok(Ok(prepared)) => prepared,
        Ok(Err(err)) => return error_response(err),
        Err(err) => return error_response(HostingError::Io(err.to_string())),
    };

    respond(headers, prepared, isolation).await
}

async fn respond(headers: &HeaderMap, prepared: Prepared, isolation: bool) -> Response {
    let total = prepared.len();
    let etag = prepared.etag().to_owned();
    let content_type = prepared.content_type();
    let mut response_headers = HeaderMap::new();
    response_headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    response_headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    response_headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(cache_control_for(content_type)),
    );
    response_headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    // 站点资源常被别的域直接 fetch（本地调试页、预览工具、CDN 回源），统一放行跨域读取，
    // 并把 Range / 长度相关响应头暴露出去，否则前端拿不到分段与总长信息。
    response_headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    response_headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, HEAD, OPTIONS"),
    );
    response_headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("Range, If-Range, If-None-Match, If-Modified-Since, Content-Type"),
    );
    response_headers.insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static(
            "Content-Length, Content-Range, Accept-Ranges, ETag, Last-Modified",
        ),
    );
    response_headers.insert(
        header::ACCESS_CONTROL_MAX_AGE,
        HeaderValue::from_static("86400"),
    );
    response_headers.insert(
        HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("cross-origin"),
    );
    if isolation {
        response_headers.insert(
            HeaderName::from_static("cross-origin-opener-policy"),
            HeaderValue::from_static("same-origin"),
        );
        response_headers.insert(
            HeaderName::from_static("cross-origin-embedder-policy"),
            HeaderValue::from_static("require-corp"),
        );
    }
    if let Some(modified) = prepared.modified() {
        if let Ok(value) = HeaderValue::from_str(&httpdate::fmt_http_date(modified)) {
            response_headers.insert(header::LAST_MODIFIED, value);
        }
    }
    if let Ok(value) = HeaderValue::from_str(&etag) {
        response_headers.insert(header::ETAG, value);
    }

    // 304：客户端缓存仍有效；ETag 优先，其次 If-Modified-Since。
    if let Some(value) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
    {
        if etag_matches(value, &etag) {
            let mut response = StatusCode::NOT_MODIFIED.into_response();
            *response.headers_mut() = response_headers;
            return response;
        }
    } else if let (Some(since), Some(modified)) = (
        headers
            .get(header::IF_MODIFIED_SINCE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| httpdate::parse_http_date(value).ok()),
        prepared.modified(),
    ) {
        // Last-Modified 只有秒精度，比较前先把修改时间截到秒，
        // 否则客户端回传同一秒的时间戳会因亚秒部分被判为「已更新」，协商缓存永远命中不了。
        if truncate_to_secs(modified) <= since {
            let mut response = StatusCode::NOT_MODIFIED.into_response();
            *response.headers_mut() = response_headers;
            return response;
        }
    }

    // 206：单段 Range。If-Range 存在时先校验资源是否变过，变过就退回完整响应。
    let range_honored = headers
        .get(header::IF_RANGE)
        .map(|value| match value.to_str() {
            Ok(value) => if_range_matches(value, &etag, prepared.modified()),
            Err(_) => false,
        })
        .unwrap_or(true);
    if range_honored {
        if let Some((start, end)) = headers
            .get(header::RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| parse_range(value, total))
        {
            let body = match prepared.slice(start, end - start + 1).await {
                Ok(body) => body,
                Err(err) => return error_response(err),
            };
            let mut response = Response::new(body);
            *response.status_mut() = StatusCode::PARTIAL_CONTENT;
            response_headers.insert(
                header::CONTENT_RANGE,
                HeaderValue::from_str(&format!("bytes {start}-{end}/{total}"))
                    .unwrap_or_else(|_| HeaderValue::from_static("bytes */*")),
            );
            if let Ok(length) = HeaderValue::from_str(&(end - start + 1).to_string()) {
                response_headers.insert(header::CONTENT_LENGTH, length);
            }
            *response.headers_mut() = response_headers;
            return response;
        }
    }

    let body = match prepared.slice(0, total).await {
        Ok(body) => body,
        Err(err) => return error_response(err),
    };
    let mut response = Response::new(body);
    if let Ok(length) = HeaderValue::from_str(&total.to_string()) {
        response_headers.insert(header::CONTENT_LENGTH, length);
    }
    *response.headers_mut() = response_headers;
    response
}

/// `OPTIONS /s/{slug}/...`：跨域预检直接放行，避免浏览器在带 Range 头的预检上卡住。
pub async fn preflight() -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, HEAD, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("Range, If-Range, If-None-Match, If-Modified-Since, Content-Type"),
    );
    headers.insert(
        header::ACCESS_CONTROL_MAX_AGE,
        HeaderValue::from_static("86400"),
    );
    response
}

/// 把时间戳对齐到秒：HTTP-date 只有秒精度，比较前必须先去掉亚秒部分。
fn truncate_to_secs(time: std::time::SystemTime) -> std::time::SystemTime {
    time.duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| std::time::UNIX_EPOCH + std::time::Duration::from_secs(elapsed.as_secs()))
        .unwrap_or(time)
}

/// If-Range 校验：ETag 形式要求强匹配（弱校验器直接判否），日期形式按「资源未被改动过」判定。
fn if_range_matches(value: &str, etag: &str, modified: Option<std::time::SystemTime>) -> bool {
    let value = value.trim();
    if value.starts_with("W/") {
        return false;
    }
    if value.starts_with('"') {
        return etag_matches(value, etag);
    }
    match (httpdate::parse_http_date(value), modified) {
        // HTTP-date 只有秒精度，先把修改时间截到秒再比，否则同一秒内会误判为已改动。
        (Ok(date), Some(modified)) => {
            httpdate::fmt_http_date(modified) == value || truncate_to_secs(modified) <= date
        }
        _ => false,
    }
}
