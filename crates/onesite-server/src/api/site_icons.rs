//! 站点图标候选：从托管目录里识别站点自带的图标，供后台「图标」控件一键选用。
//!
//! 识别顺序与导入建站完全一致（manifest `icons` → 页面 `<link rel="icon">` → `favicon.ico`
//! 等常见文件），这里直接复用 [`crate::naming::icon_candidates`]，避免两处口径漂移。
//!
//! 候选本身不落盘：列表只回标签与索引，预览走 `GET .../{index}` 的只读字节流，
//! 只有用户点选时才复制进 `icons/` 并返回 `/icons/<name>`——后台反复浏览不会往数据目录里堆垃圾文件。

use std::path::PathBuf;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use axum::Json;
use serde_json::{json, Value};

use crate::api::{ensure_admin, record_audit, require_csrf};
use crate::auth::json_ok;
use crate::auth::session::Session;
use crate::error::ApiError;
use crate::state::AppState;

/// 站点托管目录；外链站点（无 slug）或目录缺失时按 404 处理。
async fn site_root(state: &AppState, id: i64) -> Result<PathBuf, ApiError> {
    let site = crate::store::sites::find(&state.db, id)
        .await?
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::NOT_FOUND,
                "not_found",
                format!("站点 {id} 不存在"),
            )
        })?;
    let slug = site
        .slug
        .filter(|slug| !slug.trim().is_empty())
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::NOT_FOUND,
                "site_no_dir",
                "该站点是外链站点，没有托管目录，无法识别图标",
            )
        })?;
    let root = crate::paths::resolve(state).await.sites_dir.join(&slug);
    if !root.is_dir() {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "site_dir_missing",
            format!("站点目录不存在：{slug}"),
        ));
    }
    Ok(root)
}

/// 扫描候选图标（阻塞 IO 放线程池，别卡住 async runtime）。
async fn scan(state: &AppState, id: i64) -> Result<Vec<(String, Vec<u8>)>, ApiError> {
    let root = site_root(state, id).await?;
    tokio::task::spawn_blocking(move || crate::naming::icon_candidates(&root))
        .await
        .map_err(|err| ApiError::internal(format!("识别站点图标失败：{err}")))
}

/// 取第 `index` 个候选，越界返回 404。
async fn pick(state: &AppState, id: i64, index: usize) -> Result<(String, Vec<u8>), ApiError> {
    let mut candidates = scan(state, id).await?;
    if index >= candidates.len() {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "icon_candidate_missing",
            "该图标候选不存在，请重新识别",
        ));
    }
    Ok(candidates.swap_remove(index))
}

/// `GET /api/sites/{id}/icon-candidates`
///
/// 返回站点目录里识别出的图标候选（最多 8 个），只给标签和索引，图片走预览接口。
pub async fn list(
    State(state): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    ensure_admin(&session)?;
    let candidates = scan(&state, id).await?;
    let items: Vec<Value> = candidates
        .iter()
        .enumerate()
        .map(|(index, (label, bytes))| {
            json!({
                "index": index,
                "label": label,
                "size": bytes.len(),
                "url": format!("/api/sites/{id}/icon-candidates/{index}"),
            })
        })
        .collect();
    Ok(json_ok(json!({
        "site_id": id,
        "count": items.len(),
        "candidates": items,
    })))
}

/// `GET /api/sites/{id}/icon-candidates/{index}`：候选图标的原始字节，仅供后台预览。
pub async fn preview(
    State(state): State<AppState>,
    session: Session,
    Path((id, index)): Path<(i64, usize)>,
) -> Result<Response, ApiError> {
    ensure_admin(&session)?;
    let (_, bytes) = pick(&state, id, index).await?;
    let Some((_, mime)) = crate::api::icons::sniff(&bytes) else {
        return Err(ApiError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "icon_candidate_type",
            "该候选不是浏览器可展示的图片格式",
        ));
    };
    let mut response = Response::new(Body::from(bytes));
    let out = response.headers_mut();
    out.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    out.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=60"),
    );
    out.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if mime == "image/svg+xml" {
        out.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'"),
        );
    }
    Ok(response)
}

/// `POST /api/sites/{id}/icon-candidates/{index}`
///
/// 把候选复制进 `icons/` 并返回 `/icons/<name>`；前端填进表单后随站点一起保存。
pub async fn apply(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Path((id, index)): Path<(i64, usize)>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    ensure_admin(&session)?;
    let (label, bytes) = pick(&state, id, index).await?;
    let url = crate::api::icons::store_bytes(&state, &bytes)
        .await
        .ok_or_else(|| {
            ApiError::bad_request(
                "icon_candidate_rejected",
                "该候选图标超出上限或格式不支持，请改用上传方式",
            )
        })?;

    record_audit(
        &state,
        Some(session.0.user.id),
        "site.icon_candidate",
        format!("site:{id}"),
        format!("label={label};url={url};bytes={}", bytes.len()),
        &headers,
    )
    .await;

    Ok(json_ok(json!({ "url": url, "label": label })))
}
