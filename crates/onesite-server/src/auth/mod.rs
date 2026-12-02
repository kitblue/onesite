//! 鉴权接口：登录、登出、当前用户、修改口令。
//!
//! 约定：
//! - 会话令牌为 32 字节 CSPRNG 的十六进制串，落库并写入 `HttpOnly` Cookie；
//! - 登录失败一律返回同一句提示，且对不存在的用户也执行一次哑校验，避免账号枚举；
//! - 首次启动创建的管理员带 `must_change_password`，前端据此强制跳转改密页。

pub mod cookie;
pub mod csrf;
pub mod session;

use axum::extract::rejection::JsonRejection;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tracing::{info, warn};

use onesite_core::model::User;
use onesite_core::password;
use onesite_core::token;

use crate::auth::cookie::{clear_cookie_named, set_cookie};
use crate::auth::session::{OptionalSession, Session};
use crate::error::ApiError;
use crate::state::AppState;
use crate::store::{sessions, users};

/// 统一成功响应外壳。
pub fn json_ok(data: impl Serialize) -> Json<Value> {
    Json(json!({ "ok": true, "data": data }))
}

/// 登录请求体。
#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

/// 登录响应数据。
#[derive(Debug, Serialize)]
pub struct LoginData {
    pub user: User,
    /// 会话到期时间（Unix 秒）。
    pub expires_at: i64,
    /// CSRF 令牌；前端需存入内存并在写请求的 `X-CSRF-Token` 头回传。
    pub csrf_token: String,
}

/// 改密请求体。
#[derive(Debug, Deserialize)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

fn login_failed() -> ApiError {
    ApiError::new(
        axum::http::StatusCode::UNAUTHORIZED,
        "invalid_credentials",
        "用户名或口令不正确",
    )
}

fn parse_json<T>(payload: Result<Json<T>, JsonRejection>) -> Result<T, ApiError> {
    payload.map(|Json(value)| value).map_err(|rej| {
        ApiError::bad_request("invalid_body", format!("请求体无效：{}", rej.body_text()))
    })
}

/// 代理场景下取真实客户端 IP；未开启 `trust_proxy_headers` 时忽略转发头。
fn client_ip(headers: &HeaderMap, trust_proxy_headers: bool) -> Option<String> {
    if !trust_proxy_headers {
        return None;
    }
    for key in ["x-forwarded-for", "x-real-ip"] {
        if let Some(value) = headers.get(key).and_then(|v| v.to_str().ok()) {
            let first = value.split(',').next().unwrap_or("").trim();
            if !first.is_empty() {
                return Some(first.to_owned());
            }
        }
    }
    None
}

fn user_agent(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.chars().take(255).collect())
}

/// 附带多个 `Set-Cookie`（登录时同时下发会话 Cookie 与 CSRF Cookie）。
fn with_cookies<T: Serialize>(cookies: Vec<String>, body: T) -> Response {
    let mut response = Json(body).into_response();
    for cookie in cookies {
        if let Ok(value) = HeaderValue::from_str(&cookie) {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    response
}

/// `POST /api/auth/login`
pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<LoginRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    let request = parse_json(payload)?;

    let username = users::normalize_username(&request.username).map_err(|_| login_failed())?;

    let Some(record) = users::find_by_username(&state.db, &username).await? else {
        // 用户不存在也走一次哈希校验，抹平耗时差异。
        users::dummy_verify(&request.password);
        warn!(username = %username, "登录失败：用户不存在");
        return Err(login_failed());
    };

    if !password::verify_password(&request.password, &record.password_hash) {
        warn!(username = %username, "登录失败：口令不匹配");
        return Err(login_failed());
    }

    let session_token = token::generate_token();
    let security = crate::prefs::security(&state).await;
    let ttl_secs = security.session_ttl_hours.saturating_mul(3600);
    let expires_at = sessions::create(
        &state.db,
        record.user.id,
        &session_token,
        ttl_secs,
        user_agent(&headers),
        client_ip(&headers, security.trust_proxy_headers),
    )
    .await?;

    state.sessions.insert(&session_token, record.user.id);
    users::touch_last_login(&state.db, record.user.id).await?;

    info!(user_id = record.user.id, username = %record.user.username, "登录成功");

    let cookie = set_cookie(
        &session_token,
        &state.config,
        ttl_secs,
        security.cookie_secure,
    );
    let (csrf_token, csrf_cookie) = csrf::issue(&state.config, ttl_secs, security.cookie_secure);
    Ok(with_cookies(
        vec![cookie, csrf_cookie],
        json!({ "ok": true, "data": LoginData { user: record.user, expires_at, csrf_token } }),
    ))
}

/// `POST /api/auth/logout`：无论是否已登录都返回成功，并清除 Cookie。
pub async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(session_token) = cookie::extract(&headers, &state.config) {
        state.sessions.remove(&session_token);
        match sessions::delete(&state.db, &session_token).await {
            Ok(true) => info!("会话已登出"),
            Ok(false) => warn!("登出时未找到对应会话，可能已过期"),
            Err(err) => warn!(error = %err, "删除会话失败"),
        }
    }

    let cookie = clear_cookie_named(&state.config.auth.cookie_name);
    with_cookies(
        vec![cookie, csrf::clear(&state.config)],
        json!({ "ok": true, "data": { "logged_out": true } }),
    )
}

/// `GET /api/auth/me`：返回当前登录用户。
///
/// 未登录时返回 `200 { user: null }` 而非 401，避免匿名访客打开门户时
/// 在浏览器控制台产生无意义的鉴权报错；调用方据 `user` 是否为空判断登录态。
pub async fn me(OptionalSession(session): OptionalSession) -> Json<Value> {
    json_ok(json!({ "user": session.map(|current| current.user) }))
}

/// `POST /api/auth/password`：修改口令，成功后清除「必须改口令」标记。
pub async fn change_password(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    payload: Result<Json<ChangePasswordRequest>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    csrf::verify(&headers, &state.config)?;
    let request = parse_json(payload)?;
    let current = &session.0;

    let Some(record) = users::find_by_username(&state.db, &current.user.username).await? else {
        return Err(ApiError::unauthorized());
    };

    if !password::verify_password(&request.current_password, &record.password_hash) {
        warn!(user_id = current.user.id, "改密失败：当前口令不正确");
        return Err(ApiError::bad_request(
            "invalid_credentials",
            "当前口令不正确",
        ));
    }

    users::validate_password(&request.new_password)?;
    if request.new_password == request.current_password {
        return Err(ApiError::bad_request(
            "same_password",
            "新口令不能与当前口令相同",
        ));
    }

    let hash = users::hash_password(&request.new_password)?;
    users::update_password(&state.db, current.user.id, &hash, false).await?;
    sessions::delete_others(&state.db, current.user.id, &current.token).await?;

    info!(user_id = current.user.id, "口令已更新，其他会话已失效");
    Ok(json_ok(json!({ "password_changed": true })))
}

/// 便于后续管理接口复用的管理员断言。
pub fn ensure_admin(session: &Session) -> Result<(), ApiError> {
    if session.0.user.role.is_admin() {
        Ok(())
    } else {
        Err(ApiError::forbidden("需要管理员权限"))
    }
}
