//! API 路由装配与跨模块公共辅助（CSRF 校验、审计落库、客户端 IP）。

pub mod audit;
pub mod backups;
pub mod categories;
pub mod health;
pub mod hosting;
pub mod logs;
pub mod portal;
pub mod settings;
pub mod sites;
pub mod sites_upload;
pub mod storage;
pub mod users;

use axum::extract::DefaultBodyLimit;
use axum::http::HeaderMap;
use axum::middleware;
use axum::routing::{get, patch, post};
use axum::Router;

use crate::assets;
use crate::auth;
use crate::auth::session::Session;
use crate::error::ApiError;
use crate::state::AppState;
use crate::store::audit::AuditEntry;

pub use crate::auth::ensure_admin;

/// 构建完整应用路由（API + 门户托管 + 静态资源）。
pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/api/healthz", get(health::healthz))
        .route("/api/auth/login", post(auth::login))
        .route("/api/auth/logout", post(auth::logout))
        .route("/api/auth/me", get(auth::me))
        .route("/api/auth/password", post(auth::change_password))
        // 分类
        .route(
            "/api/categories",
            get(categories::list).post(categories::create),
        )
        .route("/api/categories/reorder", post(categories::reorder))
        .route(
            "/api/categories/{id}",
            patch(categories::update).delete(categories::delete),
        )
        // 站点
        .route("/api/sites", get(sites::list).post(sites::create))
        .route("/api/sites/reorder", post(sites::reorder))
        .route(
            "/api/sites/import",
            // 体积校验在 handler 内按设置项动态判断，路由层不再固定上限：
            // 固定上限会让超大包在建站前就被框架直接断开，前端只看到“网络异常”。
            post(sites_upload::import_zip).layer(DefaultBodyLimit::disable()),
        )
        .route(
            "/api/sites/import-path",
            post(sites_upload::import_path),
        )
        .route(
            "/api/sites/{id}",
            get(sites::detail).put(sites::update).delete(sites::delete),
        )
        .route("/api/sites/{id}/visibility", post(sites::set_visibility))
        // 门户（匿名）
        .route("/api/portal/bootstrap", get(portal::bootstrap))
        .route("/api/portal/search", get(portal::search))
        .route("/api/portal/click/{site_id}", post(portal::click))
        // 设置与审计
        .route("/api/settings", get(settings::get).put(settings::put))
        .route("/api/users", get(users::list).post(users::create))
        .route(
            "/api/users/{id}/reset-password",
            post(users::reset_password),
        )
        .route("/api/storage/tree", get(storage::tree))
        .route("/api/storage/paths", get(storage::paths))
        .route("/api/storage/summary", get(storage::summary))
        .route("/api/logs", get(logs::list))
        .route("/api/backups", get(backups::list).post(backups::create))
        .route(
            "/api/backups/import",
            post(backups::import).layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
        .route("/api/backups/{name}", get(backups::download))
        .route("/api/backups/{name}/restore", post(backups::restore))
        .route("/api/audit", get(audit::list))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth::session::session_middleware,
        ));

    Router::new()
        .merge(api)
        // 站点托管
        .route("/s/{slug}", get(hosting::serve_root))
        .route("/s/{slug}/", get(hosting::serve_root))
        .route("/s/{slug}/{*rest}", get(hosting::serve_path))
        .route("/", get(assets::index))
        .route("/admin", get(assets::admin))
        .route("/admin/", get(assets::admin))
        .fallback(assets::fallback)
        .with_state(state)
}

/// 写操作统一校验 CSRF 令牌（双提交 Cookie，请求头与 Cookie 必须一致）。
pub fn require_csrf(headers: &HeaderMap, state: &AppState) -> Result<(), ApiError> {
    auth::csrf::verify(headers, &state.config)
}

/// 管理员专属操作校验。
pub fn require_admin(session: &Session) -> Result<(), ApiError> {
    ensure_admin(session)
}

/// 记录一条审计日志；失败只打日志，不影响业务返回值。
pub async fn record_audit(
    state: &AppState,
    actor: Option<i64>,
    action: &str,
    target: String,
    detail: String,
    headers: &HeaderMap,
) {
    let entry = AuditEntry {
        actor_id: actor,
        action: action.to_owned(),
        target,
        detail,
        ip: client_ip(headers, state),
    };
    if let Err(err) = crate::store::audit::write(&state.db, entry).await {
        tracing::warn!(error = %err, action, "写入审计日志失败");
    }
}

/// 客户端 IP：仅在配置信任代理时读取 `X-Forwarded-For`，否则留空。
pub fn client_ip(headers: &HeaderMap, state: &AppState) -> Option<String> {
    if state.config.server.trust_proxy_headers {
        if let Some(value) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            let first = value.split(',').next().unwrap_or("").trim();
            if !first.is_empty() {
                return Some(first.to_owned());
            }
        }
        if let Some(value) = headers.get("x-real-ip").and_then(|v| v.to_str().ok()) {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}
