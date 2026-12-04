//! 数据目录浏览接口：只读列举托管目录（`sites_dir`）的层级、文件大小与站点根识别状态。
//!
//! 所有路径参数都按「相对根目录」处理：拒绝绝对路径、盘符与 `..` 越界，
//! 并在拼接后做一次 `canonicalize` 前缀校验，杜绝目录穿越。

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::ensure_admin;
use crate::auth::json_ok;
use crate::auth::session::Session;
use crate::error::ApiError;
use crate::state::AppState;

/// 单层目录最多返回的条目数。
const MAX_ENTRIES: usize = 2000;
/// 统计汇总时最多遍历的条目数，避免超大目录拖慢请求。
const MAX_WALK: usize = 20_000;
/// 视作站点入口的文件名。
const INDEX_FILES: &[&str] = &["index.html", "index.htm"];

/// 目录列举参数。
#[derive(Debug, Default, Deserialize)]
pub struct TreeQuery {
    /// 相对根目录的路径，缺省为根。
    pub path: Option<String>,
    /// 要浏览的根键（见 [`browse_roots`]），缺省为站点托管目录。
    pub root: Option<String>,
}

/// 缺省浏览根：站点托管目录。
const DEFAULT_ROOT_KEY: &str = "data";

/// 后台「服务器目录」可浏览的一个根。
///
/// 早期只暴露站点托管目录，飞牛在应用设置里授权的目录（`TRIM_DATA_ACCESSIBLE_PATHS`）
/// 因为不在 `${APPSHARE}` 下而永远进不来；这里把可浏览范围显式枚举出来，
/// 相对路径仍然只在选定根内解析，杜绝用绝对路径跳出白名单。
#[derive(Debug, Clone)]
pub struct BrowseRoot {
    pub key: String,
    pub label: String,
    pub path: PathBuf,
    /// 是否为应用自有可写目录（站点目录 / 共享目录）；授权目录对应用只读。
    pub writable: bool,
    /// 根来源：`settings`（后台设置的数据目录）、`share`（数据共享声明）、
    /// `authorized`（飞牛授权目录）。
    pub source: &'static str,
}

impl BrowseRoot {
    fn to_json(&self) -> Value {
        json!({
            "key": self.key,
            "label": self.label,
            "path": self.path.display().to_string(),
            "writable": self.writable,
            "source": self.source,
            "exists": self.path.is_dir(),
        })
    }
}

/// 枚举当前机器上可浏览的根目录。
///
/// 顺序固定为：站点托管目录 → 应用共享目录 → 共享卷根 → 各授权目录，
/// 前端下拉直接按此顺序展示；同路径只保留首个，避免重复项。
pub async fn browse_roots(state: &AppState) -> Vec<BrowseRoot> {
    let dirs = crate::paths::resolve(state).await;
    let mut roots: Vec<BrowseRoot> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut push = |root: BrowseRoot| {
        let key = root.path.display().to_string();
        if seen.iter().any(|item| item == &key) {
            return;
        }
        seen.push(key);
        roots.push(root);
    };

    push(BrowseRoot {
        key: DEFAULT_ROOT_KEY.to_owned(),
        label: "站点托管目录".to_owned(),
        path: dirs.sites_dir.clone(),
        writable: true,
        source: "settings",
    });

    if let Some(share) = crate::paths::appshare_dir() {
        push(BrowseRoot {
            key: "appshare".to_owned(),
            label: "应用共享目录".to_owned(),
            path: share,
            writable: true,
            source: "share",
        });
    }
    if let Some(share_root) = crate::paths::appshare_root_dir() {
        push(BrowseRoot {
            key: "appshare_root".to_owned(),
            label: "共享卷根".to_owned(),
            path: share_root,
            writable: false,
            source: "share",
        });
    }
    for (index, path) in crate::paths::accessible_dirs().into_iter().enumerate() {
        let label = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| path.display().to_string());
        push(BrowseRoot {
            key: format!("authorized{index}"),
            label: format!("授权目录 · {label}"),
            path,
            writable: false,
            source: "authorized",
        });
    }

    roots
}

/// 按根键取根目录；未知键直接拒绝，不做「猜一个」兜底。
fn pick_root(roots: &[BrowseRoot], key: &str) -> Result<BrowseRoot, ApiError> {
    roots
        .iter()
        .find(|root| root.key == key)
        .cloned()
        .ok_or_else(|| {
            let keys = roots
                .iter()
                .map(|root| root.key.as_str())
                .collect::<Vec<_>>()
                .join("、");
            ApiError::bad_request(
                "unknown_root",
                format!("未知的目录根：{key}（可用：{keys}）"),
            )
        })
}

/// `GET /api/storage/tree`
pub async fn tree(
    State(state): State<AppState>,
    session: Session,
    Query(query): Query<TreeQuery>,
) -> Result<Json<Value>, ApiError> {
    ensure_admin(&session)?;
    let roots = browse_roots(&state).await;
    let root_key = query
        .root
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .unwrap_or(DEFAULT_ROOT_KEY);
    let selected = pick_root(&roots, root_key)?;
    let root = selected.path.clone();
    if selected.writable {
        fs::create_dir_all(&root).map_err(|err| {
            ApiError::internal(format!("托管目录不可用：{err}（{}）", root.display()))
        })?;
    }

    let rel = query.path.unwrap_or_default();
    // 授权目录可能已被撤销授权，共享卷也可能没挂载：这时不再整体报错，
    // 仍然把可选根列表返回，用户可以立刻在下拉里换一个根继续浏览。
    let root_missing = !root.is_dir();
    let mut entries = Vec::new();
    if !root_missing {
        let target = resolve_rel(&root, &rel)?;

        let read_dir = fs::read_dir(&target).map_err(|err| {
            ApiError::bad_request(
                "storage_unreadable",
                format!("目录无法读取：{err}（{}）", target.display()),
            )
        })?;

        for item in read_dir.flatten() {
            if entries.len() >= MAX_ENTRIES {
                break;
            }
            let name = item.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let meta = match item.metadata() {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            let child_rel = join_rel(&rel, &name);
            let is_dir = meta.is_dir();
            // 绝对路径用于「服务器目录导入」直接回填：导入接口只接受服务器绝对路径，
            // 早期前端把相对路径填进去，选中后必然导入失败。
            let abs_path = item.path().display().to_string();
            let (is_site_root, child_count) = if is_dir {
                let has_index = INDEX_FILES
                    .iter()
                    .any(|name| item.path().join(name).is_file());
                let count = fs::read_dir(item.path())
                    .map(|dir| dir.flatten().count())
                    .unwrap_or(0);
                (has_index, count as i64)
            } else {
                (false, 0)
            };
            entries.push(json!({
                "name": name,
                "path": child_rel,
                "abs_path": abs_path,
                "kind": if is_dir { "dir" } else { "file" },
                "size": if is_dir { 0 } else { meta.len() as i64 },
                "modified": modified_secs(&meta),
                "is_site_root": is_site_root,
                "child_count": child_count,
            }));
        }

        // 目录优先、同类按名称自然序（忽略大小写），保证浏览顺序稳定。
        entries.sort_by(|a, b| {
            let a_dir = a["kind"] == "dir";
            let b_dir = b["kind"] == "dir";
            b_dir.cmp(&a_dir).then_with(|| {
                let an = a["name"].as_str().unwrap_or_default().to_lowercase();
                let bn = b["name"].as_str().unwrap_or_default().to_lowercase();
                an.cmp(&bn)
            })
        });
    }

    Ok(json_ok(json!({
        "root": root.display().to_string(),
        "root_key": selected.key,
        "root_label": selected.label,
        "root_writable": selected.writable,
        "roots": roots.iter().map(BrowseRoot::to_json).collect::<Vec<_>>(),
        "path": rel.replace('\\', "/"),
        "parent": parent_rel(&rel),
        "entries": entries,
        "truncated": entries.len() >= MAX_ENTRIES,
        // 根目录当前不可用（未挂载 / 授权已撤销），前端给出提示而不是空白页。
        "missing": root_missing,
    })))
}

/// `GET /api/storage/paths`：返回各数据目录的真实绝对路径与用途。
///
/// 目录以后台设置 `hosting.data_root` / `backup.dir` 为准，未设置时按默认表达式
/// 展开（`${APPSHARE}`、`${APPSHARE}/backups`），因此这里同时展示
/// 「表达式」和「解析后的真实路径」，让用户在卷号不同的机器上一眼看清落点。
pub async fn paths(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<Value>, ApiError> {
    ensure_admin(&session)?;
    let dirs = crate::paths::resolve(&state).await;
    let flat = crate::store::settings::load(&state.db).await?;
    let data_raw = crate::paths::normalize_expression(
        flat.get(crate::paths::DATA_ROOT_KEY)
            .map(String::as_str)
            .unwrap_or_default(),
    );
    let backup_raw = crate::paths::normalize_expression(
        flat.get(crate::paths::BACKUP_DIR_KEY)
            .map(String::as_str)
            .unwrap_or_default(),
    );
    let backup_dir = crate::paths::resolve_backup_with(&backup_raw, &state);
    let vol = dirs.vol.clone().or_else(crate::paths::detect_vol);
    let volumes: Vec<String> = crate::paths::list_volumes()
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    let data_expression = if data_raw.trim().is_empty() {
        crate::paths::DEFAULT_DATA_ROOT_VAR.to_owned()
    } else {
        data_raw.clone()
    };
    let backup_expression = if backup_raw.trim().is_empty() {
        crate::paths::DEFAULT_BACKUP_VAR.to_owned()
    } else {
        backup_raw.clone()
    };
    Ok(json_ok(json!({
        "data_root": absolute(Path::new(&dirs.data_root_display())),
        "data_root_source": if dirs.is_custom() { "settings" } else { "default" },
        "data_root_expression": data_expression,
        "data_root_value": data_raw,
        "data_root_is_default": data_raw.trim().is_empty(),
        // 站点元信息与后台设置都保存在这个数据库文件里，便于用户直接备份或迁移。
        "db_file": absolute(state.db.path()),
        // 数据库类型与版本：界面上「数据目录」下方直接展示，排障时不用再登机器看。
        "database": database_info(&state).await?,
        "sites_dir": absolute(&dirs.sites_dir),
        "zips_dir": absolute(&dirs.zips_dir),
        "backup_dir": absolute(&backup_dir),
        "backup_expression": backup_expression,
        "backup_value": backup_raw,
        "backup_is_default": backup_raw.trim().is_empty(),
        "vol": vol.as_ref().map(|path| path.display().to_string()),
        "vol_detected": vol.is_some(),
        "volumes": volumes,
        // 飞牛「应用设置 → 授权目录」下发的路径。这里原样展示，便于排查
        // 「授权了却在那台机器的服务器目录里看不到」这类问题：
        // 空数组说明平台没有下发 TRIM_DATA_ACCESSIBLE_PATHS，不是 OneSite 过滤掉了。
        "authorized_dirs": crate::paths::accessible_dirs()
            .iter()
            .map(|path| json!({
                "path": path.display().to_string(),
                "exists": path.is_dir(),
            }))
            .collect::<Vec<_>>(),
        "variables": [
            {"name": "${VOL}", "desc": "存储卷根，例如 /vol1、/vol2（取自 TRIM_APPDEST_VOL）"},
            {"name": "${APPSHARE}", "desc": "应用共享目录，即 /vol{n}/@appshare/OneSite（飞牛「我的应用数据/OneSite」）"},
            {"name": "${APPSHARE_ROOT}", "desc": "卷内共享根，即 /vol{n}/@appshare"},
            {"name": "${APPDATA}", "desc": "应用数据目录 /vol{n}/@appdata/onesite（TRIM_PKGVAR，升级保留）"},
            {"name": "${APPDEST}", "desc": "应用安装目录 /vol{n}/@appcenter/onesite（TRIM_APPDEST，升级替换）"},
            {"name": "${APPHOME}", "desc": "用户数据目录 /vol{n}/@apphome/onesite（TRIM_PKGHOME，升级保留）"}
        ],
        "notes": [
            "站点静态文件解压在 <数据目录>/sites/<站点标识>/ 下，通过 /s/<站点标识>/ 对外提供。",
            "导入的原始 zip 在 <数据目录>/zips/<站点标识>.zip（关闭「保留原始 zip」后不再留存）。",
            "数据库备份快照保存在 <备份目录> 下，可在「后台 - 备份」创建、下载、恢复。",
            "数据目录与备份目录都在本页统一修改，可直接写 ${APPSHARE} 这类带变量的路径；留空即用默认变量，装在不同卷号的机器上自动展开。",
            "飞牛「应用设置 → 授权目录」里授权过的目录会作为只读根出现在「导入站点 → 服务器目录」的根目录下拉中；下拉里没有，说明平台没有下发授权路径。"
        ],
    })))
}

/// 数据库类型与版本信息：引擎名、SQLite 库版本、驱动版本、schema 版本与文件体积。
///
/// 前端「数据目录」下方据此展示「SQLite 3.x / schema v8」这类信息，
/// 排障时无需登录机器执行 PRAGMA 也能确认库版本是否与程序匹配。
async fn database_info(state: &AppState) -> Result<Value, ApiError> {
    let schema_version = state.db.schema_version().await?;
    let file = absolute(state.db.path());
    let size_bytes = std::fs::metadata(state.db.path())
        .map(|meta| meta.len())
        .unwrap_or(0);
    Ok(json!({
        "engine": "SQLite",
        // rusqlite::version() 返回链接进来的 SQLite 库版本（运行时真实生效的版本）。
        "sqlite_version": rusqlite::version(),
        // 驱动：Rust 侧统一用 rusqlite（bundled SQLite），这里只标注驱动名。
        "driver": "rusqlite",
        "schema_version": schema_version,
        "file": file,
        "size_bytes": size_bytes,
    }))
}

/// 相对路径按工作目录补全成绝对路径（仅用于展示）。
fn absolute(path: &Path) -> String {
    let resolved = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    resolved.display().to_string()
}

/// `GET /api/storage/summary`
pub async fn summary(
    State(state): State<AppState>,
    session: Session,
) -> Result<Json<Value>, ApiError> {
    ensure_admin(&session)?;
    let root = crate::paths::resolve(&state).await.sites_dir;
    let mut dirs = 0i64;
    let mut files = 0i64;
    let mut bytes = 0i64;
    let mut site_roots = 0i64;
    let mut truncated = false;

    let mut stack = vec![root.clone()];
    let mut visited = 0usize;
    while let Some(dir) = stack.pop() {
        if visited >= MAX_WALK {
            truncated = true;
            break;
        }
        let read_dir = match fs::read_dir(&dir) {
            Ok(read_dir) => read_dir,
            Err(_) => continue,
        };
        let mut has_index = false;
        for item in read_dir.flatten() {
            visited += 1;
            if visited >= MAX_WALK {
                truncated = true;
                break;
            }
            let name = item.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let meta = match item.metadata() {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            if meta.is_dir() {
                dirs += 1;
                stack.push(item.path());
            } else {
                files += 1;
                bytes += meta.len() as i64;
                if INDEX_FILES.contains(&name.as_str()) {
                    has_index = true;
                }
            }
        }
        if has_index {
            site_roots += 1;
        }
    }

    Ok(json_ok(json!({
        "root": root.display().to_string(),
        "dirs": dirs,
        "files": files,
        "bytes": bytes,
        "site_roots": site_roots,
        "truncated": truncated,
    })))
}

/// 把相对路径安全地解析到根目录之下。
fn resolve_rel(root: &Path, rel: &str) -> Result<PathBuf, ApiError> {
    let mut target = root.to_path_buf();
    for part in split_rel(rel)? {
        target.push(part);
    }
    let canonical_root = root
        .canonicalize()
        .map_err(|err| ApiError::internal(format!("托管目录不可用：{err}")))?;
    let canonical = target
        .canonicalize()
        .map_err(|_| ApiError::bad_request("storage_not_found", format!("目录不存在：{rel}")))?;
    if !canonical.starts_with(&canonical_root) {
        return Err(ApiError::forbidden("目标目录超出数据目录范围"));
    }
    if !canonical.is_dir() {
        return Err(ApiError::bad_request(
            "storage_not_dir",
            format!("目标不是目录：{rel}"),
        ));
    }
    Ok(canonical)
}

/// 拆分并校验相对路径片段。
fn split_rel(rel: &str) -> Result<Vec<String>, ApiError> {
    let normalized = rel.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(ApiError::bad_request(
            "invalid_path",
            "路径必须是相对数据目录的相对路径",
        ));
    }
    // 借 Path 组件做一次规范遍历，直接拦掉盘符、根与父级跳转。
    let mut parts = Vec::new();
    for component in Path::new(&normalized).components() {
        match component {
            Component::Normal(segment) => parts.push(segment.to_string_lossy().to_string()),
            Component::CurDir => {}
            _ => {
                return Err(ApiError::bad_request(
                    "invalid_path",
                    "路径中不允许出现 `..`、盘符或根目录",
                ))
            }
        }
    }
    Ok(parts)
}

/// 拼接父子相对路径（统一使用 `/`）。
fn join_rel(parent: &str, name: &str) -> String {
    let parent = parent.replace('\\', "/");
    let trimmed = parent.trim_matches('/');
    if trimmed.is_empty() {
        name.to_owned()
    } else {
        format!("{trimmed}/{name}")
    }
}

/// 计算父级相对路径，根目录返回 `null`。
fn parent_rel(rel: &str) -> Option<String> {
    let normalized = rel.replace('\\', "/");
    let trimmed = normalized.trim_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.rsplit_once('/') {
        Some((parent, _)) => Some(parent.to_owned()),
        None => Some(String::new()),
    }
}

/// 修改时间（Unix 秒），不可用时返回 0。
fn modified_secs(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}
