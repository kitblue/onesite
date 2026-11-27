//! 用户表访问。

use onesite_core::error::CoreError;
use onesite_core::model::{now_unix, Role, User};
use onesite_core::password;
use rusqlite::{params, OptionalExtension, Row};
use tracing::warn;

use crate::store::{Db, DbResultExt};

/// 用户名最大长度。
pub const MAX_USERNAME_LEN: usize = 32;
/// 口令最短长度。
pub const MIN_PASSWORD_LEN: usize = 8;
/// 口令最长长度（避免超长输入把 argon2 拖死）。
pub const MAX_PASSWORD_LEN: usize = 128;

/// 用户 + 口令哈希，仅在登录校验链路内部使用。
#[derive(Debug, Clone)]
pub struct UserRecord {
    pub user: User,
    pub password_hash: String,
}

const SELECT_COLUMNS: &str =
    "id, username, password_hash, role, must_change_password, created_at, last_login_at";

fn map_row(row: &Row<'_>) -> rusqlite::Result<UserRecord> {
    let raw_role: String = row.get(3)?;
    let role = Role::parse(&raw_role).unwrap_or_else(|| {
        warn!(role = %raw_role, "未知角色取值，按普通成员处理");
        Role::User
    });
    Ok(UserRecord {
        user: User {
            id: row.get(0)?,
            username: row.get(1)?,
            role,
            must_change_password: row.get::<_, i64>(4)? != 0,
            created_at: row.get(5)?,
            last_login_at: row.get(6)?,
        },
        password_hash: row.get(2)?,
    })
}

/// 规范化并校验用户名。
pub fn normalize_username(raw: &str) -> Result<String, CoreError> {
    let username = raw.trim();
    if username.is_empty() {
        return Err(CoreError::Validation("用户名不能为空".to_owned()));
    }
    if username.chars().count() > MAX_USERNAME_LEN {
        return Err(CoreError::Validation(format!(
            "用户名长度不能超过 {MAX_USERNAME_LEN} 个字符"
        )));
    }
    if !username
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(CoreError::Validation(
            "用户名只能包含字母、数字、点、下划线与短横线".to_owned(),
        ));
    }
    Ok(username.to_owned())
}

/// 校验口令强度（长度 + 非常见弱口令）。
pub fn validate_password(plain: &str) -> Result<(), CoreError> {
    let length = plain.chars().count();
    if length < MIN_PASSWORD_LEN {
        return Err(CoreError::Validation(format!(
            "口令长度至少 {MIN_PASSWORD_LEN} 位"
        )));
    }
    if length > MAX_PASSWORD_LEN {
        return Err(CoreError::Validation(format!(
            "口令长度不能超过 {MAX_PASSWORD_LEN} 位"
        )));
    }
    if matches!(
        plain,
        "12345678" | "123456789" | "password" | "passw0rd" | "admin123" | "11111111"
    ) {
        return Err(CoreError::Validation("该口令过于常见，请更换".to_owned()));
    }
    Ok(())
}

/// 按用户名查用户（含口令哈希）。
pub async fn find_by_username(db: &Db, username: &str) -> Result<Option<UserRecord>, CoreError> {
    let username = username.to_owned();
    db.run_blocking(move |conn| {
        let sql = format!("SELECT {SELECT_COLUMNS} FROM users WHERE username = ?1");
        conn.query_row(&sql, params![username], map_row)
            .optional()
            .db()
    })
    .await
}

/// 按 ID 查用户（含口令哈希）。
pub async fn find_by_id(db: &Db, id: i64) -> Result<Option<UserRecord>, CoreError> {
    db.run_blocking(move |conn| {
        let sql = format!("SELECT {SELECT_COLUMNS} FROM users WHERE id = ?1");
        conn.query_row(&sql, params![id], map_row).optional().db()
    })
    .await
}

/// 列出全部用户（按创建顺序），不返回口令哈希。
pub async fn list_all(db: &Db) -> Result<Vec<User>, CoreError> {
    db.run_blocking(|conn| {
        let sql = format!("SELECT {SELECT_COLUMNS} FROM users ORDER BY id ASC");
        let mut stmt = conn.prepare(&sql).db()?;
        let rows = stmt.query_map([], map_row).db()?;
        let mut users = Vec::new();
        for row in rows {
            users.push(row.db()?.user);
        }
        Ok(users)
    })
    .await
}

/// 用户总数。
pub async fn count(db: &Db) -> Result<i64, CoreError> {
    db.run_blocking(|conn| {
        conn.query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))
            .db()
    })
    .await
}

/// 创建用户，返回新用户 ID。
pub async fn create(
    db: &Db,
    username: &str,
    password_hash: &str,
    role: Role,
    must_change_password: bool,
) -> Result<i64, CoreError> {
    let username = normalize_username(username)?;
    let password_hash = password_hash.to_owned();
    db.run_blocking(move |conn| {
        let now = now_unix();
        conn.execute(
            "INSERT INTO users (username, password_hash, role, must_change_password, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![
                username,
                password_hash,
                role.as_str(),
                i64::from(must_change_password),
                now
            ],
        )
        .map_err(|err| {
            if err.to_string().contains("UNIQUE") {
                CoreError::Conflict("用户名已存在".to_owned())
            } else {
                CoreError::Db(err.to_string())
            }
        })?;
        Ok(conn.last_insert_rowid())
    })
    .await
}

/// 记录一次成功登录时间。
pub async fn touch_last_login(db: &Db, id: i64) -> Result<(), CoreError> {
    db.run_blocking(move |conn| {
        conn.execute(
            "UPDATE users SET last_login_at = ?1 WHERE id = ?2",
            params![now_unix(), id],
        )
        .db()
        .map(|_| ())
    })
    .await
}

/// 更新口令哈希（同时清除「必须改口令」标记或重新置位）。
pub async fn update_password(
    db: &Db,
    id: i64,
    password_hash: &str,
    must_change_password: bool,
) -> Result<(), CoreError> {
    let password_hash = password_hash.to_owned();
    db.run_blocking(move |conn| {
        conn.execute(
            "UPDATE users SET password_hash = ?1, must_change_password = ?2, updated_at = ?3 WHERE id = ?4",
            params![password_hash, i64::from(must_change_password), now_unix(), id],
        )
        .db()
        .map(|_| ())
    })
    .await
}

/// 生成口令哈希（argon2id），失败映射为领域错误。
pub fn hash_password(plain: &str) -> Result<String, CoreError> {
    password::hash_password(plain)
}

/// 用户不存在时做一次等价的哈希校验，避免用响应时间判断账号是否存在。
static DUMMY_HASH: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// 哑校验：不返回结果，只为抹平「用户不存在」的响应耗时差异。
pub fn dummy_verify(plain: &str) {
    let hash = DUMMY_HASH.get_or_init(|| {
        password::hash_password(&password::generate_password(
            password::GENERATED_PASSWORD_LEN,
        ))
        .unwrap_or_default()
    });
    if !hash.is_empty() {
        let _ = password::verify_password(plain, hash);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn username_rules() {
        assert_eq!(normalize_username("  admin ").unwrap(), "admin");
        assert!(normalize_username("").is_err());
        assert!(normalize_username("a b").is_err());
        assert!(normalize_username("有中文").is_err());
        assert!(normalize_username(&"a".repeat(MAX_USERNAME_LEN + 1)).is_err());
        assert!(normalize_username("user.name-01_x").is_ok());
    }

    #[test]
    fn password_rules() {
        assert!(validate_password("short").is_err());
        assert!(validate_password("password").is_err());
        assert!(validate_password("Str0ng-Passphrase").is_ok());
    }
}
