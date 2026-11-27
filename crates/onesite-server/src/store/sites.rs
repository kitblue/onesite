//! 站点表访问：增删改查、批量排序、可见性切换、点击统计。

use onesite_core::error::CoreError;
use onesite_core::model::{now_unix, unix_to_day, Page, Site};
use onesite_core::validate::{self, Pagination};
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::store::{Db, DbResultExt};

/// 站点列表查询列。
pub const SELECT_COLUMNS: &str = "id, title, url, description, icon_url, category_id, slug, \
     sort_order, is_pinned, is_visible, click_count, created_at, updated_at";

/// 统一排序：置顶优先，其次手工排序，最后按 ID 保证分页稳定。
const ORDER_BY: &str = "ORDER BY is_pinned DESC, sort_order ASC, id ASC";

fn map_row(row: &Row<'_>) -> rusqlite::Result<Site> {
    Ok(Site {
        id: row.get(0)?,
        title: row.get(1)?,
        url: row.get(2)?,
        description: row.get(3)?,
        icon_url: row.get(4)?,
        category_id: row.get(5)?,
        slug: row.get(6)?,
        sort_order: row.get(7)?,
        is_pinned: row.get::<_, i64>(8)? != 0,
        is_visible: row.get::<_, i64>(9)? != 0,
        click_count: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

/// 站点筛选条件（全部可选）。
#[derive(Debug, Clone, Default)]
pub struct SiteFilter {
    /// 关键词，匹配标题 / 描述 / 地址。
    pub keyword: Option<String>,
    pub category_id: Option<i64>,
    /// `Some(true)` 只看可见，`Some(false)` 只看隐藏，`None` 全看。
    pub visible: Option<bool>,
}

impl SiteFilter {
    /// 校验并规范化筛选条件。
    pub fn normalize(mut self) -> Result<Self, CoreError> {
        self.keyword = validate::normalize_search(self.keyword.as_deref())?;
        if let Some(id) = self.category_id {
            if id <= 0 {
                return Err(CoreError::Validation("分类 ID 必须为正整数".to_owned()));
            }
        }
        Ok(self)
    }
}

/// 站点写入输入（新增与全量编辑共用）。
#[derive(Debug, Clone, Default)]
pub struct SiteInput {
    pub title: String,
    pub url: String,
    pub description: String,
    pub icon_url: String,
    pub category_id: Option<i64>,
    pub slug: Option<String>,
    pub sort_order: Option<i64>,
    pub is_pinned: bool,
    pub is_visible: bool,
}

impl SiteInput {
    /// 逐字段校验；`slug` 传空串等价于「不托管」。
    pub fn normalize(self) -> Result<NormalizedSite, CoreError> {
        let slug = match self.slug.as_deref().map(str::trim) {
            Some("") | None => None,
            Some(raw) => Some(validate::normalize_slug(raw)?),
        };
        Ok(NormalizedSite {
            title: validate::normalize_site_title(&self.title)?,
            url: validate::normalize_site_url(&self.url)?,
            description: validate::normalize_optional_text(
                Some(self.description.as_str()),
                validate::MAX_DESCRIPTION_LEN,
                "站点描述",
            )?,
            icon_url: validate::normalize_icon_url(Some(self.icon_url.as_str()))?,
            category_id: self.category_id,
            slug,
            sort_order: self.sort_order.map(|value| value.clamp(0, 1_000_000)),
            is_pinned: self.is_pinned,
            is_visible: self.is_visible,
        })
    }
}

/// 通过校验的站点输入。
#[derive(Debug, Clone)]
pub struct NormalizedSite {
    pub title: String,
    pub url: String,
    pub description: String,
    pub icon_url: String,
    pub category_id: Option<i64>,
    pub slug: Option<String>,
    pub sort_order: Option<i64>,
    pub is_pinned: bool,
    pub is_visible: bool,
}

/// 单次点击的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClickOutcome {
    pub site_id: i64,
    /// 站点的累计点击数（`sites.click_count`）。
    pub click_count: i64,
    /// 当日点击数（`click_stats.hits`）。
    pub hits: i64,
    /// 统计归属日期（UTC，`YYYY-MM-DD`）。
    pub day: String,
}

/// 门户统计概览。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalStats {
    pub total_sites: i64,
    pub visible_sites: i64,
    pub total_clicks: i64,
    pub today_clicks: i64,
}

/// 分页查询站点。
pub async fn list(
    db: &Db,
    filter: SiteFilter,
    pagination: Pagination,
) -> Result<Page<Site>, CoreError> {
    let keyword = filter.keyword.as_deref().map(validate::like_pattern);
    let category_id = filter.category_id;
    let visible = filter.visible.map(i64::from);

    db.run_blocking(move |conn| {
        let total: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sites
                 WHERE (?1 IS NULL OR title LIKE ?1 ESCAPE '\\'
                                  OR description LIKE ?1 ESCAPE '\\'
                                  OR url LIKE ?1 ESCAPE '\\')
                   AND (?2 IS NULL OR category_id = ?2)
                   AND (?3 IS NULL OR is_visible = ?3)",
                params![keyword, category_id, visible],
                |row| row.get(0),
            )
            .db()?;

        let sql = format!(
            "SELECT {SELECT_COLUMNS} FROM sites
             WHERE (?1 IS NULL OR title LIKE ?1 ESCAPE '\\'
                              OR description LIKE ?1 ESCAPE '\\'
                              OR url LIKE ?1 ESCAPE '\\')
               AND (?2 IS NULL OR category_id = ?2)
               AND (?3 IS NULL OR is_visible = ?3)
             {ORDER_BY}
             LIMIT ?4 OFFSET ?5"
        );
        let mut stmt = conn.prepare(&sql).db()?;
        let rows = stmt
            .query_map(
                params![
                    keyword,
                    category_id,
                    visible,
                    pagination.limit,
                    pagination.offset
                ],
                map_row,
            )
            .db()?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row.db()?);
        }
        Ok(Page::new(items, total, &pagination))
    })
    .await
}

/// 门户用：取全部可见站点（上限 1000 条，避免一次拉爆响应体）。
pub async fn list_visible(db: &Db) -> Result<Vec<Site>, CoreError> {
    db.run_blocking(|conn| {
        let sql = format!(
            "SELECT {SELECT_COLUMNS} FROM sites WHERE is_visible = 1 {ORDER_BY} LIMIT 1000"
        );
        let mut stmt = conn.prepare(&sql).db()?;
        let rows = stmt.query_map([], map_row).db()?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row.db()?);
        }
        Ok(items)
    })
    .await
}

/// 按 ID 查站点。
pub async fn find(db: &Db, id: i64) -> Result<Option<Site>, CoreError> {
    db.run_blocking(move |conn| {
        let sql = format!("SELECT {SELECT_COLUMNS} FROM sites WHERE id = ?1");
        conn.query_row(&sql, params![id], map_row).optional().db()
    })
    .await
}

/// 按 slug 查可见站点（托管入口使用）。
pub async fn find_visible_by_slug(db: &Db, slug: &str) -> Result<Option<Site>, CoreError> {
    let slug = slug.to_owned();
    db.run_blocking(move |conn| {
        let sql = format!("SELECT {SELECT_COLUMNS} FROM sites WHERE slug = ?1 AND is_visible = 1");
        conn.query_row(&sql, params![slug], map_row).optional().db()
    })
    .await
}

/// 新增站点。
pub async fn create(db: &Db, input: SiteInput) -> Result<Site, CoreError> {
    let input = input.normalize()?;
    let id = db
        .run_blocking(move |conn| {
            ensure_category(conn, input.category_id)?;
            let now = now_unix();
            let sort_order = match input.sort_order {
                Some(value) => value,
                None => next_sort_order(conn)?,
            };
            conn.execute(
                "INSERT INTO sites
                    (title, url, description, icon_url, category_id, slug, sort_order,
                     is_pinned, is_visible, click_count, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, ?10)",
                params![
                    input.title,
                    input.url,
                    input.description,
                    input.icon_url,
                    input.category_id,
                    input.slug,
                    sort_order,
                    i64::from(input.is_pinned),
                    i64::from(input.is_visible),
                    now
                ],
            )
            .map_err(map_conflict)?;
            Ok(conn.last_insert_rowid())
        })
        .await?;

    find(db, id)
        .await?
        .ok_or_else(|| CoreError::Db(format!("站点 {id} 创建后未能读回，可能存在并发删除")))
}

/// 全量更新站点。
///
/// `slug` 不参与更新：站点地址在导入（建站）时自动生成后即固定，
/// 编辑名称、描述等元信息不得改变已生效的 `/s/{slug}/` 访问地址。
pub async fn update(db: &Db, id: i64, input: SiteInput) -> Result<Site, CoreError> {
    let input = input.normalize()?;
    db.run_blocking(move |conn| {
        ensure_category(conn, input.category_id)?;
        let current: Option<i64> = conn
            .query_row(
                "SELECT sort_order FROM sites WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .db()?;
        let Some(current_sort) = current else {
            return Err(CoreError::NotFound(format!("站点 {id} 不存在")));
        };
        let sort_order = input.sort_order.unwrap_or(current_sort);
        conn.execute(
            "UPDATE sites SET
                 title = ?1, url = ?2, description = ?3, icon_url = ?4,
                 category_id = ?5, sort_order = ?6,
                 is_pinned = ?7, is_visible = ?8, updated_at = ?9
             WHERE id = ?10",
            params![
                input.title,
                input.url,
                input.description,
                input.icon_url,
                input.category_id,
                sort_order,
                i64::from(input.is_pinned),
                i64::from(input.is_visible),
                now_unix(),
                id
            ],
        )
        .map_err(map_conflict)?;
        Ok(())
    })
    .await?;

    find(db, id)
        .await?
        .ok_or_else(|| CoreError::NotFound(format!("站点 {id} 不存在")))
}

/// 切换可见性。
pub async fn set_visibility(db: &Db, id: i64, visible: bool) -> Result<Site, CoreError> {
    db.run_blocking(move |conn| {
        let affected = conn
            .execute(
                "UPDATE sites SET is_visible = ?1, updated_at = ?2 WHERE id = ?3",
                params![i64::from(visible), now_unix(), id],
            )
            .db()?;
        if affected == 0 {
            return Err(CoreError::NotFound(format!("站点 {id} 不存在")));
        }
        Ok(())
    })
    .await?;

    find(db, id)
        .await?
        .ok_or_else(|| CoreError::NotFound(format!("站点 {id} 不存在")))
}

/// 删除站点（点击统计随外键级联删除）。
pub async fn delete(db: &Db, id: i64) -> Result<(), CoreError> {
    db.run_blocking(move |conn| {
        let affected = conn
            .execute("DELETE FROM sites WHERE id = ?1", params![id])
            .db()?;
        if affected == 0 {
            return Err(CoreError::NotFound(format!("站点 {id} 不存在")));
        }
        Ok(())
    })
    .await
}

/// 按传入顺序批量重排站点（`ids[0]` 排最前）。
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
                    "UPDATE sites SET sort_order = ?1, updated_at = ?2 WHERE id = ?3",
                    params![sort_order, now_unix(), id],
                )
                .db()?;
            if affected == 0 {
                return Err(CoreError::NotFound(format!("站点 {id} 不存在")));
            }
            updated += affected;
        }
        tx.commit().db()?;
        Ok(updated)
    })
    .await
}

/// 原子累加一次点击：同日计数走 `UPSERT`，累计数同事务自增。
///
/// 返回 `None` 表示站点不存在或不可见（不泄露隐藏站点是否存在）。
pub async fn increment_click(db: &Db, site_id: i64) -> Result<Option<ClickOutcome>, CoreError> {
    db.run_blocking(move |conn| {
        let day = unix_to_day(now_unix());
        let tx = conn.transaction().db()?;

        let exists: Option<i64> = tx
            .query_row(
                "SELECT id FROM sites WHERE id = ?1 AND is_visible = 1",
                params![site_id],
                |row| row.get(0),
            )
            .optional()
            .db()?;
        if exists.is_none() {
            return Ok(None);
        }

        tx.execute(
            "UPDATE sites SET click_count = click_count + 1 WHERE id = ?1",
            params![site_id],
        )
        .db()?;
        tx.execute(
            "INSERT INTO click_stats (site_id, day, hits) VALUES (?1, ?2, 1)
             ON CONFLICT(site_id, day) DO UPDATE SET hits = hits + 1",
            params![site_id, day],
        )
        .db()?;

        let click_count: i64 = tx
            .query_row(
                "SELECT click_count FROM sites WHERE id = ?1",
                params![site_id],
                |row| row.get(0),
            )
            .db()?;
        let hits: i64 = tx
            .query_row(
                "SELECT hits FROM click_stats WHERE site_id = ?1 AND day = ?2",
                params![site_id, day],
                |row| row.get(0),
            )
            .db()?;
        tx.commit().db()?;

        Ok(Some(ClickOutcome {
            site_id,
            click_count,
            hits,
            day,
        }))
    })
    .await
}

/// 门户统计概览。
pub async fn portal_stats(db: &Db) -> Result<PortalStats, CoreError> {
    db.run_blocking(|conn| {
        let total_sites: i64 = conn
            .query_row("SELECT COUNT(*) FROM sites", [], |row| row.get(0))
            .db()?;
        let visible_sites: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sites WHERE is_visible = 1",
                [],
                |row| row.get(0),
            )
            .db()?;
        let total_clicks: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(click_count), 0) FROM sites",
                [],
                |row| row.get(0),
            )
            .db()?;
        let day = unix_to_day(now_unix());
        let today_clicks: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(hits), 0) FROM click_stats WHERE day = ?1",
                params![day],
                |row| row.get(0),
            )
            .db()?;
        Ok(PortalStats {
            total_sites,
            visible_sites,
            total_clicks,
            today_clicks,
        })
    })
    .await
}

/// 分类存在性校验（`None` 视为「未分类」，直接通过）。
fn ensure_category(conn: &Connection, category_id: Option<i64>) -> Result<(), CoreError> {
    let Some(id) = category_id else {
        return Ok(());
    };
    let found: Option<i64> = conn
        .query_row(
            "SELECT id FROM categories WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()
        .db()?;
    if found.is_none() {
        return Err(CoreError::Validation(format!("分类 {id} 不存在")));
    }
    Ok(())
}

/// 取下一个可用排序值（当前最大值 + 10）。
fn next_sort_order(conn: &Connection) -> Result<i64, CoreError> {
    let max: Option<i64> = conn
        .query_row("SELECT MAX(sort_order) FROM sites", [], |row| row.get(0))
        .db()?;
    Ok(max.unwrap_or(0) + 10)
}

/// 把唯一约束冲突翻译成可读的领域错误（slug 唯一）。
fn map_conflict(err: rusqlite::Error) -> CoreError {
    let text = err.to_string();
    if text.contains("UNIQUE") {
        CoreError::Conflict("站点标识（slug）已被占用".to_owned())
    } else {
        CoreError::Db(text)
    }
}
