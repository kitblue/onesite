//! 分类图标候选库接口：列出自有图标、上传新增、删除，以及图片输出。
//!
//! 图片存库（BLOB）而不是落盘，数据目录里不会多出图片文件；
//! 分类只记图标键（`custom-<id>`），与内置图标键共用一个字段。

use axum::body::Body;
use axum::extract::{Multipart, Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use axum::Json;
use serde_json::{json, Value};

use crate::api::icons::sniff;
use crate::api::{ensure_admin, record_audit, require_csrf};
use crate::auth::json_ok;
use crate::auth::session::Session;
use crate::error::ApiError;
use crate::state::AppState;
use crate::store::icon_library;

/// `GET /api/icon-library`（登录可见）
///
/// 返回自有图标清单；前端再与内置图标键合并成候选面板。
pub async fn list(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let items = icon_library::list(&state.db).await?;
    let payload: Vec<Value> = items
        .iter()
        .map(|item| {
            json!({
                "id": item.id,
                "name": item.name,
                "url": item.url(),
                "content_type": item.mime,
                "size": item.size,
            })
        })
        .collect();
    Ok(json_ok(json!({ "items": payload })))
}

/// `POST /api/icon-library`（需管理员 + CSRF）
///
/// 表单字段与站点图标上传一致：`file` 或 `icon`。
pub async fn upload(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    ensure_admin(&session)?;

    let limit = crate::prefs::icon_max_bytes(&state).await;
    let mut data: Option<Vec<u8>> = None;
    while let Some(field) = multipart.next_field().await.map_err(|err| {
        ApiError::bad_request("invalid_multipart", format!("解析上传内容失败：{err}"))
    })? {
        let name = field.name().unwrap_or_default().to_owned();
        if name != "file" && name != "icon" {
            continue;
        }
        let bytes = field.bytes().await.map_err(|err| {
            ApiError::bad_request("invalid_multipart", format!("读取上传内容失败：{err}"))
        })?;
        if bytes.len() > limit {
            return Err(ApiError::bad_request(
                "icon_too_large",
                format!(
                    "图标不能超过 {} KB；可在「设置 → 外观主题 → 图标上传上限（KB）」调高",
                    limit / 1024
                ),
            ));
        }
        data = Some(bytes.to_vec());
        break;
    }

    let Some(bytes) = data else {
        return Err(ApiError::bad_request(
            "icon_missing",
            "没有收到图标文件，请重新选择",
        ));
    };
    if bytes.is_empty() {
        return Err(ApiError::bad_request("icon_empty", "图标内容为空"));
    }
    let Some((_, mime)) = sniff(&bytes) else {
        return Err(ApiError::bad_request(
            "icon_type",
            "只支持 PNG / JPEG / GIF / WebP / ICO / SVG 图标",
        ));
    };

    let entry = icon_library::create(&state.db, mime, &bytes).await?;
    record_audit(
        &state,
        Some(session.0.user.id),
        "icon_library.create",
        format!("icon-library:{}", entry.id),
        format!("name={};type={};bytes={}", entry.name, entry.mime, entry.size),
        &headers,
    )
    .await;

    Ok(json_ok(json!({
        "id": entry.id,
        "name": entry.name,
        "url": entry.url(),
        "content_type": entry.mime,
        "size": entry.size,
    })))
}

/// `DELETE /api/icon-library/{id}`（需管理员 + CSRF）
///
/// 删除后仍引用该图标的分类会退回「未设置」，前端按内置键缺省显示。
pub async fn remove(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    ensure_admin(&session)?;

    let name = icon_library::delete(&state.db, id).await?;
    record_audit(
        &state,
        Some(session.0.user.id),
        "icon_library.delete",
        format!("icon-library:{id}"),
        format!("name={name}"),
        &headers,
    )
    .await;
    Ok(json_ok(json!({ "deleted": id, "name": name })))
}

/// `GET /icon-library/{id}`（匿名可访问）
///
/// 图片内容不可变，直接长缓存；SVG 额外加 CSP，避免被当作脚本页面执行。
pub async fn serve(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, ApiError> {
    let found = icon_library::find_bytes(&state.db, id).await?;
    let Some((mime, bytes)) = found else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "icon_not_found",
            "图标不存在",
        ));
    };
    let mut response = Response::new(Body::from(bytes));
    let out = response.headers_mut();
    out.insert(
        header::CONTENT_TYPE,
        HeaderValue::try_from(mime.as_str())
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    out.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=31536000, immutable"),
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
