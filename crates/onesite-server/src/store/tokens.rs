//! 外部 API 令牌表访问。
//!
//! 设计约定：
//! - 落库同时保存 SHA-256 哈希（鉴权用）与明文 `token_value`（后台可随时查看、复制）；
//! - 列表回显 `prefix` 与完整明文；v6 之前签发的历史行没有明文，只能重新签发；
//! - 令牌可设过期时间，过期后与不存在等价，鉴权时一并清理。

use onesite_core::error::CoreError;
use onesite_core::model::now_unix;
use rusqlite::{params, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::store::{Db, DbResultExt};

const SELECT_COLUMNS: &str =
    "id, name, prefix, scopes, created_at, last_used_at, expires_at, token_value";

/// 令牌元信息（不含哈希与明文）。
#[derive(Debug, Clone)]
pub struct ApiToken {
    pub id: i64,
    pub name: String,
    pub prefix: String,
    pub scopes: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub expires_at: Option<i64>,
    /// 完整令牌明文，供后台「查看」；升级到 v6 之前的历史行为 `None`。
    pub token_value: Option<String>,
}

impl ApiToken {
    /// 是否具备某项权限（`read` / `write`）。
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scopes
            .split(',')
            .map(str::trim)
            .any(|item| item == scope)
    }

    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            name: row.get(1)?,
            prefix: row.get(2)?,
            scopes: row.get(3)?,
            created_at: row.get(4)?,
            last_used_at: row.get(5)?,
            expires_at: row.get(6)?,
            token_value: row.get(7)?,
        })
    }
}

/// 计算令牌哈希（小写十六进制 SHA-256）。
pub fn hash_token(raw: &str) -> String {
    let digest = Sha256::digest(raw.as_bytes());
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// 列出全部令牌，新签发的在前。
pub async fn list(db: &Db) -> Result<Vec<ApiToken>, CoreError> {
    db.run_blocking(move |conn| {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {SELECT_COLUMNS} FROM api_tokens ORDER BY created_at DESC, id DESC"
            ))
            .db()?;
        let rows = stmt
            .query_map([], |row| ApiToken::from_row(row))
            .db()?
            .collect::<rusqlite::Result<Vec<_>>>()
            .db()?;
        Ok(rows)
    })
    .await
}

/// 写入一条令牌记录，返回自增 ID。
#[allow(clippy::too_many_arguments)]
pub async fn create(
    db: &Db,
    name: String,
    prefix: String,
    token_hash: String,
    token_value: String,
    scopes: String,
    created_by: Option<i64>,
    expires_at: Option<i64>,
) -> Result<i64, CoreError> {
    db.run_blocking(move |conn| {
        let now = now_unix();
        conn.execute(
            "INSERT INTO api_tokens (name, prefix, token_hash, token_value, scopes, created_by, created_at, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![name, prefix, token_hash, token_value, scopes, created_by, now, expires_at],
        )
        .db()?;
        Ok(conn.last_insert_rowid())
    })
    .await
}

/// 按哈希查令牌及其签发人；不存在或已过期返回 `None`（过期行顺手删除）。
pub async fn find_by_hash(db: &Db, token_hash: String) -> Result<Option<(ApiToken, Option<i64>)>, CoreError> {
    db.run_blocking(move |conn| {
        let now = now_unix();
        let found: Option<(ApiToken, Option<i64>)> = conn
            .query_row(
                &format!(
                    "SELECT {SELECT_COLUMNS}, created_by FROM api_tokens WHERE token_hash = ?1"
                ),
                params![token_hash],
                |row| Ok((ApiToken::from_row(row)?, row.get(8)?)),
            )
            .optional()
            .db()?;

        match found {
            None => Ok(None),
            Some((token, _)) if token.expires_at.is_some_and(|expires| expires <= now) => {
                conn.execute("DELETE FROM api_tokens WHERE id = ?1", params![token.id])
                    .db()?;
                Ok(None)
            }
            Some(found) => Ok(Some(found)),
        }
    })
    .await
}

/// 记录最近一次使用时间。
pub async fn touch(db: &Db, id: i64) -> Result<(), CoreError> {
    db.run_blocking(move |conn| {
        conn.execute(
            "UPDATE api_tokens SET last_used_at = ?1 WHERE id = ?2",
            params![now_unix(), id],
        )
        .db()?;
        Ok(())
    })
    .await
}

/// 吊销（删除）一条令牌，返回是否真的删到了记录。
pub async fn revoke(db: &Db, id: i64) -> Result<bool, CoreError> {
    db.run_blocking(move |conn| {
        let affected = conn
            .execute("DELETE FROM api_tokens WHERE id = ?1", params![id])
            .db()?;
        Ok(affected > 0)
    })
    .await
}
