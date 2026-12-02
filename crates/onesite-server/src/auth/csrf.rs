//! CSRF 防护：双提交 Cookie（double-submit cookie）。
//!
//! 约定：
//! - 登录成功时同时下发会话 Cookie（`HttpOnly`）与 CSRF Cookie（**必须**能被前端 JS 读取，
//!   因此不加 `HttpOnly`），两者均为 `SameSite=Lax`；
//! - 所有写操作（POST / PUT / PATCH / DELETE）除携带会话 Cookie 外，还必须在
//!   `X-CSRF-Token` 请求头里回传同一个值；服务端做常量时间比较。
//!
//! 这样即使攻击者能借用户浏览器发起跨站请求，也无法读取 CSRF Cookie 的值，
//! 因而构造不出合法请求头。

use axum::http::{header, HeaderMap, StatusCode};
use onesite_core::config::Config;

use crate::error::ApiError;

/// CSRF 请求头名。
pub const HEADER_NAME: &str = "x-csrf-token";
/// CSRF Cookie 名后缀（与会话 Cookie 名拼接）。
pub const COOKIE_SUFFIX: &str = "_csrf";

/// 计算 CSRF Cookie 名。
pub fn cookie_name(config: &Config) -> String {
    let base = if config.auth.cookie_name.is_empty() {
        crate::auth::cookie::DEFAULT_COOKIE_NAME
    } else {
        config.auth.cookie_name.as_str()
    };
    format!("{base}{COOKIE_SUFFIX}")
}

/// 生成新的 CSRF 令牌与配套的 `Set-Cookie` 值。
///
/// 有效期与 `Secure` 由调用方传入生效值（后台设置可覆盖启动配置）。
pub fn issue(config: &Config, ttl_secs: i64, secure: bool) -> (String, String) {
    let token = onesite_core::token::generate_token();
    let mut cookie = format!(
        "{}={token}; Path=/; SameSite=Lax; Max-Age={ttl_secs}",
        cookie_name(config)
    );
    if secure {
        cookie.push_str("; Secure");
    }
    (token, cookie)
}

/// 构造清除 CSRF Cookie 的 `Set-Cookie` 值。
pub fn clear(config: &Config) -> String {
    format!("{}=; Path=/; SameSite=Lax; Max-Age=0", cookie_name(config))
}

/// 从请求头里读取 CSRF Cookie。
pub fn extract(headers: &HeaderMap, config: &Config) -> Option<String> {
    let name = cookie_name(config);
    for value in headers.get_all(header::COOKIE) {
        let Ok(raw) = value.to_str() else { continue };
        for pair in raw.split(';') {
            let mut parts = pair.splitn(2, '=');
            let key = parts.next().unwrap_or("").trim();
            let val = parts.next().unwrap_or("").trim();
            if key == name && !val.is_empty() {
                return Some(val.to_owned());
            }
        }
    }
    None
}

/// 常量时间比较，避免通过响应耗时逐字节猜测令牌。
fn constant_time_eq(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// 校验写操作的 CSRF 令牌；失败返回 403 `csrf_invalid`。
pub fn verify(headers: &HeaderMap, config: &Config) -> Result<(), ApiError> {
    let header_token = headers
        .get(HEADER_NAME)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::FORBIDDEN,
                "csrf_invalid",
                format!("缺少 CSRF 请求头 {HEADER_NAME}"),
            )
        })?;

    let cookie_token = extract(headers, config).ok_or_else(|| {
        ApiError::new(
            StatusCode::FORBIDDEN,
            "csrf_invalid",
            "缺少 CSRF Cookie，请重新登录",
        )
    })?;

    if !constant_time_eq(header_token, &cookie_token) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "csrf_invalid",
            "CSRF 令牌不匹配",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn config() -> Config {
        Config::default()
    }

    #[test]
    fn cookie_name_follows_session_cookie() {
        assert_eq!(cookie_name(&config()), "onesite_sid_csrf");
    }

    #[test]
    fn issued_cookie_is_readable_by_frontend() {
        let config = config();
        let (token, cookie) = issue(&config, config.session_ttl_secs(), false);
        assert_eq!(token.len(), 64, "CSRF 令牌应为 32 字节十六进制串");
        assert!(cookie.starts_with(&format!("{}={token};", cookie_name(&config))));
        assert!(cookie.contains("SameSite=Lax"));
        assert!(cookie.contains("Path=/"));
        // 前端需要读取该 Cookie，因此不能带 HttpOnly
        assert!(!cookie.contains("HttpOnly"));
    }

    #[test]
    fn verify_accepts_matching_pair() {
        let config = config();
        let mut headers = HeaderMap::new();
        headers.append(
            header::COOKIE,
            HeaderValue::from_static("onesite_sid_csrf=token-abc"),
        );
        headers.insert(HEADER_NAME, HeaderValue::from_static("token-abc"));
        assert!(verify(&headers, &config).is_ok());
    }

    #[test]
    fn verify_rejects_missing_or_mismatched() {
        let config = config();

        let mut headers = HeaderMap::new();
        headers.append(
            header::COOKIE,
            HeaderValue::from_static("onesite_sid_csrf=token-abc"),
        );
        let err = verify(&headers, &config).unwrap_err();
        assert_eq!(err.status(), StatusCode::FORBIDDEN);

        headers.insert(HEADER_NAME, HeaderValue::from_static("token-xyz"));
        assert!(verify(&headers, &config).is_err());

        // 只有请求头、没有 Cookie
        let mut headers = HeaderMap::new();
        headers.insert(HEADER_NAME, HeaderValue::from_static("token-abc"));
        assert!(verify(&headers, &config).is_err());
    }

    #[test]
    fn constant_time_eq_behaves_like_equality() {
        assert!(constant_time_eq("abc", "abc"));
        assert!(!constant_time_eq("abc", "abd"));
        assert!(!constant_time_eq("abc", "ab"));
        assert!(constant_time_eq("", ""));
    }
}
