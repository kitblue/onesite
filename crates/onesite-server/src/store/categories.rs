//! 分类表访问与首启预置分类。

use onesite_core::error::CoreError;
use onesite_core::model::{now_unix, Category};
use onesite_core::validate;
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::store::{Db, DbResultExt};

/// 首启预置分类：`(名称, 图标键, 排序)`。
pub const DEFAULT_CATEGORIES: &[(&str, &str, i64)] = &[
    ("常用", "inbox", 10),
    ("工作", "briefcase", 20),
    ("学习", "book", 30),
    ("工具", "wrench", 40),
    ("影音", "play", 50),
    ("生活", "coffee", 60),
];

/// 列表查询列（含聚合出的站点数量）。
const SELECT_COLUMNS: &str = "c.id, c.name, c.icon, c.sort_order, c.created_at, \
     (SELECT COUNT(*) FROM sites s WHERE s.category_id = c.id) AS site_count";

fn map_row(row: &Row<'_>) -> rusqlite::Result<Category> {
    Ok(Category {
        id: row.get(0)?,
        name: row.get(1)?,
        icon: row.get(2)?,
        sort_order: row.get(3)?,
        created_at: row.get(4)?,
        site_count: row.get(5)?,
    })
}

/// 分类数量。
pub async fn count(db: &Db) -> Result<i64, CoreError> {
    db.run_blocking(|conn| {
        conn.query_row("SELECT COUNT(*) FROM categories", [], |row| row.get(0))
            .db()
    })
    .await
}

/// 按 `sort_order, id` 列出全部分类（含各分类下站点数量）。
pub async fn list(db: &Db) -> Result<Vec<Category>, CoreError> {
    db.run_blocking(|conn| {
        let sql = format!("SELECT {SELECT_COLUMNS} FROM categories c ORDER BY c.sort_order, c.id");
        let mut stmt = conn.prepare(&sql).db()?;
        let rows = stmt.query_map([], map_row).db()?;
        let mut list = Vec::new();
        for row in rows {
            list.push(row.db()?);
        }
        Ok(list)
    })
    .await
}

/// 按 ID 查单个分类。
pub async fn find(db: &Db, id: i64) -> Result<Option<Category>, CoreError> {
    db.run_blocking(move |conn| {
        let sql = format!("SELECT {SELECT_COLUMNS} FROM categories c WHERE c.id = ?1");
        conn.query_row(&sql, params![id], map_row).optional().db()
    })
    .await
}

/// 新增分类；名称为空 / 超长 / 重复均返回对应领域错误。
pub async fn create(
    db: &Db,
    name: &str,
    icon: &str,
    sort_order: Option<i64>,
) -> Result<Category, CoreError> {
    let name = validate::normalize_category_name(name)?;
    let icon = validate::normalize_category_icon(icon)?;
    let id = db
        .run_blocking(move |conn| {
            let now = now_unix();
            let sort_order = match sort_order {
                Some(value) => value.clamp(0, 1_000_000),
                None => next_sort_order(conn)?,
            };
            conn.execute(
                "INSERT INTO categories (name, icon, sort_order, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![name, icon, sort_order, now],
            )
            .map_err(map_unique_err)?;
            Ok(conn.last_insert_rowid())
        })
        .await?;
    find(db, id)
        .await?
        .ok_or_else(|| CoreError::Db(format!("分类 {id} 创建后未能读回，可能存在并发删除")))
}

/// 分类可更新字段（`None` 表示保持原值）。
#[derive(Debug, Default, Clone)]
pub struct CategoryUpdate {
    pub name: Option<String>,
    pub icon: Option<String>,
    pub sort_order: Option<i64>,
}

/// 更新分类（改名 / 换图标 / 调整排序）。
pub async fn update(db: &Db, id: i64, patch: CategoryUpdate) -> Result<Category, CoreError> {
    let name = match patch.name.as_deref() {
        Some(raw) => Some(validate::normalize_category_name(raw)?),
        None => None,
    };
    let icon = match patch.icon.as_deref() {
        Some(raw) => Some(validate::normalize_category_icon(raw)?),
        None => None,
    };
    let sort_order = patch.sort_order.map(|value| value.clamp(0, 1_000_000));

    db.run_blocking(move |conn| {
        let affected = conn
            .execute(
                "UPDATE categories SET
                     name       = COALESCE(?1, name),
                     icon       = COALESCE(?2, icon),
                     sort_order = COALESCE(?3, sort_order)
                 WHERE id = ?4",
                params![name, icon, sort_order, id],
            )
            .map_err(map_unique_err)?;
        if affected == 0 {
            return Err(CoreError::NotFound(format!("分类 {id} 不存在")));
        }
        Ok(())
    })
    .await?;

    find(db, id)
        .await?
        .ok_or_else(|| CoreError::NotFound(format!("分类 {id} 不存在")))
}

/// 按传入顺序批量重排分类（`ids[0]` 排最前）。
pub async fn reorder(db: &Db, ids: &[i64]) -> Result<usize, CoreError> {
    validate::validate_ids(ids)?;
    let ids = ids.to_vec();
    db.run_blocking(move |conn| {
        let tx = conn.transaction().db()?;
        let mut updated = 0usize;
        for (index, id) in ids.iter().enumerate() {
            let sort_order = i64::try_from(index).unwrap_or(i64::MAX) * 10 + 10;
            let affected = tx
                .execute(
                    "UPDATE categories SET sort_order = ?1 WHERE id = ?2",
                    params![sort_order, id],
                )
                .db()?;
            if affected == 0 {
                return Err(CoreError::NotFound(format!("分类 {id} 不存在")));
            }
            updated += affected;
        }
        tx.commit().db()?;
        Ok(updated)
    })
    .await
}

/// 删除分类；其下站点因外键 `ON DELETE SET NULL` 自动转为「未分类」。
pub async fn delete(db: &Db, id: i64) -> Result<(), CoreError> {
    db.run_blocking(move |conn| {
        let affected = conn
            .execute("DELETE FROM categories WHERE id = ?1", params![id])
            .db()?;
        if affected == 0 {
            return Err(CoreError::NotFound(format!("分类 {id} 不存在")));
        }
        Ok(())
    })
    .await
}

/// 取下一个可用排序值（当前最大值 + 10）。
fn next_sort_order(conn: &Connection) -> Result<i64, CoreError> {
    let max: Option<i64> = conn
        .query_row("SELECT MAX(sort_order) FROM categories", [], |row| {
            row.get(0)
        })
        .db()?;
    Ok(max.unwrap_or(0) + 10)
}

/// 把唯一约束冲突翻译成可读的领域错误。
fn map_unique_err(err: rusqlite::Error) -> CoreError {
    let text = err.to_string();
    if text.contains("UNIQUE") {
        CoreError::Conflict("分类名称已存在".to_owned())
    } else {
        CoreError::Db(text)
    }
}

/// 表为空时写入预置分类，返回新写入条数。
///
/// 同步版本，供 [`crate::store::bootstrap`] 在同一个阻塞任务里复用。
pub fn seed_defaults_sync(conn: &mut Connection) -> Result<usize, CoreError> {
    let existing: i64 = conn
        .query_row("SELECT COUNT(*) FROM categories", [], |row| row.get(0))
        .db()?;
    if existing > 0 {
        return Ok(0);
    }

    let now = now_unix();
    let tx = conn.transaction().db()?;
    for (name, icon, sort_order) in DEFAULT_CATEGORIES {
        tx.execute(
            "INSERT OR IGNORE INTO categories (name, icon, sort_order, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![name, icon, sort_order, now],
        )
        .db()?;
    }
    tx.commit().db()?;
    Ok(DEFAULT_CATEGORIES.len())
}
