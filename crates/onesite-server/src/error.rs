//! HTTP 层错误：把领域错误翻译成统一响应 `{"ok":false,"error":{"code","message"}}`。

use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use onesite_core::error::CoreError;
use serde_json::json;
use tracing::error;

use crate::auth::cookie;

/// 统一 API 错误类型。
#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
    clear_session_cookie: bool,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            clear_session_cookie: false,
        }
    }

    /// 401：未认证 / 会话过期，同时下发清除 Cookie 的指令。
    pub fn unauthorized() -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            code: "unauthorized",
            message: "未认证或会话已过期，请重新登录".to_owned(),
            clear_session_cookie: true,
        }
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, "forbidden", message)
    }

    pub fn bad_request(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", message)
    }

    /// HTTP 状态码（测试与统一日志用）。
    pub fn status(&self) -> StatusCode {
        self.status
    }

    /// 机器可读错误码（测试与统一日志用）。
    pub fn code(&self) -> &'static str {
        self.code
    }

    /// 面向用户的错误文案（后台任务需要把错误转成结果快照时用）。
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl From<CoreError> for ApiError {
    fn from(err: CoreError) -> Self {
        match &err {
            CoreError::Unauthorized => ApiError::unauthorized(),
            CoreError::NotFound(message) => {
                ApiError::new(StatusCode::NOT_FOUND, "not_found", message.clone())
            }
            CoreError::Conflict(message) => {
                ApiError::new(StatusCode::CONFLICT, "conflict", message.clone())
            }
            CoreError::Validation(message) => {
                ApiError::new(StatusCode::BAD_REQUEST, "invalid_argument", message.clone())
            }
            other => {
                // 细节只进日志，避免把内部信息透给调用方。
                error!(error = %other, "请求处理失败");
                ApiError::internal("服务内部错误，请稍后重试或查看服务日志")
            }
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = Json(json!({
            "ok": false,
            "error": {"code": self.code, "message": self.message}
        }));
        let mut response = (self.status, body).into_response();
        if self.clear_session_cookie {
            if let Ok(value) = HeaderValue::from_str(&cookie::clear_cookie()) {
                response.headers_mut().append(header::SET_COOKIE, value);
            }
        }
        response
    }
}
