//! 首启引导：库中没有任何用户时创建管理员，并预置默认分类。
//!
//! 安全约定（对应设计方案第 6 章）：
//! - 初始口令**不落配置文件、不硬编码**，默认由 CSPRNG 生成 16 位随机串；
//! - 随机口令只在启动日志中输出一次，且账号被标记 `must_change_password`；
//! - 运维如确需指定初始口令，可通过环境变量 `ONESITE_INITIAL_PASSWORD` 注入
//!   （单次覆盖，同样会被强制改口令）。

use onesite_core::config::Config;
use onesite_core::error::CoreError;
use onesite_core::model::Role;
use onesite_core::password;
use rusqlite::Connection;
use tracing::info;

use crate::store::{categories, users, DbResultExt};

/// 环境变量：手工指定首启管理员口令。
pub const ENV_INITIAL_PASSWORD: &str = "ONESITE_INITIAL_PASSWORD";

/// 引导结果。
#[derive(Debug, Default)]
pub struct BootstrapOutcome {
    /// 新建的管理员用户名（无新建时为 `None`）。
    pub created_username: Option<String>,
    /// 与该管理员配对的一次性口令（仅内存态，不写日志以外的任何地方）。
    pub temp_password: Option<String>,
    /// 本次预置的分类数量。
    pub preset_categories: usize,
}

/// 执行首启引导（需在迁移完成后调用）。
pub fn run(conn: &mut Connection, config: &Config) -> Result<BootstrapOutcome, CoreError> {
    let user_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))
        .db()?;

    let mut outcome = BootstrapOutcome::default();

    if user_count == 0 {
        let username = users::normalize_username(&config.auth.admin_username)
            .unwrap_or_else(|_| "admin".to_owned());

        let (plain, from_env) = match std::env::var(ENV_INITIAL_PASSWORD) {
            Ok(value) if !value.trim().is_empty() => (value.trim().to_owned(), true),
            _ => (
                password::generate_password(password::GENERATED_PASSWORD_LEN),
                false,
            ),
        };
        users::validate_password(&plain)?;

        let hash = password::hash_password(&plain)?;
        conn.execute(
            "INSERT INTO users (username, password_hash, role, must_change_password, created_at, updated_at)
             VALUES (?1, ?2, ?3, 1, ?4, ?4)",
            rusqlite::params![username, hash, Role::Admin.as_str(), onesite_core::model::now_unix()],
        )
        .db()?;

        if from_env {
            info!(%username, source = ENV_INITIAL_PASSWORD, "已按环境变量创建管理员账号");
        }

        outcome.created_username = Some(username);
        outcome.temp_password = Some(plain);
    }

    outcome.preset_categories = categories::seed_defaults_sync(conn)?;
    Ok(outcome)
}
