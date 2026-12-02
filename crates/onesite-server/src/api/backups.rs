//! 备份接口：列表、手动快照、下载、导入与恢复。
//!
//! 快照文件名统一为 `<kind>-<unix 秒>.db`，保存在设置项 `backup.dir` 指定的目录
//! （默认 `${APPSHARE}/backups`；展开失败时回退 `data_dir/backups`）。
//! 恢复前会先生成一份 `pre-restore-*.db` 安全快照，避免误操作造成不可逆损失。

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use axum::body::Body;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::backup::Backup;
use rusqlite::{params, Connection, OpenFlags};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::{ensure_admin, record_audit, require_csrf};
use crate::auth::json_ok;
use crate::auth::session::Session;
use crate::error::ApiError;
use crate::state::AppState;
use crate::store::migrations;

/// SQLite 文件头，用于快速识别非法上传。
const SQLITE_MAGIC: &[u8] = b"SQLite format 3\0";

/// 超过设置上限时的统一错误（带上可修改的位置）。
fn import_too_large(limit: u64) -> ApiError {
    ApiError::bad_request(
        "too_large",
        format!(
            "备份文件超过 {} MB 上限；可在「设置 → 备份与恢复 → 备份导入上限（MB）」调高，填 0 表示不限制",
            limit / (1024 * 1024)
        ),
    )
}

fn content_length(headers: &HeaderMap) -> Option<u64> {
    headers
        .get(header::CONTENT_LENGTH)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// 导入参数。
#[derive(Debug, Default, Deserialize)]
pub struct ImportQuery {
    /// 自定义文件名（可选），缺省按时间生成。
    pub name: Option<String>,
}

/// `GET /api/backups`
pub async fn list(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<Value>, ApiError> {
    ensure_admin(&session)?;
    let dir = backup_dir(&state).await;
    let items = list_files(&dir)?;
    Ok(json_ok(json!({
        "dir": dir.display().to_string(),
        "items": items,
        "total": items.len(),
    })))
}

/// `POST /api/backups`
pub async fn create(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    ensure_admin(&session)?;
    let dir = backup_dir(&state).await;
    fs::create_dir_all(&dir).map_err(|err| ApiError::internal(format!("备份目录不可用：{err}")))?;

    let name = unique_name(&dir, "manual");
    let target = dir.join(&name);
    snapshot(&state, &target).await?;

    record_audit(
        &state,
        Some(session.0.user.id),
        "backup.create",
        format!("backup:{name}"),
        "手动创建备份".to_owned(),
        &headers,
    )
    .await;

    let item = describe(&target)?;
    Ok(json_ok(
        json!({ "backup": item, "dir": dir.display().to_string() }),
    ))
}

/// `GET /api/backups/{name}` 下载备份文件。
pub async fn download(
    State(state): State<AppState>,
    session: Session,
    AxumPath(name): AxumPath<String>,
) -> Result<Response, ApiError> {
    ensure_admin(&session)?;
    let dir = backup_dir(&state).await;
    let path = safe_backup_path(&dir, &name)?;
    let bytes =
        fs::read(&path).map_err(|err| ApiError::internal(format!("读取备份失败：{err}")))?;
    let disposition = format!("attachment; filename=\"{name}\"");
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_owned()),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        bytes,
    )
        .into_response())
}

/// `POST /api/backups/import`
pub async fn import(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Query(query): Query<ImportQuery>,
    body: Body,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    ensure_admin(&session)?;

    let limit = crate::prefs::backup_import_limit(&state).await;
    if let (Some(limit), Some(length)) = (limit, content_length(&headers)) {
        if length > limit {
            return Err(import_too_large(limit));
        }
    }
    let max_bytes = limit
        .map(|value| value.min(usize::MAX as u64))
        .unwrap_or(usize::MAX as u64);
    let body = axum::body::to_bytes(body, max_bytes as usize)
        .await
        .map_err(|_| match limit {
            Some(limit) => import_too_large(limit),
            None => ApiError::bad_request("read_failed", "读取上传内容失败，请重试"),
        })?;
    if body.is_empty() {
        return Err(ApiError::bad_request("empty_body", "导入内容为空"));
    }
    if !body.starts_with(SQLITE_MAGIC) {
        return Err(ApiError::bad_request(
            "invalid_file",
            "文件不是有效的 SQLite 数据库",
        ));
    }

    let dir = backup_dir(&state).await;
    fs::create_dir_all(&dir).map_err(|err| ApiError::internal(format!("备份目录不可用：{err}")))?;

    let name = match query
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(custom) => {
            validate_name(custom)?;
            let candidate = dir.join(custom);
            if candidate.exists() {
                return Err(ApiError::bad_request("name_taken", "同名备份已存在"));
            }
            custom.to_owned()
        }
        None => unique_name(&dir, "imported"),
    };

    let target = dir.join(&name);
    let temp = dir.join(format!("{name}.uploading"));
    fs::write(&temp, &body).map_err(|err| ApiError::internal(format!("写入失败：{err}")))?;
    verify_integrity(&temp).inspect_err(|_err| {
        let _ = fs::remove_file(&temp);
    })?;
    fs::rename(&temp, &target).map_err(|err| ApiError::internal(format!("保存失败：{err}")))?;

    record_audit(
        &state,
        Some(session.0.user.id),
        "backup.import",
        format!("backup:{name}"),
        format!("导入 {} 字节", body.len()),
        &headers,
    )
    .await;

    Ok(json_ok(json!({ "backup": describe(&target)? })))
}

/// `POST /api/backups/{name}/restore`
pub async fn restore(
    State(state): State<AppState>,
    session: Session,
    AxumPath(name): AxumPath<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    ensure_admin(&session)?;
    let dir = backup_dir(&state).await;
    let source = safe_backup_path(&dir, &name)?;
    verify_integrity(&source)?;

    // 1) 恢复前先留一份安全快照。
    let safety_name = unique_name(&dir, "pre-restore");
    let safety = dir.join(&safety_name);
    snapshot(&state, &safety).await?;

    // 2) 用 SQLite 在线备份 API 覆盖当前库（不删除文件，避免 WAL 句柄失效）。
    let source_clone = source.clone();
    state
        .db
        .run_blocking(move |conn| {
            let from = Connection::open_with_flags(
                &source_clone,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )
            .map_err(|err| onesite_core::error::CoreError::Db(format!("打开备份失败：{err}")))?;
            let backup = Backup::new(&from, conn).map_err(|err| {
                onesite_core::error::CoreError::Db(format!("初始化恢复失败：{err}"))
            })?;
            backup
                .run_to_completion(128, Duration::from_millis(5), None)
                .map_err(|err| onesite_core::error::CoreError::Db(format!("恢复失败：{err}")))?;
            Ok(())
        })
        .await?;

    record_audit(
        &state,
        Some(session.0.user.id),
        "backup.restore",
        format!("backup:{name}"),
        format!("已恢复，安全快照={safety_name}"),
        &headers,
    )
    .await;

    Ok(json_ok(json!({
        "restored": name,
        "safety_backup": safety_name,
        "schema_version": migrations::LATEST_VERSION,
    })))
}

/// 用 `VACUUM INTO` 生成一份一致性快照。
async fn snapshot(state: &AppState, target: &Path) -> Result<(), ApiError> {
    let target_string = target.display().to_string();
    state
        .db
        .run_blocking(move |conn| {
            conn.execute("VACUUM INTO ?1", params![target_string])
                .map(|_| ())
                .map_err(|err| onesite_core::error::CoreError::Db(format!("创建备份失败：{err}")))
        })
        .await?;
    Ok(())
}

/// 备份目录绝对路径。
///
/// 以设置项 `backup.dir` 为准（支持 `${APPSHARE}` / `${VOL}` 变量，留空即
/// `${APPSHARE}/backups`），展开失败时回退到旧行为 `data_dir/backups`。
async fn backup_dir(state: &AppState) -> PathBuf {
    if let Some(cached) = state.cached_backup_dir() {
        return cached;
    }
    let dir = crate::paths::resolve_backup(state).await;
    state.cache_backup_dir(dir.clone());
    dir
}

/// 生成不冲突的文件名。
fn unique_name(dir: &Path, kind: &str) -> String {
    let stamp = onesite_core::model::now_unix();
    let mut candidate = format!("{kind}-{stamp}.db");
    let mut counter = 1;
    while dir.join(&candidate).exists() {
        candidate = format!("{kind}-{stamp}-{counter}.db");
        counter += 1;
    }
    candidate
}

/// 校验用户提供的文件名，拒绝路径分隔符与可疑扩展名。
fn validate_name(name: &str) -> Result<(), ApiError> {
    if name.len() > 96
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.starts_with('.')
        || !name.ends_with(".db")
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(ApiError::bad_request(
            "invalid_name",
            "备份名只能包含字母、数字、点、连字符与下划线，且必须以 .db 结尾",
        ));
    }
    Ok(())
}

/// 解析备份路径并确保其位于备份目录内。
fn safe_backup_path(dir: &Path, name: &str) -> Result<PathBuf, ApiError> {
    validate_name(name)?;
    let path = dir.join(name);
    if !path.is_file() {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("备份 {name} 不存在"),
        ));
    }
    Ok(path)
}

/// 列出备份文件（按修改时间倒序）。
fn list_files(dir: &Path) -> Result<Vec<Value>, ApiError> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let read_dir =
        fs::read_dir(dir).map_err(|err| ApiError::internal(format!("读取备份目录失败：{err}")))?;
    let mut items = Vec::new();
    for item in read_dir.flatten() {
        let name = item.file_name().to_string_lossy().to_string();
        if !name.ends_with(".db") {
            continue;
        }
        if let Ok(value) = describe(&item.path()) {
            items.push(value);
        }
    }
    items.sort_by(|a, b| {
        let at = a["created_at"].as_i64().unwrap_or(0);
        let bt = b["created_at"].as_i64().unwrap_or(0);
        bt.cmp(&at)
    });
    Ok(items)
}

/// 描述单个备份文件。
fn describe(path: &Path) -> Result<Value, ApiError> {
    let meta =
        fs::metadata(path).map_err(|err| ApiError::internal(format!("读取备份信息失败：{err}")))?;
    let name = path
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_default();
    let kind = if name.starts_with("manual-") {
        "manual"
    } else if name.starts_with("imported-") {
        "imported"
    } else if name.starts_with("pre-restore-") {
        "safety"
    } else if name.starts_with("auto-") {
        "auto"
    } else {
        "other"
    };
    Ok(json!({
        "name": name,
        "kind": kind,
        "size": meta.len() as i64,
        "created_at": meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or(0),
    }))
}

/// 校验备份文件是不是可读、版本不超前的 SQLite 数据库。
fn verify_integrity(path: &Path) -> Result<(), ApiError> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|err| ApiError::bad_request("invalid_file", format!("无法打开备份：{err}")))?;
    let check: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|err| ApiError::bad_request("invalid_file", format!("完整性校验失败：{err}")))?;
    if check != "ok" {
        return Err(ApiError::bad_request(
            "corrupted",
            format!("备份文件已损坏：{check}"),
        ));
    }
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap_or(0);
    if version > migrations::LATEST_VERSION {
        return Err(ApiError::bad_request(
            "version_mismatch",
            format!(
                "备份 schema 版本 {version} 高于当前支持的 {}",
                migrations::LATEST_VERSION
            ),
        ));
    }
    Ok(())
}
