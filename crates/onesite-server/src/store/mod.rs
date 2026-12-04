//! SQLite 连接与存储子模块。
//!
//! 设计要点：
//! - 单连接 + `Mutex`：本项目的写入量极小（站点元数据、点击统计），
//!   单连接可以天然避免 `SQLITE_BUSY` 竞争，同时保持内存占用最低；
//! - 全部 SQL 访问通过 `run_blocking` 进入 `spawn_blocking`，
//!   不阻塞 tokio 工作线程；
//! - 打开即启用 WAL、`busy_timeout`、外键约束。

pub mod admin;
pub mod audit;
pub mod bootstrap;
pub mod categories;
pub mod donation;
pub mod icon_library;
pub mod legacy;
pub mod migrations;
pub mod sessions;
pub mod settings;
pub mod sites;
pub mod tokens;
pub mod users;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use onesite_core::error::CoreError;
use rusqlite::Connection;
use tracing::{info, warn};

/// 数据库句柄（`Arc` 内部共享，克隆廉价）。
#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
    path: PathBuf,
}

impl Db {
    /// 写锁等待上限，与设计方案一致。
    pub const BUSY_TIMEOUT_MS: u64 = 5_000;

    /// 打开（必要时创建）数据库文件，并启用 WAL / busy_timeout / 外键。
    pub fn open(path: &Path, data_dir: &Path) -> Result<Self, CoreError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::create_dir_all(data_dir)?;

        let conn = Connection::open(path)
            .map_err(|err| CoreError::Db(format!("打开数据库 {} 失败：{err}", path.display())))?;

        conn.busy_timeout(Duration::from_millis(Self::BUSY_TIMEOUT_MS))
            .map_err(|err| CoreError::Db(format!("设置 busy_timeout 失败：{err}")))?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|err| CoreError::Db(format!("启用 WAL 失败：{err}")))?;
        conn.pragma_update(None, "synchronous", "NORMAL")
            .map_err(|err| CoreError::Db(format!("设置 synchronous 失败：{err}")))?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(|err| CoreError::Db(format!("启用外键失败：{err}")))?;

        let journal_mode: String = conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .map_err(|err| CoreError::Db(format!("读取 journal_mode 失败：{err}")))?;
        if journal_mode.eq_ignore_ascii_case("wal") {
            info!(journal_mode, "数据库已启用 WAL");
        } else {
            // 某些网络盘 / 只读挂载不支持 WAL，此时退化为默认模式但功能不受影响。
            warn!(
                journal_mode,
                "当前存储介质未启用 WAL，并发性能会下降；请把数据库放在本地磁盘"
            );
        }

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            path: path.to_path_buf(),
        })
    }

    /// 数据库文件路径。
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 在阻塞线程池中独占连接执行一段数据库操作。
    pub async fn run_blocking<F, T>(&self, f: F) -> Result<T, CoreError>
    where
        F: FnOnce(&mut Connection) -> Result<T, CoreError> + Send + 'static,
        T: Send + 'static,
    {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let mut guard = conn
                .lock()
                .map_err(|_| CoreError::Db("数据库连接锁已中毒（内部错误）".to_owned()))?;
            f(&mut guard)
        })
        .await
        .map_err(|err| CoreError::Db(format!("数据库后台任务异常：{err}")))?
    }

    /// 在阻塞线程里直接取连接执行（调用方已在阻塞上下文时用这个，
    /// 异步上下文请一律走 [`Db::run_blocking`]，否则会阻塞 tokio 工作线程）。
    pub fn with_conn<F, T>(&self, f: F) -> Result<T, CoreError>
    where
        F: FnOnce(&mut Connection) -> Result<T, CoreError>,
    {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| CoreError::Db("数据库连接锁已中毒（内部错误）".to_owned()))?;
        f(&mut guard)
    }

    /// 读取当前 schema 版本（`PRAGMA user_version`）。
    pub async fn schema_version(&self) -> Result<i64, CoreError> {
        self.run_blocking(|conn| {
            conn.query_row("PRAGMA user_version", [], |row| row.get(0))
                .db()
        })
        .await
    }
}

/// 把 `rusqlite::Result` 收敛为 `CoreError`，避免每处都写 `map_err`。
pub trait DbResultExt<T> {
    fn db(self) -> Result<T, CoreError>;
}

impl<T> DbResultExt<T> for rusqlite::Result<T> {
    fn db(self) -> Result<T, CoreError> {
        self.map_err(|err| CoreError::Db(err.to_string()))
    }
}
