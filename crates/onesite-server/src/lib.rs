//! OneSite 3.0 服务端：axum 路由 + SQLite 存储 + 会话鉴权。
//!
//! 对外只暴露两个入口：`init`（装配状态、跑迁移）与 `build_router`（构建路由），
//! 二进制 `main.rs` 与集成测试 `tests/` 共用这两个入口，保证测试路径与生产一致。

pub mod api;
pub mod archive;
pub mod assets;
pub mod auth;
pub mod categorize;
pub mod cli;
pub mod error;
pub mod hosting;
pub mod logging;
pub mod naming;
pub mod paths;
pub mod prefs;
pub mod recognition;
pub mod siteinfo;
pub mod state;
pub mod store;
pub mod tech;
pub mod web_runtime;

#[cfg(test)]
mod tests;

use std::path::Path;

use tracing::{info, warn};

use onesite_core::config::Config;
use onesite_core::error::CoreError;

use crate::state::AppState;
use crate::store::Db;

/// 启动装配结果，携带需要打印到启动日志的一次性信息。
#[derive(Debug, Clone)]
pub struct InitReport {
    /// 首次启动创建的管理员用户名。
    pub created_admin: Option<String>,
    /// 与新管理员配对的初始口令（默认 123456，登录后强制修改）。
    pub temp_password: Option<String>,
    /// 本次预置的分类数量。
    pub preset_categories: usize,
    /// 当前数据库 schema 版本。
    pub schema_version: i64,
    /// 首启自动执行的 2.x 数据迁移结果（未发现 `data/db.json` 时为 `None`）。
    pub legacy_import: Option<store::legacy::ImportReport>,
}

/// 初始化数据库、执行迁移、写入首启引导数据。
pub async fn init(config: &Config) -> Result<(AppState, InitReport), CoreError> {
    let db = Db::open(&config.database.path, config.paths.data_dir.as_path())?;
    let schema_version = db.run_blocking(store::migrations::migrate).await?;

    // 升级不再转换数据库文件：3.x 的数据本来就是 SQLite，`data/db.json` 只是 2.x 遗留物。
    // 早期版本在每次启动时都尝试把它「转换」成 SQLite，会在数据目录里多出
    // `db.json.bak-<时间戳>` 一类文件；现在默认关闭，仅在显式设置环境变量
    // `ONESITE_LEGACY_IMPORT=1` 时才于首启迁移（也可以手动执行 `--import-legacy`）。
    let legacy_import = if legacy_import_enabled() {
        let data_dir = config.paths.data_dir.clone();
        let sites_dir = config.paths.sites_dir.clone();
        // 2.x 迁移必须排在首启引导之前：迁移已写入分类 / 用户后，
        // `bootstrap` 会因「表里已有数据」而自行跳过，避免覆盖历史配置与账号。
        db.run_blocking(move |conn| store::legacy::auto_import(conn, &data_dir, Some(&sites_dir)))
            .await?
    } else {
        None
    };

    // `run_blocking` 要求闭包 `'static`，因此把配置整体搬进闭包。
    let bootstrap_config = config.clone();
    let bootstrap = db
        .run_blocking(move |conn| store::bootstrap::run(conn, &bootstrap_config))
        .await?;

    if let Some(path) = config.database.path.to_str() {
        info!(
            database = path,
            schema_version,
            wal = true,
            busy_timeout_ms = Db::BUSY_TIMEOUT_MS,
            "SQLite 已就绪"
        );
    }

    match (&bootstrap.created_username, &bootstrap.temp_password) {
        (Some(username), Some(password)) => {
            warn!("首次启动：已创建管理员账号，请登录后立即修改口令");
            info!(
                username = %username,
                initial_password = %password,
                "【初始口令】默认账号 admin / 默认口令 123456，登录后必须先修改口令"
            );
        }
        _ => info!("检测到已有用户，跳过首启引导"),
    }

    if let Some(legacy) = &legacy_import {
        if legacy.skipped {
            info!(
                source = %legacy.source,
                reason = legacy.skip_reason.as_deref().unwrap_or(""),
                "2.x 数据迁移已跳过"
            );
        } else {
            info!(
                source = %legacy.source,
                backup = legacy.backup.as_deref().unwrap_or(""),
                comparison = %legacy.compare_line(),
                hosted_sites = legacy.hosted_sites,
                "2.x 数据迁移结果（分类/用户/站点/设置/点击）"
            );
            if !legacy.users_need_reset.is_empty() {
                warn!(
                    users = %legacy.users_need_reset.join(", "),
                    "以下用户的口令哈希无法复用，已标记为需重置口令"
                );
            }
        }
    }

    let report = InitReport {
        created_admin: bootstrap.created_username,
        temp_password: bootstrap.temp_password,
        preset_categories: bootstrap.preset_categories,
        schema_version,
        legacy_import,
    };
    let state = AppState::new(db, config.clone());

    // 日志写入器在数据库之前初始化，这里把设置里的滚动上限同步进去。
    prefs::apply_log_settings(&state).await;

    // 升级后按新规则重扫既有站点：识别能力变强了，但站点目录没变，
    // 旧结论（尤其是「不支持」）必须靠这次重扫才能刷新。整体放后台，不拖慢启动。
    let refresh_state = state.clone();
    tokio::spawn(async move {
        match recognition::refresh(&refresh_state).await {
            Ok(result) if result.skipped => {
                info!(
                    version = siteinfo::RULES_VERSION,
                    "识别规则版本未变，跳过站点重识别"
                );
            }
            Ok(result) => {
                info!(
                    version = siteinfo::RULES_VERSION,
                    scanned = result.scanned,
                    changed = result.changed.len(),
                    upgraded = result.upgraded.len(),
                    upgraded_sites = %result.upgraded.join(", "),
                    "升级后已完成站点重识别"
                );
            }
            Err(err) => warn!(error = %err, "升级后站点重识别失败，将在下次启动重试"),
        }
    });

    Ok((state, report))
}

/// 是否在启动时把 2.x 的 `data/db.json` 转换成 SQLite。
///
/// 默认关闭：升级场景下数据目录里的数据库已经是 SQLite，自动转换只会多出
/// `db.json.bak-<时间戳>` 之类的额外文件。确需迁移 2.x 数据时，
/// 用 `ONESITE_LEGACY_IMPORT=1` 启动一次，或执行 `onesite-server --import-legacy <db.json>`。
fn legacy_import_enabled() -> bool {
    match std::env::var("ONESITE_LEGACY_IMPORT") {
        Ok(value) => matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ),
        Err(_) => false,
    }
}

/// 一次性迁移入口（`--import-legacy`）：打开数据库、补齐 schema、导入后返回报告，不启动服务。
pub async fn import_legacy(
    config: &Config,
    source: &Path,
) -> Result<store::legacy::ImportReport, CoreError> {
    let db = Db::open(&config.database.path, config.paths.data_dir.as_path())?;
    db.run_blocking(store::migrations::migrate).await?;
    let source = source.to_path_buf();
    let sites_dir = config.paths.sites_dir.clone();
    db.run_blocking(move |conn| store::legacy::import_file(conn, &source, Some(&sites_dir)))
        .await
}

/// 一次性重置入口（`--reset-admin`）：打开数据库、补齐 schema、恢复管理员后返回结果，不启动服务。
///
/// 只处理配置里的 `auth.admin_username`，不动其它管理员；口令取
/// `ONESITE_INITIAL_PASSWORD`，未设置时用默认口令兜底。
pub async fn reset_admin(config: &Config) -> Result<store::admin::ResetOutcome, CoreError> {
    let db = Db::open(&config.database.path, config.paths.data_dir.as_path())?;
    db.run_blocking(store::migrations::migrate).await?;
    let admin_username = config.auth.admin_username.clone();
    db.run_blocking(move |conn| store::admin::reset_admin(conn, &admin_username, None))
        .await
}

/// 构建完整路由（含静态资源与鉴权中间件）。
pub fn build_router(state: AppState) -> axum::Router {
    api::router(state)
}
