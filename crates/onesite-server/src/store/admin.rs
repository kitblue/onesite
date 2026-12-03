//! 管理员账号恢复（口令找回）。
//!
//! 设计要点：
//! - 只由安装 / 升级向导通过一次性命令 `--reset-admin` 触发，后台**不提供**
//!   未鉴权的口令重置接口，避免变成远程改密后门；
//! - 目标是配置里的 `auth.admin_username`：存在则重置口令并把角色提回 admin，
//!   不存在则按首启同款口径新建，绝不改动其它管理员账号；
//! - 重置后一律置 `must_change_password = 1`，并用默认口令兜底，
//!   安全性由“登录后强制改口令”保证；
//! - 顺带清空该用户的会话，让旧 cookie 立即失效。

use onesite_core::error::CoreError;
use onesite_core::model::{now_unix, Role};
use rusqlite::{params, Connection, OptionalExtension};

use crate::store::bootstrap::{DEFAULT_ADMIN_PASSWORD, ENV_INITIAL_PASSWORD};
use crate::store::{users, DbResultExt};

/// 重置动作：新建还是覆盖已有账号。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetAction {
    /// 库里没有同名账号，已新建管理员。
    Created,
    /// 同名账号已存在，已重置口令并提权为管理员。
    Updated,
}

impl ResetAction {
    /// 报告与日志统一使用的字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Updated => "updated",
        }
    }

    /// 面向运维的中文描述。
    pub const fn label(self) -> &'static str {
        match self {
            Self::Created => "已新建管理员账号",
            Self::Updated => "已重置既有账号口令",
        }
    }
}

/// 口令来源，便于输出里说明“口令是哪来的”。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordSource {
    /// 默认兜底口令（`123456`）。
    Default,
    /// 环境变量 `ONESITE_INITIAL_PASSWORD` 注入。
    Env,
}

/// 重置结果。
#[derive(Debug, Clone)]
pub struct ResetOutcome {
    /// 被重置（或新建）的用户名。
    pub username: String,
    /// 本次动作。
    pub action: ResetAction,
    /// 重置后使用的口令。
    pub temp_password: String,
    /// 口令来源。
    pub password_source: PasswordSource,
    /// 被清理掉的会话条数。
    pub sessions_revoked: usize,
    /// 库里其它管理员用户名（重置只动目标账号，这些需要人工处理）。
    pub other_admins: Vec<String>,
}

impl ResetOutcome {
    /// 面向终端的一行摘要。
    pub fn summary(&self) -> String {
        let source = match self.password_source {
            PasswordSource::Default => "默认口令",
            PasswordSource::Env => "环境变量注入",
        };
        format!(
            "{} {}（{}），已清理 {} 个会话",
            self.username,
            self.action.label(),
            source,
            self.sessions_revoked
        )
    }
}

/// 解析本次要用的口令：显式参数 > 环境变量 > 默认兜底。
///
/// 默认口令不走强度校验（与首启 bootstrap 一致），显式 / 环境变量注入的口令
/// 必须通过 `users::validate_password`。
fn resolve_password(explicit: Option<&str>) -> Result<(String, PasswordSource), CoreError> {
    if let Some(value) = explicit {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            users::validate_password(trimmed)?;
            return Ok((trimmed.to_owned(), PasswordSource::Env));
        }
    }
    match std::env::var(ENV_INITIAL_PASSWORD) {
        Ok(value) if !value.trim().is_empty() => {
            let custom = value.trim().to_owned();
            users::validate_password(&custom)?;
            Ok((custom, PasswordSource::Env))
        }
        _ => Ok((DEFAULT_ADMIN_PASSWORD.to_owned(), PasswordSource::Default)),
    }
}

/// 在给定连接上执行一次管理员恢复（同步版本，供一次性命令与单测使用）。
pub fn reset_admin(
    conn: &mut Connection,
    admin_username: &str,
    password: Option<&str>,
) -> Result<ResetOutcome, CoreError> {
    // 用户名非法时退回 admin，与首启 bootstrap 口径一致，保证总能恢复出可登录账号。
    let username = users::normalize_username(admin_username).unwrap_or_else(|_| "admin".to_owned());
    let (plain, password_source) = resolve_password(password)?;
    let hash = users::hash_password(&plain)?;
    let now = now_unix();

    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM users WHERE username = ?1",
            params![username],
            |row| row.get(0),
        )
        .optional()
        .db()?;

    let (action, sessions_revoked) = match existing {
        Some(id) => {
            conn.execute(
                "UPDATE users SET password_hash = ?1, role = ?2, must_change_password = 1, updated_at = ?3
                 WHERE id = ?4",
                params![hash, Role::Admin.as_str(), now, id],
            )
            .db()?;
            let revoked = conn
                .execute("DELETE FROM sessions WHERE user_id = ?1", params![id])
                .db()?;
            (ResetAction::Updated, revoked)
        }
        None => {
            conn.execute(
                "INSERT INTO users (username, password_hash, role, must_change_password, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 1, ?4, ?4)",
                params![username, hash, Role::Admin.as_str(), now],
            )
            .db()?;
            (ResetAction::Created, 0)
        }
    };

    let mut stmt = conn
        .prepare("SELECT username FROM users WHERE role = ?1 AND username <> ?2 ORDER BY username")
        .db()?;
    let other_admins: Vec<String> = stmt
        .query_map(params![Role::Admin.as_str(), username], |row| row.get(0))
        .db()?
        .collect::<Result<Vec<String>, _>>()
        .db()?;

    Ok(ResetOutcome {
        username,
        action,
        temp_password: plain,
        password_source,
        sessions_revoked,
        other_admins,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::migrations;

    fn setup() -> Connection {
        let mut conn = Connection::open_in_memory().expect("内存库应打开成功");
        migrations::migrate(&mut conn).expect("迁移应成功");
        conn
    }

    fn password_hash_of(conn: &Connection, username: &str) -> (String, String, i64) {
        conn.query_row(
            "SELECT password_hash, role, must_change_password FROM users WHERE username = ?1",
            params![username],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .expect("用户应存在")
    }

    #[test]
    fn creates_admin_when_absent() {
        let mut conn = setup();
        let outcome = reset_admin(&mut conn, "admin", Some("Abcd1234xy")).expect("应成功");
        assert_eq!(outcome.action, ResetAction::Created);
        assert_eq!(outcome.username, "admin");
        assert_eq!(outcome.sessions_revoked, 0);
        let (hash, role, must_change) = password_hash_of(&conn, "admin");
        assert_eq!(role, "admin");
        assert_eq!(must_change, 1);
        assert!(onesite_core::password::verify_password("Abcd1234xy", &hash));
    }

    #[test]
    fn updates_existing_and_revokes_sessions() {
        let mut conn = setup();
        reset_admin(&mut conn, "admin", Some("Abcd1234xy")).expect("首次应成功");
        let id: i64 = conn
            .query_row("SELECT id FROM users WHERE username = 'admin'", [], |row| {
                row.get(0)
            })
            .expect("应取到 id");
        conn.execute(
            "INSERT INTO sessions (token, user_id, created_at, expires_at) VALUES ('t1', ?1, 0, 9999999999)",
            params![id],
        )
        .expect("会话应写入");

        let outcome = reset_admin(&mut conn, "admin", Some("Zxcv9876qw")).expect("再次应成功");
        assert_eq!(outcome.action, ResetAction::Updated);
        assert_eq!(outcome.sessions_revoked, 1);
        let (hash, role, must_change) = password_hash_of(&conn, "admin");
        assert_eq!(role, "admin");
        assert_eq!(must_change, 1);
        assert!(onesite_core::password::verify_password("Zxcv9876qw", &hash));
    }

    #[test]
    fn keeps_other_admins_untouched() {
        let mut conn = setup();
        let hash = users::hash_password("Other1234xy").expect("哈希应成功");
        conn.execute(
            "INSERT INTO users (username, password_hash, role, must_change_password, created_at, updated_at)
             VALUES ('ops', ?1, 'admin', 0, 0, 0)",
            params![hash],
        )
        .expect("其它管理员应写入");

        let outcome = reset_admin(&mut conn, "admin", Some("Abcd1234xy")).expect("应成功");
        assert_eq!(outcome.other_admins, vec!["ops".to_owned()]);
        let (_, role, must_change) = password_hash_of(&conn, "ops");
        assert_eq!(role, "admin");
        assert_eq!(must_change, 0, "其它管理员不应被强制改密");
    }

    #[test]
    fn rejects_weak_injected_password() {
        let mut conn = setup();
        assert!(reset_admin(&mut conn, "admin", Some("password")).is_err());
    }
}
