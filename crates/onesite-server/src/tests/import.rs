//! 上传 zip 建站闭环：multipart 上传 → 安全解压 → 引用路径改写 → 站点记录 → 直接访问。

use std::io::Write;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};

use super::{read_json, TestApp};

/// 表单字段 `file` 的 multipart 包装（其余字段为普通文本）。
fn multipart_body(
    file_name: &str,
    zip_bytes: &[u8],
    extra_fields: &[(&str, &str)],
) -> (String, Vec<u8>) {
    let boundary = "----onesite-test-boundary".to_string();
    let mut body = Vec::new();
    for (name, value) in extra_fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(value.as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\n\
             Content-Type: application/zip\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(zip_bytes);
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (boundary, body)
}

/// 用内存中的文件清单打包一个 zip。
fn build_zip(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, content) in entries {
            writer
                .start_file(*name, options)
                .expect("写入 zip 条目失败");
            writer
                .write_all(content.as_bytes())
                .expect("写入 zip 内容失败");
        }
        writer.finish().expect("完成 zip 失败");
    }
    buffer.into_inner()
}

/// 解析 multipart 上传响应，返回创建的站点 JSON。
async fn import_zip(
    app: &TestApp,
    client: &super::Client,
    zip_bytes: &[u8],
    extra_fields: &[(&str, &str)],
) -> (StatusCode, Value) {
    let (boundary, body) = multipart_body("site.zip", zip_bytes, extra_fields);
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/sites/import")
        .header(header::COOKIE, &client.cookie)
        .header(crate::auth::csrf::HEADER_NAME, &client.csrf)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .expect("构造上传请求失败");
    let response = app.send(request).await;
    let status = response.status();
    let body = read_json(response).await;
    if status != StatusCode::OK {
        return (status, body);
    }
    // 解压建站已转到后台作业，这里轮询到终态再还原成导入结果。
    let job_id = body["data"]["job_id"]
        .as_str()
        .expect("上传受理后应返回 job_id")
        .to_owned();
    for _ in 0..400 {
        let (status, payload) =
            get_json(app, client, &format!("/api/sites/import/jobs/{job_id}")).await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        let data = &payload["data"];
        match data["status"].as_str().unwrap_or_default() {
            "done" => return (StatusCode::OK, json!({ "data": data["result"].clone() })),
            "failed" => {
                return (
                    StatusCode::BAD_REQUEST,
                    json!({ "error": data["error"].clone() }),
                )
            }
            _ => tokio::time::sleep(std::time::Duration::from_millis(20)).await,
        }
    }
    panic!("导入作业超时未结束");
}

async fn get_json(app: &TestApp, client: &super::Client, uri: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(header::COOKIE, &client.cookie)
        .body(Body::empty())
        .expect("构造请求失败");
    let response = app.send(request).await;
    let status = response.status();
    (status, read_json(response).await)
}

async fn get_text(app: &TestApp, client: &super::Client, uri: &str) -> (StatusCode, String) {
    let request = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(header::COOKIE, &client.cookie)
        .body(Body::empty())
        .expect("构造请求失败");
    let response = app.send(request).await;
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("读取响应体失败")
        .to_bytes();
    (status, String::from_utf8_lossy(&bytes).to_string())
}

/// 轮询导入作业到终态，并按上传接口的响应形状还原结果。
async fn wait_job(app: &TestApp, client: &super::Client, job_id: &str) -> (StatusCode, Value) {
    for _ in 0..400 {
        let (status, payload) =
            get_json(app, client, &format!("/api/sites/import/jobs/{job_id}")).await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        let data = &payload["data"];
        match data["status"].as_str().unwrap_or_default() {
            "done" => return (StatusCode::OK, json!({ "data": data["result"].clone() })),
            "failed" => {
                return (
                    StatusCode::BAD_REQUEST,
                    json!({ "error": data["error"].clone() }),
                )
            }
            _ => tokio::time::sleep(std::time::Duration::from_millis(20)).await,
        }
    }
    panic!("导入作业超时未结束");
}

#[tokio::test]
async fn upload_zip_creates_site_and_is_reachable() {
    let app = TestApp::new().await;
    let client = app.client().await;

    let zip_bytes = build_zip(&[
        (
            "index.html",
            r##"<html><head><link rel="stylesheet" href="/assets/app.css"></head>
<body><img src="assets/img/logo.png"><a href="/about/">about</a>
<script src="/assets/app.js"></script></body></html>"##,
        ),
        (
            "assets/app.css",
            "body{background:url(../assets/img/logo.png)}",
        ),
        ("assets/app.js", "fetch('/api/healthz')"),
        ("assets/img/logo.png", "png-bytes"),
        ("about/index.html", r#"<a href="../index.html">home</a>"#),
    ]);

    let (status, body) = import_zip(&app, &client, &zip_bytes, &[("title", "演示站点")]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let site = &body["data"]["site"];
    let slug = site["slug"].as_str().expect("应返回 slug").to_owned();
    assert_eq!(site["title"], "演示站点");
    // 返回的站点地址为绝对 URL，其路径必须指向托管前缀。
    let url = site["url"].as_str().expect("应返回 url");
    assert!(url.ends_with(&format!("/s/{slug}/")), "{url}");
    let import = &body["data"]["import"];
    assert_eq!(import["files"], 5, "{body}");
    assert_eq!(import["skipped_count"], 0, "{body}");
    assert_eq!(import["rewritten"], 3, "三个文本文件被改写：{body}");

    // 解压结果落盘，且 HTML/CSS 中的根绝对路径已改写为站点前缀。
    let root = app.config.paths.sites_dir.join(&slug);
    let index = std::fs::read_to_string(root.join("index.html")).expect("应生成 index.html");
    assert!(
        index.contains(&format!(r#"href="/s/{slug}/assets/app.css""#)),
        "{index}"
    );
    assert!(
        index.contains(&format!(r#"src="/s/{slug}/assets/img/logo.png""#)),
        "{index}"
    );
    assert!(
        index.contains(&format!(r#"href="/s/{slug}/about/""#)),
        "{index}"
    );
    assert!(
        index.contains(&format!(r#"src="/s/{slug}/assets/app.js""#)),
        "{index}"
    );

    let css = std::fs::read_to_string(root.join("assets/app.css")).expect("应生成 css");
    assert!(
        css.contains(&format!("url(/s/{slug}/assets/img/logo.png)")),
        "{css}"
    );
    let sub = std::fs::read_to_string(root.join("about/index.html")).expect("应生成子页");
    assert!(
        sub.contains(&format!(r#"href="/s/{slug}/index.html""#)),
        "{sub}"
    );

    // 站点记录已可见，且能直接通过托管路由访问。
    let (status, list) = get_text(&app, &client, "/api/sites").await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert!(list.contains(&slug), "{list}");

    let (status, page) = get_text(&app, &client, &format!("/s/{slug}/")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("stylesheet"), "{page}");

    let (status, asset) = get_text(&app, &client, &format!("/s/{slug}/assets/app.css")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(asset.contains("background"), "{asset}");
}

#[tokio::test]
async fn upload_zip_strips_wrapper_directory() {
    let app = TestApp::new().await;
    let client = app.client().await;

    let zip_bytes = build_zip(&[
        ("dist/index.html", "<html>ok</html>"),
        ("dist/assets/main.js", "console.log(1)"),
    ]);
    let (status, body) = import_zip(&app, &client, &zip_bytes, &[("slug", "wrapped")]).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let root = app.config.paths.sites_dir.join("wrapped");
    assert!(
        root.join("index.html").is_file(),
        "根目录应扁平化到 index.html"
    );
    assert!(root.join("assets/main.js").is_file());
}

#[tokio::test]
async fn upload_zip_skips_unsafe_archive_entries() {
    let app = TestApp::new().await;
    let client = app.client().await;

    // 越权路径条目只跳过，不让整包导入失败。
    let zip_bytes = build_zip(&[("../escape.html", "x"), ("index.html", "ok")]);
    let (status, body) = import_zip(&app, &client, &zip_bytes, &[]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body["data"]["import"]["skipped"]
            .to_string()
            .contains("escape.html"),
        "{body}"
    );
    assert!(
        !app.config.paths.sites_dir.join("escape.html").exists(),
        "越界文件绝不能落盘"
    );

    // 没有可托管 HTML 的包同样被拒。
    let zip_bytes = build_zip(&[("readme.txt", "no html here")]);
    let (status, body) = import_zip(&app, &client, &zip_bytes, &[]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    // 非 zip 扩展名直接拒绝。
    let (status, body) = import_zip(&app, &client, b"not a zip at all", &[]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn upload_zip_requires_csrf_token() {
    let app = TestApp::new().await;
    let client = app.client().await;
    let zip_bytes = build_zip(&[("index.html", "<html/>")]);
    let (boundary, body) = multipart_body("site.zip", &zip_bytes, &[]);
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/sites/import")
        .header(header::COOKIE, &client.cookie)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .expect("构造请求失败");
    let response = app.send(request).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

/// 上传未构建的前端源码包时，服务端只注入浏览器端运行时，不编译源码。
#[tokio::test]
async fn source_project_is_hosted_with_client_build_runtime() {
    let app = TestApp::new().await;
    let client = app.client().await;

    let zip_bytes = build_zip(&[
        (
            "index.html",
            r#"<html><head><script type="module" src="/src/main.ts"></script></head><body><div id="app"></div></body></html>"#,
        ),
        (
            "src/main.ts",
            "import './style.css';\ndocument.title = 'ok';",
        ),
        ("src/style.css", "body{color:#39d353}"),
        (
            "package.json",
            r#"{"name":"demo","dependencies":{"dayjs":"^1.11.10"}}"#,
        ),
    ]);

    let (status, body) = import_zip(&app, &client, &zip_bytes, &[("title", "源码站")]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let slug = body["data"]["site"]["slug"]
        .as_str()
        .expect("应返回 slug")
        .to_owned();

    // 首页被改写成浏览器端构建入口：注入运行时配置、引导脚本与首屏占位。
    let (status, page) = get_text(&app, &client, &format!("/s/{slug}/")).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert!(page.contains("id=\"onesite-source\""), "{page}");
    assert!(page.contains("/runtime/source-runtime.js"), "{page}");
    assert!(page.contains("onesite-source-boot"), "{page}");
    assert!(
        !page.contains(&format!("type=\"module\" src=\"/s/{slug}/src/main.ts\"")),
        "源码入口应被移除：{page}"
    );

    // 源码文件按原样托管，服务端不做任何编译。
    let (status, source) = get_text(&app, &client, &format!("/s/{slug}/src/main.ts")).await;
    assert_eq!(status, StatusCode::OK, "{source}");
    assert!(source.contains("document.title = 'ok'"), "{source}");

    // 运行时静态资源匿名可读，且只放行白名单文件。
    let (status, runtime) = get_text(&app, &client, "/runtime/source-runtime.js").await;
    assert_eq!(status, StatusCode::OK);
    assert!(runtime.contains("onesite-source"), "{runtime}");
    let (status, denied) = get_text(&app, &client, "/runtime/not-allowed.js").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{denied}");
}

/// POST 一个 JSON 请求体（带 CSRF 头）。
async fn post_json(
    app: &TestApp,
    client: &super::Client,
    uri: &str,
    payload: Value,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::COOKIE, &client.cookie)
        .header(crate::auth::csrf::HEADER_NAME, &client.csrf)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(payload.to_string()))
        .expect("构造请求失败");
    let response = app.send(request).await;
    let status = response.status();
    (status, read_json(response).await)
}

#[tokio::test]
async fn upload_zip_overwrites_existing_site() {
    let app = TestApp::new().await;
    let client = app.client().await;

    let first = build_zip(&[("index.html", "<html>v1</html>"), ("a.css", "body{}")]);
    let (status, body) = import_zip(
        &app,
        &client,
        &first,
        &[("slug", "alpha"), ("title", "第一版")],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let id = body["data"]["site"]["id"].as_i64().expect("缺少站点 ID");

    // 覆盖导入：替换文件，slug / 标题沿用目标站点，旧文件被清理。
    let second = build_zip(&[("index.html", "<html>v2</html>")]);
    let (status, body) = import_zip(
        &app,
        &client,
        &second,
        &[("target_site_id", &id.to_string())],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let data = &body["data"];
    assert_eq!(data["replaced"], true, "{body}");
    assert_eq!(data["site"]["id"], id);
    assert_eq!(data["site"]["slug"], "alpha");
    assert_eq!(data["site"]["title"], "第一版");
    assert_eq!(data["site"]["url"], "/s/alpha/");

    let root = app.config.paths.sites_dir.join("alpha");
    let index = std::fs::read_to_string(root.join("index.html")).expect("读取首页失败");
    assert!(index.contains("v2"), "{index}");
    assert!(!root.join("a.css").exists(), "旧文件应随覆盖清理");

    let (status, page) = get_text(&app, &client, "/s/alpha/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("v2"), "{page}");
}

#[tokio::test]
async fn import_server_directory_recognizes_metadata() {
    let app = TestApp::new().await;
    let client = app.client().await;

    // 模拟服务器上的站点目录：标题、描述与图标都应被自动识别。
    let dir = std::env::temp_dir().join(format!("onesite-path-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("创建目录失败");
    std::fs::write(
        dir.join("index.html"),
        r#"<html><head><title>导航站</title>
<meta name="description" content="常用入口集合">
<link rel="icon" href="favicon.png"></head><body>hi</body></html>"#,
    )
    .expect("写入首页失败");
    std::fs::write(
        dir.join("favicon.png"),
        [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0],
    )
    .expect("写入图标失败");

    let payload = json!({
        "path": dir.to_string_lossy(),
        "slug": "meta-site",
    });
    let (status, body) = post_json(&app, &client, "/api/sites/import-path", payload).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let job_id = body["data"]["job_id"]
        .as_str()
        .expect("缺少 job_id")
        .to_owned();
    let (status, body) = wait_job(&app, &client, &job_id).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let site = &body["data"]["site"];
    assert_eq!(site["slug"], "meta-site");
    assert_eq!(site["title"], "导航站");
    assert_eq!(site["description"], "常用入口集合");
    assert_eq!(site["url"], "/s/meta-site/");
    let icon = site["icon_url"].as_str().unwrap_or_default();
    assert!(icon.starts_with("/icons/"), "{body}");

    let (status, page) = get_text(&app, &client, "/s/meta-site/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("导航站"), "{page}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn delete_site_purges_site_dir_and_archive() {
    let app = TestApp::new().await;
    let client = app.client().await;

    let zip_bytes = build_zip(&[("index.html", "<html>待删</html>")]);
    let (status, body) = import_zip(
        &app,
        &client,
        &zip_bytes,
        &[("slug", "dropme"), ("title", "待删站点")],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let id = body["data"]["site"]["id"].as_i64().expect("缺少站点 ID");

    // 导入后应同时存在解压目录与归档 zip（hosting.keep_zip 默认开启）。
    let site_dir = app.config.paths.sites_dir.join("dropme");
    let zip_file = app.config.paths.zips_dir.join("dropme.zip");
    assert!(site_dir.is_dir(), "导入后应生成站点目录");
    assert!(zip_file.is_file(), "导入后应归档原始 zip");

    let response = app
        .send(client.request(Method::DELETE, &format!("/api/sites/{id}"), None))
        .await;
    let status = response.status();
    let body = read_json(response).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["deleted"], id);
    assert_eq!(body["data"]["files"]["site_dir_removed"], true, "{body}");
    assert_eq!(body["data"]["files"]["zip_removed"], true, "{body}");
    assert_eq!(
        body["data"]["files"]["errors"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(1),
        0,
        "{body}"
    );

    // 磁盘资源与站点记录一起消失，托管地址不再可访问。
    assert!(!site_dir.exists(), "站点目录应被同步删除");
    assert!(!zip_file.exists(), "归档 zip 应被同步删除");
    let (status, _) = get_text(&app, &client, "/s/dropme/").await;
    assert!(!status.is_success(), "站点删除后托管地址不应再可访问：{status}");

    // 重复删除应报 404 而不是清理到别的东西上。
    let response = app
        .send(client.request(Method::DELETE, &format!("/api/sites/{id}"), None))
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}
