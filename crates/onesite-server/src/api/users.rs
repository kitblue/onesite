//! 用户管理接口：列表、新建、重置口令（均要求管理员 + CSRF）。

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use onesite_core::model::Role;

use crate::api::{ensure_admin, record_audit, require_csrf};
use crate::auth::json_ok;
use crate::auth::session::Session;
use crate::error::ApiError;
use crate::state::AppState;
use crate::store::users;

/// 新建用户请求体。
#[derive(Debug, Deserialize)]
pub struct CreateUserRequest {
    pub username: String,
    pub password: String,
    /// `admin` / `user`，缺省为普通成员。
    #[serde(default)]
    pub role: Option<String>,
}

/// 重置口令请求体。
#[derive(Debug, Deserialize)]
pub struct ResetPasswordRequest {
    pub password: String,
    /// 是否要求该用户下次登录后立即改口令，缺省为 `true`。
    #[serde(default = "default_true")]
    pub must_change_password: bool,
}

fn default_true() -> bool {
    true
}

fn parse_json<T>(payload: Result<Json<T>, JsonRejection>, what: &str) -> Result<T, ApiError> {
    payload.map(|Json(value)| value).map_err(|rej| {
        ApiError::bad_request(
            "invalid_body",
            format!("{what}请求体无效：{}", rej.body_text()),
        )
    })
}

/// `GET /api/users`
pub async fn list(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<Value>, ApiError> {
    ensure_admin(&session)?;
    let items = users::list_all(&state.db).await?;
    Ok(json_ok(json!({ "items": items, "total": items.len() })))
}

/// `POST /api/users`
pub async fn create(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    payload: Result<Json<CreateUserRequest>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    ensure_admin(&session)?;
    let payload = parse_json(payload, "新建用户")?;

    let role = match payload.role.as_deref().map(str::trim) {
        None | Some("") => Role::User,
        Some(raw) => Role::parse(raw).ok_or_else(|| {
            ApiError::bad_request(
                "invalid_role",
                format!("未知角色 `{raw}`，仅支持 admin / user"),
            )
        })?,
    };
    users::validate_password(&payload.password)?;
    let hash = users::hash_password(&payload.password)?;
    let id = users::create(&state.db, &payload.username, &hash, role, true).await?;

    record_audit(
        &state,
        Some(session.0.user.id),
        "user.create",
        format!("user:{id}"),
        format!(
            "username={}, role={}",
            payload.username.trim(),
            role.as_str()
        ),
        &headers,
    )
    .await;

    let user = users::find_by_id(&state.db, id)
        .await?
        .map(|record| record.user);
    Ok(json_ok(json!({ "user": user })))
}

/// `POST /api/users/{id}/reset-password`
pub async fn reset_password(
    State(state): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
    headers: HeaderMap,
    payload: Result<Json<ResetPasswordRequest>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    ensure_admin(&session)?;
    let payload = parse_json(payload, "重置口令")?;

    users::find_by_id(&state.db, id).await?.ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("用户 {id} 不存在"),
        )
    })?;

    users::validate_password(&payload.password)?;
    let hash = users::hash_password(&payload.password)?;
    users::update_password(&state.db, id, &hash, payload.must_change_password).await?;

    record_audit(
        &state,
        Some(session.0.user.id),
        "user.reset_password",
        format!("user:{id}"),
        format!("must_change_password={}", payload.must_change_password),
        &headers,
    )
    .await;
    let user = users::find_by_id(&state.db, id)
        .await?
        .map(|record| record.user);
    Ok(json_ok(json!({ "user": user })))
}
