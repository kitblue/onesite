//! 分类图标候选库：内置图标键之外的「自有图标」以 BLOB 存库。
//!
//! 只存图片本体，不落任何文件：分类的 `icon` 字段写 `custom-<id>`，
//! 前端据此按 `/icon-library/<id>` 取图，数据目录保持整洁。

use onesite_core::error::CoreError;
use onesite_core::model::now_unix;
use rusqlite::{params, OptionalExtension, Row};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::store::{Db, DbResultExt};

/// 占位名去重序号：同一秒内多次上传也不会撞唯一索引。
static PLACEHOLDER_SEQ: AtomicU64 = AtomicU64::new(0);

/// 候选库条目元信息（不含图片字节）。
#[derive(Debug, Clone)]
pub struct IconLibraryEntry {
    pub id: i64,
    /// 写进 `categories.icon` 的图标键，形如 `custom-3`。
    pub name: String,
    pub mime: String,
    pub size: i64,
    pub created_at: i64,
}

impl IconLibraryEntry {
    /// 前端取图地址。
    pub fn url(&self) -> String {
        format!("/icon-library/{}", self.id)
    }
}

fn map_row(row: &Row<'_>) -> rusqlite::Result<IconLibraryEntry> {
    Ok(IconLibraryEntry {
        id: row.get(0)?,
        name: row.get(1)?,
        mime: row.get(2)?,
        size: row.get(3)?,
        created_at: row.get(4)?,
    })
}

/// 按创建顺序列出全部候选图标。
pub async fn list(db: &Db) -> Result<Vec<IconLibraryEntry>, CoreError> {
    db.run_blocking(|conn| {
        let mut stmt = conn
            .prepare("SELECT id, name, mime, size, created_at FROM icon_library ORDER BY id")
            .db()?;
        let rows = stmt.query_map([], map_row).db()?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row.db()?);
        }
        Ok(items)
    })
    .await
}

/// 新增一个候选图标，返回落库后的元信息。
///
/// 图标键在拿到自增 ID 后才确定，插入时先用占位名，再回写 `custom-<id>`。
pub async fn create(
    db: &Db,
    mime: &str,
    bytes: &[u8],
) -> Result<IconLibraryEntry, CoreError> {
    let mime = mime.to_owned();
    let payload = bytes.to_vec();
    let size = i64::try_from(payload.len()).unwrap_or(i64::MAX);
    let id = db
        .run_blocking(move |conn| {
            let now = now_unix();
            let seq = PLACEHOLDER_SEQ.fetch_add(1, Ordering::Relaxed);
            let placeholder = format!("pending-{now}-{seq}");
            conn.execute(
                "INSERT INTO icon_library (name, mime, bytes, size, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![placeholder, mime, payload, size, now],
            )
            .db()?;
            let id = conn.last_insert_rowid();
            conn.execute(
                "UPDATE icon_library SET name = ?1 WHERE id = ?2",
                params![format!("custom-{id}"), id],
            )
            .db()?;
            Ok(id)
        })
        .await?;
    find(db, id)
        .await?
        .ok_or_else(|| CoreError::Db(format!("图标 {id} 写入后未能读回")))
}

/// 按 ID 取元信息。
pub async fn find(db: &Db, id: i64) -> Result<Option<IconLibraryEntry>, CoreError> {
    db.run_blocking(move |conn| {
        conn.query_row(
            "SELECT id, name, mime, size, created_at FROM icon_library WHERE id = ?1",
            params![id],
            map_row,
        )
        .optional()
        .db()
    })
    .await
}

/// 按 ID 取图片字节与 MIME（静态输出用）。
pub async fn find_bytes(
    db: &Db,
    id: i64,
) -> Result<Option<(String, Vec<u8>)>, CoreError> {
    db.run_blocking(move |conn| {
        conn.query_row(
            "SELECT mime, bytes FROM icon_library WHERE id = ?1",
            params![id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?)),
        )
        .optional()
        .db()
    })
    .await
}

/// 删除候选图标；返回被删条目的图标键，供调用方清理引用。
pub async fn delete(db: &Db, id: i64) -> Result<String, CoreError> {
    db.run_blocking(move |conn| {
        let name: Option<String> = conn
            .query_row(
                "SELECT name FROM icon_library WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .db()?;
        let Some(name) = name else {
            return Err(CoreError::NotFound(format!("图标 {id} 不存在")));
        };
        conn.execute("DELETE FROM icon_library WHERE id = ?1", params![id])
            .db()?;
        Ok(name)
    })
    .await
}
