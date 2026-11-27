//! 2.x `data/db.json` → SQLite 数据迁移（P4）。
//!
//! 设计要点：
//! 1. **先备份再读**：读到的文件立刻重命名为 `db.json.bak-<时间戳>`，之后只读备份，
//!    原始数据永远保留在磁盘上，出问题可人工回滚。
//! 2. **幂等**：`legacy_imports.digest`（内容 SHA-256）拦住「同一份文件导入两次」；
//!    即使换成另一份内容重叠的 db.json，分类按名称、用户按用户名、设置按 key、
//!    站点按 `(title, url)` 逐行去重，不会产生重复记录。
//! 3. **原样保留**：站点 `slug` / 图标 / 站点目录一律不改，托管链接 `/s/{slug}/` 继续可用；
//!    仅当 slug 本身非法（含中文、大写混排等不满足 3.0 规则）时降级为「仅门户链接」并告警。
//! 4. **口令**：2.x 的 `pbkdf2$...` 哈希 3.0 可校验，直接复用，用户无需重置；
//!    无法识别的哈希保留记录但标记 `must_change_password = 1`，由管理员重置。
//!
//! 迁移只做 `INSERT`/`UPDATE`，从不 `DELETE`，也不触碰 2.x 目录内的任何文件（除本次备份改名）。

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use onesite_core::error::CoreError;
use onesite_core::legacy_hash;
use onesite_core::model::{now_unix, unix_to_day, Role};
use onesite_core::password;
use onesite_core::validate;
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::{Map, Value};
use time::OffsetDateTime;
use tracing::{info, warn};

use crate::store::DbResultExt;

/// 单类数据的导入计数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Section {
    /// 新写入的条数。
    pub inserted: usize,
    /// 已存在、直接复用的条数（幂等去重命中）。
    pub reused: usize,
    /// 因数据不合法而跳过的条数。
    pub skipped: usize,
}

/// 数据总量快照，用于迁移前后对比。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Totals {
    pub categories: i64,
    pub users: i64,
    pub sites: i64,
    pub settings: i64,
    pub clicks: i64,
}

/// 一次导入的完整结果，既用于日志也用于 `--import-legacy` 的 JSON 输出。
#[derive(Debug, Clone, Default, Serialize)]
pub struct ImportReport {
    /// 迁移源文件路径。
    pub source: String,
    /// 备份文件路径（成功改名后才有值）。
    pub backup: Option<String>,
    /// 源文件内容指纹（SHA-256）。
    pub digest: String,
    /// 2.x 的 `version` 字段（缺失时为 `None`）。
    pub legacy_version: Option<i64>,
    /// 本次是否被幂等规则拦下、未做任何改动。
    pub skipped: bool,
    /// 跳过原因。
    pub skip_reason: Option<String>,
    pub categories: Section,
    pub users: Section,
    pub sites: Section,
    pub settings_imported: usize,
    pub settings_skipped: usize,
    /// 2.x 里存在但 3.0 没有对应键、被明确忽略的设置项。
    pub settings_unmapped: Vec<String>,
    /// 由历史累计点击数还原成当日统计的站点数。
    pub clicks_imported: usize,
    /// 导入后 `click_stats.hits` 的总和。
    pub click_total: i64,
    /// 带有效 slug（可作为静态站点托管）的站点数。
    pub hosted_sites: usize,
    /// 需要管理员重置口令的用户名。
    pub users_need_reset: Vec<String>,
    /// 数据层面的告警（角色降级、slug 非法、分类缺失等）。
    pub warnings: Vec<String>,
    /// 迁移说明（固定提示，便于前台展示）。
    pub notes: Vec<String>,
    /// 导入前：2.x 文件里的条数。
    pub legacy_totals: Totals,
    /// 导入后：数据库里的条数。
    pub imported_totals: Totals,
}

impl ImportReport {
    /// 迁移前后条数对比的一行摘要，供启动日志与命令行输出复用。
    pub fn compare_line(&self) -> String {
        format!(
            "分类 {}→{} / 用户 {}→{} / 站点 {}→{} / 设置 {}→{} / 点击 {}→{}",
            self.legacy_totals.categories,
            self.imported_totals.categories,
            self.legacy_totals.users,
            self.imported_totals.users,
            self.legacy_totals.sites,
            self.imported_totals.sites,
            self.legacy_totals.settings,
            self.imported_totals.settings,
            self.legacy_totals.clicks,
            self.imported_totals.clicks,
        )
    }
}

/// 2.x 设置项 → 3.0 设置键的映射表。
///
/// 3.0 的设置采用 `分组.名称` 扁平存储，2.x 是驼峰单层 key，
/// 这里只搬运语义等价的项，无法对应的（如 `autoscan`、`iconMode`）明确忽略。
const SETTING_MAP: &[(&str, &str)] = &[
    ("title", "general.site_name"),
    ("subtitle", "general.site_description"),
    ("footer", "general.footer"),
    ("logo", "appearance.logo"),
    ("theme", "appearance.theme"),
];

/// 导入成功写入的固定说明。
const IMPORT_NOTES: &[&str] = &[
    "站点 slug、图标与站点目录均按原值保留，/s/{slug}/ 托管链接不受影响",
    "2.x 只保存站点累计点击数，已按导入当日还原为 click_stats 的一条汇总记录",
    "旧版会话（Cookie）不迁移，升级后需重新登录一次",
];

/// 执行一次导入。
///
/// - `source`：2.x 的 `db.json` 路径；
/// - `sites_dir`：3.0 的站点目录，仅用于统计「哪些 slug 有真实目录」，不参与写入。
pub fn import_file(
    conn: &mut Connection,
    source: &Path,
    sites_dir: Option<&Path>,
) -> Result<ImportReport, CoreError> {
    let bytes = fs::read(source).map_err(|err| {
        CoreError::Validation(format!("读取迁移源 {} 失败：{err}", source.display()))
    })?;
    let digest = legacy_hash::sha256_hex(&bytes);

    let mut report = ImportReport {
        source: source.display().to_string(),
        digest: digest.clone(),
        ..ImportReport::default()
    };
    report.notes = IMPORT_NOTES.iter().map(|note| (*note).to_owned()).collect();

    if let Some(reason) = already_imported(conn, &digest)? {
        report.skipped = true;
        report.skip_reason = Some(reason);
        report.imported_totals = totals(conn)?;
        info!(source = %report.source, "db.json 内容指纹已存在，跳过重复导入");
        return Ok(report);
    }

    // 先改名再解析：即使后续解析失败，原始文件也已安全落到 .bak 备份里。
    let backup = next_backup_path(source, now_unix());
    fs::rename(source, &backup).map_err(|err| {
        CoreError::Validation(format!(
            "备份 {} → {} 失败：{err}",
            source.display(),
            backup.display()
        ))
    })?;
    report.backup = Some(backup.display().to_string());
    info!(backup = %backup.display(), "已将 db.json 重命名为备份文件");

    let text = fs::read_to_string(&backup).map_err(|err| {
        CoreError::Validation(format!("读取备份 {} 失败：{err}", backup.display()))
    })?;
    let root: Value = serde_json::from_str(&text).map_err(|err| {
        CoreError::Validation(format!(
            "解析 {} 失败（文件已备份为 {}）：{err}",
            source.display(),
            backup.display()
        ))
    })?;
    let object = root
        .as_object()
        .ok_or_else(|| CoreError::Validation("db.json 顶层必须是 JSON 对象".to_owned()))?;
    if object.is_empty() {
        return Err(CoreError::Validation(
            "db.json 是空对象，未发现可迁移的数据".to_owned(),
        ));
    }

    report.legacy_version = object.get("version").and_then(Value::as_i64);
    report.legacy_totals = legacy_totals(object);

    let now = now_unix();
    let tx = conn.transaction().db()?;

    let categories = import_categories(&tx, object, &mut report, now)?;
    import_users(&tx, object, &mut report, now)?;
    let new_site_ids = import_sites(&tx, object, &mut report, now, &categories, sites_dir)?;
    import_settings(&tx, object, &mut report, now)?;
    if !report.settings_unmapped.is_empty() {
        report.notes.push(format!(
            "以下 2.x 设置项在 3.0 没有对应键，已明确忽略：{}",
            report.settings_unmapped.join("、")
        ));
    }
    import_clicks(&tx, object, &mut report, now, &new_site_ids)?;

    let summary = serde_json::to_string(&serde_json::json!({
        "categories": report.categories,
        "users": report.users,
        "sites": report.sites,
        "settings_imported": report.settings_imported,
        "settings_skipped": report.settings_skipped,
        "clicks_imported": report.clicks_imported,
        "users_need_reset": report.users_need_reset,
    }))
    .unwrap_or_default();
    tx.execute(
        "INSERT OR REPLACE INTO legacy_imports (source, digest, imported_at, summary)
         VALUES (?1, ?2, ?3, ?4)",
        params![report.source, digest, now, summary],
    )
    .db()?;

    tx.commit().db()?;

    report.imported_totals = totals(conn)?;
    report.click_total = report.imported_totals.clicks;
    info!(
        source = %report.source,
        backup = %backup.display(),
        comparison = %report.compare_line(),
        "2.x 数据迁移完成"
    );
    Ok(report)
}

/// 首启自动迁移：仅当 `data_dir/db.json` 存在且数据库里还没有任何用户时才执行。
///
/// 返回 `None` 表示「没有可迁移的 db.json」；返回 `Some(report)` 无论成功与否都带说明，
/// 由调用方决定如何打印。
pub fn auto_import(
    conn: &mut Connection,
    data_dir: &Path,
    sites_dir: Option<&Path>,
) -> Result<Option<ImportReport>, CoreError> {
    let legacy = data_dir.join("db.json");
    if !legacy.is_file() {
        return Ok(None);
    }
    let user_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))
        .db()?;
    if user_count > 0 {
        warn!(
            path = %legacy.display(),
            "检测到 2.x 的 db.json，但数据库中已有用户，自动迁移已跳过（如需导入请执行 --import-legacy）"
        );
        return Ok(Some(ImportReport {
            source: legacy.display().to_string(),
            skipped: true,
            skip_reason: Some(
                "数据库中已有用户数据，为避免覆盖现有账号，首启自动迁移已跳过".to_owned(),
            ),
            ..ImportReport::default()
        }));
    }
    info!(path = %legacy.display(), "检测到 2.x 的 db.json，开始自动迁移");
    import_file(conn, &legacy, sites_dir).map(Some)
}

fn already_imported(conn: &Connection, digest: &str) -> Result<Option<String>, CoreError> {
    let existing: Option<(String, i64)> = conn
        .query_row(
            "SELECT source, imported_at FROM legacy_imports WHERE digest = ?1",
            params![digest],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
        )
        .ok();
    Ok(existing.map(|(source, imported_at)| {
        format!("同一份 db.json（{source}）已于 {imported_at} 导入过，本次不做任何改动")
    }))
}

/// `db.json` → `db.json.bak-<时间戳>`；同名已存在时追加序号，绝不覆盖。
fn next_backup_path(source: &Path, now: i64) -> PathBuf {
    let file_name = source
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "db.json".to_owned());
    let stamp = OffsetDateTime::from_unix_timestamp(now)
        .map(|moment| {
            format!(
                "{:04}{:02}{:02}-{:02}{:02}{:02}",
                moment.year(),
                u8::from(moment.month()),
                moment.day(),
                moment.hour(),
                moment.minute(),
                moment.second()
            )
        })
        .unwrap_or_else(|_| "unknown".to_owned());

    let mut candidate = source.with_file_name(format!("{file_name}.bak-{stamp}"));
    let mut index = 1;
    while candidate.exists() {
        candidate = source.with_file_name(format!("{file_name}.bak-{stamp}-{index}"));
        index += 1;
    }
    candidate
}

/// 2.x 分类的两种引用方式对照表。
///
/// 2.x 的站点用 `category` 字段存的是**分类 id**（如 `c_media`，见 OneSite.java 的
/// `firstCategoryId()` / `findById(categories(), catId)`），而分类名只是展示用；
/// 早期手写导出里也有直接用名字的，因此这里两种键都保留，解析时优先 id。
#[derive(Debug, Default)]
struct CategoryIndex {
    by_id: HashMap<String, i64>,
    by_name: HashMap<String, i64>,
}

impl CategoryIndex {
    fn resolve(&self, raw: &str) -> Option<i64> {
        self.by_id
            .get(raw)
            .or_else(|| self.by_name.get(raw))
            .copied()
    }
}

fn import_categories(
    tx: &rusqlite::Transaction<'_>,
    object: &Map<String, Value>,
    report: &mut ImportReport,
    now: i64,
) -> Result<CategoryIndex, CoreError> {
    let mut categories = CategoryIndex::default();
    let mut seen: HashSet<String> = HashSet::new();

    for (index, item) in array_of(object, "categories").iter().enumerate() {
        let Some(entry) = item.as_object() else {
            report.categories.skipped += 1;
            report
                .warnings
                .push(format!("分类第 {} 项不是对象，已跳过", index + 1));
            continue;
        };
        let name = text_of(entry, "name");
        if name.is_empty() {
            report.categories.skipped += 1;
            report
                .warnings
                .push(format!("分类第 {} 项缺少 name，已跳过", index + 1));
            continue;
        }
        let legacy_id = text_of(entry, "id");
        if !seen.insert(name.clone()) {
            report.categories.reused += 1;
            if let Some(id) = find_category_id(tx, &name)? {
                categories.by_name.insert(name, id);
                if !legacy_id.is_empty() {
                    categories.by_id.insert(legacy_id, id);
                }
            }
            continue;
        }

        if let Some(id) = find_category_id(tx, &name)? {
            categories.by_name.insert(name, id);
            if !legacy_id.is_empty() {
                categories.by_id.insert(legacy_id, id);
            }
            report.categories.reused += 1;
            continue;
        }

        let icon = text_of(entry, "icon");
        let sort_order = int_of(entry, "sort").unwrap_or(index as i64);
        tx.execute(
            "INSERT INTO categories (name, icon, sort_order, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![name, icon, sort_order, now],
        )
        .db()?;
        let id = tx.last_insert_rowid();
        categories.by_name.insert(name, id);
        if !legacy_id.is_empty() {
            categories.by_id.insert(legacy_id, id);
        }
        report.categories.inserted += 1;
    }
    Ok(categories)
}

fn find_category_id(tx: &rusqlite::Transaction<'_>, name: &str) -> Result<Option<i64>, CoreError> {
    match tx.query_row(
        "SELECT id FROM categories WHERE name = ?1",
        params![name],
        |row| row.get::<_, i64>(0),
    ) {
        Ok(id) => Ok(Some(id)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(err) => Err(CoreError::Db(format!("查询分类失败：{err}"))),
    }
}

fn import_users(
    tx: &rusqlite::Transaction<'_>,
    object: &Map<String, Value>,
    report: &mut ImportReport,
    now: i64,
) -> Result<(), CoreError> {
    let mut seen: HashSet<String> = HashSet::new();

    for (index, item) in array_of(object, "users").iter().enumerate() {
        let Some(entry) = item.as_object() else {
            report.users.skipped += 1;
            report
                .warnings
                .push(format!("用户第 {} 项不是对象，已跳过", index + 1));
            continue;
        };
        let username = text_of(entry, "username");
        if username.is_empty() {
            report.users.skipped += 1;
            report
                .warnings
                .push(format!("用户第 {} 项缺少 username，已跳过", index + 1));
            continue;
        }
        if !seen.insert(username.clone()) {
            report.users.reused += 1;
            report.warnings.push(format!(
                "用户名 {username} 在 db.json 中重复出现，已按第一条处理"
            ));
            continue;
        }
        if user_exists(tx, &username)? {
            report.users.reused += 1;
            info!(username = %username, "用户已存在，保留现有账号");
            continue;
        }

        let legacy_role = text_of(entry, "role").to_ascii_lowercase();
        let role = match legacy_role.as_str() {
            "admin" | "owner" | "superadmin" => Role::Admin,
            "" => Role::User,
            other => {
                if other != "user" {
                    report.warnings.push(format!(
                        "用户 {username} 的角色 `{other}` 在 3.0 中没有对应档位，已降级为普通成员"
                    ));
                }
                Role::User
            }
        };

        // 2.x 的真实字段名是 `pass`（见 OneSite.java 的 hashPw 写入），
        // 同时兼容早期样例或第三方导出里可能出现的 `passwordHash`。
        let raw_hash = {
            let primary = text_of(entry, "pass");
            if primary.is_empty() {
                text_of(entry, "passwordHash")
            } else {
                primary
            }
        };
        let (password_hash, must_change) = if password::is_usable_hash(&raw_hash) {
            (raw_hash, 0)
        } else {
            report.users_need_reset.push(username.clone());
            report.warnings.push(format!(
                "用户 {username} 的口令哈希无法被 3.0 校验，已标记为需重置口令"
            ));
            (RESET_REQUIRED_HASH.to_owned(), 1)
        };

        let created_at = parse_legacy_timestamp(&text_of(entry, "createdAt")).unwrap_or(now);
        tx.execute(
            "INSERT INTO users (username, password_hash, role, must_change_password, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![username, password_hash, role.as_str(), must_change, created_at],
        )
        .db()?;
        report.users.inserted += 1;
    }
    Ok(())
}

/// 占位哈希：任何口令都无法通过校验，且能被 `is_usable_hash` 判为不可用。
const RESET_REQUIRED_HASH: &str = "!reset-required";

fn user_exists(tx: &rusqlite::Transaction<'_>, username: &str) -> Result<bool, CoreError> {
    match tx.query_row(
        "SELECT 1 FROM users WHERE username = ?1",
        params![username],
        |row| row.get::<_, i64>(0),
    ) {
        Ok(_) => Ok(true),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(false),
        Err(err) => Err(CoreError::Db(format!("查询用户失败：{err}"))),
    }
}

fn import_sites(
    tx: &rusqlite::Transaction<'_>,
    object: &Map<String, Value>,
    report: &mut ImportReport,
    now: i64,
    categories: &CategoryIndex,
    sites_dir: Option<&Path>,
) -> Result<HashSet<i64>, CoreError> {
    let mut used_slugs: HashSet<String> = HashSet::new();
    // 只返回「本次新建」的站点 id：已存在的站点其点击量早已随首次导入写入，
    // 再累加会导致重复导入时点击数虚增。
    let mut inserted_ids: HashSet<i64> = HashSet::new();

    for (index, item) in array_of(object, "sites").iter().enumerate() {
        let Some(entry) = item.as_object() else {
            report.sites.skipped += 1;
            report
                .warnings
                .push(format!("站点第 {} 项不是对象，已跳过", index + 1));
            continue;
        };
        let title = text_of(entry, "name");
        let url = text_of(entry, "url");
        if title.is_empty() || url.is_empty() {
            report.sites.skipped += 1;
            report
                .warnings
                .push(format!("站点第 {} 项缺少 name 或 url，已跳过", index + 1));
            continue;
        }
        if site_exists(tx, &title, &url)? {
            report.sites.reused += 1;
            continue;
        }

        // slug 原样保留：只做合法性判定，不做大小写或命名风格改写，
        // 否则会与磁盘上已有的 sites_dir/{slug} 目录错配。
        let raw_slug = text_of(entry, "slug");
        let slug = match normalize_legacy_slug(&raw_slug) {
            Ok(value) if used_slugs.contains(&value) => {
                report.warnings.push(format!(
                    "站点 {title} 的 slug `{value}` 与前面站点重复，已改为仅门户链接"
                ));
                None
            }
            Ok(value) => {
                used_slugs.insert(value.clone());
                Some(value)
            }
            Err(reason) => {
                if !raw_slug.is_empty() {
                    report.warnings.push(format!(
                        "站点 {title} 的 slug `{raw_slug}` 不满足 3.0 规则（{reason}），已降级为仅门户链接"
                    ));
                }
                None
            }
        };

        // 2.x 存的是分类 id，历史上也有手写导出写分类名，两种都尝试解析。
        let category_raw = text_of(entry, "category");
        let category_id = if category_raw.is_empty() {
            None
        } else {
            match categories.resolve(&category_raw) {
                Some(id) => Some(id),
                None => {
                    report.warnings.push(format!(
                        "站点 {title} 引用的分类 `{category_raw}` 不存在，已设为未分类"
                    ));
                    None
                }
            }
        };

        let icon_url = text_of(entry, "icon");
        let description = text_of(entry, "desc");
        let sort_order = int_of(entry, "sort").unwrap_or(index as i64);
        // 2.x 用 `featured` 表示门户置顶；`pinned` 仅为兼容旧样例。
        let is_pinned = bool_of(entry, "pinned")
            .or_else(|| bool_of(entry, "featured"))
            .unwrap_or(false);
        let is_visible = bool_of(entry, "visible").unwrap_or(true);
        let click_count = int_of(entry, "clicks").unwrap_or(0).max(0);
        let created_at = parse_legacy_timestamp(&text_of(entry, "createdAt")).unwrap_or(now);

        tx.execute(
            "INSERT INTO sites
                (title, url, description, icon_url, category_id, sort_order,
                 is_pinned, is_visible, click_count, created_at, updated_at, slug)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10, ?11)",
            params![
                title,
                url,
                description,
                icon_url,
                category_id,
                sort_order,
                i64::from(is_pinned),
                i64::from(is_visible),
                click_count,
                created_at,
                slug,
            ],
        )
        .db()?;
        inserted_ids.insert(tx.last_insert_rowid());

        if let (Some(slug), Some(root)) = (&slug, sites_dir) {
            if root.join(slug).is_dir() {
                report.hosted_sites += 1;
            } else {
                report.warnings.push(format!(
                    "站点 {title} 的 slug `{slug}` 尚未在 {} 下找到同名目录，/s/{slug}/ 会在目录补齐后生效",
                    root.display()
                ));
            }
        } else if slug.is_some() {
            report.hosted_sites += 1;
        }

        report.sites.inserted += 1;
    }
    Ok(inserted_ids)
}

/// 站点 slug 的原样校验：合法则返回原字符串，非法则给出原因。
fn normalize_legacy_slug(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        return Err("为空".to_owned());
    }
    validate::normalize_slug(trimmed)
        .map(|_| trimmed.to_owned())
        .map_err(|err| err.to_string())
}

fn site_exists(tx: &rusqlite::Transaction<'_>, title: &str, url: &str) -> Result<bool, CoreError> {
    match tx.query_row(
        "SELECT 1 FROM sites WHERE title = ?1 AND url = ?2",
        params![title, url],
        |row| row.get::<_, i64>(0),
    ) {
        Ok(_) => Ok(true),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(false),
        Err(err) => Err(CoreError::Db(format!("查询站点失败：{err}"))),
    }
}

fn import_settings(
    tx: &rusqlite::Transaction<'_>,
    object: &Map<String, Value>,
    report: &mut ImportReport,
    now: i64,
) -> Result<(), CoreError> {
    let Some(settings) = object.get("settings").and_then(Value::as_object) else {
        return Ok(());
    };

    // 2.x 里存在但 3.0 没有对应键的设置项（如 autoscan / iconMode）如实登记，
    // 避免运维误以为设置已全部迁移。
    for legacy_key in settings.keys() {
        if !SETTING_MAP
            .iter()
            .any(|entry| entry.0 == legacy_key.as_str())
        {
            report.settings_unmapped.push(legacy_key.clone());
        }
    }

    for (legacy_key, target) in SETTING_MAP {
        let Some(value) = settings.get(*legacy_key) else {
            continue;
        };
        let text = match value {
            Value::String(text) => text.trim().to_owned(),
            Value::Bool(flag) => flag.to_string(),
            Value::Number(number) => number.to_string(),
            Value::Null | Value::Array(_) | Value::Object(_) => continue,
        };
        if text.is_empty() {
            continue;
        }
        if setting_exists(tx, target)? {
            report.settings_skipped += 1;
            continue;
        }
        tx.execute(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)",
            params![target, text, now],
        )
        .db()?;
        report.settings_imported += 1;
    }
    Ok(())
}

fn setting_exists(tx: &rusqlite::Transaction<'_>, key: &str) -> Result<bool, CoreError> {
    match tx.query_row(
        "SELECT 1 FROM settings WHERE key = ?1",
        params![key],
        |row| row.get::<_, i64>(0),
    ) {
        Ok(_) => Ok(true),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(false),
        Err(err) => Err(CoreError::Db(format!("查询设置失败：{err}"))),
    }
}

/// 2.x 只有累计点击数，没有按天明细：把累计值落到「导入当天」，
/// 保证总量不丢（首页「今日点击」会在第二天自然归零，历史总量仍可通过 SUM 核对）。
/// 只为 `new_site_ids` 中的新建站点写入，避免重复导入时点击数被反复累加。
fn import_clicks(
    tx: &rusqlite::Transaction<'_>,
    object: &Map<String, Value>,
    report: &mut ImportReport,
    now: i64,
    new_site_ids: &HashSet<i64>,
) -> Result<(), CoreError> {
    let day = unix_to_day(now);
    let mut total: i64 = 0;

    for item in array_of(object, "sites") {
        let Some(entry) = item.as_object() else {
            continue;
        };
        let clicks = int_of(entry, "clicks").unwrap_or(0).max(0);
        if clicks == 0 {
            continue;
        }
        let title = text_of(entry, "name");
        let url = text_of(entry, "url");
        let Some(site_id) = find_site_id(tx, &title, &url)? else {
            continue;
        };
        if !new_site_ids.contains(&site_id) {
            continue;
        }
        tx.execute(
            "INSERT INTO click_stats (site_id, day, hits) VALUES (?1, ?2, ?3)
             ON CONFLICT(site_id, day) DO UPDATE SET hits = hits + ?3",
            params![site_id, day, clicks],
        )
        .db()?;
        total += clicks;
        report.clicks_imported += 1;
    }
    report.click_total = total;
    Ok(())
}

fn find_site_id(
    tx: &rusqlite::Transaction<'_>,
    title: &str,
    url: &str,
) -> Result<Option<i64>, CoreError> {
    match tx.query_row(
        "SELECT id FROM sites WHERE title = ?1 AND url = ?2",
        params![title, url],
        |row| row.get::<_, i64>(0),
    ) {
        Ok(id) => Ok(Some(id)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(err) => Err(CoreError::Db(format!("查询站点失败：{err}"))),
    }
}

/// 读取数据库当前的数据总量。
pub fn totals(conn: &Connection) -> Result<Totals, CoreError> {
    Ok(Totals {
        categories: count(conn, "categories")?,
        users: count(conn, "users")?,
        sites: count(conn, "sites")?,
        settings: count(conn, "settings")?,
        clicks: conn
            .query_row(
                "SELECT COALESCE(SUM(hits), 0) FROM click_stats",
                [],
                |row| row.get::<_, i64>(0),
            )
            .db()?,
    })
}

fn count(conn: &Connection, table: &str) -> Result<i64, CoreError> {
    // `table` 只来自本函数内部的固定字面量，不含外部输入。
    let sql = format!("SELECT COUNT(*) FROM {table}");
    conn.query_row(&sql, [], |row| row.get::<_, i64>(0)).db()
}

/// 2.x 文件里「本应迁入」的条数，用于迁移前后对比。
fn legacy_totals(object: &Map<String, Value>) -> Totals {
    Totals {
        categories: array_of(object, "categories").len() as i64,
        users: array_of(object, "users").len() as i64,
        sites: array_of(object, "sites").len() as i64,
        settings: object
            .get("settings")
            .and_then(Value::as_object)
            .map_or(0, |settings| settings.len() as i64),
        clicks: array_of(object, "sites")
            .iter()
            .filter_map(Value::as_object)
            .map(|entry| int_of(entry, "clicks").unwrap_or(0).max(0))
            .sum(),
    }
}

fn array_of<'a>(object: &'a Map<String, Value>, key: &str) -> &'a [Value] {
    object
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
}

fn text_of(object: &Map<String, Value>, key: &str) -> String {
    match object.get(key) {
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        _ => String::new(),
    }
}

fn int_of(object: &Map<String, Value>, key: &str) -> Option<i64> {
    match object.get(key) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|value| value as i64)),
        Some(Value::String(text)) => text.trim().parse::<i64>().ok(),
        Some(Value::Bool(flag)) => Some(i64::from(*flag)),
        _ => None,
    }
}

fn bool_of(object: &Map<String, Value>, key: &str) -> Option<bool> {
    match object.get(key) {
        Some(Value::Bool(flag)) => Some(*flag),
        Some(Value::Number(number)) => Some(number.as_i64().unwrap_or(0) != 0),
        Some(Value::String(text)) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Some(true),
            "false" | "0" | "no" | "off" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// 解析 2.x 的时间字段：支持 Unix 秒 / 毫秒与 `yyyy-MM-dd HH:mm:ss` 两种形态。
fn parse_legacy_timestamp(raw: &str) -> Option<i64> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(value) = text.parse::<i64>() {
        return Some(normalize_epoch(value));
    }
    let (date_part, time_part) = text.split_once(' ').or_else(|| text.split_once('T'))?;
    let mut date_iter = date_part.split('-');
    let year: i32 = date_iter.next()?.trim().parse().ok()?;
    let month: u8 = date_iter.next()?.trim().parse().ok()?;
    let day: u8 = date_iter.next()?.trim().parse().ok()?;

    let mut time_iter = time_part.trim_end_matches('Z').split(':');
    let hour: u8 = time_iter.next()?.trim().parse().ok()?;
    let minute: u8 = time_iter.next().unwrap_or("0").trim().parse().ok()?;
    let second_text = time_iter.next().unwrap_or("0");
    let second: u8 = second_text
        .split('.')
        .next()
        .unwrap_or("0")
        .trim()
        .parse()
        .ok()?;

    let month = time::Month::try_from(month).ok()?;
    let date = time::Date::from_calendar_date(year, month, day).ok()?;
    let clock = time::Time::from_hms(hour, minute, second).ok()?;
    Some(
        time::PrimitiveDateTime::new(date, clock)
            .assume_utc()
            .unix_timestamp(),
    )
}

fn normalize_epoch(value: i64) -> i64 {
    // 2.x 前端偶尔会用毫秒时间戳，超过 2001 年的秒级值一律按毫秒折算。
    if value > 1_000_000_000_000 {
        value / 1000
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::migrations;

    fn memo_conn() -> Connection {
        let mut conn = Connection::open_in_memory().expect("内存库应可用");
        migrations::migrate(&mut conn).expect("迁移应成功");
        conn
    }

    /// 与 2.x 结构一致的样例 db.json（含中文站点名、私有字段与非法 slug）。
    fn sample_db() -> Value {
        serde_json::json!({
            "version": 2,
            "settings": {
                "title": "我的导航",
                "subtitle": "内部站点集合",
                "footer": "© 2024",
                "logo": "logo.png",
                "theme": "auto",
                "autoscan": true,
                "iconMode": "favicon",
                "showAdminEntry": true
            },
            "categories": [
                { "name": "常用", "icon": "inbox", "sort": 0 },
                { "name": "工作", "icon": "briefcase", "sort": 1 }
            ],
            "users": [
                {
                    "username": "admin",
                    "passwordHash": "pbkdf2$120000$MDEyMzQ1Njc4OWFiY2RlZg==$ML6x4XaogR/t8nc3v9BTbNSUVIuMLa3SlKcHxX9/rvI=",
                    "role": "admin",
                    "createdAt": "2024-03-05 08:09:10"
                },
                {
                    "username": "editor",
                    "passwordHash": "plaintext-or-md5-unknown",
                    "role": "editor",
                    "createdAt": 1710000000
                }
            ],
            "sites": [
                {
                    "name": "文档中心",
                    "url": "https://docs.example.com",
                    "desc": "内部文档",
                    "slug": "docs",
                    "icon": "https://docs.example.com/favicon.ico",
                    "category": "工作",
                    "clicks": 12,
                    "visible": true,
                    "sort": 0,
                    "createdAt": "2024-03-05 08:09:10"
                },
                {
                    "name": "图床",
                    "url": "https://img.example.com",
                    "slug": "图床",
                    "category": "常用",
                    "clicks": 3,
                    "sort": 1
                },
                {
                    "name": "外链站点",
                    "url": "https://plain.example.com",
                    "slug": "",
                    "category": "不存在的分类",
                    "clicks": 0,
                    "visible": false,
                    "sort": 2
                }
            ]
        })
    }

    fn write_sample(dir: &Path) -> PathBuf {
        let path = dir.join("db.json");
        fs::write(&path, serde_json::to_vec_pretty(&sample_db()).unwrap()).expect("写样例失败");
        path
    }

    #[test]
    fn imports_everything_and_renames_source() {
        let dir = tempfile::tempdir().expect("临时目录");
        let sites_dir = dir.path().join("sites");
        fs::create_dir_all(sites_dir.join("docs")).expect("建站点目录");
        let source = write_sample(dir.path());

        let mut conn = memo_conn();
        let report = import_file(&mut conn, &source, Some(&sites_dir)).expect("导入应成功");

        assert!(!report.skipped);
        assert!(!source.exists(), "原始 db.json 应被改名");
        let backup = report.backup.as_ref().expect("应记录备份路径");
        assert!(backup.contains("db.json.bak-"), "备份名格式应带时间戳");
        assert!(Path::new(backup).is_file(), "备份文件应真实存在");

        assert_eq!(report.categories.inserted, 2);
        assert_eq!(report.users.inserted, 2);
        assert_eq!(report.sites.inserted, 3);
        assert_eq!(report.settings_imported, 5);
        assert_eq!(report.settings_skipped, 0);
        assert_eq!(report.clicks_imported, 2);
        assert_eq!(report.click_total, 15);
        assert_eq!(report.hosted_sites, 1, "只有 docs 目录真实存在");
        assert_eq!(report.users_need_reset, vec!["editor".to_owned()]);
        assert_eq!(report.legacy_version, Some(2));

        // slug / 图标原样保留
        let (slug, icon): (Option<String>, String) = conn
            .query_row(
                "SELECT slug, icon_url FROM sites WHERE title = '文档中心'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("应能查到站点");
        assert_eq!(slug.as_deref(), Some("docs"));
        assert_eq!(icon, "https://docs.example.com/favicon.ico");

        // 非法 slug 降级为空
        let invalid_slug: Option<String> = conn
            .query_row("SELECT slug FROM sites WHERE title = '图床'", [], |row| {
                row.get(0)
            })
            .expect("应能查到站点");
        assert_eq!(invalid_slug, None);
        assert!(report.warnings.iter().any(|line| line.contains("图床")));
        assert!(report
            .warnings
            .iter()
            .any(|line| line.contains("角色 `editor`")));

        // 分类关联与不可见站点
        let (category_name, visible): (Option<String>, i64) = conn
            .query_row(
                "SELECT c.name, s.is_visible FROM sites s LEFT JOIN categories c ON c.id = s.category_id
                 WHERE s.title = '文档中心'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("应能查到站点");
        assert_eq!(category_name.as_deref(), Some("工作"));
        assert_eq!(visible, 1);

        // 设置映射到 3.0 的扁平键
        let site_name: String = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'general.site_name'",
                [],
                |row| row.get(0),
            )
            .expect("应有站点名称设置");
        assert_eq!(site_name, "我的导航");
        assert!(report.compare_line().contains("分类 2→2"));

        // 迁移前的原始文件仍在备份里，可回滚
        let backup_text = fs::read_to_string(backup).expect("读取备份");
        assert!(backup_text.contains("我的导航"));
    }

    #[test]
    fn second_import_is_idempotent() {
        let dir = tempfile::tempdir().expect("临时目录");
        let source = write_sample(dir.path());
        let mut conn = memo_conn();

        let first = import_file(&mut conn, &source, None).expect("首次导入");
        assert_eq!(first.sites.inserted, 3);
        let totals_after_first = totals(&conn).expect("统计");

        // 同一份内容再写一次 → 内容指纹命中，直接跳过
        let source = write_sample(dir.path());
        let second = import_file(&mut conn, &source, None).expect("二次导入");
        assert!(second.skipped);
        assert_eq!(second.sites.inserted, 0);
        assert_eq!(second.users.inserted, 0);
        assert!(source.exists(), "跳过的文件不应被改名");
        assert_eq!(totals(&conn).expect("统计"), totals_after_first);

        // 换成内容略有差异的同一批数据（新增一个站点）→ 逐行去重，不产生重复
        let mut changed = sample_db();
        changed["sites"]
            .as_array_mut()
            .expect("sites 是数组")
            .push(serde_json::json!({
                "name": "新站点",
                "url": "https://new.example.com",
                "slug": "new",
                "category": "常用",
                "clicks": 5
            }));
        let source = dir.path().join("db2.json");
        fs::write(&source, serde_json::to_vec(&changed).unwrap()).expect("写第二份");
        let third = import_file(&mut conn, &source, None).expect("三次导入");
        assert_eq!(third.sites.inserted, 1);
        assert_eq!(third.sites.reused, 3);
        assert_eq!(third.users.reused, 2);
        assert_eq!(third.categories.reused, 2);

        let final_totals = totals(&conn).expect("统计");
        assert_eq!(final_totals.sites, 4);
        assert_eq!(final_totals.users, 2);
        assert_eq!(final_totals.categories, 2);
        // 点击量按 (site_id, day) 累加，不会因为重复导入而丢失历史
        assert_eq!(final_totals.clicks, 20);
    }

    #[test]
    fn auto_import_only_runs_on_first_boot() {
        let dir = tempfile::tempdir().expect("临时目录");
        let source = write_sample(dir.path());
        let mut conn = memo_conn();

        let report = auto_import(&mut conn, dir.path(), None)
            .expect("自动迁移应成功")
            .expect("应返回报告");
        assert_eq!(report.sites.inserted, 3);
        assert!(!source.exists());

        // 已有用户 + 又出现 db.json → 跳过，避免覆盖现有账号
        write_sample(dir.path());
        let skipped = auto_import(&mut conn, dir.path(), None)
            .expect("自动迁移应成功")
            .expect("仍应返回报告");
        assert!(skipped.skipped);
        assert!(dir.path().join("db.json").exists());

        // 没有 db.json → None
        fs::remove_file(dir.path().join("db.json")).expect("删除样例");
        assert!(auto_import(&mut conn, dir.path(), None)
            .expect("应成功")
            .is_none());
    }

    #[test]
    fn broken_json_is_backed_up_and_reports_error() {
        let dir = tempfile::tempdir().expect("临时目录");
        let source = dir.path().join("db.json");
        fs::write(&source, b"{ not json").expect("写坏文件");
        let mut conn = memo_conn();

        let error = import_file(&mut conn, &source, None).expect_err("坏 JSON 应报错");
        assert!(error.to_string().contains("解析"));
        assert!(!source.exists(), "解析失败也应保留备份");
        let backups: Vec<_> = fs::read_dir(dir.path())
            .expect("读目录")
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("db.json.bak-")
            })
            .collect();
        assert_eq!(backups.len(), 1);
    }

    #[test]
    fn missing_source_is_rejected() {
        let mut conn = memo_conn();
        let error =
            import_file(&mut conn, Path::new("不存在/db.json"), None).expect_err("缺少文件应报错");
        assert!(error.to_string().contains("读取迁移源"));
    }

    #[test]
    fn legacy_timestamps_and_flags_are_parsed() {
        assert_eq!(
            parse_legacy_timestamp("2024-03-05 08:09:10"),
            Some(1_709_626_150)
        );
        assert_eq!(
            parse_legacy_timestamp("2024-03-05T08:09:10Z"),
            Some(1_709_626_150)
        );
        assert_eq!(parse_legacy_timestamp("1_710_000_000"), None);
        assert_eq!(parse_legacy_timestamp("1710000000000"), Some(1_710_000_000));
        assert_eq!(parse_legacy_timestamp("1710000000"), Some(1_710_000_000));
        assert_eq!(parse_legacy_timestamp(""), None);
        assert_eq!(parse_legacy_timestamp("2024-13-05 08:09:10"), None);

        let object = serde_json::json!({ "visible": "false", "pinned": 1, "clicks": "7" });
        let map = object.as_object().expect("对象");
        assert_eq!(bool_of(map, "visible"), Some(false));
        assert_eq!(bool_of(map, "pinned"), Some(true));
        assert_eq!(int_of(map, "clicks"), Some(7));
        assert_eq!(text_of(map, "missing"), "");
    }

    #[test]
    fn slug_handling_keeps_raw_value() {
        assert_eq!(normalize_legacy_slug("docs"), Ok("docs".to_owned()));
        assert_eq!(normalize_legacy_slug(" Docs/ "), Ok("Docs".to_owned()));
        assert!(normalize_legacy_slug("图床").is_err());
        assert!(normalize_legacy_slug("").is_err());
        assert!(normalize_legacy_slug("admin").is_err(), "保留字应被拒绝");
    }
}
