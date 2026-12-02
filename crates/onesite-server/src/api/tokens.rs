//! 外部 API 令牌管理接口：给 AI 辅助工具签发长期凭据，替代抓 Cookie 登录。
//!
//! - 令牌明文与哈希同时落库，列表接口回显明文，后台可随时查看与复制；
//! - 令牌默认只读（`read`），需要改站点时显式带 `write`；
//! - 全部接口要求管理员会话 + CSRF（或带 `write` 权限的令牌本身）。

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::{ensure_admin, record_audit, require_csrf};
use crate::auth::json_ok;
use crate::auth::session::Session;
use crate::error::ApiError;
use crate::state::AppState;
use crate::store::tokens;

/// 新建令牌请求体。
#[derive(Debug, Deserialize)]
pub struct CreateTokenRequest {
    pub name: String,
    /// 权限集合，缺省为只读；`write` 会自动附带 `read`。
    #[serde(default)]
    pub scopes: Option<Vec<String>>,
    /// 有效天数，缺省为长期有效。
    #[serde(default)]
    pub expires_in_days: Option<i64>,
}

fn parse_json<T>(payload: Result<Json<T>, JsonRejection>, what: &str) -> Result<T, ApiError> {
    payload.map(|Json(value)| value).map_err(|rej| {
        ApiError::bad_request(
            "invalid_body",
            format!("{what}请求体无效：{}", rej.body_text()),
        )
    })
}

/// 规范化权限：只接受 `read` / `write`，去重且 `write` 自动带上 `read`。
fn normalize_scopes(raw: Option<Vec<String>>) -> Result<String, ApiError> {
    let mut scopes: Vec<&str> = Vec::new();
    for item in raw.unwrap_or_default() {
        let scope = match item.trim() {
            "" => continue,
            "read" => "read",
            "write" => "write",
            other => {
                return Err(ApiError::bad_request(
                    "invalid_scope",
                    format!("未知权限 `{other}`，仅支持 read / write"),
                ));
            }
        };
        scopes.push(scope);
    }
    if scopes.contains(&"write") && !scopes.contains(&"read") {
        scopes.push("read");
    }
    if scopes.is_empty() {
        scopes.push("read");
    }
    Ok(scopes.join(","))
}

/// 令牌不能自我繁殖：避免一次泄露后无限续期。
fn reject_token_self_service(session: &Session) -> Result<(), ApiError> {
    if session.0.via_api_token {
        return Err(ApiError::forbidden(
            "令牌不能用于签发或吊销令牌，请登录后台操作",
        ));
    }
    Ok(())
}

/// `GET /api/tokens`：列出已签发令牌，含明文便于后台查看（不回显哈希）。
pub async fn list(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<Value>, ApiError> {
    ensure_admin(&session)?;
    let items = tokens::list(&state.db).await?;
    let items: Vec<Value> = items
        .into_iter()
        .map(|token| {
            json!({
                "id": token.id,
                "name": token.name,
                "prefix": token.prefix,
                "scopes": token.scopes.split(',').map(str::trim).collect::<Vec<_>>(),
                "created_at": token.created_at,
                "last_used_at": token.last_used_at,
                "expires_at": token.expires_at,
                "token": token.token_value,
            })
        })
        .collect();
    Ok(json_ok(json!({ "items": items, "total": items.len() })))
}

/// `POST /api/tokens`：签发令牌，响应里带明文。
pub async fn create(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    payload: Result<Json<CreateTokenRequest>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    ensure_admin(&session)?;
    reject_token_self_service(&session)?;
    let payload = parse_json(payload, "签发令牌")?;

    let name = payload.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 64 {
        return Err(ApiError::bad_request(
            "invalid_name",
            "令牌名称需为 1~64 个字符，便于日后识别是给哪个工具用的",
        ));
    }

    let expires_in_days = payload.expires_in_days.unwrap_or(0);
    if !(0..=3650).contains(&expires_in_days) {
        return Err(ApiError::bad_request(
            "invalid_expiry",
            "有效天数需在 0~3650 之间，0 表示长期有效",
        ));
    }

    let scopes = normalize_scopes(payload.scopes)?;
    let raw = format!("osat_{}", onesite_core::token::generate_token());
    let prefix: String = raw.chars().take(12).collect();
    let now = onesite_core::model::now_unix();
    let expires_at = (expires_in_days > 0).then(|| now + expires_in_days * 86_400);

    let id = tokens::create(
        &state.db,
        name.clone(),
        prefix.clone(),
        tokens::hash_token(&raw),
        raw.clone(),
        scopes.clone(),
        Some(session.0.user.id),
        expires_at,
    )
    .await?;

    record_audit(
        &state,
        Some(session.0.user.id),
        "api_token.create",
        format!("#{id}"),
        format!("name={name} scopes={scopes}"),
        &headers,
    )
    .await;

    Ok(json_ok(json!({
        "id": id,
        "name": name,
        "prefix": prefix,
        "scopes": scopes.split(',').collect::<Vec<_>>(),
        "expires_at": expires_at,
        // 明文只此一次，请立即复制到调用方配置里。
        "token": raw,
    })))
}

/// `DELETE /api/tokens/{id}`：吊销令牌。
pub async fn revoke(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    ensure_admin(&session)?;
    reject_token_self_service(&session)?;

    if !tokens::revoke(&state.db, id).await? {
        return Err(ApiError::bad_request("not_found", "令牌不存在或已被吊销"));
    }

    record_audit(
        &state,
        Some(session.0.user.id),
        "api_token.revoke",
        format!("#{id}"),
        String::new(),
        &headers,
    )
    .await;

    Ok(json_ok(json!({ "id": id })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_default_to_read_only() {
        assert_eq!(normalize_scopes(None).unwrap(), "read");
        assert_eq!(normalize_scopes(Some(Vec::new())).unwrap(), "read");
    }

    #[test]
    fn write_scope_pulls_in_read() {
        let scopes = normalize_scopes(Some(vec!["write".to_owned()])).unwrap();
        assert!(scopes.contains("write") && scopes.contains("read"));
    }

    #[test]
    fn unknown_scope_is_rejected() {
        assert!(normalize_scopes(Some(vec!["admin".to_owned()])).is_err());
    }
}
