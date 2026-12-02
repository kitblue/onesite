//! 日志落盘：把 tracing 输出同时写到标准输出与 `data_dir/logs/onesite.log`。
//!
//! 单文件超过当前上限（默认 [`MAX_LOG_BYTES`]，可在后台「高级与维护」调整）
//! 时滚动为 `onesite.log.1`（只保留一代），既支撑后台「日志」视图的实时查看，
//! 又不会无限占用磁盘。

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use tracing_subscriber::fmt::MakeWriter;

/// 单个日志文件的默认上限：8 MiB。
pub const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;

/// 运行期生效的日志上限（字节），由设置项 `advanced.log_max_mb` 同步。
static MAX_BYTES: AtomicU64 = AtomicU64::new(MAX_LOG_BYTES);

/// 更新日志滚动上限（字节）；0 会被忽略，保持原值。
pub fn set_max_bytes(bytes: u64) {
    if bytes > 0 {
        MAX_BYTES.store(bytes, Ordering::Relaxed);
    }
}

/// 当前生效的日志滚动上限（字节）。
pub fn max_bytes() -> u64 {
    MAX_BYTES.load(Ordering::Relaxed)
}
/// 日志目录名（相对 `data_dir`）。
pub const LOG_DIR: &str = "logs";
/// 日志文件名。
pub const LOG_FILE: &str = "onesite.log";

/// 返回日志文件路径（目录不存在时按需创建）。
pub fn log_path(data_dir: &Path) -> PathBuf {
    data_dir.join(LOG_DIR).join(LOG_FILE)
}

/// 确保日志目录存在，返回日志文件路径。
pub fn ensure_log_dir(data_dir: &Path) -> io::Result<PathBuf> {
    let dir = data_dir.join(LOG_DIR);
    fs::create_dir_all(&dir)?;
    Ok(dir.join(LOG_FILE))
}

struct Inner {
    path: PathBuf,
    file: Option<File>,
    size: u64,
    broken: bool,
}

/// 可克隆的写盘句柄，实现 [`MakeWriter`] 供 `tracing_subscriber` 使用。
#[derive(Clone)]
pub struct TeeWriter {
    inner: Arc<Mutex<Inner>>,
}

impl fmt::Debug for TeeWriter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TeeWriter")
            .field("inner", &"<log file>")
            .finish()
    }
}

impl TeeWriter {
    /// 打开（或追加）日志文件；打不开时退化为空实现，不影响服务启动。
    pub fn new(path: PathBuf) -> Self {
        let (file, size) = match open(&path) {
            Ok((file, size)) => (Some(file), size),
            Err(_) => (None, 0),
        };
        let broken = file.is_none();
        Self {
            inner: Arc::new(Mutex::new(Inner {
                path,
                file,
                size,
                broken,
            })),
        }
    }

    /// 当前日志文件路径。
    pub fn path(&self) -> PathBuf {
        self.inner
            .lock()
            .map(|inner| inner.path.clone())
            .unwrap_or_default()
    }
}

/// 打开文件并返回（文件句柄, 当前大小）。
fn open(path: &Path) -> io::Result<(File, u64)> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    let size = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    Ok((file, size))
}

impl Write for TeeWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut inner = match self.inner.lock() {
            Ok(inner) => inner,
            Err(poisoned) => poisoned.into_inner(),
        };
        if inner.broken {
            return Ok(buf.len());
        }
        if inner.file.is_none() {
            match open(&inner.path) {
                Ok((file, size)) => {
                    inner.file = Some(file);
                    inner.size = size;
                }
                Err(_) => {
                    inner.broken = true;
                    return Ok(buf.len());
                }
            }
        }
        if let Some(file) = inner.file.as_mut() {
            if file.write_all(buf).is_err() {
                inner.broken = true;
                return Ok(buf.len());
            }
        }
        inner.size = inner.size.saturating_add(buf.len() as u64);
        if inner.size > max_bytes() {
            rotate(&mut inner);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Ok(mut inner) = self.inner.lock() {
            if let Some(file) = inner.file.as_mut() {
                let _ = file.flush();
            }
        }
        Ok(())
    }
}

/// 滚动日志：关闭当前文件，改名到 `.1`，重新打开空文件。
fn rotate(inner: &mut Inner) {
    inner.file = None;
    let backup = inner.path.with_extension("log.1");
    let _ = fs::rename(&inner.path, &backup);
    match open(&inner.path) {
        Ok((file, size)) => {
            inner.file = Some(file);
            inner.size = size;
        }
        Err(_) => {
            inner.broken = true;
        }
    }
}

impl<'a> MakeWriter<'a> for TeeWriter {
    type Writer = TeeWriter;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}
