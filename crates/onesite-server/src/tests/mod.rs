//! 服务端集成测试：路由 + 迁移 + 首启引导 + 鉴权闭环。
//!
//! 每个用例在独立的临时目录里跑真实的 `init` → `build_router` → `oneshot`，
//! 与生产启动路径保持一致（不 mock 数据库）。

use axum::body::Body;
use axum::http::{header, Method, Request, Response, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use onesite_core::config::Config;

use crate::api;
use crate::auth::csrf;
use crate::state::AppState;
use crate::store::migrations;
use crate::InitReport;

mod import;
mod p2;
mod tokens;

/// 极简临时目录：进程内唯一命名，`Drop` 时清理。
/// （不引入 tempfile，避免多一个仅为测试服务的依赖。）
struct TempDir {
    path: std::path::PathBuf,
}

impl TempDir {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        // 命名带上时间戳：残留目录（SQLite 句柄未释放时 Drop 删不掉）与复用 PID
        // 撞名会让下一个用例拿到半初始化的旧库，迁移直接报错。
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or(0);
        let unique = format!(
            "onesite-test-{}-{}-{stamp}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&path).expect("创建临时目录失败");
        Self { path }
    }

    fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

struct TestApp {
    state: AppState,
    report: InitReport,
    config: Config,
    // 目录必须在用例结束前保持存活，否则 SQLite 文件会被删掉。
    _dir: TempDir,
}

impl TestApp {
    async fn new() -> Self {
        let dir = TempDir::new();
        let mut config = Config::default();
        config.database.path = dir.path().join("data").join("onesite.db");
        config.paths.data_dir = dir.path().join("data");
        config.paths.sites_dir = dir.path().join("sites");
        config.paths.zips_dir = dir.path().join("zips");

        let (state, report) = crate::init(&config).await.expect("初始化失败");
        Self {
            state,
            report,
            config,
            _dir: dir,
        }
    }

    fn router(&self) -> axum::Router {
        api::router(self.state.clone())
    }

    fn temp_password(&self) -> &str {
        self.report
            .temp_password
            .as_deref()
            .expect("首启应生成一次性口令")
    }

    fn admin_username(&self) -> &str {
        self.report
            .created_admin
            .as_deref()
            .expect("首启应创建管理员")
    }

    async fn send(&self, request: Request<Body>) -> Response<Body> {
        self.router().oneshot(request).await.expect("请求执行失败")
    }

    async fn login(&self, username: &str, password: &str) -> Response<Body> {
        let body = json!({
            "username": username,
            "password": password,
        });
        self.send(request_with_body(
            Method::POST,
            "/api/auth/login",
            Some(&body),
            None,
        ))
        .await
    }

    /// 用首启管理员身份登录，返回同时携带会话 Cookie 与 CSRF 令牌的测试客户端。
    async fn client(&self) -> Client {
        let response = self
            .login(self.admin_username(), self.temp_password())
            .await;
        let session_cookie = cookie_pair(&set_cookie(&response).expect("应下发会话 Cookie"));
        let body = read_json(response).await;
        let csrf = body["data"]["csrf_token"]
            .as_str()
            .expect("登录应返回 CSRF 令牌")
            .to_owned();
        let csrf_cookie = format!("{}={}", csrf::cookie_name(&self.config), csrf);
        Client {
            cookie: format!("{session_cookie}; {csrf_cookie}"),
            csrf,
        }
    }
}

/// 携带会话 Cookie 与 CSRF 令牌的测试客户端，写操作用例统一走它。
struct Client {
    cookie: String,
    csrf: String,
}

impl Client {
    fn request(&self, method: Method, uri: &str, body: Option<&Value>) -> Request<Body> {
        let builder = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::COOKIE, &self.cookie)
            .header(csrf::HEADER_NAME, &self.csrf);

        match body {
            Some(value) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(value.to_string()))
                .expect("构造请求失败"),
            None => builder.body(Body::empty()).expect("构造请求失败"),
        }
    }

    fn get(&self, uri: &str) -> Request<Body> {
        self.request(Method::GET, uri, None)
    }

    fn post(&self, uri: &str, body: Option<&Value>) -> Request<Body> {
        self.request(Method::POST, uri, body)
    }

    fn put(&self, uri: &str, body: Option<&Value>) -> Request<Body> {
        self.request(Method::PUT, uri, body)
    }

    fn patch(&self, uri: &str, body: Option<&Value>) -> Request<Body> {
        self.request(Method::PATCH, uri, body)
    }

    fn delete(&self, uri: &str) -> Request<Body> {
        self.request(Method::DELETE, uri, None)
    }

    /// 故意去掉 CSRF 请求头，用于断言写操作必须校验令牌。
    fn without_csrf(&self, method: Method, uri: &str, body: Option<&Value>) -> Request<Body> {
        let builder = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::COOKIE, &self.cookie);

        match body {
            Some(value) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(value.to_string()))
                .expect("构造请求失败"),
            None => builder.body(Body::empty()).expect("构造请求失败"),
        }
    }
}

fn request_with_body(
    method: Method,
    uri: &str,
    body: Option<&Value>,
    cookie: Option<&str>,
) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(value) = cookie {
        builder = builder.header(header::COOKIE, value);
    }

    match body {
        Some(value) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(value.to_string()))
            .expect("构造请求失败"),
        None => builder.body(Body::empty()).expect("构造请求失败"),
    }
}

fn get(uri: &str, cookie: Option<&str>) -> Request<Body> {
    request_with_body(Method::GET, uri, None, cookie)
}

async fn read_json(response: Response<Body>) -> Value {
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("读取响应体失败")
        .to_bytes();
    serde_json::from_slice(&bytes).expect("响应不是合法 JSON")
}

fn set_cookie(response: &Response<Body>) -> Option<String> {
    response
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.to_owned())
}

fn cookie_pair(set_cookie: &str) -> String {
    set_cookie.split(';').next().unwrap_or("").trim().to_owned()
}

fn code_of(body: &Value) -> &str {
    body.get("error")
        .and_then(|error| error.get("code"))
        .and_then(|code| code.as_str())
        .unwrap_or("")
}

#[tokio::test]
async fn healthz_reports_ok_and_version() {
    let app = TestApp::new().await;
    let response = app.send(get("/api/healthz", None)).await;

    assert_eq!(response.status(), StatusCode::OK);
    let body = read_json(response).await;
    assert_eq!(body["ok"], json!(true));
    assert_eq!(body["version"], json!(env!("CARGO_PKG_VERSION")));
    assert_eq!(body["schema_version"], json!(migrations::LATEST_VERSION));
}

#[tokio::test]
async fn migrations_create_expected_schema() {
    let app = TestApp::new().await;
    let version = app.state.db.schema_version().await.expect("读取版本失败");
    assert_eq!(version, migrations::LATEST_VERSION);

    let tables = app
        .state
        .db
        .run_blocking(|conn| {
            let mut statement = conn
                .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
                .map_err(|err| onesite_core::error::CoreError::Db(err.to_string()))?;
            let rows = statement
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|err| onesite_core::error::CoreError::Db(err.to_string()))?;
            let mut names = Vec::new();
            for row in rows {
                names.push(row.map_err(|err| onesite_core::error::CoreError::Db(err.to_string()))?);
            }
            Ok(names)
        })
        .await
        .expect("查询表失败");

    for table in [
        "audit_logs",
        "categories",
        "click_stats",
        "sessions",
        "settings",
        "sites",
        "users",
    ] {
        assert!(
            tables.iter().any(|name| name == table),
            "缺少表 {table}，实际为 {tables:?}"
        );
    }
}

#[tokio::test]
async fn first_boot_creates_admin_with_default_password() {
    let app = TestApp::new().await;
    assert_eq!(app.admin_username(), "admin");
    // 首启使用固定初始口令（登录后强制改密），便于内网部署直接取用。
    assert_eq!(
        app.temp_password(),
        crate::store::bootstrap::DEFAULT_ADMIN_PASSWORD,
        "首启口令应为固定初始口令"
    );

    assert_eq!(app.report.preset_categories, 6, "应预置 6 个分类");
}

#[tokio::test]
async fn login_sets_httponly_cookie_and_me_returns_user() {
    let app = TestApp::new().await;
    let response = app.login("admin", app.temp_password()).await;

    assert_eq!(response.status(), StatusCode::OK);
    let set_cookie = set_cookie(&response).expect("登录应下发 Cookie");
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Lax"));
    assert!(set_cookie.contains("Path=/"));

    let body = read_json(response).await;
    assert_eq!(body["ok"], json!(true));
    assert_eq!(body["data"]["user"]["username"], json!("admin"));
    assert_eq!(body["data"]["user"]["role"], json!("admin"));
    assert_eq!(body["data"]["user"]["must_change_password"], json!(true));

    let cookie = cookie_pair(&set_cookie);
    let response = app.send(get("/api/auth/me", Some(&cookie))).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = read_json(response).await;
    assert_eq!(body["data"]["user"]["username"], json!("admin"));
}

#[tokio::test]
async fn me_returns_null_user_when_anonymous() {
    let app = TestApp::new().await;
    let response = app.send(get("/api/auth/me", None)).await;
    // 未登录不返回 401，避免匿名访问门户时控制台出现鉴权报错。
    assert_eq!(response.status(), StatusCode::OK);

    let body = read_json(response).await;
    assert_eq!(body["ok"], json!(true));
    assert_eq!(body["data"]["user"], json!(null));
}

#[tokio::test]
async fn wrong_password_is_rejected_without_leaking_details() {
    let app = TestApp::new().await;
    let response = app.login("admin", "definitely-wrong").await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = read_json(response).await;
    assert_eq!(code_of(&body), "invalid_credentials");

    // 不存在的用户与口令错误返回同一个错误码，避免账号枚举。
    let response = app.login("nobody", "definitely-wrong").await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = read_json(response).await;
    assert_eq!(code_of(&body), "invalid_credentials");
}

#[tokio::test]
async fn logout_clears_session() {
    let app = TestApp::new().await;
    let login = app.login("admin", app.temp_password()).await;
    let cookie = cookie_pair(&set_cookie(&login).expect("应下发 Cookie"));

    let response = app
        .send(request_with_body(
            Method::POST,
            "/api/auth/logout",
            None,
            Some(&cookie),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let cleared = set_cookie(&response).expect("登出应清除 Cookie");
    assert!(cleared.contains("Max-Age=0"));

    let response = app.send(get("/api/auth/me", Some(&cookie))).await;
    // 会话失效后 me 返回 200 且 user 为空，不再以 401 制造控制台噪音。
    assert_eq!(response.status(), StatusCode::OK);
    let body = read_json(response).await;
    assert_eq!(body["data"]["user"], json!(null));
}

#[tokio::test]
async fn change_password_updates_credentials_and_flag() {
    let app = TestApp::new().await;
    let old_password = app.temp_password().to_owned();
    let new_password = "N3w-Strong-Passphrase".to_owned();

    let client = app.client().await;

    let body = json!({
        "current_password": old_password,
        "new_password": new_password,
    });
    let response = app
        .send(client.post("/api/auth/password", Some(&body)))
        .await;
    assert_eq!(response.status(), StatusCode::OK);

    let body = read_json(app.send(client.get("/api/auth/me")).await).await;
    assert_eq!(body["data"]["user"]["must_change_password"], json!(false));

    // 新口令可登录，旧口令失效。
    assert_eq!(
        app.login("admin", &old_password).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        app.login("admin", &new_password).await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn change_password_rejects_weak_and_same() {
    let app = TestApp::new().await;
    let password = app.temp_password().to_owned();
    let client = app.client().await;

    let weak = json!({ "current_password": password, "new_password": "short" });
    let response = app
        .send(client.post("/api/auth/password", Some(&weak)))
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let same = json!({ "current_password": password, "new_password": password });
    let response = app
        .send(client.post("/api/auth/password", Some(&same)))
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn index_serves_embedded_html() {
    let app = TestApp::new().await;
    let response = app.send(get("/", None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("text/html; charset=utf-8")
    );
}

#[tokio::test]
async fn unknown_api_path_returns_json_404() {
    let app = TestApp::new().await;
    let response = app.send(get("/api/unknown", None)).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = read_json(response).await;
    assert_eq!(code_of(&body), "not_found");
}

#[tokio::test]
async fn config_uses_default_port_8790() {
    let app = TestApp::new().await;
    assert_eq!(app.config.server.port, 8790);
    assert_eq!(app.config.bind_addr(), "0.0.0.0:8790");
}

#[tokio::test]
async fn settings_update_persists_and_audit_records_actor_name() {
    let app = TestApp::new().await;
    let client = app.client().await;

    // 改写一个布尔设置项，随后重新读取应拿到新值（落库）。
    let patch = json!({ "settings": { "portal.show_stats": "false" } });
    let response = app.send(client.put("/api/settings", Some(&patch))).await;
    assert_eq!(response.status(), StatusCode::OK);

    let body = read_json(app.send(client.get("/api/settings")).await).await;
    assert_eq!(body["data"]["flat"]["portal.show_stats"], json!("false"));

    // 审计日志应带上操作者用户名，而不是只有 actor_id。
    let body = read_json(app.send(client.get("/api/audit?page=1&per_page=10")).await).await;
    let items = body["data"]["items"]
        .as_array()
        .expect("审计分页应有 items");
    let entry = items
        .iter()
        .find(|item| item["action"] == json!("settings.update"))
        .expect("应存在 settings.update 审计记录");
    assert_eq!(entry["actor_name"], json!("admin"));
    assert_eq!(entry["actor_id"], json!(1));
}
