//! 审计日志访问：写操作留痕 + 分页查询。

use onesite_core::error::CoreError;
use onesite_core::model::{now_unix, AuditLog, Page};
use onesite_core::validate::Pagination;
use rusqlite::{params, Row};

use crate::store::{Db, DbResultExt};

/// 单条审计记录的写入参数。
#[derive(Debug, Clone)]
pub struct AuditEntry {
    /// 操作者用户 ID（系统动作可为 `None`）。
    pub actor_id: Option<i64>,
    /// 动作标识，建议 `资源.动作` 形式，如 `site.create`。
    pub action: String,
    /// 目标标识，如 `site:12`。
    pub target: String,
    /// 变更摘要（建议 JSON 或简短文本，避免写入敏感值）。
    pub detail: String,
    pub ip: Option<String>,
}

impl AuditEntry {
    /// 构造一条审计记录。
    pub fn new(
        actor_id: Option<i64>,
        action: impl Into<String>,
        target: impl Into<String>,
        detail: impl Into<String>,
        ip: Option<String>,
    ) -> Self {
        Self {
            actor_id,
            action: action.into(),
            target: target.into(),
            detail: detail.into(),
            ip,
        }
    }
}

/// 写入一条审计日志。
///
/// 审计失败不应影响主流程，因此调用方通常用 `let _ = ...` 忽略返回错误，
/// 但这里仍把错误暴露出来，便于测试断言。
pub async fn write(db: &Db, entry: AuditEntry) -> Result<i64, CoreError> {
    db.run_blocking(move |conn| {
        conn.execute(
            "INSERT INTO audit_logs (actor_id, action, target, detail, ip, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                entry.actor_id,
                entry.action,
                entry.target,
                entry.detail,
                entry.ip,
                now_unix()
            ],
        )
        .db()?;
        Ok(conn.last_insert_rowid())
    })
    .await
}

fn map_row(row: &Row<'_>) -> rusqlite::Result<AuditLog> {
    Ok(AuditLog {
        id: row.get(0)?,
        actor_id: row.get(1)?,
        actor_name: row.get(2)?,
        action: row.get(3)?,
        target: row.get(4)?,
        detail: row.get(5)?,
        ip: row.get(6)?,
        created_at: row.get(7)?,
    })
}

/// 按时间倒序分页查询审计日志。
pub async fn list(db: &Db, pagination: Pagination) -> Result<Page<AuditLog>, CoreError> {
    db.run_blocking(move |conn| {
        let total: i64 = conn
            .query_row("SELECT COUNT(*) FROM audit_logs", [], |row| row.get(0))
            .db()?;
        let mut stmt = conn
            .prepare(
                "SELECT a.id, a.actor_id, u.username, a.action, a.target, a.detail, a.ip, a.created_at
                 FROM audit_logs a
                 LEFT JOIN users u ON u.id = a.actor_id
                 ORDER BY a.id DESC LIMIT ?1 OFFSET ?2",
            )
            .db()?;
        let rows = stmt
            .query_map(params![pagination.limit, pagination.offset], map_row)
            .db()?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row.db()?);
        }
        Ok(Page::new(items, total, &pagination))
    })
    .await
}

/// 按动作前缀统计条数（测试与运维核对用）。
pub async fn count_by_action(db: &Db, action: &str) -> Result<i64, CoreError> {
    let action = action.to_owned();
    db.run_blocking(move |conn| {
        conn.query_row(
            "SELECT COUNT(*) FROM audit_logs WHERE action = ?1",
            params![action],
            |row| row.get(0),
        )
        .db()
    })
    .await
}
