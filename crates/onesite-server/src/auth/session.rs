//! 会话中间件与提取器。
//!
//! 请求进入业务处理前，中间件把 Cookie 里的令牌解析成用户，写入请求扩展；
//! 处理函数通过 [`Session`]（强制登录）或 [`OptionalSession`]（可匿名）取用，
//! 避免每个处理函数都重复查库。

use axum::extract::{FromRequestParts, Request, State};
use axum::http::header;
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use onesite_core::model::User;
use tracing::{debug, error, info};

use crate::auth::cookie;
use crate::error::ApiError;
use crate::state::AppState;
use crate::store::{sessions, tokens, users};

/// 请求级「鉴权来源」内部标记头。
///
/// 由 [`session_middleware`] 在 Bearer 令牌校验通过后写入，处理函数不会看到客户端
/// 自己设置的同名头（中间件入口先移除）；CSRF 校验据此区分「后台页面会话」与
/// 「外部 API 令牌」两类调用方。
pub const AUTH_SOURCE_HEADER: &str = "x-onesite-auth-source";

/// [`AUTH_SOURCE_HEADER`] 的取值：调用方使用通过校验的 API 令牌。
pub const AUTH_SOURCE_API_TOKEN: &str = "api-token";

/// 已认证的当前用户（挂在请求扩展里）。
#[derive(Debug, Clone)]
pub struct CurrentUser {
    pub user: User,
    /// 本次请求携带的会话令牌，登出 / 改密时需要。
    pub token: String,
    /// 是否来自外部 API 令牌（`Authorization: Bearer`）。
    /// 这类请求没有 Cookie，双提交 CSRF 校验不适用，写接口据此放行。
    pub via_api_token: bool,
}

/// 请求级会话中间件：先认 Cookie 会话，再认外部 API 令牌。
///
/// 两条通道注入同一个 [`CurrentUser`]，因此所有既有处理函数不必区分调用方是
/// 后台页面还是 AI 辅助工具；令牌的权限收窄在 [`resolve_api_token`] 里完成。
pub async fn session_middleware(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    // 先抹掉客户端自己塞进来的鉴权来源标记，避免伪造该头绕过 CSRF 校验。
    request.headers_mut().remove(AUTH_SOURCE_HEADER);

    if let Some(token) = cookie::extract(request.headers(), &state.config) {
        if let Some(user) = resolve_user(&state, &token).await {
            debug!(user_id = user.id, username = %user.username, "会话命中");
            request.extensions_mut().insert(CurrentUser {
                user,
                token,
                via_api_token: false,
            });
            return next.run(request).await;
        }
    }

    if let Some(raw) = bearer_token(request.headers()) {
        match resolve_api_token(&state, &raw, request.method()).await {
            Ok(Some(current)) => {
                request.extensions_mut().insert(current);
                // 只有真正校验通过的令牌才打上这个标记，供 CSRF 校验区分调用方。
                request
                    .headers_mut()
                    .insert(AUTH_SOURCE_HEADER, HeaderValue::from_static(AUTH_SOURCE_API_TOKEN));
            }
            Ok(None) => {}
            Err(rejection) => return rejection.into_response(),
        }
    }

    next.run(request).await
}

/// 从 `Authorization: Bearer <token>` 取出令牌原文。
pub fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?.trim();
    let (scheme, rest) = value.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = rest.trim();
    (!token.is_empty()).then(|| token.to_owned())
}

/// 写方法与只读方法的边界：`GET/HEAD/OPTIONS` 之外一律要求 `write` 权限。
fn needs_write(method: &Method) -> bool {
    !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

/// 令牌 → 用户；只读令牌的写请求直接 403，避免 AI 工具误改线上站点。
async fn resolve_api_token(
    state: &AppState,
    raw: &str,
    method: &Method,
) -> Result<Option<CurrentUser>, ApiError> {
    let hash = tokens::hash_token(raw);
    let found = match tokens::find_by_hash(&state.db, hash).await {
        Ok(found) => found,
        Err(err) => {
            error!(error = %err, "查询 API 令牌失败");
            return Err(ApiError::internal("API 令牌校验失败"));
        }
    };

    let Some((token, created_by)) = found else {
        return Ok(None);
    };
    if needs_write(method) && !token.has_scope("write") {
        return Err(ApiError::forbidden(
            "该 API 令牌只有只读权限，请在 OneSite 后台重新签发带 write 权限的令牌",
        ));
    }

    // 签发人被删除后令牌失去宿主，不能让残留令牌继续以“幽灵用户”身份操作。
    let Some(created_by) = created_by else {
        info!(token_id = token.id, "API 令牌签发人已被删除，拒绝访问");
        return Ok(None);
    };

    let user = match users::find_by_id(&state.db, created_by).await {
        Ok(Some(record)) => record.user,
        Ok(None) => return Ok(None),
        Err(err) => {
            error!(error = %err, "查询 API 令牌所属用户失败");
            return Err(ApiError::internal("API 令牌校验失败"));
        }
    };

    debug!(user_id = user.id, token_id = token.id, "API 令牌命中");
    if let Err(err) = tokens::touch(&state.db, token.id).await {
        debug!(error = %err, "刷新令牌使用时间失败");
    }

    Ok(Some(CurrentUser {
        user,
        token: raw.to_owned(),
        via_api_token: true,
    }))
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
