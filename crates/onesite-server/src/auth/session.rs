//! 会话中间件与提取器。
//!
//! 请求进入业务处理前，中间件把 Cookie 里的令牌解析成用户，写入请求扩展；
//! 处理函数通过 [`Session`]（强制登录）或 [`OptionalSession`]（可匿名）取用，
//! 避免每个处理函数都重复查库。

use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::Response;
use onesite_core::model::User;
use tracing::{debug, error, info};

use crate::auth::cookie;
use crate::error::ApiError;
use crate::state::AppState;
use crate::store::{sessions, users};

/// 已认证的当前用户（挂在请求扩展里）。
#[derive(Debug, Clone)]
pub struct CurrentUser {
    pub user: User,
    /// 本次请求携带的会话令牌，登出 / 改密时需要。
    pub token: String,
}

/// 请求级会话中间件：解析 Cookie → 查缓存 → 回源数据库 → 注入扩展。
pub async fn session_middleware(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    if let Some(token) = cookie::extract(request.headers(), &state.config) {
        if let Some(user) = resolve_user(&state, &token).await {
            debug!(user_id = user.id, username = %user.username, "会话命中");
            request.extensions_mut().insert(CurrentUser { user, token });
        }
    }
    next.run(request).await
}

/// 令牌 → 用户；失效令牌会顺手从内存缓存剔除。
async fn resolve_user(state: &AppState, token: &str) -> Option<User> {
    let user_id = match state.sessions.get(token) {
        Some(cached) => cached,
        None => {
            let found = match sessions::find_user_id(&state.db, token).await {
                Ok(found) => found,
                Err(err) => {
                    error!(error = %err, "查询会话失败");
                    return None;
                }
            };
            match found {
                Some(user_id) => {
                    state.sessions.insert(token, user_id);
                    user_id
                }
                None => return None,
            }
        }
    };

    match users::find_by_id(&state.db, user_id).await {
        Ok(Some(record)) => Some(record.user),
        Ok(None) => {
            // 会话指向的用户已被删除：清掉脏会话。
            info!(user_id, "会话对应的用户不存在，已清除");
            state.sessions.remove(token);
            let _ = sessions::delete(&state.db, token).await;
            None
        }
        Err(err) => {
            error!(error = %err, "查询用户失败");
            None
        }
    }
}

/// 强制登录提取器：未登录直接返回 401。
#[derive(Debug, Clone)]
pub struct Session(pub CurrentUser);

impl FromRequestParts<AppState> for Session {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        _state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<CurrentUser>()
            .cloned()
            .map(Session)
            .ok_or_else(ApiError::unauthorized)
    }
}

/// 可选登录提取器：登录与否都能进处理函数。
#[derive(Debug, Clone)]
pub struct OptionalSession(pub Option<CurrentUser>);

impl FromRequestParts<AppState> for OptionalSession {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        _state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        Ok(OptionalSession(
            parts.extensions.get::<CurrentUser>().cloned(),
        ))
    }
}
