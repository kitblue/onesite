//! 设置项存取（`key = 分组.名称`，值为纯文本）。
//!
//! 采用「代码内置默认值 + 数据库覆盖」的模式：首次读取时不需要任何初始化，
//! 用户只改自己关心的键，未落库的键始终回落到默认值，便于后续版本演进。

use std::collections::BTreeMap;

use onesite_core::error::CoreError;
use onesite_core::model::now_unix;
use onesite_core::validate;
use rusqlite::params;

use crate::store::{Db, DbResultExt};

/// 允许的设置分组白名单。
pub const GROUPS: &[&str] = &[
    "general",
    "appearance",
    "hosting",
    "backup",
    "portal",
    "security",
    "advanced",
];

/// 内置默认值（键必须落在 [`GROUPS`] 之内）。
pub const DEFAULTS: &[(&str, &str)] = &[
    ("general.site_name", "OneSite"),
    ("general.site_description", "个人导航与站点托管"),
    ("general.icp", ""),
    ("general.footer", ""),
    ("appearance.theme", "auto"),
    ("appearance.accent", "#3b82f6"),
    ("appearance.logo", ""),
    // 图标（站点 / 分类 / Logo）上传的单张大小上限，单位 KB。
    ("appearance.icon_max_kb", "512"),
    ("hosting.index_file", "index.html"),
    ("hosting.spa_fallback", "false"),
    ("hosting.cross_origin_isolation", "false"),
    ("hosting.max_upload_mb", "4096"),
    // 解压限制；0 表示不限制。默认值与 archive 模块的内置上限保持一致。
    ("hosting.unzip_max_file_mb", "256"),
    ("hosting.unzip_max_total_mb", "2048"),
    ("hosting.unzip_max_entries", "5000"),
    ("hosting.keep_zip", "true"),
    // 站点与导入包的存放根目录；留空表示默认表达式 `${APPSHARE}`
    // （即飞牛 `data-share` 目录 `/vol{n}/@appshare/OneSite`，安装时自动创建，
    // 运行期按 `TRIM_DATA_SHARE_PATHS` 解析）。留空即变量，换卷后自动跟随。
    // 目录表达式支持 `${VOL}` / `${APPSHARE}` /
    // `${APPSHARE_ROOT}` / `${APPDATA}` / `${APPDEST}` / `${APPHOME}`，运行时按本机实际卷号展开。
    ("hosting.data_root", ""),
    // 备份导入上限（MB），0 表示不限制。
    ("backup.max_import_mb", "64"),
    // 备份快照目录；留空表示默认表达式 `${APPSHARE}/backups`。
    ("backup.dir", ""),
    ("portal.show_stats", "true"),
    ("portal.default_view", "grid"),
    // 安全与访问：留空表示跟随 config.toml / 环境变量里的启动配置。
    ("security.session_ttl_hours", ""),
    ("security.cookie_secure", ""),
    ("security.trust_proxy_headers", ""),
    // 单个日志文件的滚动上限（MB）。
    ("advanced.log_max_mb", "8"),
];

/// 读取全部设置（默认值 + 数据库覆盖）。
pub async fn load(db: &Db) -> Result<BTreeMap<String, String>, CoreError> {
    let stored = db
        .run_blocking(|conn| {
            let mut stmt = conn.prepare("SELECT key, value FROM settings").db()?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .db()?;
            let mut map = BTreeMap::new();
            for row in rows {
                let (key, value) = row.db()?;
                map.insert(key, value);
            }
            Ok(map)
        })
        .await?;

    let mut merged: BTreeMap<String, String> = DEFAULTS
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect();
    merged.extend(stored);
    Ok(merged)
}

/// 把扁平键值按分组切分，供前端直接渲染分组表单。
pub fn group(flat: &BTreeMap<String, String>) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut grouped: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for (key, value) in flat {
        let (group, name) = key.split_once('.').unwrap_or((key.as_str(), ""));
        grouped
            .entry(group.to_owned())
            .or_default()
            .insert(name.to_owned(), value.clone());
    }
    grouped
}

/// 校验一组待写入的设置项（键与值），返回规范化后的键值对。
pub fn validate_patch(
    values: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, CoreError> {
    if values.is_empty() {
        return Err(CoreError::Validation("设置项不能为空".to_owned()));
    }
    let mut normalized = BTreeMap::new();
    for (key, value) in values {
        let key = validate::normalize_settings_key(key)?;
        let group = key.split('.').next().unwrap_or_default();
        if !GROUPS.contains(&group) {
            return Err(CoreError::Validation(format!(
                "未知设置分组 `{group}`，允许的分组为 {}",
                GROUPS.join(" / ")
            )));
        }
        let value = validate::normalize_settings_value(value)?;
        validate_value(&key, &value)?;
        normalized.insert(key, value);
    }
    Ok(normalized)
}

/// 已知数值 / 枚举设置项的取值校验，避免落库后才在运行时静默回退。
fn validate_value(key: &str, value: &str) -> Result<(), CoreError> {
    let trimmed = value.trim();
    let parse_u64 = |name: &str| {
        trimmed
            .parse::<u64>()
            .map_err(|_| CoreError::Validation(format!("`{name}` 需要非负整数，实际为：{value}")))
    };
    match key {
        "hosting.max_upload_mb"
        | "hosting.unzip_max_file_mb"
        | "hosting.unzip_max_total_mb"
        | "hosting.unzip_max_entries"
        | "backup.max_import_mb" => {
            parse_u64(key)?;
        }
        "advanced.log_max_mb" => {
            let mb = parse_u64(key)?;
            if !(1..=4096).contains(&mb) {
                return Err(CoreError::Validation(
                    "日志文件上限需在 1–4096 MB 之间".to_owned(),
                ));
            }
        }
        "appearance.icon_max_kb" => {
            let kb = parse_u64(key)?;
            if !(1..=16384).contains(&kb) {
                return Err(CoreError::Validation(
                    "图标上传上限需在 1–16384 KB 之间".to_owned(),
                ));
            }
        }
        "security.session_ttl_hours" => {
            if !trimmed.is_empty() {
                let hours = parse_u64(key)?;
                if !(1..=87600).contains(&hours) {
                    return Err(CoreError::Validation(
                        "登录有效期需在 1–87600 小时之间".to_owned(),
                    ));
                }
            }
        }
        "security.cookie_secure" | "security.trust_proxy_headers"
            if !trimmed.is_empty()
                && !matches!(
                    trimmed.to_ascii_lowercase().as_str(),
                    "1" | "0" | "true" | "false" | "yes" | "no" | "on" | "off"
                ) =>
        {
            return Err(CoreError::Validation(format!(
                "`{key}` 需要留空或 true/false，实际为：{value}"
            )));
        }
        _ => {}
    }
    Ok(())
}

/// 批量写入设置（事务内 UPSERT），返回落库条数。
pub async fn put(db: &Db, values: BTreeMap<String, String>) -> Result<usize, CoreError> {
    let values = validate_patch(&values)?;
    db.run_blocking(move |conn| {
        let now = now_unix();
        let tx = conn.transaction().db()?;
        let mut written = 0usize;
        for (key, value) in &values {
            tx.execute(
                "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                params![key, value, now],
            )
            .db()?;
            written += 1;
        }
        tx.commit().db()?;
        Ok(written)
    })
    .await
}
