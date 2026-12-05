//! 站点管理接口（分页、搜索、CRUD、批量排序、可见性切换）。
//!
//! 写操作一律要求登录 + CSRF，并把变更摘要写入 `audit_logs`。

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use onesite_core::model::Site;
use onesite_core::validate::{self, Pagination};

use crate::api::{ensure_admin, record_audit, require_csrf};
use crate::auth::json_ok;
use crate::auth::session::Session;
use crate::error::ApiError;
use crate::state::AppState;
use crate::store::sites::{self, SiteFilter, SiteInput};

/// 站点列表查询参数。
#[derive(Debug, Default, Deserialize)]
pub struct ListQuery {
    pub page: Option<u32>,
    pub per_page: Option<u32>,
    /// 关键词（匹配标题 / 描述 / 地址）。
    #[serde(alias = "q")]
    pub keyword: Option<String>,
    pub category_id: Option<i64>,
    /// `true` 仅可见，`false` 仅隐藏，缺省全部。
    pub visible: Option<bool>,
}

/// 新增 / 编辑站点请求体。
#[derive(Debug, Deserialize)]
pub struct SiteRequest {
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub category_id: Option<i64>,
    /// 空串或不传表示不托管。
    #[serde(default)]
    pub slug: Option<String>,
    #[serde(default)]
    pub sort_order: Option<i64>,
    #[serde(default)]
    pub is_pinned: bool,
    /// 缺省为 `true`（新建站点默认公开可见）。
    #[serde(default = "default_visible")]
    pub is_visible: bool,
}

fn default_visible() -> bool {
    true
}

/// 可见性切换请求体。
#[derive(Debug, Deserialize)]
pub struct VisibilityRequest {
    pub visible: bool,
}

/// 详情查询参数：`refresh=1` 时忽略技术指纹缓存强制重扫。
#[derive(Debug, Default, Deserialize)]
pub struct DetailQuery {
    #[serde(default)]
    pub refresh: Option<u8>,
}

/// 批量排序请求体。
#[derive(Debug, Deserialize)]
pub struct ReorderRequest {
    pub ids: Vec<i64>,
}

impl SiteRequest {
    fn into_input(self) -> SiteInput {
        SiteInput {
            title: self.title,
            url: self.url,
            description: self.description.unwrap_or_default(),
            icon_url: self.icon_url.unwrap_or_default(),
            category_id: self.category_id,
            slug: self.slug,
            sort_order: self.sort_order,
            is_pinned: self.is_pinned,
            is_visible: self.is_visible,
        }
    }
}

fn parse_json<T>(payload: Result<Json<T>, JsonRejection>, what: &str) -> Result<T, ApiError> {
    payload.map(|Json(value)| value).map_err(|rej| {
        ApiError::bad_request(
            "invalid_body",
            format!("{what}请求体无效：{}", rej.body_text()),
        )
    })
}

/// `GET /api/sites`
///
/// 后台列表会返回隐藏站点，因此要求管理员登录；门户侧一律走 `/api/portal/*`。
pub async fn list(
    State(state): State<AppState>,
    session: Session,
    Query(query): Query<ListQuery>,
) -> Result<Json<Value>, ApiError> {
    ensure_admin(&session)?;
    let pagination = Pagination::new(query.page, query.per_page);
    let filter = SiteFilter {
        keyword: query.keyword,
        category_id: query.category_id,
        visible: query.visible,
    }
    .normalize()?;

    let page = sites::list(&state.db, filter, pagination).await?;
    // 列表页要展示「性质 / 运行 / 支持情况」，这里对当前页站点做一次有界目录探测。
    let dirs = crate::paths::resolve(&state).await;
    let index_file = index_file(&state).await;
    let mut value = serde_json::to_value(&page)
        .map_err(|err| ApiError::internal(format!("序列化站点列表失败：{err}")))?;
    if let Some(items) = value.get_mut("items").and_then(|item| item.as_array_mut()) {
        for item in items.iter_mut() {
            let slug = item
                .get("slug")
                .and_then(|slug| slug.as_str())
                .unwrap_or_default()
                .to_owned();
            let info = crate::siteinfo::probe(&dirs.sites_dir, &slug, &index_file);
            if let Some(obj) = item.as_object_mut() {
                obj.insert("site_info".to_owned(), info.to_json());
            }
        }
    }
    Ok(json_ok(value))
}

/// 读取「默认文档」设置，探测入口文件时与托管逻辑保持一致。
async fn index_file(state: &AppState) -> String {
    let flat = crate::store::settings::load(&state.db)
        .await
        .unwrap_or_default();
    flat.get(crate::paths::INDEX_FILE_KEY)
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "index.html".to_owned())
}

/// `GET /api/sites/{id}`
pub async fn detail(
    State(state): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
    Query(query): Query<DetailQuery>,
) -> Result<Json<Value>, ApiError> {
    ensure_admin(&session)?;
    let site = sites::find(&state.db, id).await?.ok_or_else(|| {
        ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "not_found",
            format!("站点 {id} 不存在"),
        )
    })?;
    // 详情页要展示「用的什么语言 / 有没数据库」这类信息，这里顺带探测并缓存。
    let slug = site.slug.as_deref().unwrap_or_default();
    let tags = if query.refresh.unwrap_or(0) == 1 {
        crate::tech::rescan(&state, site.id, slug).await
    } else {
        crate::tech::ensure(&state, site.id, slug).await
    };
    let value = serde_json::to_value(&site)
        .map_err(|err| ApiError::internal(format!("序列化站点失败：{err}")))?;
    Ok(json_ok(crate::tech::attach(value, &tags)))
}

/// `POST /api/sites`
pub async fn create(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    payload: Result<Json<SiteRequest>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    let request = parse_json(payload, "新增站点")?;
    let site = sites::create(&state.db, request.into_input()).await?;
    record_audit(
        &state,
        Some(session.0.user.id),
        "site.create",
        format!("site:{}", site.id),
        format!(
            "title={};url={};slug={}",
            site.title,
            site.url,
            site.slug.as_deref().unwrap_or("-")
        ),
        &headers,
    )
    .await;
    Ok(json_ok(site))
}

/// `PUT /api/sites/{id}`
pub async fn update(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Path(id): Path<i64>,
    payload: Result<Json<SiteRequest>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    let request = parse_json(payload, "编辑站点")?;
    let site = sites::update(&state.db, id, request.into_input()).await?;
    record_audit(
        &state,
        Some(session.0.user.id),
        "site.update",
        format!("site:{id}"),
        format!(
            "title={};visible={};slug={}",
            site.title,
            site.is_visible,
            site.slug.as_deref().unwrap_or("-")
        ),
        &headers,
    )
    .await;
    Ok(json_ok(site))
}

/// `POST /api/sites/{id}/visibility`
pub async fn set_visibility(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Path(id): Path<i64>,
    payload: Result<Json<VisibilityRequest>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    let request = parse_json(payload, "可见性切换")?;
    let site = sites::set_visibility(&state.db, id, request.visible).await?;
    record_audit(
        &state,
        Some(session.0.user.id),
        "site.visibility",
        format!("site:{id}"),
        format!("visible={}", site.is_visible),
        &headers,
    )
    .await;
    Ok(json_ok(site))
}

/// 重新识别请求体：默认直接写回，`overwrite_category` 允许覆盖已有分类。
#[derive(Debug, Default, Deserialize)]
pub struct RecognizeRequest {
    /// 缺省为 `true`：识别结果直接写入站点。
    #[serde(default)]
    pub apply: Option<bool>,
    /// 缺省为 `false`：站点已有分类时保留人工选择。
    #[serde(default)]
    pub overwrite_category: Option<bool>,
}

/// `POST /api/sites/{id}/recognize`
///
/// 对站点托管目录重跑一次元数据识别（标题 / 简介 / 分类），用于：
/// - 识别规则升级后，把既有站点的旧标题刷新成新规则的结果；
/// - 手工改过标题又想要回自动识别值。
///
/// 图标不在本接口处理，避免覆盖用户自定义图标（候选仍走 `/icon-candidates`）。
pub async fn recognize_info(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Path(id): Path<i64>,
    payload: Result<Json<RecognizeRequest>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    let request = payload.map(|Json(value)| value).unwrap_or_default();
    let site = sites::find(&state.db, id).await?.ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "site_not_found",
            format!("站点 {id} 不存在，可能已被删除"),
        )
    })?;
    let Some(slug) = site.slug.clone().filter(|value| !value.is_empty()) else {
        return Err(ApiError::bad_request(
            "site_not_hosted",
            "该站点没有托管目录，无法识别".to_owned(),
        ));
    };

    let dirs = crate::paths::resolve(&state).await;
    let site_dir = dirs.sites_dir.join(&slug);
    if !site_dir.is_dir() {
        return Err(ApiError::bad_request(
            "site_dir_missing",
            format!("站点目录不存在：{}", site_dir.display()),
        ));
    }

    // 目录探测要读文件，放阻塞线程里跑，避免卡住异步运行时。
    let probe_dir = site_dir.clone();
    let probe_slug = slug.clone();
    let identity =
        tokio::task::spawn_blocking(move || crate::naming::from_dir(&probe_dir, &probe_slug))
            .await
            .map_err(|err| ApiError::internal(format!("识别任务失败：{err}")))?;

    let description = identity.description.clone().unwrap_or_default();
    let categories = crate::store::categories::list(&state.db).await?;
    let matched = crate::categorize::classify(&identity.title, &description, &slug, &categories);

    let mut applied: Vec<&'static str> = Vec::new();
    let mut updated = site.clone();
    if request.apply.unwrap_or(true) {
        let category_id = if request.overwrite_category.unwrap_or(false) {
            matched.as_ref().map(|hit| hit.id).or(site.category_id)
        } else {
            site.category_id.or_else(|| matched.as_ref().map(|hit| hit.id))
        };
        let input = SiteInput {
            title: identity.title.clone(),
            url: site.url.clone(),
            description: description.clone(),
            icon_url: site.icon_url.clone(),
            category_id,
            slug: Some(slug.clone()),
            sort_order: Some(site.sort_order),
            is_pinned: site.is_pinned,
            is_visible: site.is_visible,
        };
        if !identity.title.is_empty() && identity.title != site.title {
            applied.push("title");
        }
        if !description.is_empty() && description != site.description {
            applied.push("description");
        }
        if category_id != site.category_id {
            applied.push("category");
        }
        updated = sites::update(&state.db, id, input).await?;
    }

    record_audit(
        &state,
        Some(session.0.user.id),
        "site.recognize",
        format!("site:{id}"),
        format!(
            "title={};applied={:?};category={}",
            identity.title,
            applied,
            matched
                .as_ref()
                .map(|hit| hit.name.clone())
                .unwrap_or_else(|| "-".to_owned())
        ),
        &headers,
    )
    .await;

    Ok(json_ok(json!({
        "suggestion": {
            "title": identity.title,
            "description": description,
            "name_source": identity.source.as_str(),
            "entry_dir": identity.entry_dir,
            "category_id": matched.as_ref().map(|hit| hit.id),
            "category_name": matched.as_ref().map(|hit| hit.name.clone()),
            "category_score": matched.as_ref().map(|hit| hit.score),
        },
        "applied": applied,
        "site": updated,
    })))
}

/// 网址预检请求体：只带一个待探明的站点地址。
#[derive(Debug, Deserialize)]
pub struct UrlProbeRequest {
    pub url: String,
}

/// `POST /api/sites/probe-url`
///
/// 新增站点时按填写的网址回填网站名称、描述与图标。抓取放在服务端做，
/// 前端不必为此承担跨域与安全风险；抓不到就返回空字段，不阻断保存。
pub async fn probe_url(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<UrlProbeRequest>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    let request = parse_json(payload, "网址预检")?;
    let url = request.url.trim().to_owned();
    if url.is_empty() {
        return Err(ApiError::bad_request("url_required", "请先填写站点地址再识别。"));
    }

    match crate::linkinfo::probe(&url).await {
        Ok(preview) => Ok(json_ok(preview.to_json())),
        Err(message) => Err(ApiError::bad_request("probe_failed", message)),
    }
}

/// `POST /api/sites/reorder`
pub async fn reorder(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    payload: Result<Json<ReorderRequest>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    let request = parse_json(payload, "站点排序")?;
    let updated = sites::reorder(&state.db, &request.ids).await?;
    record_audit(
        &state,
        Some(session.0.user.id),
        "site.reorder",
        "site:*".to_owned(),
        format!("ids={:?}", request.ids),
        &headers,
    )
    .await;
    Ok(json_ok(json!({ "updated": updated })))
}

/// `DELETE /api/sites/{id}`：删除站点记录，并同步清理磁盘上的站点资源。
///
/// 托管站点的文件分两处：解压后的站点目录 `<data>/sites/<slug>/`，
/// 以及导入时归档的原始包 `<data>/zips/<slug>.zip`。只删数据库记录会留下
/// 孤儿文件——目录树里还能看到、磁盘空间也不回收，所以这里一并删除。
pub async fn delete(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    // 先取出站点（拿到 slug）再删记录：删完就查不到 slug，无法定位文件。
    let site = sites::find(&state.db, id).await?.ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "site_not_found",
            format!("站点 {id} 不存在，可能已被删除"),
        )
    })?;
    sites::delete(&state.db, id).await?;
    // 记录已删除后再动磁盘：文件删除失败不影响站点从列表消失，只回报原因。
    let purged = purge_site_files(&state, &site).await;
    record_audit(
        &state,
        Some(session.0.user.id),
        "site.delete",
        format!("site:{id}"),
        format!(
            "站点已删除；slug={};站点目录={};归档包={};异常={}",
            site.slug.as_deref().unwrap_or("-"),
            if purged.site_dir_removed {
                "已删除"
            } else {
                "未删除"
            },
            if purged.zip_removed {
                "已删除"
            } else {
                "未删除"
            },
            if purged.errors.is_empty() {
                "无".to_owned()
            } else {
                purged.errors.join(" | ")
            }
        ),
        &headers,
    )
    .await;
    Ok(json_ok(json!({
        "deleted": id,
        "files": {
            "site_dir": purged.site_dir,
            "site_dir_removed": purged.site_dir_removed,
            "zip": purged.zip,
            "zip_removed": purged.zip_removed,
            "errors": purged.errors,
        },
    })))
}

/// 站点资源清理结果（`None` 表示该路径不适用，`false` 表示保留未删）。
#[derive(Debug, Default)]
struct PurgedFiles {
    site_dir: Option<String>,
    site_dir_removed: bool,
    zip: Option<String>,
    zip_removed: bool,
    errors: Vec<String>,
}

/// 删除站点关联的磁盘资源：解压后的站点目录与归档 zip。
///
/// 只处理托管站点（`slug` 非空）：外链站点没有落盘资源，直接跳过。
/// `slug` 虽然创建时已被 `validate::normalize_slug` 约束，这里再校验一次，
/// 避免历史脏数据里的 `..`、`/`、`\` 等字符让删除越出数据目录。
async fn purge_site_files(state: &AppState, site: &Site) -> PurgedFiles {
    let mut out = PurgedFiles::default();
    let Some(raw_slug) = site
        .slug
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return out;
    };
    let slug = match validate::normalize_slug(raw_slug) {
        Ok(slug) => slug,
        Err(err) => {
            out.errors
                .push(format!("站点标识不合法，跳过文件清理：{err}"));
            return out;
        }
    };

    let dirs = crate::paths::resolve(state).await;
    let site_dir = dirs.sites_dir.join(&slug);
    let zip_file = dirs.zips_dir.join(format!("{slug}.zip"));
    out.site_dir = Some(site_dir.to_string_lossy().to_string());
    out.zip = Some(zip_file.to_string_lossy().to_string());

    if tokio::fs::symlink_metadata(&site_dir).await.is_ok() {
        match tokio::fs::remove_dir_all(&site_dir).await {
            Ok(()) => out.site_dir_removed = true,
            Err(err) => out.errors.push(format!("删除站点目录失败：{err}")),
        }
    }
    if tokio::fs::symlink_metadata(&zip_file).await.is_ok() {
        match tokio::fs::remove_file(&zip_file).await {
            Ok(()) => out.zip_removed = true,
            Err(err) => out.errors.push(format!("删除归档 zip 失败：{err}")),
        }
    }
    out
}
