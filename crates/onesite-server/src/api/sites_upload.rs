//! 上传 zip 包建站：`POST /api/sites/import`。
//!
//! 流程：CSRF 校验 → 流式落盘上传包（超限立即中断）→ 后台线程安全解压到临时目录
//! → 原子改名为站点目录 → 写入 `sites` 记录 → 审计。
//! 任一步失败都会清理临时目录与上传包，不留半成品。

use std::path::{Path, PathBuf};

use axum::body::Bytes;
use axum::extract::Path as UrlPath;
use axum::extract::{Multipart, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;

use onesite_core::model::Site;
use onesite_core::validate;

use crate::api::{record_audit, require_admin, require_csrf};
use crate::archive::{self, ArchiveError, ExtractReport};
use crate::auth::json_ok;
use crate::auth::session::Session;
use crate::error::ApiError;
use crate::naming;
use crate::state::{AppState, ImportJobState};
use crate::store::settings;
use crate::store::sites::{self, SiteInput};

/// 响应里最多回显多少条被跳过的条目。
const SKIPPED_PREVIEW: usize = 50;

/// 表单里的可选字段。
#[derive(Debug, Default)]
struct ImportForm {
    title: Option<String>,
    slug: Option<String>,
    description: Option<String>,
    is_visible: Option<bool>,
    /// 覆盖现有站点：文件替换目标目录，保留 slug/分类/排序等元数据。
    target_site_id: Option<i64>,
}

impl ImportForm {
    /// 从 JSON 请求体里读取导入字段（服务器目录 / 服务器 zip 导入共用）。
    fn from_json(body: &Value) -> Self {
        let text = |key: &str| {
            body.get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .filter(|value| !value.trim().is_empty())
        };
        Self {
            title: text("title"),
            slug: text("slug"),
            description: text("description"),
            is_visible: body.get("is_visible").and_then(Value::as_bool),
            target_site_id: body.get("target_site_id").and_then(Value::as_i64),
        }
    }
}

/// 解析后的导入元数据：覆盖目标、地址、标题、描述、可见性。
struct ImportMeta {
    target: Option<Site>,
    slug: String,
    title: String,
    description: String,
    is_visible: bool,
}

/// 覆盖导入沿用目标站点已生效的元数据，新建则回退到名称探测结果。
async fn resolve_import_meta(
    state: &AppState,
    identity: &naming::WebIdentity,
    form: &ImportForm,
) -> Result<ImportMeta, ApiError> {
    let target = match form.target_site_id {
        Some(id) => Some(find_target(state, id).await?),
        None => None,
    };

    let slug_raw = match &target {
        Some(existing) => existing.slug.clone().ok_or_else(|| {
            ApiError::bad_request("not_hosted", "目标站点不是托管站点，无法覆盖其目录")
        })?,
        None => match form.slug.as_deref().map(str::trim) {
            Some(value) if !value.is_empty() => value.to_owned(),
            _ => identity.slug.clone(),
        },
    };
    let slug = validate::normalize_slug(&slug_raw).map_err(|err| {
        ApiError::bad_request("invalid_slug", format!("站点的站点标识不可用：{err}"))
    })?;

    let title_raw = match form.title.as_deref().map(str::trim) {
        Some(value) if !value.is_empty() => value.to_owned(),
        _ => target
            .as_ref()
            .map(|site| site.title.clone())
            .unwrap_or_else(|| identity.title.clone()),
    };
    let title = truncate_chars(&title_raw, 60);
    let description = match form.description.as_deref().map(str::trim) {
        Some(value) if !value.is_empty() => value.to_owned(),
        _ => target
            .as_ref()
            .map(|site| site.description.clone())
            .filter(|value| !value.is_empty())
            .or_else(|| identity.description.clone())
            .unwrap_or_default(),
    };
    let is_visible = form
        .is_visible
        .unwrap_or_else(|| target.as_ref().map(|site| site.is_visible).unwrap_or(true));

    Ok(ImportMeta {
        target,
        slug,
        title,
        description,
        is_visible,
    })
}

/// `POST /api/sites/import`：上传 zip 包，解压为可访问的静态站点。
pub async fn import_zip(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    multipart: Multipart,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    let (zip_path, original_name, form) = read_zip_upload(&state, multipart).await?;

    // 上传包已完整落盘，解压与建站转后台执行：大包解压会超过代理读超时，
    // 同步等待会被掐断连接（前端报“上传连接中断”），这里立刻回 job_id 由前端轮询。
    let job_id = new_job_id();
    let bg_state = state.clone();
    let bg_headers = headers.clone();
    let bg_user = session.0.user.id;
    spawn_import_job(&state, &job_id, async move {
        let outcome = prepare_and_import(
            &bg_state,
            &bg_headers,
            bg_user,
            &zip_path,
            &original_name,
            &form,
        )
        .await;
        // 提交后统一清理上传包。
        let _ = tokio::fs::remove_file(&zip_path).await;
        outcome
    });

    Ok(json_ok(json!({
        "job_id": job_id,
        "status": "running",
    })))
}

/// 读取 multipart 表单：文件落盘 + 站点字段，体积上限按设置项动态判断。
async fn read_zip_upload(
    state: &AppState,
    mut multipart: Multipart,
) -> Result<(PathBuf, String, ImportForm), ApiError> {
    let mut form = ImportForm::default();
    let limit = crate::prefs::upload_limit_bytes(state).await;
    let mut upload: Option<(PathBuf, String)> = None;

    while let Some(field) = multipart.next_field().await.map_err(|err| {
        ApiError::bad_request("invalid_multipart", format!("解析上传内容失败：{err}"))
    })? {
        let name = field.name().unwrap_or_default().to_owned();
        if name == "file" {
            if upload.is_some() {
                return Err(ApiError::bad_request(
                    "duplicate_file",
                    "一次只能上传一个 zip 包",
                ));
            }
            let file_name = field
                .file_name()
                .map(|value| value.to_owned())
                .unwrap_or_else(|| "site.zip".to_owned());
            let staging = upload_path(state).await?;
            let mut handle = tokio::fs::File::create(&staging)
                .await
                .map_err(|err| ApiError::internal(format!("创建上传临时文件失败：{err}")))?;
            let mut total: u64 = 0;
            let mut field = field;
            while let Some(chunk) = field.chunk().await.map_err(|err| {
                ApiError::bad_request("invalid_multipart", format!("读取上传内容失败：{err}"))
            })? {
                total = total.saturating_add(chunk.len() as u64);
                if let Some(limit) = limit {
                    if total > limit {
                        drop(handle);
                        let _ = tokio::fs::remove_file(&staging).await;
                        return Err(ApiError::bad_request(
                            "upload_too_large",
                            format!(
                                "压缩包 {} MB，超过当前上限 {} MB；可在「后台 - 设置 - 站点托管」调大上限或设为 0 表示不限制",
                                bytes_to_mb(total),
                                bytes_to_mb(limit)
                            ),
                        ));
                    }
                }
                handle
                    .write_all(&chunk)
                    .await
                    .map_err(|err| ApiError::internal(format!("写入上传临时文件失败：{err}")))?;
            }
            handle.flush().await.ok();
            drop(handle);
            if total == 0 {
                let _ = tokio::fs::remove_file(&staging).await;
                return Err(ApiError::bad_request("empty_file", "上传的压缩包是空文件"));
            }
            upload = Some((staging, file_name));
            continue;
        }
        let text = field.text().await.map_err(|err| {
            ApiError::bad_request("invalid_multipart", format!("读取表单字段失败：{err}"))
        })?;
        match name.as_str() {
            "title" => form.title = Some(text),
            "slug" => form.slug = Some(text),
            "description" => form.description = Some(text),
            "is_visible" => {
                form.is_visible = Some(matches!(
                    text.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                ))
            }
            "target_site_id" => form.target_site_id = text.trim().parse::<i64>().ok(),
            _ => {}
        }
    }

    let Some((zip_path, original_name)) = upload else {
        return Err(ApiError::bad_request(
            "missing_file",
            "请选择要上传的 zip 压缩包（表单字段名 file）",
        ));
    };
    Ok((zip_path, original_name, form))
}

/// 分片上传：单块最大字节数，超过由路由层拒绝。
pub const CHUNK_LIMIT: usize = 8 * 1024 * 1024;

/// 分片上传：推荐分片大小（前端按此切片）。
const CHUNK_SIZE: usize = 4 * 1024 * 1024;

/// 分片上传：最多允许的分片数量（8MB × 5000 ≈ 40GB，足够覆盖上限放开的情况）。
const MAX_CHUNKS: u32 = 5_000;

/// `POST /api/sites/import/init`：创建一个分片上传会话。
///
/// 请求体：`{ "file_name": "site.zip", "total_bytes"?: 0, "total_chunks"?: 8 }`
pub async fn chunk_init(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;

    let file_name = body
        .get("file_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| truncate_chars(value, 200))
        .unwrap_or_else(|| "site.zip".to_owned());
    let total_bytes = body.get("total_bytes").and_then(Value::as_u64).unwrap_or(0);
    if let Some(limit) = crate::prefs::upload_limit_bytes(&state).await {
        if total_bytes > limit {
            return Err(ApiError::bad_request(
                "upload_too_large",
                format!(
                    "压缩包 {} MB，超过当前上限 {} MB；可在「后台 - 设置 - 站点托管」调大上限或设为 0 表示不限制",
                    bytes_to_mb(total_bytes),
                    bytes_to_mb(limit)
                ),
            ));
        }
    }
    let total_chunks = body
        .get("total_chunks")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if total_chunks > u64::from(MAX_CHUNKS) {
        return Err(ApiError::bad_request(
            "too_many_chunks",
            format!("分片数量不能超过 {MAX_CHUNKS}"),
        ));
    }

    let dirs = crate::paths::resolve(&state).await;
    dirs.ensure()
        .map_err(|err| ApiError::internal(format!("创建数据目录失败：{err}")))?;
    let upload_id = format!("{:016x}", rand::random::<u64>());
    let dir = dirs.zips_dir.join("import").join(&upload_id);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|err| ApiError::internal(format!("创建分片目录失败：{err}")))?;
    tokio::fs::write(dir.join("name"), file_name.as_bytes())
        .await
        .map_err(|err| ApiError::internal(format!("写入上传信息失败：{err}")))?;

    record_audit(
        &state,
        Some(session.0.user.id),
        "site.upload_init",
        format!("upload:{upload_id}"),
        format!("file={file_name};bytes={total_bytes}"),
        &headers,
    )
    .await;

    Ok(json_ok(json!({
        "upload_id": upload_id,
        "chunk_size": CHUNK_SIZE,
        "max_chunks": MAX_CHUNKS,
        "data_root": crate::paths::resolve(&state).await.data_root_display(),
    })))
}

/// `PUT /api/sites/import/{upload_id}/{index}`：写入第 `index` 个分片（0 基）。
pub async fn chunk_put(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    UrlPath((upload_id, index)): UrlPath<(String, u32)>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    let dir = chunk_dir(&state, &upload_id).await?;
    if index >= MAX_CHUNKS {
        return Err(ApiError::bad_request(
            "invalid_chunk",
            format!("分片序号不能超过 {}", MAX_CHUNKS - 1),
        ));
    }
    if body.len() > CHUNK_LIMIT {
        return Err(ApiError::bad_request(
            "chunk_too_large",
            format!("单个分片不能超过 {} MB", bytes_to_mb(CHUNK_LIMIT as u64)),
        ));
    }
    tokio::fs::write(dir.join(chunk_name(index)), &body)
        .await
        .map_err(|err| ApiError::internal(format!("写入分片失败：{err}")))?;
    let _ = session;
    Ok(json_ok(json!({ "index": index, "bytes": body.len() })))
}

/// `POST /api/sites/import/{upload_id}/complete`：合并分片并导入站点。
pub async fn chunk_complete(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    UrlPath(upload_id): UrlPath<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    let dir = chunk_dir(&state, &upload_id).await?;
    let original_name = tokio::fs::read_to_string(dir.join("name"))
        .await
        .map(|raw| raw.trim().to_owned())
        .unwrap_or_else(|_| "site.zip".to_owned());

    let merged = dir.join("merged.zip");
    let merged_for_join = merged.clone();
    let dir_for_join = dir.clone();
    let joined = tokio::task::spawn_blocking(move || join_chunks(&dir_for_join, &merged_for_join))
        .await
        .map_err(|err| ApiError::internal(format!("合并分片任务异常：{err}")))?;
    let bytes = match joined {
        Ok(bytes) => bytes,
        Err(err) => {
            cleanup_dir(&dir).await;
            return Err(err);
        }
    };
    if bytes == 0 {
        cleanup_dir(&dir).await;
        return Err(ApiError::bad_request("empty_file", "上传的压缩包是空文件"));
    }
    if let Some(limit) = crate::prefs::upload_limit_bytes(&state).await {
        if bytes > limit {
            cleanup_dir(&dir).await;
            return Err(ApiError::bad_request(
                "upload_too_large",
                format!(
                    "压缩包 {} MB，超过当前上限 {} MB；可在「后台 - 设置 - 站点托管」调大上限或设为 0 表示不限制",
                    bytes_to_mb(bytes),
                    bytes_to_mb(limit)
                ),
            ));
        }
    }

    let form = ImportForm {
        title: body.get("title").and_then(Value::as_str).map(str::to_owned),
        slug: body.get("slug").and_then(Value::as_str).map(str::to_owned),
        description: body
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned),
        is_visible: body.get("is_visible").and_then(Value::as_bool),
        target_site_id: body.get("target_site_id").and_then(Value::as_i64),
    };

    // 解压 + 建站转后台执行：大包解压常常超过反向代理的读超时，
    // 同步等待会被代理掐断连接，前端就显示“上传连接中断”。
    // 这里只做分片合并，立即返回 job_id，前端轮询 `jobs/{job_id}` 取结果。
    let job_id = new_job_id();
    let bg_state = state.clone();
    let bg_headers = headers.clone();
    let bg_user = session.0.user.id;
    let bg_dir = dir.clone();
    let bg_zip = merged.clone();
    let bg_name = original_name.clone();
    spawn_import_job(&state, &job_id, async move {
        let outcome =
            prepare_and_import(&bg_state, &bg_headers, bg_user, &bg_zip, &bg_name, &form).await;
        cleanup_dir(&bg_dir).await;
        outcome
    });

    Ok(json_ok(json!({
        "job_id": job_id,
        "status": "running",
    })))
}

/// `GET /api/sites/import/jobs/{job_id}`：查询后台导入作业状态。
pub async fn chunk_job(
    State(state): State<AppState>,
    _session: Session,
    UrlPath(job_id): UrlPath<String>,
) -> Result<Json<Value>, ApiError> {
    match state.imports.get(&job_id) {
        None => Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "job_not_found",
            "导入作业不存在或已过期，请重新上传压缩包",
        )),
        Some(ImportJobState::Running) => Ok(json_ok(json!({
            "job_id": job_id,
            "status": "running",
        }))),
        Some(ImportJobState::Done(data)) => Ok(json_ok(json!({
            "job_id": job_id,
            "status": "done",
            "result": data,
        }))),
        Some(ImportJobState::Failed { code, message }) => Ok(json_ok(json!({
            "job_id": job_id,
            "status": "failed",
            "error": { "code": code, "message": message },
        }))),
    }
}

/// `DELETE /api/sites/import/{upload_id}`：放弃一次分片上传。
pub async fn chunk_abort(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    UrlPath(upload_id): UrlPath<String>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    let dir = chunk_dir(&state, &upload_id).await?;
    cleanup_dir(&dir).await;
    record_audit(
        &state,
        Some(session.0.user.id),
        "site.upload_abort",
        format!("upload:{upload_id}"),
        "分片上传已取消".to_owned(),
        &headers,
    )
    .await;
    Ok(json_ok(json!({ "upload_id": upload_id, "aborted": true })))
}

/// 校验并返回某个分片上传会话的临时目录。
async fn chunk_dir(state: &AppState, upload_id: &str) -> Result<PathBuf, ApiError> {
    if upload_id.len() != 16 || !upload_id.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(ApiError::bad_request(
            "invalid_upload_id",
            "上传会话标识不合法",
        ));
    }
    let dirs = crate::paths::resolve(state).await;
    let dir = dirs.zips_dir.join("import").join(upload_id);
    if !dir.is_dir() {
        return Err(ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "upload_not_found",
            "上传会话不存在或已过期，请重新上传",
        ));
    }
    Ok(dir)
}

fn chunk_name(index: u32) -> String {
    format!("part-{index:06}")
}

/// 按序号拼接分片，返回总字节数。缺失分片会报错，避免拼出残缺包。
fn join_chunks(dir: &Path, target: &Path) -> Result<u64, ApiError> {
    let mut indexes: Vec<u32> = Vec::new();
    let entries = std::fs::read_dir(dir)
        .map_err(|err| ApiError::internal(format!("读取分片目录失败：{err}")))?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if let Some(raw) = name.strip_prefix("part-") {
            if let Ok(index) = raw.parse::<u32>() {
                indexes.push(index);
            }
        }
    }
    if indexes.is_empty() {
        return Err(ApiError::bad_request("missing_chunk", "没有收到任何分片"));
    }
    indexes.sort_unstable();
    for (expected, actual) in indexes.iter().enumerate() {
        if *actual != expected as u32 {
            return Err(ApiError::bad_request(
                "missing_chunk",
                format!("缺少第 {expected} 个分片，请重新上传"),
            ));
        }
    }
    let mut out = std::fs::File::create(target)
        .map_err(|err| ApiError::internal(format!("创建合并文件失败：{err}")))?;
    let mut total = 0u64;
    for index in &indexes {
        let path = dir.join(chunk_name(*index));
        let mut part = std::fs::File::open(&path)
            .map_err(|err| ApiError::internal(format!("打开分片失败：{err}")))?;
        total = total.saturating_add(
            std::io::copy(&mut part, &mut out)
                .map_err(|err| ApiError::internal(format!("合并分片失败：{err}")))?,
        );
    }
    Ok(total)
}

async fn prepare_and_import(
    state: &AppState,
    headers: &HeaderMap,
    user_id: i64,
    zip_path: &Path,
    original_name: &str,
    form: &ImportForm,
) -> Result<Value, ApiError> {
    if !std::path::Path::new(original_name)
        .extension()
        .map(|ext| ext.eq_ignore_ascii_case("zip"))
        .unwrap_or(false)
    {
        return Err(ApiError::bad_request(
            "unsupported_format",
            "只支持上传 .zip 压缩包",
        ));
    }

    let stem = std::path::Path::new(original_name)
        .file_stem()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_default();

    // 文件名往往只是产物名（`dist`、`repo-main`、`xxx-1.4.0`）：先读包内的
    // `<title>`、manifest、README、package.json 认出站点真名。用户显式填写的
    // slug / title 仍然最优先，探测不到就回退到文件名。
    let identity = {
        let probe = zip_path.to_path_buf();
        let probe_stem = stem.clone();
        tokio::task::spawn_blocking(move || naming::from_zip_file(&probe, &probe_stem))
            .await
            .unwrap_or_else(|_| naming::from_stem(&stem))
    };

    let meta = resolve_import_meta(state, &identity, form).await?;

    // 目录可能刚从后台改到共享目录，落盘前先建好，避免解压时父目录不存在。
    let dirs = crate::paths::resolve(state).await;
    dirs.ensure()
        .map_err(|err| ApiError::internal(format!("创建站点目录失败：{err}")))?;
    let sites_dir = dirs.sites_dir;
    // 新建时地址一律自动生成：目录重名时追加序号，不向用户索取托管路径；
    // 覆盖时沿用目标站点已生效的地址。
    let slug = if meta.target.is_some() {
        meta.slug.clone()
    } else {
        unique_slug(&sites_dir, &meta.slug)
    };

    let index_file = index_file_setting(state).await;

    let staging = sites_dir.join(format!(
        ".import-{}-{:016x}",
        now_unix(),
        rand::random::<u64>()
    ));
    let prefix = format!("/s/{slug}");

    let staged = staging.clone();
    let zip_owned = zip_path.to_path_buf();
    let index_owned = index_file.clone();
    let extract_limits = crate::prefs::unzip_limits(state).await;
    let extraction = tokio::task::spawn_blocking(move || {
        let file = std::fs::File::open(&zip_owned)
            .map_err(|err| ArchiveError::Io(format!("打开上传包失败：{err}")))?;
        archive::extract_with_limits(
            std::io::BufReader::new(file),
            &staged,
            &prefix,
            &index_owned,
            extract_limits,
        )
    })
    .await
    .map_err(|err| ApiError::internal(format!("解压任务异常：{err}")))?;

    let report = match extraction {
        Ok(report) => report,
        Err(err) => {
            cleanup_dir(&staging).await;
            return Err(ApiError::bad_request(
                "invalid_archive",
                format!("压缩包无法用于建站：{err}"),
            ));
        }
    };

    // 资源包里带图标（manifest icons / link rel=icon / favicon）时自动用作卡片图标；
    // 覆盖导入且原站点已有图标时不打扰用户的手动设置。
    let icon_url = if meta
        .target
        .as_ref()
        .map(|site| site.icon_url.is_empty())
        .unwrap_or(true)
    {
        detect_icon(state, &staging).await
    } else {
        None
    };

    let finalized = finalize_site(
        state,
        &staging,
        &slug,
        meta.target.as_ref(),
        meta.title,
        meta.description,
        meta.is_visible,
        icon_url,
    )
    .await?;

    // 归档原始 zip（设置项 `hosting.keep_zip` 可关闭），便于回溯与重建站点。
    let archived = if keep_zip_enabled(state).await {
        archive_zip(state, zip_path, &slug).await
    } else {
        None
    };

    record_audit(
        state,
        Some(user_id),
        "site.import",
        format!("site:{}", finalized.site.id),
        format!(
            "slug={slug};replaced={};files={};bytes={};rewritten={};skipped={}",
            finalized.replaced,
            report.files,
            report.bytes,
            report.rewritten,
            report.skipped.len()
        ),
        headers,
    )
    .await;

    let site_value = serde_json::to_value(&finalized.site)
        .map_err(|err| ApiError::internal(format!("序列化站点失败：{err}")))?;
    Ok(json_ok(json!({
        "site": crate::tech::attach(site_value, &finalized.tags),
        "import": import_summary(&report, identity.source.as_str()),
        "replaced": finalized.replaced,
        "archive": archived,
        "paths": {
            "site_dir": absolute_path(&sites_dir.join(&slug)),
            "archive": archived,
        },
    }))
    .0)
}

/// 落库结果：站点记录、技术标签、是否覆盖了旧站点。
struct Finalized {
    site: Site,
    tags: Vec<crate::tech::TechTag>,
    replaced: bool,
}

/// 依据标题 / 简介 / 站点标识推断分类，看不出来时返回 `None`。
async fn auto_category(
    state: &AppState,
    title: &str,
    description: &str,
    slug: &str,
) -> Option<i64> {
    let categories = crate::store::categories::list(&state.db).await.ok()?;
    if categories.is_empty() {
        return None;
    }
    crate::categorize::classify(title, description, slug, &categories).map(|hit| hit.id)
}

/// 从暂存目录识别资源包里的图标并落库，返回 `/icons/<name>`。
async fn detect_icon(state: &AppState, dir: &Path) -> Option<String> {
    let probe = dir.to_path_buf();
    let candidates = tokio::task::spawn_blocking(move || naming::icon_candidates(&probe))
        .await
        .ok()?;
    for (_, bytes) in candidates {
        if let Some(url) = crate::api::icons::store_bytes(state, &bytes).await {
            return Some(url);
        }
    }
    None
}

/// 把暂存目录正式落盘并写入站点记录。
///
/// - `target = Some(existing)`：覆盖旧站点目录（旧目录先挪开，新目录就位后清理），
///   保留 slug / 分类 / 排序 / 置顶等元数据，并重扫技术指纹；
/// - `target = None`：新建站点记录并探测技术指纹。
#[allow(clippy::too_many_arguments)]
async fn finalize_site(
    state: &AppState,
    staging: &Path,
    slug: &str,
    target: Option<&Site>,
    title: String,
    description: String,
    is_visible: bool,
    icon_url: Option<String>,
) -> Result<Finalized, ApiError> {
    let dirs = crate::paths::resolve(state).await;
    let dest = dirs.sites_dir.join(slug);
    if let Some(existing) = target {
        let backup = dirs
            .sites_dir
            .join(format!(".replace-{slug}-{:016x}", rand::random::<u64>()));
        if dest.exists() {
            if let Err(err) = tokio::fs::rename(&dest, &backup).await {
                cleanup_dir(staging).await;
                return Err(ApiError::internal(format!("备份旧站点目录失败：{err}")));
            }
        }
        if let Err(err) = tokio::fs::rename(staging, &dest).await {
            // 回滚旧目录，避免覆盖失败后站点直接消失。
            let _ = tokio::fs::rename(&backup, &dest).await;
            cleanup_dir(staging).await;
            return Err(ApiError::internal(format!("落盘站点目录失败：{err}")));
        }
        cleanup_dir(&backup).await;
        let input = SiteInput {
            title,
            url: existing.url.clone(),
            description,
            icon_url: if existing.icon_url.is_empty() {
                icon_url.unwrap_or_default()
            } else {
                existing.icon_url.clone()
            },
            category_id: existing.category_id,
            slug: Some(slug.to_owned()),
            sort_order: Some(existing.sort_order),
            is_pinned: existing.is_pinned,
            is_visible,
        };
        let site = sites::update(&state.db, existing.id, input)
            .await
            .map_err(ApiError::from)?;
        let tags = crate::tech::rescan(state, site.id, slug).await;
        return Ok(Finalized {
            site,
            tags,
            replaced: true,
        });
    }

    if let Err(err) = tokio::fs::rename(staging, &dest).await {
        cleanup_dir(staging).await;
        return Err(ApiError::internal(format!("落盘站点目录失败：{err}")));
    }
    // 分类过去只能人工挑，导入后新站点一律「未分类」。这里按标题 / 简介 / 标识
    // 推断一个最贴近的既有分类，推断不出来就留空，等人工归位。
    let category_id = auto_category(state, &title, &description, slug).await;
    let input = SiteInput {
        title,
        // 托管站点存站内路径：换域名、换端口或走反向代理后链接依然有效，
        // 前台按当前访问入口展开为完整地址。
        url: format!("/s/{slug}/"),
        description,
        icon_url: icon_url.unwrap_or_default(),
        category_id,
        slug: Some(slug.to_owned()),
        sort_order: None,
        is_pinned: false,
        is_visible,
    };
    let site = match sites::create(&state.db, input).await {
        Ok(site) => site,
        Err(err) => {
            cleanup_dir(&dest).await;
            return Err(ApiError::from(err));
        }
    };
    let tags = crate::tech::ensure(state, site.id, slug).await;
    Ok(Finalized {
        site,
        tags,
        replaced: false,
    })
}

/// 查询覆盖导入的目标站点，不存在时报 404。
async fn find_target(state: &AppState, id: i64) -> Result<Site, ApiError> {
    sites::find(&state.db, id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::NOT_FOUND,
                "site_not_found",
                format!("要覆盖的站点 #{id} 不存在，可能已被删除"),
            )
        })
}

/// 站点入口文件设置（`hosting.index_file`，默认 index.html）。
async fn index_file_setting(state: &AppState) -> String {
    settings::load(&state.db)
        .await
        .map(|flat| {
            flat.get("hosting.index_file")
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "index.html".to_owned())
        })
        .unwrap_or_else(|_| "index.html".to_owned())
}

/// 生成后台导入作业 id。
fn new_job_id() -> String {
    format!("job-{}-{:016x}", now_unix(), rand::random::<u64>())
}

/// 起一个后台导入作业：解压/复制与建站全部在后台跑，HTTP 立刻返回 `job_id`，
/// 前端轮询 `jobs/{job_id}` 取结果。
///
/// 之所以统一走后台：解压大包动辄数十秒，超过反向代理的读超时后连接会被掐断，
/// 前端只能看到“上传连接中断”，而实际上服务端仍在解压，用户会误判为服务崩溃。
fn spawn_import_job<F>(state: &AppState, job_id: &str, task: F)
where
    F: std::future::Future<Output = Result<Value, ApiError>> + Send + 'static,
{
    state.imports.start(job_id);
    let bg_state = state.clone();
    let bg_job = job_id.to_owned();
    tokio::spawn(async move {
        // 再包一层 spawn：任务内部 panic 时 JoinError 可被捕获，
        // 作业会落成 failed，前端不会一直停在“正在导入”。
        let handle = tokio::spawn(task);
        match handle.await {
            Ok(Ok(value)) => {
                let data = value.get("data").cloned().unwrap_or(value);
                bg_state.imports.finish(&bg_job, data);
            }
            Ok(Err(err)) => bg_state.imports.fail(&bg_job, err.code(), err.message()),
            Err(err) => {
                let reason = if err.is_panic() {
                    "导入任务异常终止（服务端 panic）"
                } else {
                    "导入任务被取消"
                };
                bg_state.imports.fail(
                    &bg_job,
                    "import_crashed",
                    &format!("{reason}，请查看「后台 - 日志」后重试"),
                );
            }
        }
    });
}

/// `POST /api/sites/import-path`：把服务器上的目录或 zip 包直接登记为站点。
///
/// 请求体：`{ "path": "/vol2/@appshare/x/dist/site", "title"?: "", "slug"?: "",
/// "description"?: "", "is_visible"?: true, "target_site_id"?: 3 }`
///
/// 路径为目录时复制目录建站；为 `.zip` 时走解压建站（与上传 zip 同一管线），
/// 源 zip 文件不会被移动或删除。
pub async fn import_path(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    require_admin(&session)?;
    require_csrf(&headers, &state)?;

    let raw = body
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("missing_path", "请提供站点目录或 zip 的绝对路径"))?;
    // 支持 ${VOL} / ${APPSHARE} 变量写法，避免用户在不同卷号机器上手改路径。
    let expanded = crate::paths::expand(raw, crate::paths::detect_vol().as_deref())
        .ok_or_else(|| ApiError::bad_request("unknown_variable", "路径中存在无法识别的变量"))?;
    let src = expanded;
    if !src.is_absolute() {
        return Err(ApiError::bad_request(
            "invalid_path",
            "只接受服务器上的绝对路径",
        ));
    }
    let meta = tokio::fs::metadata(&src)
        .await
        .map_err(|err| ApiError::bad_request("path_not_found", format!("路径不可访问：{err}")))?;

    let form = ImportForm::from_json(&body);
    // 覆盖目标先查一次，提交时立刻回报 404，不必等后台作业。
    if let Some(id) = form.target_site_id {
        find_target(&state, id).await?;
    }

    if meta.is_file() {
        let is_zip = src
            .extension()
            .map(|ext| ext.eq_ignore_ascii_case("zip"))
            .unwrap_or(false);
        if !is_zip {
            return Err(ApiError::bad_request(
                "invalid_path",
                "路径指向的文件不是 .zip；请提供已解压的站点目录或 zip 压缩包",
            ));
        }
        let original_name = src
            .file_name()
            .map(|value| value.to_string_lossy().to_string())
            .unwrap_or_else(|| "site.zip".to_owned());
        let job_id = new_job_id();
        let bg_state = state.clone();
        let bg_headers = headers.clone();
        let bg_user = session.0.user.id;
        let bg_form = form;
        spawn_import_job(&state, &job_id, async move {
            // 服务器上的 zip 只读：解压建站后源文件保持原样。
            prepare_and_import(
                &bg_state,
                &bg_headers,
                bg_user,
                &src,
                &original_name,
                &bg_form,
            )
            .await
        });
        return Ok(json_ok(json!({
            "job_id": job_id,
            "status": "running",
        })));
    }
    if !meta.is_dir() {
        return Err(ApiError::bad_request(
            "invalid_path",
            "路径既不是目录也不是文件",
        ));
    }

    let stem = src
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_owned();
    // 目录名同样不可靠（`dist`、`my-site-main`）：读目录里的入口页与项目元数据识别名称。
    let identity = {
        let probe = src.clone();
        let probe_stem = stem.clone();
        tokio::task::spawn_blocking(move || naming::from_dir(&probe, &probe_stem))
            .await
            .unwrap_or_else(|_| naming::from_stem(&stem))
    };
    let meta = resolve_import_meta(&state, &identity, &form).await?;

    // 大目录复制与建站耗时可超过代理读超时，统一转后台作业，前端轮询 job 取结果。
    let job_id = new_job_id();
    let bg_state = state.clone();
    let bg_headers = headers.clone();
    let bg_user = session.0.user.id;
    let bg_src = src.clone();
    let bg_raw = raw.to_owned();
    spawn_import_job(&state, &job_id, async move {
        run_path_import(bg_state, bg_headers, bg_user, bg_src, bg_raw, meta).await
    });

    Ok(json_ok(json!({
        "job_id": job_id,
        "status": "running",
    })))
}

/// 服务器目录导入的实际执行体（在后台作业内运行）。
async fn run_path_import(
    state: AppState,
    headers: HeaderMap,
    user_id: i64,
    src: PathBuf,
    raw: String,
    meta: ImportMeta,
) -> Result<Value, ApiError> {
    let state = &state;
    let headers = &headers;
    // 目录可能刚从后台改到共享目录，落盘前先建好，避免解压时父目录不存在。
    let dirs = crate::paths::resolve(state).await;
    dirs.ensure()
        .map_err(|err| ApiError::internal(format!("创建站点目录失败：{err}")))?;
    let sites_dir = dirs.sites_dir;
    // 新建时地址一律自动生成：目录重名时追加序号；覆盖时沿用目标站点地址。
    let slug = if meta.target.is_some() {
        meta.slug.clone()
    } else {
        unique_slug(&sites_dir, &meta.slug)
    };

    let staging = sites_dir.join(format!(
        ".import-{}-{:016x}",
        now_unix(),
        rand::random::<u64>()
    ));
    let copy_src = src.clone();
    let copy_dst = staging.clone();
    let copied = tokio::task::spawn_blocking(move || copy_dir_all(&copy_src, &copy_dst))
        .await
        .map_err(|err| ApiError::internal(format!("复制任务异常：{err}")))?;
    let bytes = match copied {
        Ok(bytes) => bytes,
        Err(err) => {
            cleanup_dir(&staging).await;
            return Err(ApiError::bad_request(
                "copy_failed",
                format!("复制站点目录失败：{err}"),
            ));
        }
    };

    let icon_url = if meta
        .target
        .as_ref()
        .map(|site| site.icon_url.is_empty())
        .unwrap_or(true)
    {
        detect_icon(state, &staging).await
    } else {
        None
    };

    let finalized = finalize_site(
        state,
        &staging,
        &slug,
        meta.target.as_ref(),
        meta.title,
        meta.description,
        meta.is_visible,
        icon_url,
    )
    .await?;

    record_audit(
        state,
        Some(user_id),
        "site.import_path",
        format!("site:{}", finalized.site.id),
        format!(
            "slug={slug};replaced={};from={raw};bytes={bytes}",
            finalized.replaced
        ),
        headers,
    )
    .await;

    let site_value = serde_json::to_value(&finalized.site)
        .map_err(|err| ApiError::internal(format!("序列化站点失败：{err}")))?;
    Ok(json_ok(json!({
        "site": crate::tech::attach(site_value, &finalized.tags),
        "replaced": finalized.replaced,
        "paths": {
            "source": absolute_path(&src),
            "site_dir": absolute_path(&sites_dir.join(&slug)),
        },
        "bytes": bytes,
    }))
    .0)
}

/// 递归复制目录（跳过符号链接与特殊文件），返回复制字节数。
fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<u64> {
    std::fs::create_dir_all(dst)?;
    let mut bytes = 0u64;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            bytes += copy_dir_all(&path, &target)?;
        } else if file_type.is_file() {
            std::fs::copy(&path, &target)?;
            bytes += entry.metadata().map(|meta| meta.len()).unwrap_or(0);
        }
    }
    Ok(bytes)
}

/// 是否保留导入的原始 zip 包（设置项 `hosting.keep_zip`）。
async fn keep_zip_enabled(state: &AppState) -> bool {
    settings::load(&state.db)
        .await
        .ok()
        .and_then(|flat| {
            flat.get("hosting.keep_zip").map(|raw| {
                matches!(
                    raw.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                )
            })
        })
        .unwrap_or(true)
}

/// 把导入包复制到 `<zips>/<slug>.zip`，返回归档文件绝对路径。
async fn archive_zip(state: &AppState, source: &Path, slug: &str) -> Option<String> {
    let dir = crate::paths::resolve(state).await.zips_dir;
    if let Err(err) = tokio::fs::create_dir_all(&dir).await {
        eprintln!("[onesite] 创建压缩包目录失败：{err}");
        return None;
    }
    let target = dir.join(format!("{slug}.zip"));
    // 源包可能就来自归档目录（服务器 zip 导入直接选中了 `<zips>/xxx.zip`），
    // 同路径自我复制会截断文件，直接判定已归档。
    let same = match (source.canonicalize(), target.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if same {
        return Some(absolute_path(&target));
    }
    match tokio::fs::copy(source, &target).await {
        Ok(_) => Some(absolute_path(&target)),
        Err(err) => {
            eprintln!("[onesite] 归档导入包失败：{err}");
            None
        }
    }
}

/// 把相对路径补成绝对路径，便于前端/接口直接告诉用户文件落盘位置。
fn absolute_path(path: &Path) -> String {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    absolute.to_string_lossy().to_string()
}

/// 字节数向上取整到 MB，仅用于提示文案。
fn bytes_to_mb(bytes: u64) -> u64 {
    bytes.saturating_add(1024 * 1024 - 1) / (1024 * 1024)
}

fn import_summary(report: &ExtractReport, name_source: &str) -> Value {
    json!({
        "files": report.files,
        "bytes": report.bytes,
        "rewritten": report.rewritten,
        "skipped_count": report.skipped.len(),
        "skipped": report.skipped.iter().take(SKIPPED_PREVIEW).cloned().collect::<Vec<_>>(),
        "entry_dir": report.entry_dir,
        "name_source": name_source,
        "warnings": report.warnings,
    })
}

/// 上传包落盘位置：`<zips>/import/<时间戳>-<随机>.zip`（子目录来自设置项 `hosting.data_root`）。
async fn upload_path(state: &AppState) -> Result<PathBuf, ApiError> {
    let dirs = crate::paths::resolve(state).await;
    let dir = dirs.zips_dir.join("import");
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|err| ApiError::internal(format!("创建压缩包目录失败：{err}")))?;
    Ok(dir.join(format!("{}-{:016x}.zip", now_unix(), rand::random::<u64>())))
}

async fn cleanup_dir(dir: &Path) {
    let target = dir.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || std::fs::remove_dir_all(&target)).await;
}

/// 由包名推导站点标识：非字母数字统一转短横线。
/// 自动生成不冲突的站点标识：目录已存在时依次尝试 `-2`、`-3`…，最坏情况追加时间戳。
fn unique_slug(sites_dir: &Path, base: &str) -> String {
    if !sites_dir.join(base).exists() {
        return base.to_owned();
    }
    for n in 2..=99u32 {
        let candidate = format!("{base}-{n}");
        if !sites_dir.join(&candidate).exists() {
            return candidate;
        }
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_secs())
        .unwrap_or_default();
    format!("{base}-{stamp}")
}

/// 按字符（而非字节）截断，避免切碎多字节字符。
fn truncate_chars(raw: &str, limit: usize) -> String {
    if raw.chars().count() <= limit {
        return raw.to_owned();
    }
    raw.chars().take(limit).collect()
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_chars_is_char_safe() {
        assert_eq!(truncate_chars("站点名称", 2), "站点");
    }
}
