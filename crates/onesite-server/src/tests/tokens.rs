//! API 令牌鉴权闭环：签发、Bearer 写操作免 CSRF、只读令牌受限、伪造来源头不可绕过 CSRF。
//!
//! 全部走真实路由 + 真实 SQLite，不 mock；用首启管理员会话签发令牌，
//! 再用纯 Bearer（无 Cookie、无 CSRF 头）调用写接口，验证中间件与 CSRF 放行的配合。

use axum::body::Body;
use axum::http::{header, HeaderValue, Method, Request, StatusCode};
use serde_json::{json, Value};

use super::{read_json, Client, TestApp};

/// 构造纯 Bearer 请求：不带 Cookie、不带 CSRF 头，模拟 AI 辅助工具调用。
fn bearer_request(method: Method, uri: &str, token: &str, body: Option<&Value>) -> Request<Body> {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"));

    match body {
        Some(value) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(value.to_string()))
            .expect("构造请求失败"),
        None => builder.body(Body::empty()).expect("构造请求失败"),
    }
}

/// 用管理员会话签发令牌，返回令牌明文。
async fn issue_token(app: &TestApp, client: &Client, scopes: Value) -> String {
    let body = json!({ "name": "AI 助手", "scopes": scopes });
    let response = app.send(client.post("/api/tokens", Some(&body))).await;
    assert_eq!(response.status(), StatusCode::OK, "签发令牌应成功");
    let value = read_json(response).await;
    value["data"]["token"]
        .as_str()
        .expect("创建结果应带令牌明文")
        .to_owned()
}

#[tokio::test]
async fn bearer_write_token_can_write_without_csrf() {
    let app = TestApp::new().await;
    let client = app.client().await;
    let token = issue_token(&app, &client, json!(["write"])).await;

    let response = app
        .send(bearer_request(
            Method::POST,
            "/api/categories",
            &token,
            Some(&json!({ "name": "AI 创建的分类" })),
        ))
        .await;

    assert_eq!(
        response.status(),
        StatusCode::OK,
        "带 write 权限的令牌应能直接写数据，且无需 CSRF 头"
    );
}

#[tokio::test]
async fn read_only_token_is_rejected_on_write() {
    let app = TestApp::new().await;
    let client = app.client().await;
    let token = issue_token(&app, &client, json!(["read"])).await;

    let response = app
        .send(bearer_request(
            Method::POST,
            "/api/categories",
            &token,
            Some(&json!({ "name": "不该被写入的分类" })),
        ))
        .await;

    assert_eq!(
        response.status(),
        StatusCode::FORBIDDEN,
        "只读令牌不能执行写操作"
    );

    let request = bearer_request(Method::GET, "/api/settings", &token, None);
    let response = app.send(request).await;
    assert_eq!(response.status(), StatusCode::OK, "只读令牌应能读取数据");
}

#[tokio::test]
async fn unknown_token_is_rejected() {
    let app = TestApp::new().await;

    let response = app
        .send(bearer_request(Method::GET, "/api/settings", "osat_deadbeef", None))
        .await;

    assert_eq!(
        response.status(),
        StatusCode::UNAUTHORIZED,
        "无效令牌不应通过鉴权"
    );
}

#[tokio::test]
async fn token_cannot_manage_tokens() {
    let app = TestApp::new().await;
    let client = app.client().await;
    let token = issue_token(&app, &client, json!(["write"])).await;

    let response = app
        .send(bearer_request(
            Method::POST,
            "/api/tokens",
            &token,
            Some(&json!({ "name": "自签令牌" })),
        ))
        .await;

    assert_eq!(
        response.status(),
        StatusCode::FORBIDDEN,
        "令牌不能用于签发新令牌，必须登录后台操作"
    );
}

#[tokio::test]
async fn forged_auth_source_header_cannot_bypass_csrf() {
    let app = TestApp::new().await;
    let client = app.client().await;

    // 带会话 Cookie、缺 CSRF 头，同时伪造中间件内部使用的鉴权来源标记。
    let mut request =
        client.without_csrf(Method::POST, "/api/categories", Some(&json!({ "name": "伪造分类" })));
    request.headers_mut().insert(
        "x-onesite-auth-source",
        HeaderValue::from_static("api-token"),
    );

    let response = app.send(request).await;
    assert_eq!(
        response.status(),
        StatusCode::FORBIDDEN,
        "客户端伪造的来源头必须在中间件入口被清除，不能绕过 CSRF"
    );
}

#[tokio::test]
async fn revoked_token_stops_working() {
    let app = TestApp::new().await;
    let client = app.client().await;

    let body = json!({ "name": "待吊销", "scopes": ["write"] });
    let response = app.send(client.post("/api/tokens", Some(&body))).await;
    let created = read_json(response).await;
    let token = created["data"]["token"].as_str().expect("应返回明文").to_owned();
    let id = created["data"]["id"].as_i64().expect("应返回 id");

    let response = app.send(bearer_request(Method::GET, "/api/settings", &token, None)).await;
    assert_eq!(response.status(), StatusCode::OK, "吊销前应可用");

    let response = app.send(client.delete(&format!("/api/tokens/{id}"))).await;
    assert_eq!(response.status(), StatusCode::OK, "吊销应成功");

    let response = app.send(bearer_request(Method::GET, "/api/settings", &token, None)).await;
    assert_eq!(
        response.status(),
        StatusCode::UNAUTHORIZED,
        "吊销后令牌应立即失效"
    );
}

#[tokio::test]
async fn issued_token_is_listed_in_plaintext() {
    let app = TestApp::new().await;
    let client = app.client().await;
    let token = issue_token(&app, &client, json!(["read"])).await;

    let response = app.send(client.get("/api/tokens")).await;
    assert_eq!(response.status(), StatusCode::OK, "列表接口应可用");
    let value = read_json(response).await;
    let items = value["data"]["items"].as_array().expect("items 应为数组");
    assert_eq!(items.len(), 1, "应只列出刚签发的那一个令牌");
    assert_eq!(
        items[0]["token"].as_str(),
        Some(token.as_str()),
        "列表应回显令牌明文，后台才能随时查看与复制"
    );
    assert!(
        items[0].get("token_hash").is_none(),
        "列表不应回显哈希"
    );
}
