//! 打赏收款码接口：后台上传 / 更换 / 清除，以及图片只读输出。
//!
//! 图片存库（BLOB）而不是落盘，数据目录里不会多出图片文件；
//! 后台预览与门户展示共用同一个只读地址 `/donation/qr`，
//! 未上传自有图片时自动回落为编译期内置的默认图。

use axum::body::Body;
use axum::extract::{Multipart, State};
use axum::http::{header, HeaderMap, HeaderValue};
use axum::response::Response;
use axum::Json;
use serde_json::{json, Value};

use crate::api::icons::sniff;
use crate::api::{ensure_admin, record_audit, require_csrf};
use crate::auth::json_ok;
use crate::auth::session::Session;
use crate::error::ApiError;
use crate::state::AppState;
use crate::store::donation;

/// 收款码的对外地址；`v` 为更新时间，便于更换后立刻刷新缓存。
/// 使用内置默认图时 `updated_at` 为 0，等价于不带版本号。
pub fn qr_url(updated_at: i64) -> String {
    format!("/donation/qr?v={updated_at}")
}

/// `GET /api/donation`（需管理员）
///
/// 后台设置页用它渲染预览与「恢复默认图」按钮状态，不含图片字节。
pub async fn meta(State(state): State<AppState>, session: Session) -> Result<Json<Value>, ApiError> {
    ensure_admin(&session)?;
    let info = donation::meta(&state.db).await?;
    Ok(json_ok(json!({
        "custom": info.custom,
        "content_type": info.mime,
        "size": info.size,
        "updated_at": info.updated_at,
        "url": qr_url(info.updated_at),
        "max_kb": crate::prefs::DONATION_QR_MAX_KB,
    })))
}

/// `POST /api/donation/qr`（需管理员 + CSRF）
///
/// 表单字段兼容 `file` / `image` / `qr`；上传即落库，无需再点「保存修改」。
pub async fn upload(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    ensure_admin(&session)?;

    let limit = (crate::prefs::DONATION_QR_MAX_KB * 1024) as usize;
    let mut data: Option<Vec<u8>> = None;
    while let Some(field) = multipart.next_field().await.map_err(|err| {
        ApiError::bad_request("invalid_multipart", format!("解析上传内容失败：{err}"))
    })? {
        let name = field.name().unwrap_or_default().to_owned();
        if name != "file" && name != "image" && name != "qr" {
            continue;
        }
        let bytes = field.bytes().await.map_err(|err| {
            ApiError::bad_request("invalid_multipart", format!("读取上传内容失败：{err}"))
        })?;
        if bytes.len() > limit {
            return Err(ApiError::bad_request(
                "donation_too_large",
                format!("收款码图片不能超过 {} MB", limit / 1024 / 1024),
            ));
        }
        data = Some(bytes.to_vec());
        break;
    }

    let Some(bytes) = data else {
        return Err(ApiError::bad_request(
            "donation_missing",
            "没有收到收款码图片，请重新选择",
        ));
    };
    if bytes.is_empty() {
        return Err(ApiError::bad_request(
            "donation_empty",
            "收款码图片内容为空",
        ));
    }
    let Some((_, mime)) = sniff(&bytes) else {
        return Err(ApiError::bad_request(
            "donation_type",
            "收款码只支持 PNG / JPEG / GIF / WebP / ICO / SVG 图片",
        ));
    };

    let info = donation::save(&state.db, mime, &bytes).await?;
    record_audit(
        &state,
        Some(session.0.user.id),
        "donation.upload",
        "donation:qr".to_owned(),
        format!("type={};bytes={}", info.mime, info.size),
        &headers,
    )
    .await;

    Ok(json_ok(json!({
        "custom": info.custom,
        "content_type": info.mime,
        "size": info.size,
        "updated_at": info.updated_at,
        "url": qr_url(info.updated_at),
    })))
}

/// `DELETE /api/donation/qr`（需管理员 + CSRF）
///
/// 清除后回到内置默认图，数据目录与数据库都不再保留旧图片。
pub async fn clear(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    ensure_admin(&session)?;

    let removed = donation::clear(&state.db).await?;
    record_audit(
        &state,
        Some(session.0.user.id),
        "donation.clear",
        "donation:qr".to_owned(),
        format!("removed={removed}"),
        &headers,
    )
    .await;
    let info = donation::meta(&state.db).await?;
    Ok(json_ok(json!({
        "custom": info.custom,
        "content_type": info.mime,
        "size": info.size,
        "updated_at": info.updated_at,
        "url": qr_url(info.updated_at),
    })))
}

/// `GET /donation/qr`（匿名可访问）
///
/// 后台预览与门户弹层都读这个地址：有自有图片就输出库里的字节，
/// 否则输出编译期内置的默认图。自有图片用 `no-cache`，
/// 更换后立刻生效（前端还会带上 `?v=<updated_at>` 进一步避免旧缓存）。
pub async fn serve(State(state): State<AppState>) -> Result<Response, ApiError> {
    let found = donation::bytes(&state.db).await?;
    let (mime, bytes, cache) = match found {
        Some((mime, bytes)) => (mime, bytes, "no-cache"),
        None => (
            crate::assets::DONATION_QR_DEFAULT_MIME,
            crate::assets::DONATION_QR_DEFAULT.to_vec(),
            "public, max-age=86400",
        ),
    };

    let mut response = Response::new(Body::from(bytes));
    let out = response.headers_mut();
    out.insert(
        header::CONTENT_TYPE,
        HeaderValue::try_from(mime).unwrap_or_else(|_| HeaderValue::from_static("image/webp")),
    );
    out.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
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
