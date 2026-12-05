//! API 路由装配与跨模块公共辅助（CSRF 校验、审计落库、客户端 IP）。

pub mod audit;
pub mod backups;
pub mod categories;
pub mod donation;
pub mod health;
pub mod hosting;
pub mod icon_library;
pub mod icons;
pub mod logs;
pub mod portal;
pub mod settings;
pub mod site_icons;
pub mod sites;
pub mod sites_upload;
pub mod storage;
pub mod tokens;
pub mod users;

use axum::extract::DefaultBodyLimit;
use axum::http::HeaderMap;
use axum::middleware;
use axum::routing::{delete, get, patch, post, put};
use axum::Router;
use tower_http::compression::CompressionLayer;

use crate::assets;
use crate::auth;
use crate::auth::session::Session;
use crate::error::ApiError;
use crate::state::AppState;
use crate::store::audit::AuditEntry;

/// 分片上传路由的请求体上限：单块上限 + 1MB multipart/JSON 余量。
const CHUNK_BODY_LIMIT: usize = sites_upload::CHUNK_LIMIT + 1024 * 1024;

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
        // 新增站点时按网址回填网站名称 / 描述 / 图标
        .route("/api/sites/probe-url", post(sites::probe_url))
        .route(
            "/api/sites/import",
            // 体积校验在 handler 内按设置项动态判断，路由层不再固定上限：
            // 固定上限会让超大包在建站前就被框架直接断开，前端只看到“网络异常”。
            post(sites_upload::import_zip).layer(DefaultBodyLimit::disable()),
        )
        .route("/api/sites/import-path", post(sites_upload::import_path))
        // 分片上传：整包走一条连接容易被反代/浏览器中断，切成 4MB 分片逐块提交。
        .route("/api/sites/import/init", post(sites_upload::chunk_init))
        .route(
            "/api/sites/import/{upload_id}/{index}",
            put(sites_upload::chunk_put).layer(DefaultBodyLimit::max(CHUNK_BODY_LIMIT)),
        )
        .route(
            "/api/sites/import/{upload_id}/complete",
            post(sites_upload::chunk_complete).layer(DefaultBodyLimit::max(CHUNK_BODY_LIMIT)),
        )
        .route(
            "/api/sites/import/{upload_id}",
            delete(sites_upload::chunk_abort),
        )
        // 解压与建站走后台作业，这里按 job_id 取最终结果。
        .route(
            "/api/sites/import/jobs/{job_id}",
            get(sites_upload::chunk_job),
        )
        .route(
            "/api/sites/{id}",
            get(sites::detail).put(sites::update).delete(sites::delete),
        )
        .route("/api/sites/{id}/visibility", post(sites::set_visibility))
        .route("/api/sites/{id}/recognize", post(sites::recognize_info))
        // 站点图标候选：从托管目录里识别站点自带图标，后台图标控件一键选用
        .route(
            "/api/sites/{id}/icon-candidates",
            get(site_icons::list),
        )
        .route(
            "/api/sites/{id}/icon-candidates/{index}",
            get(site_icons::preview).post(site_icons::apply),
        )
        // 图标上传（粘贴 / 本地文件都走这里，落盘后回填 /icons/<name>）
        .route(
            "/api/icons",
            post(icons::upload).layer(DefaultBodyLimit::max(crate::prefs::ICON_UPLOAD_BODY_LIMIT)),
        )
        // 分类候选图标库（自有图标入库，按 /icon-library/<id> 输出）
        .route("/api/icon-library", get(icon_library::list))
        .route(
            "/api/icon-library",
            post(icon_library::upload)
                .layer(DefaultBodyLimit::max(crate::prefs::ICON_UPLOAD_BODY_LIMIT)),
        )
        .route("/api/icon-library/{id}", delete(icon_library::remove))
        // 打赏收款码（图片入库，按 /donation/qr 输出；后台预览与门户共用）
        .route("/api/donation", get(donation::meta))
        .route(
            "/api/donation/qr",
            post(donation::upload)
                .delete(donation::clear)
                .layer(DefaultBodyLimit::max(crate::prefs::DONATION_QR_BODY_LIMIT)),
        )
        // 门户（匿名）
        .route("/api/portal/bootstrap", get(portal::bootstrap))
        .route("/api/portal/search", get(portal::search))
        .route("/api/portal/click/{site_id}", post(portal::click))
        // 设置与审计
        .route("/api/settings", get(settings::get).put(settings::put))
        .route("/api/users", get(users::list))
        .route(
            "/api/users/{id}/reset-password",
            post(users::reset_password),
        )
        .route("/api/storage/tree", get(storage::tree))
        .route("/api/storage/paths", get(storage::paths))
        .route("/api/storage/summary", get(storage::summary))
        // 外部 API 令牌：给 AI 辅助工具签发的长期凭据
        .route("/api/tokens", get(tokens::list).post(tokens::create))
        .route("/api/tokens/{id}", delete(tokens::revoke))
        .route("/api/logs", get(logs::list))
        .route("/api/backups", get(backups::list).post(backups::create))
        .route(
            "/api/backups/import",
            // 上限在 handler 内按设置项动态判断：固定上限会让用户在后台调高后仍被框架拒绝。
            post(backups::import).layer(DefaultBodyLimit::disable()),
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
        .route(
            "/s/{slug}",
            get(hosting::serve_root).options(hosting::preflight),
        )
        .route(
            "/s/{slug}/",
            get(hosting::serve_root).options(hosting::preflight),
        )
        .route(
            "/s/{slug}/{*rest}",
            get(hosting::serve_path).options(hosting::preflight),
        )
        // 站点图标（门户匿名展示，故放在登录中间件之外）
        .route("/icons/{name}", get(icons::serve))
        // 分类候选图标（同样需要在门户匿名展示）
        .route("/icon-library/{id}", get(icon_library::serve))
        // 打赏收款码（门户弹层与后台预览都匿名读这张图）
        .route("/donation/qr", get(donation::serve))
        // 客户端源码运行时（浏览器端构建所需的脚本与 wasm，匿名只读）
        .route("/runtime/{name}", get(assets::runtime))
        .route("/", get(assets::index))
        .route("/admin", get(assets::admin))
        .route("/admin/", get(assets::admin))
        // 独立打赏页（可单独分享，也可用自包含单文件产物替代访问）
        .route("/donate", get(assets::donate))
        .route("/donate/", get(assets::donate))
        .fallback(assets::fallback)
        .layer(CompressionLayer::new().compress_when(compress_predicate))
        .with_state(state)
}

/// 压缩判定：只压文本类资源。206 分段响应本身就是字节切片，再压会打乱续传语义，
/// 直接跳过；图片/音视频/模型/字体一般已是压缩格式，二次压缩只白烧 CPU。
fn compress_predicate(
    status: axum::http::StatusCode,
    _version: axum::http::Version,
    headers: &axum::http::HeaderMap,
    _extensions: &axum::http::Extensions,
) -> bool {
    if status == axum::http::StatusCode::PARTIAL_CONTENT
        || headers.contains_key(axum::http::header::CONTENT_RANGE)
        || headers.contains_key(axum::http::header::CONTENT_ENCODING)
    {
        return false;
    }
    let content_type = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    // SVG 是文本，照压。
    if content_type.starts_with("image/") && !content_type.starts_with("image/svg") {
        return false;
    }
    if content_type.starts_with("video/")
        || content_type.starts_with("audio/")
        || content_type.starts_with("model/")
        || content_type.starts_with("font/")
        || content_type.starts_with("application/zip")
        || content_type.starts_with("application/octet-stream")
        || content_type.starts_with("image/ktx2")
        || content_type.starts_with("image/astc")
    {
        return false;
    }
    // 太小的响应压了反而更大。
    if let Some(len) = headers
        .get(axum::http::header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
    {
        return len >= 64;
    }
    true
}

/// 写操作统一校验 CSRF 令牌（双提交 Cookie，请求头与 Cookie 必须一致）。
///
/// 外部 API 令牌调用没有 Cookie，双提交校验无从谈起：令牌由 AI 工具放在
/// `Authorization` 头里显式发送，浏览器不会跨站自动附加，因此这类请求直接放行。
/// 判定依据是会话中间件在校验通过后写入的内部标记头，客户端自己伪造同名头会在
/// 进入中间件时被清掉；令牌本身的有效性与 `read` / `write` 权限由中间件校验。
pub fn require_csrf(headers: &HeaderMap, state: &AppState) -> Result<(), ApiError> {
    if headers
        .get(auth::session::AUTH_SOURCE_HEADER)
        .and_then(|value| value.to_str().ok())
        == Some(auth::session::AUTH_SOURCE_API_TOKEN)
    {
        return Ok(());
    }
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
    let trust_proxy = crate::prefs::trust_proxy_headers(state).await;
    let entry = AuditEntry {
        actor_id: actor,
        action: action.to_owned(),
        target,
        detail,
        ip: client_ip(headers, trust_proxy),
    };
    if let Err(err) = crate::store::audit::write(&state.db, entry).await {
        tracing::warn!(error = %err, action, "写入审计日志失败");
    }
}

/// 客户端 IP：仅在信任代理时读取 `X-Forwarded-For`，否则留空。
pub fn client_ip(headers: &HeaderMap, trust_proxy_headers: bool) -> Option<String> {
    if trust_proxy_headers {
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
