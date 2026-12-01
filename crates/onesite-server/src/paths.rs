//! 站点与导入包的存放目录解析。
//!
//! 目录来源优先级：
//! 1. 后台设置项 [`DATA_ROOT_KEY`]（`hosting.data_root`，绝对路径），站点落在
//!    `<root>/sites`、导入包落在 `<root>/zips`；
//! 2. 未设置时回退到启动配置（`ONESITE_HOME` / `ONESITE_SITES_DIR` /
//!    `ONESITE_ZIPS_DIR`），打包场景下由 `config` 脚本指向 `@appshare` 共享目录。
//!
//! 解析结果缓存在 [`AppState`] 里，设置写入后由设置接口调用
//! [`crate::state::AppState::invalidate_dirs`] 让下一次请求重新解析。

use std::path::{Path, PathBuf};

use onesite_core::error::CoreError;

use crate::state::AppState;
use crate::store::settings;

/// 后台可配置的数据根目录键。
pub const DATA_ROOT_KEY: &str = "hosting.data_root";

/// 解析后的目录集合。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteDirs {
    /// 设置项指定的根目录；`None` 表示沿用启动配置。
    pub root: Option<PathBuf>,
    /// 站点目录（每个站点一个子目录）。
    pub sites_dir: PathBuf,
    /// 导入包目录（`import/` 放上传暂存，`<slug>.zip` 放归档）。
    pub zips_dir: PathBuf,
}

impl SiteDirs {
    /// 以某个根目录派生站点目录与包目录。
    pub fn with_root(root: PathBuf) -> Self {
        Self {
            sites_dir: root.join("sites"),
            zips_dir: root.join("zips"),
            root: Some(root),
        }
    }

    /// 沿用启动配置的目录布局。
    pub fn from_config(state: &AppState) -> Self {
        Self {
            root: None,
            sites_dir: state.config.paths.sites_dir.clone(),
            zips_dir: state.config.paths.zips_dir.clone(),
        }
    }

    /// 目录是否来自后台设置（而不是启动配置）。
    pub fn is_custom(&self) -> bool {
        self.root.is_some()
    }

    /// 给前端展示的数据根目录（未设置时展示站点目录的父目录）。
    pub fn data_root_display(&self) -> String {
        let path = match &self.root {
            Some(root) => root.clone(),
            None => self
                .sites_dir
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.sites_dir.clone()),
        };
        path.to_string_lossy().to_string()
    }

    /// 确保两个目录存在。
    pub fn ensure(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.sites_dir)?;
        std::fs::create_dir_all(&self.zips_dir)?;
        Ok(())
    }
}

/// 读取当前生效的目录（带进程内缓存）。
pub async fn resolve(state: &AppState) -> SiteDirs {
    if let Some(cached) = state.cached_dirs() {
        return cached;
    }
    let raw = settings::load(&state.db)
        .await
        .ok()
        .and_then(|flat| flat.get(DATA_ROOT_KEY).cloned())
        .unwrap_or_default();
    let dirs = match parse_data_root(&raw) {
        Some(root) => SiteDirs::with_root(root),
        None => SiteDirs::from_config(state),
    };
    state.cache_dirs(dirs.clone());
    dirs
}

/// 判定绝对路径：目标平台是 Linux，但开发机可能是 Windows，
/// 这里把 `/` 开头的 POSIX 路径也一并认作绝对路径，避免本机调试时被误判为相对路径。
fn is_absolute_any(trimmed: &str) -> bool {
    trimmed.starts_with('/') || Path::new(trimmed).is_absolute()
}

/// 把设置里的字符串解析成绝对路径；空值或相对路径一律当作“未设置”。
pub fn parse_data_root(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if is_absolute_any(trimmed) {
        Some(PathBuf::from(trimmed))
    } else {
        None
    }
}

/// 保存前校验数据根目录：必须是绝对路径，且能创建、能写入。
///
/// 空字符串表示“恢复为启动配置的默认目录”，直接放行。
pub fn validate_data_root(raw: &str, writable: bool) -> Result<(), CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    if !is_absolute_any(trimmed) {
        return Err(CoreError::Validation(
            "数据目录必须是绝对路径，例如 /vol1/@appshare/OneSite".to_owned(),
        ));
    }
    if !writable {
        return Ok(());
    }
    let path = Path::new(trimmed);
    std::fs::create_dir_all(path).map_err(|err| {
        CoreError::Validation(format!("无法创建数据目录 {trimmed}：{err}"))
    })?;
    let probe = path.join(format!(".onesite-write-test-{}", std::process::id()));
    std::fs::write(&probe, b"ok").map_err(|err| {
        CoreError::Validation(format!("数据目录 {trimmed} 不可写：{err}"))
    })?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_or_relative_root_is_ignored() {
        assert!(parse_data_root("").is_none());
        assert!(parse_data_root("   ").is_none());
        assert!(parse_data_root("sites").is_none());
        assert_eq!(
            parse_data_root("/vol1/@appshare/OneSite"),
            Some(PathBuf::from("/vol1/@appshare/OneSite"))
        );
    }

    #[test]
    fn validate_rejects_relative_path() {
        assert!(validate_data_root("relative/path", false).is_err());
        assert!(validate_data_root("", false).is_ok());
    }
}
