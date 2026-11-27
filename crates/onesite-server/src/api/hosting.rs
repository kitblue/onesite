//! 站点托管 HTTP 层：`/s/{slug}/` 及其子路径。
//!
//! 只服务「可见」站点，隐藏站点与不存在的站点一律 404，避免枚举探测。
//! 文件读取 + 路径校验放在阻塞线程池里执行，不占 async 运行时。

use std::path::{Path as StdPath, PathBuf};

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

use onesite_core::validate;

use crate::hosting::{
    content_type_for, etag_matches, file_etag, needs_rewrite, parse_range, percent_decode,
    resolve_file, rewrite_paths, HostingError,
};
use crate::state::AppState;
use crate::store::{settings, sites};

/// 阻塞线程里准备好的文件内容。
struct Prepared {
    bytes: Vec<u8>,
    etag: String,
    content_type: &'static str,
}

fn prepare(root: &StdPath, relative: &StdPath, index_file: &str) -> Result<Prepared, HostingError> {
    let path = resolve_file(root, relative, index_file)?;
    let meta = std::fs::metadata(&path).map_err(|err| HostingError::Io(err.to_string()))?;
    let etag = file_etag(&meta);
    let content_type = content_type_for(&path);
    let mut bytes = std::fs::read(&path).map_err(|err| HostingError::Io(err.to_string()))?;

    if needs_rewrite(&path) {
        let prefix = format!("/s/{}", root_slug(root).unwrap_or_default());
        if let Ok(text) = std::str::from_utf8(&bytes) {
            bytes = rewrite_paths(text, &prefix).into_bytes();
        }
    }

    Ok(Prepared {
        bytes,
        etag,
        content_type,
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

    let root = state.config.paths.sites_dir.join(&slug);
    let decoded = percent_decode(rest.trim_start_matches('/'));
    let relative = match crate::hosting::safe_relative(&decoded) {
        Ok(relative) => relative,
        Err(err) => return error_response(err),
    };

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

    respond(headers, prepared)
}

fn respond(headers: &HeaderMap, prepared: Prepared) -> Response {
    let total = prepared.bytes.len() as u64;
    let mut response_headers = HeaderMap::new();
    response_headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(prepared.content_type),
    );
    response_headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    response_headers.insert(
        header::CACHE_CONTROL,
        if prepared.content_type.starts_with("text/html") {
            HeaderValue::from_static("no-cache")
        } else {
            HeaderValue::from_static("public, max-age=300")
        },
    );
    response_headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if let Ok(etag) = HeaderValue::from_str(&prepared.etag) {
        response_headers.insert(header::ETAG, etag);
    }

    // 304：客户端缓存仍有效。
    if let Some(value) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
    {
        if etag_matches(value, &prepared.etag) {
            let mut response = StatusCode::NOT_MODIFIED.into_response();
            *response.headers_mut() = response_headers;
            return response;
        }
    }

    // 206：单段 Range。
    if let Some(value) = headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
    {
        if let Some((start, end)) = parse_range(value, total) {
            let slice = prepared.bytes[start as usize..=end as usize].to_vec();
            let mut response = Response::new(Body::from(slice));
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

    if let Ok(length) = HeaderValue::from_str(&total.to_string()) {
        response_headers.insert(header::CONTENT_LENGTH, length);
    }
    let mut response = Response::new(Body::from(prepared.bytes));
    *response.headers_mut() = response_headers;
    response
}

/// 便于将来扩展：把站点根目录暴露给调用方（当前仅测试使用）。
#[allow(dead_code)]
pub fn site_root(state: &AppState, slug: &str) -> PathBuf {
    state.config.paths.sites_dir.join(slug)
}
