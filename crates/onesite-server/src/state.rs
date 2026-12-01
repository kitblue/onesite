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

/// 导入作业的最终结果快照。
#[derive(Clone)]
pub enum ImportJobState {
    /// 解压与建站仍在进行。
    Running,
    /// 导入完成，值为返回给前端的完整结果。
    Done(serde_json::Value),
    /// 导入失败，保留错误码与文案。
    Failed { code: String, message: String },
}

/// 上传导入作业表：`complete` 只负责合并分片，解压与建站转后台执行，
/// 避免大包解压超过反向代理超时被掐断（前端会看到“上传连接中断”）。
#[derive(Clone, Default)]
pub struct ImportJobs {
    inner: Arc<Mutex<HashMap<String, ImportJobState>>>,
}

impl ImportJobs {
    pub fn new() -> Self {
        Self::default()
    }

    /// 登记一个刚开始的作业。
    pub fn start(&self, job_id: &str) {
        if let Ok(mut map) = self.inner.lock() {
            // 只保留近 64 条，防止长期运行后无限增长。
            if map.len() >= 64 {
                let stale: Vec<String> = map
                    .iter()
                    .filter(|(_, state)| !matches!(state, ImportJobState::Running))
                    .map(|(id, _)| id.clone())
                    .take(map.len() - 63)
                    .collect();
                for id in stale {
                    map.remove(&id);
                }
            }
            map.insert(job_id.to_owned(), ImportJobState::Running);
        }
    }

    /// 写入成功结果。
    pub fn finish(&self, job_id: &str, value: serde_json::Value) {
        if let Ok(mut map) = self.inner.lock() {
            map.insert(job_id.to_owned(), ImportJobState::Done(value));
        }
    }

    /// 写入失败结果。
    pub fn fail(&self, job_id: &str, code: &str, message: &str) {
        if let Ok(mut map) = self.inner.lock() {
            map.insert(
                job_id.to_owned(),
                ImportJobState::Failed {
                    code: code.to_owned(),
                    message: message.to_owned(),
                },
            );
        }
    }

    /// 查询作业状态。
    pub fn get(&self, job_id: &str) -> Option<ImportJobState> {
        self.inner
            .lock()
            .ok()
            .and_then(|map| map.get(job_id).cloned())
    }
}

/// 全局应用状态（廉价可克隆）。
#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub config: Arc<Config>,
    pub sessions: Arc<SessionStore>,
    /// 解析后的站点 / 导入包目录缓存（设置改动后置空重算）。
    dirs: Arc<Mutex<Option<crate::paths::SiteDirs>>>,
    /// 解析后的备份目录缓存（设置改动后置空重算）。
    backup_dir: Arc<Mutex<Option<std::path::PathBuf>>>,
    /// 进程启动时刻，用于 `/healthz` 暴露运行时长。
    started_at: Instant,
    /// 后台导入作业表。
    pub imports: ImportJobs,
}

impl AppState {
    pub fn new(db: Db, config: Config) -> Self {
        Self {
            db,
            config: Arc::new(config),
            sessions: Arc::new(SessionStore::new()),
            dirs: Arc::new(Mutex::new(None)),
            backup_dir: Arc::new(Mutex::new(None)),
            started_at: Instant::now(),
            imports: ImportJobs::new(),
        }
    }

    /// 读取缓存的目录解析结果。
    pub fn cached_dirs(&self) -> Option<crate::paths::SiteDirs> {
        self.dirs.lock().ok().and_then(|slot| slot.clone())
    }

    /// 写入目录解析结果。
    pub fn cache_dirs(&self, dirs: crate::paths::SiteDirs) {
        if let Ok(mut slot) = self.dirs.lock() {
            *slot = Some(dirs);
        }
    }

    /// 读取缓存的备份目录。
    pub fn cached_backup_dir(&self) -> Option<std::path::PathBuf> {
        self.backup_dir.lock().ok().and_then(|slot| slot.clone())
    }

    /// 写入解析后的备份目录。
    pub fn cache_backup_dir(&self, dir: std::path::PathBuf) {
        if let Ok(mut slot) = self.backup_dir.lock() {
            *slot = Some(dir);
        }
    }

    /// 让目录缓存失效（设置项变更后调用）。
    pub fn invalidate_dirs(&self) {
        if let Ok(mut slot) = self.dirs.lock() {
            *slot = None;
        }
        if let Ok(mut slot) = self.backup_dir.lock() {
            *slot = None;
        }
    }

    /// 已运行秒数。
    pub fn uptime_secs(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }
}
