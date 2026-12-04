//! 版本化迁移：用 `PRAGMA user_version` 记录已应用到的版本号。
//!
//! 每个元素是一条不可变迁移脚本，索引即目标版本（`MIGRATIONS[0]` 对应 v1）。
//! **已发布的脚本禁止修改**，只能追加新脚本，否则老库升级会与实际结构不符。

use onesite_core::error::CoreError;
use rusqlite::Connection;
use tracing::info;

use crate::store::DbResultExt;

/// 当前程序支持的最高 schema 版本。
pub const LATEST_VERSION: i64 = MIGRATIONS.len() as i64;

/// 迁移脚本列表（顺序不可变更）。
pub const MIGRATIONS: &[&str] = &[
    SCHEMA_V1,
    SCHEMA_V2,
    SCHEMA_V3,
    SCHEMA_V4,
    SCHEMA_V5,
    SCHEMA_V6,
    SCHEMA_V7,
    SCHEMA_V8,
];

/// 生成初始 schema。
const SCHEMA_V1: &str = r#"
CREATE TABLE IF NOT EXISTS users (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    username             TEXT    NOT NULL UNIQUE,
    password_hash        TEXT    NOT NULL,
    role                 TEXT    NOT NULL DEFAULT 'user' CHECK (role IN ('admin', 'user')),
    must_change_password INTEGER NOT NULL DEFAULT 0 CHECK (must_change_password IN (0, 1)),
    created_at           INTEGER NOT NULL,
    updated_at           INTEGER NOT NULL,
    last_login_at        INTEGER
);

CREATE TABLE IF NOT EXISTS sessions (
    token      TEXT    PRIMARY KEY,
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    user_agent TEXT,
    ip         TEXT
);
CREATE INDEX IF NOT EXISTS idx_sessions_user    ON sessions(user_id);
CREATE INDEX IF NOT EXISTS idx_sessions_expires ON sessions(expires_at);

CREATE TABLE IF NOT EXISTS categories (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT    NOT NULL UNIQUE,
    icon       TEXT    NOT NULL DEFAULT '',
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sites (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    title        TEXT    NOT NULL,
    url          TEXT    NOT NULL,
    description  TEXT    NOT NULL DEFAULT '',
    icon_url     TEXT    NOT NULL DEFAULT '',
    category_id  INTEGER REFERENCES categories(id) ON DELETE SET NULL,
    sort_order   INTEGER NOT NULL DEFAULT 0,
    is_pinned    INTEGER NOT NULL DEFAULT 0 CHECK (is_pinned IN (0, 1)),
    is_visible   INTEGER NOT NULL DEFAULT 1 CHECK (is_visible IN (0, 1)),
    click_count  INTEGER NOT NULL DEFAULT 0,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_sites_category ON sites(category_id);
CREATE INDEX IF NOT EXISTS idx_sites_sort     ON sites(category_id, sort_order);

CREATE TABLE IF NOT EXISTS settings (
    key        TEXT PRIMARY KEY,
    value      TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS click_stats (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    site_id INTEGER NOT NULL REFERENCES sites(id) ON DELETE CASCADE,
    day     TEXT    NOT NULL,
    hits    INTEGER NOT NULL DEFAULT 0,
    UNIQUE (site_id, day)
);
CREATE INDEX IF NOT EXISTS idx_click_stats_day ON click_stats(day);

CREATE TABLE IF NOT EXISTS audit_logs (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    actor_id   INTEGER,
    action     TEXT    NOT NULL,
    target     TEXT    NOT NULL DEFAULT '',
    detail     TEXT    NOT NULL DEFAULT '',
    ip         TEXT,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_audit_logs_created ON audit_logs(created_at);
"#;

/// 追加站点托管标识（P2）。
///
/// `slug` 为可空：为空表示该站点只在门户里以「外链」形式出现；
/// 非空表示同时把 `sites_dir/{slug}/` 目录作为静态站点托管在 `/s/{slug}/`。
/// 唯一索引带 `WHERE slug IS NOT NULL` 过滤，避免多个外链站点互相冲突。
const SCHEMA_V2: &str = r#"
ALTER TABLE sites ADD COLUMN slug TEXT;
CREATE UNIQUE INDEX IF NOT EXISTS idx_sites_slug ON sites(slug) WHERE slug IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_sites_visible_sort ON sites(is_visible, sort_order, id);
CREATE INDEX IF NOT EXISTS idx_sites_category ON sites(category_id);
"#;

/// 记录 2.x `data/db.json` 的导入历史（P4）。
///
/// - `digest` 为导入源文件内容的 SHA-256：同一份文件的重复导入在入口即被跳过，
///   保证「重复执行幂等」；
/// - `summary` 存本次导入的计数快照，便于事后核对迁移前后条数。
const SCHEMA_V3: &str = r#"
CREATE TABLE IF NOT EXISTS legacy_imports (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    source      TEXT    NOT NULL,
    digest      TEXT    NOT NULL,
    imported_at INTEGER NOT NULL,
    summary     TEXT    NOT NULL DEFAULT ''
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_legacy_imports_digest ON legacy_imports(digest);
"#;

/// 站点技术指纹缓存（P5）。
///
/// - `digest` 是站点目录的轻量指纹（文件数 + 总字节 + 最新 mtime），
///   目录没变过就直接复用 `payload`，不必每次打开详情页都重扫；
/// - `payload` 是 `[{group,label,evidence}]` 的 JSON 数组；
/// - 站点删除时由外键级联清理。
const SCHEMA_V4: &str = r#"
CREATE TABLE IF NOT EXISTS site_tech (
    site_id    INTEGER PRIMARY KEY REFERENCES sites(id) ON DELETE CASCADE,
    digest     TEXT    NOT NULL DEFAULT '',
    payload    TEXT    NOT NULL DEFAULT '[]',
    updated_at INTEGER NOT NULL
);
"#;

/// 外部 API 令牌（v5）。
///
/// - 只存 `token_hash`（SHA-256 十六进制），明文令牌仅在创建响应里出现一次；
/// - `prefix` 是令牌前 8 位，用于列表展示与人工核对，也可走索引定位；
/// - `scopes` 是逗号分隔的权限集合：`read` 只允许 GET 类读接口，`write` 放开写接口；
/// - `created_by` 记录签发人，签发人被删后令牌保留但失去宿主，鉴权时直接拒绝。
const SCHEMA_V5: &str = r#"
CREATE TABLE IF NOT EXISTS api_tokens (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    name         TEXT    NOT NULL,
    prefix       TEXT    NOT NULL,
    token_hash   TEXT    NOT NULL UNIQUE,
    scopes       TEXT    NOT NULL DEFAULT 'read',
    created_by   INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at   INTEGER NOT NULL,
    last_used_at INTEGER,
    expires_at   INTEGER
);
CREATE INDEX IF NOT EXISTS idx_api_tokens_prefix ON api_tokens(prefix);
"#;

/// 令牌明文可回看（v6）。
///
/// - `token_value` 保存完整令牌，供后台「查看 / 复制」；
/// - 鉴权仍走 `token_hash`，明文只用于人工取用；
/// - 升级前签发的历史行该列为 NULL，后台提示重新签发。
const SCHEMA_V6: &str = r#"
ALTER TABLE api_tokens ADD COLUMN token_value TEXT;
"#;

/// 分类图标候选库（v7）。
///
/// 后台「分类」页的候选图标除了内置图标键，还允许上传自有图片。
/// 图片直接以 BLOB 存库、按 `/icon-library/{id}` 输出，不在数据目录里另建图片文件，
/// 保证目录里只有站点、压缩包、数据库与日志几类东西。
/// `name` 是写进 `categories.icon` 的图标键（形如 `custom-3`），与内置键共用同一字段。
const SCHEMA_V7: &str = r#"
CREATE TABLE IF NOT EXISTS icon_library (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT    NOT NULL UNIQUE,
    mime       TEXT    NOT NULL,
    bytes      BLOB    NOT NULL,
    size       INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_icon_library_name ON icon_library(name);
"#;

/// 打赏收款码（v8）。
///
/// 后台「设置 → 打赏」上传的收款码图片同样以 BLOB 存库，按 `/donation/qr` 输出，
/// 数据目录里不会多出图片文件。表内固定只有一行（`id = 1`）：
/// 没有这一行就表示「使用内置默认图」，清除时直接删行即可。
const SCHEMA_V8: &str = r#"
CREATE TABLE IF NOT EXISTS donation_qr (
    id         INTEGER PRIMARY KEY CHECK (id = 1),
    mime       TEXT    NOT NULL,
    bytes      BLOB    NOT NULL,
    size       INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
"#;

/// 把数据库升级到 [`LATEST_VERSION`]，返回升级后的版本号。
///
/// 每条迁移在独立事务中执行，`user_version` 与 DDL 同步提交，
/// 因此中途失败不会留下「半张表」。
pub fn migrate(conn: &mut Connection) -> Result<i64, CoreError> {
    let current: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .db()?;

    if current > LATEST_VERSION {
        return Err(CoreError::Db(format!(
            "数据库 schema 版本为 {current}，高于当前程序支持的 {LATEST_VERSION}，请升级程序后再启动"
        )));
    }

    let mut version = current;
    while version < LATEST_VERSION {
        let target = version + 1;
        let script = MIGRATIONS[version as usize];
        let tx = conn.transaction().db()?;
        tx.execute_batch(script)
            .map_err(|err| CoreError::Db(format!("迁移 v{target} 执行失败：{err}")))?;
        tx.pragma_update(None, "user_version", target).db()?;
        tx.commit().db()?;
        info!(version = target, "已应用数据库迁移");
        version = target;
    }

    Ok(version)
}
