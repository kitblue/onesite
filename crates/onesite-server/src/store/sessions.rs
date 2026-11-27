//! 会话表访问。
//!
//! 会话以随机令牌为主键落库，`expires_at` 为绝对 Unix 时间戳。
//! 每次登录顺带清理该用户的过期会话，避免表无限增长。

use onesite_core::error::CoreError;
use onesite_core::model::now_unix;
use rusqlite::{params, OptionalExtension};
use tracing::info;

use crate::store::{Db, DbResultExt};

/// 写入一条会话记录。
pub async fn create(
    db: &Db,
    user_id: i64,
    token: &str,
    ttl_secs: i64,
    user_agent: Option<String>,
    ip: Option<String>,
) -> Result<i64, CoreError> {
    let token = token.to_owned();
    db.run_blocking(move |conn| {
        let now = now_unix();
        let expires_at = now.saturating_add(ttl_secs);
        let tx = conn.transaction().db()?;
        tx.execute(
            "DELETE FROM sessions WHERE user_id = ?1 AND expires_at <= ?2",
            params![user_id, now],
        )
        .db()?;
        tx.execute(
            "INSERT INTO sessions (token, user_id, created_at, expires_at, user_agent, ip)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![token, user_id, now, expires_at, user_agent, ip],
        )
        .db()?;
        tx.commit().db()?;
        Ok(expires_at)
    })
    .await
}

/// 查令牌对应的用户 ID；不存在或已过期返回 `None`（并顺手删除过期行）。
pub async fn find_user_id(db: &Db, token: &str) -> Result<Option<i64>, CoreError> {
    let token = token.to_owned();
    db.run_blocking(move |conn| {
        let now = now_unix();
        let found: Option<(i64, i64)> = conn
            .query_row(
                "SELECT user_id, expires_at FROM sessions WHERE token = ?1",
                params![token],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .db()?;

        match found {
            None => Ok(None),
            Some((user_id, expires_at)) if expires_at <= now => {
                conn.execute("DELETE FROM sessions WHERE token = ?1", params![token])
                    .db()?;
                info!(user_id, "会话已过期，已清理");
                Ok(None)
            }
            Some((user_id, _)) => Ok(Some(user_id)),
        }
    })
    .await
}

/// 删除单个会话（登出）。返回是否真的删掉了行。
pub async fn delete(db: &Db, token: &str) -> Result<bool, CoreError> {
    let token = token.to_owned();
    db.run_blocking(move |conn| {
        let affected = conn
            .execute("DELETE FROM sessions WHERE token = ?1", params![token])
            .db()?;
        Ok(affected > 0)
    })
    .await
}

/// 删除某用户的全部会话（改密后强制重新登录）。
pub async fn delete_by_user(db: &Db, user_id: i64) -> Result<usize, CoreError> {
    db.run_blocking(move |conn| {
        conn.execute("DELETE FROM sessions WHERE user_id = ?1", params![user_id])
            .db()
    })
    .await
}

/// 删除某用户除 `keep_token` 之外的会话（改密后保留当前登录）。
pub async fn delete_others(db: &Db, user_id: i64, keep_token: &str) -> Result<usize, CoreError> {
    let keep_token = keep_token.to_owned();
    db.run_blocking(move |conn| {
        conn.execute(
            "DELETE FROM sessions WHERE user_id = ?1 AND token <> ?2",
            params![user_id, keep_token],
        )
        .db()
    })
    .await
}

/// 未过期会话数量（供 /healthz 与后续运维面板使用）。
pub async fn count_active(db: &Db) -> Result<i64, CoreError> {
    db.run_blocking(|conn| {
        conn.query_row(
            "SELECT COUNT(*) FROM sessions WHERE expires_at > ?1",
            params![now_unix()],
            |row| row.get(0),
        )
        .db()
    })
    .await
}
