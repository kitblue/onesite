//! OneSite 3.0 服务端：axum 路由 + SQLite 存储 + 会话鉴权。
//!
//! 对外只暴露两个入口：`init`（装配状态、跑迁移）与 `build_router`（构建路由），
//! 二进制 `main.rs` 与集成测试 `tests/` 共用这两个入口，保证测试路径与生产一致。

pub mod api;
pub mod archive;
pub mod assets;
pub mod auth;
pub mod cli;
pub mod error;
pub mod hosting;
pub mod logging;
pub mod state;
pub mod store;
pub mod tech;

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

    // 2.x 迁移必须排在首启引导之前：迁移已写入分类 / 用户后，
    // `bootstrap` 会因「表里已有数据」而自行跳过，避免覆盖历史配置与账号。
    let legacy_import = {
        let data_dir = config.paths.data_dir.clone();
        let sites_dir = config.paths.sites_dir.clone();
        db.run_blocking(move |conn| store::legacy::auto_import(conn, &data_dir, Some(&sites_dir)))
            .await?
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
    Ok((AppState::new(db, config.clone()), report))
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

/// 构建完整路由（含静态资源与鉴权中间件）。
pub fn build_router(state: AppState) -> axum::Router {
    api::router(state)
}

/// 便捷入口：按给定配置全量启动装配（供测试与 `main` 复用）。
pub async fn init_from_path(
    config_path: Option<&Path>,
) -> Result<(AppState, InitReport), CoreError> {
    let config = Config::load(config_path)?;
    init(&config).await
}
