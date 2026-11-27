//! 首启引导：库中没有任何用户时创建管理员，并预置默认分类。
//!
//! 口令约定（与安装向导、应用中心介绍、README 保持同一口径）：
//! - 首启固定创建管理员 `admin`，初始口令固定为 `123456`；
//! - 该账号创建时即标记 `must_change_password`，登录后必须先改口令才能使用后台；
//! - 运维如确需指定其它初始口令，可用环境变量 `ONESITE_INITIAL_PASSWORD` 注入，
//!   注入口令同样要求登录后立即修改。

use onesite_core::config::Config;
use onesite_core::error::CoreError;
use onesite_core::model::Role;
use onesite_core::password;
use rusqlite::Connection;
use tracing::info;

use crate::store::{categories, users, DbResultExt};

/// 环境变量：手工指定首启管理员口令。
pub const ENV_INITIAL_PASSWORD: &str = "ONESITE_INITIAL_PASSWORD";

/// 首启管理员的固定初始口令（安装向导、应用介绍、README 统一写此值）。
///
/// 该口令只用于“首次登录”，账号创建即带 `must_change_password`，
/// 登录后必须先改成至少 8 位的新口令，因此这里不做强度校验。
pub const DEFAULT_ADMIN_PASSWORD: &str = "123456";

/// 引导结果。
#[derive(Debug, Default)]
pub struct BootstrapOutcome {
    /// 新建的管理员用户名（无新建时为 `None`）。
    pub created_username: Option<String>,
    /// 与该管理员配对的初始口令（固定 123456 或环境变量注入值）。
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

        // 初始口令固定为 123456，安全性由“首登强制修改”保证；
        // 运维需要别的初始口令时用环境变量覆盖（覆盖值仍按常规强度校验）。
        let (plain, from_env) = match std::env::var(ENV_INITIAL_PASSWORD) {
            Ok(value) if !value.trim().is_empty() => {
                let custom = value.trim().to_owned();
                users::validate_password(&custom)?;
                (custom, true)
            }
            _ => (DEFAULT_ADMIN_PASSWORD.to_owned(), false),
        };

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
