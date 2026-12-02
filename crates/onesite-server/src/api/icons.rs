//! 站点 / 分类图标上传与读取。
//!
//! 后台编辑图标支持三种录入方式：直接写网络地址、粘贴剪贴板里的图片、上传本地图片。
//! 后两者统一走 `POST /api/icons`（multipart），图片落到数据根目录下的 `icons/`，
//! 返回 `/icons/<文件名>` 相对地址写进 `icon_url`；该地址由 `GET /icons/{name}`
//! 匿名提供，门户页面不登录也能显示。

use std::path::PathBuf;

use axum::body::Body;
use axum::extract::{Multipart, Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use axum::Json;
use serde_json::{json, Value};

use crate::api::{ensure_admin, record_audit, require_csrf};
use crate::auth::json_ok;
use crate::auth::session::Session;
use crate::error::ApiError;
use crate::state::AppState;

/// 允许的图标类型：扩展名与 MIME 一一对应。
const ICON_KINDS: [(&str, &str); 6] = [
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("ico", "image/x-icon"),
    ("svg", "image/svg+xml"),
];

/// 图标落盘目录：`<数据根目录>/icons`，跟随后台设置的数据目录。
async fn icon_dir(state: &AppState) -> PathBuf {
    let dirs = crate::paths::resolve(state).await;
    PathBuf::from(dirs.data_root_display()).join("icons")
}

/// 按文件头识别图标类型，不只信任客户端给的 Content-Type。
///
/// 站点图标候选的预览也复用它做白名单校验（见 [`super::site_icons`]）。
pub(crate) fn sniff(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some(ICON_KINDS[0]);
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(ICON_KINDS[1]);
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(ICON_KINDS[2]);
    }
    if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(ICON_KINDS[3]);
    }
    if bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]) {
        return Some(ICON_KINDS[4]);
    }
    let head = &bytes[..bytes.len().min(4096)];
    let text = String::from_utf8_lossy(head);
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    if trimmed.starts_with('<') && text.to_ascii_lowercase().contains("<svg") {
        return Some(ICON_KINDS[5]);
    }
    None
}

/// 按扩展名给出响应 MIME。
fn mime_for(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or_default();
    ICON_KINDS
        .iter()
        .find(|(kind, _)| kind.eq_ignore_ascii_case(ext))
        .map(|(_, mime)| *mime)
        .unwrap_or("application/octet-stream")
}

/// 生成一个不可猜测的文件名（两个 64 位随机数的十六进制）。
fn random_name(ext: &str) -> String {
    let a: u64 = rand::random();
    let b: u64 = rand::random();
    format!("{a:016x}{b:016x}.{ext}")
}

/// 校验读取用的文件名：只允许 `[A-Za-z0-9._-]`，禁止路径穿越。
fn sanitize(name: &str) -> Result<&str, ApiError> {
    let ok = !name.is_empty()
        && name.len() <= 96
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if ok {
        Ok(name)
    } else {
        Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "icon_not_found",
            "图标不存在",
        ))
    }
}

/// `POST /api/icons`
///
/// multipart 上传一张图标，字段名 `file`（也接受 `icon`）。成功返回
/// `{"url":"/icons/xxxx.png"}`，前端把它填进 `icon_url` 即可。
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
            "没有收到图标文件，请重新选择或粘贴图片",
        ));
    };
    if bytes.is_empty() {
        return Err(ApiError::bad_request("icon_empty", "图标内容为空"));
    }
    let Some((ext, mime)) = sniff(&bytes) else {
        return Err(ApiError::bad_request(
            "icon_type",
            "只支持 PNG / JPEG / GIF / WebP / ICO / SVG 图标",
        ));
    };

    let dir = icon_dir(&state).await;
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|err| ApiError::internal(format!("创建图标目录失败：{err}")))?;
    let file_name = random_name(ext);
    let path = dir.join(&file_name);
    tokio::fs::write(&path, &bytes)
        .await
        .map_err(|err| ApiError::internal(format!("写入图标失败：{err}")))?;

    record_audit(
        &state,
        Some(session.0.user.id),
        "icon.upload",
        format!("icon:{file_name}"),
        format!("type={mime};bytes={}", bytes.len()),
        &headers,
    )
    .await;

    Ok(json_ok(json!({
        "url": format!("/icons/{file_name}"),
        "name": file_name,
        "content_type": mime,
        "size": bytes.len(),
    })))
}

/// 导入建站时从资源包里识别出的图标：走同一存储与校验，返回 `/icons/<name>`。
///
/// 识别失败（空文件、超限、格式不支持）返回 `None`，由调用方退回默认卡片样式。
pub(crate) async fn store_bytes(state: &AppState, bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() || bytes.len() > crate::prefs::icon_max_bytes(state).await {
        return None;
    }
    let (ext, _) = sniff(bytes)?;
    let dir = icon_dir(state).await;
    tokio::fs::create_dir_all(&dir).await.ok()?;
    let file_name = random_name(ext);
    tokio::fs::write(dir.join(&file_name), bytes).await.ok()?;
    Some(format!("/icons/{file_name}"))
}

/// `GET /icons/{name}`（匿名可访问）
///
/// 图标内容不可变，直接长缓存；SVG 额外加 CSP，避免被当作脚本页面执行。
pub async fn serve(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Response, ApiError> {
    let file_name = sanitize(&name)?;
    let path = icon_dir(&state).await.join(file_name);
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| ApiError::new(StatusCode::NOT_FOUND, "icon_not_found", "图标不存在"))?;

    let mime = mime_for(file_name);
    let mut response = Response::new(Body::from(bytes));
    let out = response.headers_mut();
    out.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniff_detects_png_and_rejects_plain_text() {
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0];
        assert_eq!(sniff(&png).map(|(ext, _)| ext), Some("png"));
        assert!(sniff(b"<html>plain</html>").is_none());
    }

    #[test]
    fn sniff_accepts_svg() {
        assert_eq!(
            sniff(b"<?xml version=\"1.0\"?><svg xmlns=\"http://www.w3.org/2000/svg\"></svg>")
                .map(|(ext, _)| ext),
            Some("svg")
        );
    }

    #[test]
    fn sanitize_blocks_traversal() {
        assert!(sanitize("../secrets.png").is_err());
        assert!(sanitize("a/b.png").is_err());
        assert!(sanitize("abc123.png").is_ok());
    }
}
