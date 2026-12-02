//! 设置接口：`GET /api/settings` 读取分组键值，`PUT /api/settings` 批量写入。
//!
//! 读取对登录用户开放（前端需要渲染表单），写入要求管理员 + CSRF，并落审计日志。

use std::collections::BTreeMap;

use axum::extract::rejection::JsonRejection;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::{ensure_admin, record_audit, require_csrf};
use crate::auth::json_ok;
use crate::auth::session::Session;
use crate::error::ApiError;
use crate::state::AppState;
use crate::store::settings;

/// 写入设置请求体：既支持 `{"settings": {...}}`，也支持直接传扁平对象。
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum SettingsPayload {
    Wrapped { settings: BTreeMap<String, String> },
    Flat(BTreeMap<String, String>),
}

impl SettingsPayload {
    fn into_map(self) -> BTreeMap<String, String> {
        match self {
            SettingsPayload::Wrapped { settings } => settings,
            SettingsPayload::Flat(map) => map,
        }
    }
}

/// `GET /api/settings`
pub async fn get(State(state): State<AppState>, session: Session) -> Result<Json<Value>, ApiError> {
    ensure_admin(&session)?;
    let flat = settings::load(&state.db).await?;
    let grouped = settings::group(&flat);
    Ok(json_ok(json!({
        "settings": grouped,
        "flat": flat,
        "groups": settings::GROUPS,
    })))
}

/// `PUT /api/settings`
pub async fn put(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    payload: Result<Json<SettingsPayload>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    ensure_admin(&session)?;

    let payload = payload.map(|Json(value)| value).map_err(|rej| {
        ApiError::bad_request(
            "invalid_body",
            format!("设置请求体无效：{}", rej.body_text()),
        )
    })?;

    let patch = payload.into_map();
    // 目录类设置在落库前先验证：变量合法 + 能展开成绝对路径 + 可创建 + 可写，
    // 避免存进去才发现站点或备份写不了。
    if let Some(raw) = patch.get(crate::paths::DATA_ROOT_KEY) {
        crate::paths::validate_dir(raw, "数据目录", true)
            .map_err(|err| ApiError::bad_request("invalid_data_root", err.to_string()))?;
    }
    if let Some(raw) = patch.get(crate::paths::BACKUP_DIR_KEY) {
        crate::paths::validate_dir(raw, "备份目录", true)
            .map_err(|err| ApiError::bad_request("invalid_backup_dir", err.to_string()))?;
    }
    let changed: Vec<String> = {
        let mut keys: Vec<String> = patch.keys().cloned().collect();
        keys.sort();
        keys
    };

    let written = settings::put(&state.db, patch).await?;
    // 目录类设置可能变了，让下一次请求重新解析站点 / 包目录。
    state.invalidate_dirs();
    // 日志上限是全局写入器的运行期参数，落库后立即同步。
    if changed.iter().any(|key| key == "advanced.log_max_mb") {
        crate::prefs::apply_log_settings(&state).await;
    }
    record_audit(
        &state,
        Some(session.0.user.id),
        "settings.update",
        "settings:*".to_owned(),
        format!("keys={}", changed.join(",")),
        &headers,
    )
    .await;

    let flat = settings::load(&state.db).await?;
    Ok(json_ok(json!({
        "updated": written,
        "keys": changed,
        "settings": settings::group(&flat),
    })))
}
