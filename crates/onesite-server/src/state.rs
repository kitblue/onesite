//! 应用共享状态。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use onesite_core::config::Config;

use crate::store::Db;

/// 内存中的会话索引：`token -> 用户 ID`。
///
/// 只在 `ensure_session` 命中数据库后写入，作为短路径缓存；
/// 进程重启后自然失效，不影响持久化在 `sessions` 表里的会话。
#[derive(Default)]
pub struct SessionStore {
    cache: Mutex<HashMap<String, i64>>,
}

impl SessionStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, token: &str) -> Option<i64> {
        self.cache
            .lock()
            .ok()
            .and_then(|map| map.get(token).copied())
    }

    pub fn insert(&self, token: &str, user_id: i64) {
        if let Ok(mut map) = self.cache.lock() {
            map.insert(token.to_owned(), user_id);
        }
    }

    pub fn remove(&self, token: &str) {
        if let Ok(mut map) = self.cache.lock() {
            map.remove(token);
        }
    }

    pub fn len(&self) -> usize {
        self.cache.lock().map(|map| map.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// 全局应用状态（廉价可克隆）。
#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub config: Arc<Config>,
    pub sessions: Arc<SessionStore>,
    /// 进程启动时刻，用于 `/healthz` 暴露运行时长。
    started_at: Instant,
}

impl AppState {
    pub fn new(db: Db, config: Config) -> Self {
        Self {
            db,
            config: Arc::new(config),
            sessions: Arc::new(SessionStore::new()),
            started_at: Instant::now(),
        }
    }

    /// 已运行秒数。
    pub fn uptime_secs(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }
}
