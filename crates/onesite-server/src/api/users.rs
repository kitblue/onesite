//! 管理员账号接口：只暴露唯一内置管理员 `admin` 的查询与口令修改。
//!
//! 后台不提供新建用户能力：账号体系收敛为单管理员模式，
//! 因此这里没有创建接口，列表也只返回 `admin` 一个账号。

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::{ensure_admin, record_audit, require_csrf};
use crate::auth::json_ok;
use crate::auth::session::Session;
use crate::error::ApiError;
use crate::state::AppState;
use crate::store::users;

/// 内置管理员用户名（固定，不可自定义）。
pub const ADMIN_USERNAME: &str = "admin";

/// 修改管理员口令请求体。
#[derive(Debug, Deserialize)]
pub struct ResetPasswordRequest {
    pub password: String,
    /// 是否要求下次登录后立即改口令，缺省为 `true`。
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
///
/// 只返回内置管理员 `admin`；即使历史库中存在其它账号，也不会出现在响应里。
pub async fn list(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<Value>, ApiError> {
    ensure_admin(&session)?;
    let all = users::list_all(&state.db).await?;
    let items: Vec<_> = all
        .into_iter()
        .filter(|user| user.username == ADMIN_USERNAME)
        .collect();
    Ok(json_ok(json!({ "items": items, "total": items.len() })))
}

/// `POST /api/users/{id}/reset-password`
///
/// 仅允许修改内置管理员 `admin` 的口令，其它目标一律拒绝。
pub async fn reset_password(
    State(state): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
    headers: HeaderMap,
    payload: Result<Json<ResetPasswordRequest>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    ensure_admin(&session)?;
    let payload = parse_json(payload, "修改口令")?;

    let target = users::find_by_id(&state.db, id).await?.ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("账号 {id} 不存在"),
        )
    })?;

    if target.user.username != ADMIN_USERNAME {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "admin_only",
            "后台只保留内置管理员 admin，不能修改其它账号的密码",
        ));
    }

    users::validate_password(&payload.password)?;
    let hash = users::hash_password(&payload.password)?;
    users::update_password(&state.db, id, &hash, payload.must_change_password).await?;

    record_audit(
        &state,
        Some(session.0.user.id),
        "user.reset_password",
        format!("user:{id}"),
        format!(
            "username={}, must_change_password={}",
            ADMIN_USERNAME, payload.must_change_password
        ),
        &headers,
    )
    .await;
    let user = users::find_by_id(&state.db, id).await?;
    Ok(json_ok(json!({ "user": user.map(|record| record.user) })))
}
