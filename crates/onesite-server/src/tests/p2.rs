//! P2 阶段集成测试：分类 / 站点 CRUD、门户接口、站点托管、设置与审计。
//!
//! 全部走真实路由 + 真实 SQLite，不 mock；托管用例在临时 `sites_dir` 里
//! 生成真实文件，覆盖 MIME、ETag、Range、目录索引回退与路径穿越防护。

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;

use super::{read_json, TestApp};

/// 构造带自定义头的 GET 请求（托管用例需要 If-None-Match / Range）。
fn get_with(uri: &str, headers: &[(&str, &str)]) -> Request<Body> {
    let mut builder = Request::builder().method(Method::GET).uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    builder.body(Body::empty()).expect("构造请求失败")
}

fn get(uri: &str) -> Request<Body> {
    get_with(uri, &[])
}

async fn body_text(response: axum::response::Response) -> String {
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("读取响应体失败")
        .to_bytes();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// 在临时 `sites_dir` 下铺一套静态站点文件。
fn seed_site_files(app: &TestApp, slug: &str) -> std::path::PathBuf {
    let root = app.config.paths.sites_dir.join(slug);
    std::fs::create_dir_all(root.join("assets")).expect("创建站点目录失败");
    std::fs::create_dir_all(root.join("docs")).expect("创建子目录失败");
    std::fs::write(
        root.join("index.html"),
        concat!(
            "<!doctype html><html><head><meta charset=\"utf-8\">",
            "<link rel=\"stylesheet\" href=\"/style.css\">",
            "<script src=\"/assets/app.js\"></script></head>",
            "<body><h1>Demo</h1><a href=\"https://example.com\">外链</a></body></html>"
        ),
    )
    .expect("写入 index.html 失败");
    std::fs::write(root.join("style.css"), "body{color:red}").expect("写入 style.css 失败");
    std::fs::write(root.join("assets/app.js"), "console.log('demo');").expect("写入 js 失败");
    std::fs::write(root.join("docs/index.html"), "<h1>Docs</h1>").expect("写入子页失败");
    root
}

#[tokio::test]
async fn categories_crud_requires_auth_and_csrf() {
    let app = TestApp::new().await;
    let client = app.client().await;
    let body = json!({ "name": "资源" });

    // 匿名写入：401，且不应产生分类。
    let response = app
        .send(super::request_with_body(
            Method::POST,
            "/api/categories",
            Some(&body),
            None,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // 已登录但缺 CSRF 头：403。
    let response = app
        .send(client.without_csrf(Method::POST, "/api/categories", Some(&body)))
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // 正常写入：200。
    let response = app.send(client.post("/api/categories", Some(&body))).await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn categories_crud_flow() {
    let app = TestApp::new().await;
    let client = app.client().await;

    let response = app
        .send(client.post(
            "/api/categories",
            Some(&json!({ "name": "  资源  ", "icon": "star", "sort_order": 50 })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let created = read_json(response).await;
    let id = created["data"]["id"].as_i64().expect("应返回分类 ID");
    assert_eq!(created["data"]["name"], json!("资源"), "名称应被裁剪空白");

    // 同名重复：409。
    let response = app
        .send(client.post("/api/categories", Some(&json!({ "name": "资源" }))))
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);

    // 改名 + 改排序。
    let response = app
        .send(client.patch(
            &format!("/api/categories/{id}"),
            Some(&json!({ "name": "资源库", "sort_order": 7 })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let updated = read_json(response).await;
    assert_eq!(updated["data"]["name"], json!("资源库"));
    assert_eq!(updated["data"]["sort_order"], json!(7));

    // 列表：预置 6 个分类 + 新增 1 个。
    let response = app.send(get("/api/categories")).await;
    assert_eq!(response.status(), StatusCode::OK);
    let listed = read_json(response).await;
    assert_eq!(listed["data"]["total"], json!(7));

    // 批量排序。
    let response = app
        .send(client.post("/api/categories/reorder", Some(&json!({ "ids": [id] }))))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(read_json(response).await["data"]["updated"], json!(1));

    // 空 ID 列表：400。
    let response = app
        .send(client.post("/api/categories/reorder", Some(&json!({ "ids": [] }))))
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    // 删除后列表回到 6 个。
    let response = app
        .send(client.delete(&format!("/api/categories/{id}")))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = app.send(get("/api/categories")).await;
    assert_eq!(read_json(response).await["data"]["total"], json!(6));

    // 删除不存在的分类：404。
    let response = app
        .send(client.delete(&format!("/api/categories/{id}")))
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn sites_crud_pagination_and_search() {
    let app = TestApp::new().await;
    let client = app.client().await;

    // 后台列表需要登录。
    let response = app.send(get("/api/sites")).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let response = app
        .send(client.post(
            "/api/sites",
            Some(&json!({
                "title": "Rust 官网",
                "url": "https://www.rust-lang.org",
                "description": "系统级编程语言",
                "slug": "Rust-Demo",
                "sort_order": 1,
            })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let rust_site = read_json(response).await;
    let rust_id = rust_site["data"]["id"].as_i64().expect("应返回站点 ID");
    assert_eq!(
        rust_site["data"]["slug"],
        json!("rust-demo"),
        "slug 应规范化为小写"
    );

    for (title, visible) in [("内部工具", false), ("旧书签", true)] {
        let response = app
            .send(client.post(
                "/api/sites",
                Some(&json!({
                    "title": title,
                    "url": "https://example.com/x",
                    "is_visible": visible,
                })),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::OK);
    }

    // slug 非法与保留字：400。
    for bad in ["api", "a b", "-lead", "trail-", "tool.bar"] {
        let response = app
            .send(client.post(
                "/api/sites",
                Some(&json!({ "title": "坏 slug", "url": "https://example.com", "slug": bad })),
            ))
            .await;
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "slug `{bad}` 应被拒绝"
        );
    }

    // 分页边界：per_page=2 → 2 条 / 共 3 条 / 2 页。
    let response = app.send(client.get("/api/sites?page=1&per_page=2")).await;
    assert_eq!(response.status(), StatusCode::OK);
    let page1 = read_json(response).await;
    assert_eq!(page1["data"]["items"].as_array().unwrap().len(), 2);
    assert_eq!(page1["data"]["total"], json!(3));
    assert_eq!(page1["data"]["total_pages"], json!(2));

    // 超出尾页：条目为空，但 total 不变。
    let response = app.send(client.get("/api/sites?page=99&per_page=2")).await;
    let page99 = read_json(response).await;
    assert_eq!(page99["data"]["items"].as_array().unwrap().len(), 0);
    assert_eq!(page99["data"]["total"], json!(3));

    // 非法分页参数收敛到合法区间，而不是报错。
    let response = app.send(client.get("/api/sites?page=0&per_page=0")).await;
    assert_eq!(response.status(), StatusCode::OK);
    let clamped = read_json(response).await;
    assert_eq!(clamped["data"]["page"], json!(1));
    assert_eq!(clamped["data"]["per_page"], json!(1));
    assert_eq!(clamped["data"]["items"].as_array().unwrap().len(), 1);

    // 每页上限 100：传 1000 被夹到 100。
    let response = app.send(client.get("/api/sites?per_page=1000")).await;
    assert_eq!(read_json(response).await["data"]["per_page"], json!(100));

    // 关键词搜索（标题 / 描述 / 地址）。
    let response = app.send(client.get("/api/sites?keyword=rust")).await;
    let searched = read_json(response).await;
    assert_eq!(searched["data"]["total"], json!(1));
    assert_eq!(
        searched["data"]["items"][0]["title"],
        json!("Rust 官网"),
        "搜索应命中标题"
    );

    let response = app
        .send(client.get("/api/sites?keyword=%E7%B3%BB%E7%BB%9F%E7%BA%A7"))
        .await;
    assert_eq!(
        read_json(response).await["data"]["total"],
        json!(1),
        "搜索应命中描述"
    );

    // 按可见性过滤。
    let response = app.send(client.get("/api/sites?visible=false")).await;
    let hidden = read_json(response).await;
    assert_eq!(hidden["data"]["total"], json!(1));
    assert_eq!(hidden["data"]["items"][0]["title"], json!("内部工具"));

    // 分类 ID 必须为正整数。
    let response = app.send(client.get("/api/sites?category_id=0")).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    // 编辑：标题与可见性同时变更。
    let response = app
        .send(client.put(
            &format!("/api/sites/{rust_id}"),
            Some(&json!({
                "title": "Rust 语言",
                "url": "https://www.rust-lang.org",
                "slug": "rust-demo",
                "is_visible": false,
            })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        read_json(response).await["data"]["title"],
        json!("Rust 语言")
    );

    // 可见性切换。
    let response = app
        .send(client.post(
            &format!("/api/sites/{rust_id}/visibility"),
            Some(&json!({ "visible": true })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(read_json(response).await["data"]["is_visible"], json!(true));

    // 批量排序。
    let response = app
        .send(client.post("/api/sites/reorder", Some(&json!({ "ids": [rust_id] }))))
        .await;
    assert_eq!(read_json(response).await["data"]["updated"], json!(1));

    // 详情 + 删除。
    let response = app.send(client.get(&format!("/api/sites/{rust_id}"))).await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = app
        .send(client.delete(&format!("/api/sites/{rust_id}")))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = app.send(client.get(&format!("/api/sites/{rust_id}"))).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn portal_bootstrap_and_search_hide_invisible_sites() {
    let app = TestApp::new().await;
    let client = app.client().await;

    for (title, visible) in [("公开站点", true), ("隐藏站点", false)] {
        let response = app
            .send(client.post(
                "/api/sites",
                Some(&json!({
                    "title": title,
                    "url": "https://example.com/portal",
                    "is_visible": visible,
                })),
            ))
            .await;
        assert_eq!(response.status(), StatusCode::OK);
    }

    // 门户是匿名接口。
    let response = app.send(get("/api/portal/bootstrap")).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bootstrap = read_json(response).await;
    let data = &bootstrap["data"];

    let sites = data["sites"].as_array().expect("应返回站点数组");
    assert_eq!(sites.len(), 1, "门户不得下发隐藏站点");
    assert_eq!(sites[0]["title"], json!("公开站点"));
    let categories = data["categories"].as_array().expect("应返回分类数组");
    assert!(
        categories
            .iter()
            .all(|item| item["site_count"].as_i64().unwrap_or(0) > 0),
        "门户不下发空分类"
    );
    assert_eq!(data["stats"]["total_sites"], json!(1));
    assert!(data["settings"]["site_name"].is_string());
    assert!(data["generated_at"].as_i64().is_some());

    // 搜索：命中公开站点、不命中隐藏站点。
    let response = app
        .send(get("/api/portal/search?q=%E5%85%AC%E5%BC%80"))
        .await;
    let searched = read_json(response).await;
    assert_eq!(searched["data"]["total"], json!(1));
    assert_eq!(searched["data"]["items"][0]["title"], json!("公开站点"));

    let response = app
        .send(get("/api/portal/search?q=%E9%9A%90%E8%97%8F"))
        .await;
    assert_eq!(
        read_json(response).await["data"]["total"],
        json!(0),
        "隐藏站点不得被搜索到"
    );

    // 空关键词不报错。
    let response = app.send(get("/api/portal/search?q=")).await;
    assert_eq!(response.status(), StatusCode::OK);
    let empty = read_json(response).await;
    assert_eq!(empty["data"]["total"], json!(0));

    // 隐藏站点的点击：404（不可反推存在性）。
    let response = app.send(client.get("/api/sites?visible=false")).await;
    let hidden = read_json(response).await;
    let hidden_id = hidden["data"]["items"][0]["id"].as_i64().unwrap();
    let request = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/portal/click/{hidden_id}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.send(request).await.status(), StatusCode::NOT_FOUND);

    // 不存在的站点：404。
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/portal/click/999999")
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.send(request).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn portal_click_increments_atomically_under_concurrency() {
    let app = TestApp::new().await;
    let client = app.client().await;

    let response = app
        .send(client.post(
            "/api/sites",
            Some(&json!({ "title": "被点击的站点", "url": "https://example.com/c" })),
        ))
        .await;
    let site_id = read_json(response).await["data"]["id"]
        .as_i64()
        .expect("应返回站点 ID");

    // 20 个并发点击，不允许丢计数。
    const CLICKS: usize = 20;
    let router = app.router();
    let mut handles = Vec::with_capacity(CLICKS);
    for _ in 0..CLICKS {
        let router = router.clone();
        handles.push(tokio::spawn(async move {
            let request = Request::builder()
                .method(Method::POST)
                .uri(format!("/api/portal/click/{site_id}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::empty())
                .expect("构造请求失败");
            router
                .oneshot(request)
                .await
                .expect("请求执行失败")
                .status()
        }));
    }
    for handle in handles {
        assert_eq!(handle.await.expect("任务执行失败"), StatusCode::OK);
    }

    let response = app.send(client.get(&format!("/api/sites/{site_id}"))).await;
    let site = read_json(response).await;
    assert_eq!(
        site["data"]["click_count"],
        json!(CLICKS as i64),
        "并发点击必须全部累加"
    );

    let response = app.send(get("/api/portal/bootstrap")).await;
    let stats = read_json(response).await;
    assert_eq!(stats["data"]["stats"]["today_clicks"], json!(CLICKS as i64));
    assert_eq!(stats["data"]["stats"]["total_clicks"], json!(CLICKS as i64));
}

#[tokio::test]
async fn hosting_serves_files_with_etag_range_and_rewrite() {
    let app = TestApp::new().await;
    let client = app.client().await;

    let response = app
        .send(client.post(
            "/api/sites",
            Some(&json!({
                "title": "演示站点",
                "url": "https://example.com/demo",
                "slug": "demo",
            })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    seed_site_files(&app, "demo");

    // 根路径与索引回退。
    for uri in ["/s/demo", "/s/demo/"] {
        let response = app.send(get(uri)).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri} 应返回 200");
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/html; charset=utf-8"
        );
        let body = body_text(response).await;
        assert!(body.contains("/s/demo/style.css"), "应改写绝对资源路径");
        assert!(body.contains("/s/demo/assets/app.js"), "应改写脚本路径");
        assert!(body.contains("https://example.com"), "外链不得被改写");
    }

    // 子目录索引回退。
    let response = app.send(get("/s/demo/docs/")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_text(response).await, "<h1>Docs</h1>");

    // 静态资源 MIME。
    let response = app.send(get("/s/demo/style.css")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/css; charset=utf-8"
    );
    assert_eq!(response.headers()[header::ACCEPT_RANGES], "bytes");

    let response = app.send(get("/s/demo/assets/app.js")).await;
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/javascript; charset=utf-8"
    );

    // ETag / 304。
    let response = app.send(get("/s/demo/style.css")).await;
    let etag = response.headers()[header::ETAG]
        .to_str()
        .expect("应下发 ETag")
        .to_owned();
    let response = app
        .send(get_with(
            "/s/demo/style.css",
            &[("if-none-match", etag.as_str())],
        ))
        .await;
    assert_eq!(response.status(), StatusCode::NOT_MODIFIED);

    // If-Modified-Since 回传同一秒的 Last-Modified 必须命中 304：mtime 带亚秒，
    // 不先对齐到秒就会永远判为已更新。
    let response = app.send(get("/s/demo/style.css")).await;
    let last_modified = response.headers()[header::LAST_MODIFIED]
        .to_str()
        .expect("应下发 Last-Modified")
        .to_owned();
    let response = app
        .send(get_with(
            "/s/demo/style.css",
            &[("if-modified-since", last_modified.as_str())],
        ))
        .await;
    assert_eq!(
        response.status(),
        StatusCode::NOT_MODIFIED,
        "同一秒 Last-Modified 应命中协商缓存"
    );

    // Range / 206。
    let response = app
        .send(get_with("/s/demo/style.css", &[("range", "bytes=0-3")]))
        .await;
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes 0-3/15");
    assert_eq!(response.headers()[header::CONTENT_LENGTH], "4");
    assert_eq!(body_text(response).await, "body");

    // 开区间 Range。
    let response = app
        .send(get_with("/s/demo/style.css", &[("range", "bytes=5-")]))
        .await;
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(body_text(response).await, "color:red}");

    // 越界 Range 降级为全量。
    let response = app
        .send(get_with("/s/demo/style.css", &[("range", "bytes=100-200")]))
        .await;
    assert_eq!(response.status(), StatusCode::OK);

    // 路径穿越（百分号编码绕不过检查）。
    for uri in [
        "/s/demo/%2e%2e%2fsecret.txt",
        "/s/demo/..%2f..%2fsecret.txt",
        "/s/demo/..%5csecret.txt",
    ] {
        let response = app.send(get(uri)).await;
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "{uri} 应被路径穿越防护拦截"
        );
    }

    // 不存在的文件 / 未托管的 slug：404。
    assert_eq!(
        app.send(get("/s/demo/missing.html")).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.send(get("/s/not-exist/")).await.status(),
        StatusCode::NOT_FOUND
    );

    // 隐藏站点不托管。
    let response = app
        .send(client.post(
            "/api/sites",
            Some(&json!({
                "title": "隐藏托管站",
                "url": "https://example.com/hidden",
                "slug": "hidden",
                "is_visible": false,
            })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    seed_site_files(&app, "hidden");
    assert_eq!(
        app.send(get("/s/hidden/")).await.status(),
        StatusCode::NOT_FOUND,
        "隐藏站点不得对外托管"
    );
}

#[tokio::test]
async fn settings_update_requires_auth_and_lands_in_audit_log() {
    let app = TestApp::new().await;
    let client = app.client().await;

    // 匿名读设置：401。
    let response = app.send(get("/api/settings")).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let response = app.send(client.get("/api/settings")).await;
    assert_eq!(response.status(), StatusCode::OK);
    let current = read_json(response).await;
    assert!(current["data"]["groups"].as_array().unwrap().len() >= 3);
    assert!(current["data"]["settings"]["general"].is_object());

    // 缺 CSRF：403。
    let response = app
        .send(client.without_csrf(
            Method::PUT,
            "/api/settings",
            Some(&json!({ "settings": { "general.site_name": "X" } })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // 正常写入（扁平结构同样支持）。
    let response = app
        .send(client.put(
            "/api/settings",
            Some(&json!({
                "settings": {
                    "general.site_name": "我的导航站",
                    "general.footer": "© 2026",
                    "portal.show_stats": "false",
                }
            })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let updated = read_json(response).await;
    assert_eq!(updated["data"]["updated"], json!(3));
    assert_eq!(
        updated["data"]["settings"]["general"]["site_name"],
        json!("我的导航站")
    );

    // 写入立即对门户生效（且只暴露展示字段）。
    let response = app.send(get("/api/portal/bootstrap")).await;
    let bootstrap = read_json(response).await;
    assert_eq!(
        bootstrap["data"]["settings"]["site_name"],
        json!("我的导航站")
    );
    assert_eq!(bootstrap["data"]["settings"]["show_stats"], json!(false));

    // 审计日志：设置变更与站点创建都应留痕。
    let response = app
        .send(client.post(
            "/api/sites",
            Some(&json!({ "title": "审计用站点", "url": "https://example.com/a" })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = app.send(client.get("/api/audit?per_page=50")).await;
    assert_eq!(response.status(), StatusCode::OK);
    let logs = read_json(response).await;
    let actions: Vec<String> = logs["data"]["items"]
        .as_array()
        .expect("应返回审计条目")
        .iter()
        .map(|item| item["action"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert!(
        actions.iter().any(|action| action == "settings.update"),
        "审计应记录 settings.update，实际：{actions:?}"
    );
    assert!(
        actions.iter().any(|action| action == "site.create"),
        "审计应记录 site.create，实际：{actions:?}"
    );

    // 匿名读审计：401。
    assert_eq!(
        app.send(get("/api/audit")).await.status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn portal_settings_only_expose_public_keys() {
    let app = TestApp::new().await;
    let client = app.client().await;

    let response = app
        .send(client.put(
            "/api/settings",
            Some(&json!({ "settings": { "hosting.index_file": "main.html" } })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = app.send(get("/api/portal/bootstrap")).await;
    let bootstrap = read_json(response).await;
    let settings = bootstrap["data"]["settings"]
        .as_object()
        .expect("应返回设置对象");
    assert!(
        !settings.contains_key("hosting"),
        "门户不得暴露托管内部配置，实际：{settings:?}"
    );
    assert!(settings.contains_key("site_name"));

    // index_file 生效：站点根改为读 main.html。
    let response = app
        .send(client.post(
            "/api/sites",
            Some(&json!({
                "title": "自定义首页",
                "url": "https://example.com/custom",
                "slug": "custom",
            })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let root = app.config.paths.sites_dir.join("custom");
    std::fs::create_dir_all(&root).expect("创建站点目录失败");
    std::fs::write(root.join("main.html"), "<h1>Main</h1>").expect("写入 main.html 失败");

    let response = app.send(get("/s/custom/")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_text(response).await, "<h1>Main</h1>");
}

/// 静态站响应头探针：MIME / CORS / 缓存分级 / Range / 协商缓存 / 敏感路径拦截 / 压缩。
#[tokio::test]
async fn hosting_response_headers_probe() {
    let app = TestApp::new().await;
    let client = app.client().await;
    let response = app
        .send(client.post(
            "/api/sites",
            Some(&json!({
                "title": "probe",
                "url": "https://example.com/probe.zip",
                "slug": "probe",
            })),
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let slug = "probe".to_string();
    let root = app.config.paths.sites_dir.join(&slug);
    std::fs::create_dir_all(&root).expect("site root");
    let json_body = "{\"planets\":[1,2,3,4,5,6,7,8]}";
    std::fs::write(root.join("data.json"), json_body).expect("json");
    std::fs::write(
        root.join("big.html"),
        format!("<html><body>{}</body></html>", "star ".repeat(60)),
    )
    .expect("html");
    std::fs::write(root.join("model.glb"), vec![0u8; 4096]).expect("glb");
    std::fs::create_dir_all(root.join(".git")).expect("git dir");
    std::fs::write(root.join(".git").join("config"), "[core]\n").expect("git config");

    // 1) JSON：application/json + 协商缓存策略。
    let response = app
        .send(get_with(&format!("/s/{slug}/data.json"), &[]))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/json; charset=utf-8"
    );
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-cache");
    assert_eq!(response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
    assert!(response.headers().contains_key(header::ETAG));
    assert!(response.headers().contains_key(header::LAST_MODIFIED));
    let etag = response.headers()[header::ETAG]
        .to_str()
        .unwrap()
        .to_string();

    // 2) glb：模型 MIME + 长缓存。
    let response = app
        .send(get_with(&format!("/s/{slug}/model.glb"), &[]))
        .await;
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "model/gltf-binary"
    );
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "public, max-age=604800"
    );

    // 3) Range：206 + Content-Range，且分段响应不被压缩层打乱。
    let response = app
        .send(get_with(
            &format!("/s/{slug}/data.json"),
            &[("range", "bytes=0-3")],
        ))
        .await;
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        response.headers()[header::CONTENT_RANGE],
        format!("bytes 0-3/{}", json_body.len())
    );
    assert!(!response.headers().contains_key(header::CONTENT_ENCODING));

    // 4) 协商缓存：ETag 命中返回 304。
    let response = app
        .send(get_with(
            &format!("/s/{slug}/data.json"),
            &[("if-none-match", &etag)],
        ))
        .await;
    assert_eq!(response.status(), StatusCode::NOT_MODIFIED);

    // 5) 文本资源按接受编码压缩。
    let response = app
        .send(get_with(
            &format!("/s/{slug}/big.html"),
            &[("accept-encoding", "gzip")],
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_ENCODING], "gzip");

    // 6) 版本库文件不外发。
    let response = app
        .send(get_with(&format!("/s/{slug}/.git/config"), &[]))
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    // 7) If-Range：校验器一致才给 206，不一致就退回完整 200。
    let response = app
        .send(get_with(
            &format!("/s/{slug}/data.json"),
            &[("range", "bytes=0-3"), ("if-range", &etag)],
        ))
        .await;
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    let last_modified = response.headers()[header::LAST_MODIFIED]
        .to_str()
        .unwrap()
        .to_string();

    for stale in ["\"stale-etag\"", "Mon, 01 Jan 1990 00:00:00 GMT"] {
        let response = app
            .send(get_with(
                &format!("/s/{slug}/data.json"),
                &[("range", "bytes=0-3"), ("if-range", stale)],
            ))
            .await;
        assert_eq!(response.status(), StatusCode::OK, "stale if-range: {stale}");
        assert!(!response.headers().contains_key(header::CONTENT_RANGE));
    }

    // 弱校验器不能用于 If-Range 的强比较。
    let weak = format!("W/{etag}");
    let response = app
        .send(get_with(
            &format!("/s/{slug}/data.json"),
            &[("range", "bytes=0-3"), ("if-range", weak.as_str())],
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);

    // 日期形式：与资源修改时间一致则继续分段。
    let response = app
        .send(get_with(
            &format!("/s/{slug}/data.json"),
            &[("range", "bytes=0-3"), ("if-range", last_modified.as_str())],
        ))
        .await;
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);

    // 8) 预检放行。
    let request = Request::builder()
        .method(Method::OPTIONS)
        .uri(format!("/s/{slug}/data.json"))
        .body(Body::empty())
        .expect("request");
    let response = app.send(request).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        response.headers()[header::ACCESS_CONTROL_ALLOW_METHODS],
        "GET, HEAD, OPTIONS"
    );
}
