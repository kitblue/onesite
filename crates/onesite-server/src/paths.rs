//! 站点、导入包与备份目录解析。
//!
//! 目录支持「变量 + 绝对路径」两种写法，变量在运行时按本机实际存储卷展开，
//! 因此同一份配置在 `/vol1`、`/vol2`、`/volume1` 等不同卷号的机器上都能直接用：
//!
//! - `${VOL}`：自动识别到的存储卷根，如 `/vol1`；
//! - `${APPSHARE}`：卷内的共享目录，即 `${VOL}/@appshare`。
//!
//! 目录来源优先级：
//! 1. 后台设置 [`DATA_ROOT_KEY`]（`hosting.data_root`）：站点落 `<root>/sites`、
//!    导入包落 `<root>/zips`；
//! 2. 未设置时按 [`DEFAULT_DATA_ROOT_VAR`]（`${APPSHARE}/OneSite`）展开；
//! 3. 变量展开失败（例如非飞牛环境认不到 `/vol*`）时回退到启动配置
//!    （`ONESITE_HOME` / `ONESITE_SITES_DIR` / `ONESITE_ZIPS_DIR`）。
//!
//! 备份目录同理：默认 [`DEFAULT_BACKUP_VAR`]（`${APPSHARE}/backups`），
//! 展开失败回退到 `data_dir/backups`。
//!
//! 解析结果缓存在 [`AppState`] 里，设置写入后由设置接口调用
//! [`crate::state::AppState::invalidate_dirs`] 让下一次请求重新解析。

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use onesite_core::error::CoreError;

use crate::state::AppState;
use crate::store::settings;

/// 后台可配置的数据根目录键。
pub const DATA_ROOT_KEY: &str = "hosting.data_root";

/// 后台可配置的备份目录键。
pub const BACKUP_DIR_KEY: &str = "backup.dir";

/// 默认文档设置键（站点运行探测与托管共用同一入口文件名）。
pub const INDEX_FILE_KEY: &str = "hosting.index_file";

/// 存储卷根变量。
pub const VOL_VAR: &str = "${VOL}";

/// 共享目录变量。
pub const APPSHARE_VAR: &str = "${APPSHARE}";

/// 数据目录默认表达式（未设置时使用）。
pub const DEFAULT_DATA_ROOT_VAR: &str = "${APPSHARE}/OneSite";

/// 备份目录默认表达式（未设置时使用）。
pub const DEFAULT_BACKUP_VAR: &str = "${APPSHARE}/backups";

/// 探测卷号时的上限（`/vol24` 封顶，再多也不像真实卷号）。
const MAX_VOL_PROBE: u32 = 24;

/// 解析后的目录集合。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteDirs {
    /// 设置项里的原始表达式（可能含变量）；空串表示按默认表达式展开。
    pub expression: String,
    /// 展开后的根目录；`None` 表示展开失败、沿用启动配置。
    pub root: Option<PathBuf>,
    /// 站点目录（每个站点一个子目录）。
    pub sites_dir: PathBuf,
    /// 导入包目录（`import/` 放上传暂存，`<slug>.zip` 放归档）。
    pub zips_dir: PathBuf,
    /// 自动识别到的存储卷根。
    pub vol: Option<PathBuf>,
}

impl SiteDirs {
    /// 以某个根目录派生站点目录与包目录。
    pub fn with_root(root: PathBuf, expression: String, vol: Option<PathBuf>) -> Self {
        Self {
            sites_dir: root.join("sites"),
            zips_dir: root.join("zips"),
            root: Some(root),
            expression,
            vol,
        }
    }

    /// 沿用启动配置的目录布局。
    pub fn from_config(state: &AppState) -> Self {
        Self {
            expression: String::new(),
            root: None,
            sites_dir: state.config.paths.sites_dir.clone(),
            zips_dir: state.config.paths.zips_dir.clone(),
            vol: None,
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

/// 自动识别的存储卷根（进程内只探测一次）。
///
/// 判定顺序：`ONESITE_VOL` 环境变量 → 首个含 `@appshare` 的 `/vol<N>` →
/// 卷号最小的 `/vol<N>`。非 Unix 环境（开发机）不猜，直接返回 `None`。
pub fn detect_vol() -> Option<PathBuf> {
    static CACHE: OnceLock<Option<PathBuf>> = OnceLock::new();
    CACHE.get_or_init(probe_vol).clone()
}

fn probe_vol() -> Option<PathBuf> {
    if let Ok(raw) = std::env::var("ONESITE_VOL") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            if path.is_dir() {
                return Some(path);
            }
        }
    }
    let volumes = list_volumes();
    if let Some(found) = volumes
        .iter()
        .find(|path| path.join("@appshare").is_dir())
        .cloned()
    {
        return Some(found);
    }
    volumes.into_iter().next()
}

/// 本机存在的存储卷根清单（按卷号升序）。
pub fn list_volumes() -> Vec<PathBuf> {
    if cfg!(windows) {
        return Vec::new();
    }
    (1..=MAX_VOL_PROBE)
        .map(|index| PathBuf::from(format!("/vol{index}")))
        .filter(|path| path.is_dir())
        .collect()
}

/// 展开目录变量，返回绝对路径；变量无法展开时返回 `None`。
pub fn expand(raw: &str, vol: Option<&Path>) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut text = trimmed.to_owned();
    let needs_vol = contains_var(&text, "VOL") || contains_var(&text, "APPSHARE");
    let vol_path = match (needs_vol, vol) {
        (true, Some(vol)) => vol.to_string_lossy().to_string(),
        (true, None) => return None,
        (false, _) => String::new(),
    };
    let appshare = if vol_path.is_empty() {
        String::new()
    } else {
        format!("{}/@appshare", vol_path.trim_end_matches('/'))
    };
    text = replace_var(&text, "APPSHARE", &appshare);
    text = replace_var(&text, "VOL", &vol_path);
    if let Some(unknown) = unknown_vars(&text) {
        // 未知变量不猜，交给校验阶段报错。
        let _ = unknown;
        return None;
    }
    if is_absolute_any(&text) {
        Some(PathBuf::from(text))
    } else {
        None
    }
}

/// 找出表达式里第一个未知变量名（`${XXX}` / `$XXX`）。
pub fn unknown_vars(raw: &str) -> Option<String> {
    let chars: Vec<char> = raw.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] != '$' {
            index += 1;
            continue;
        }
        let start = index;
        index += 1;
        let braced = chars.get(index) == Some(&'{');
        if braced {
            index += 1;
        }
        let mut name = String::new();
        while index < chars.len() && (chars[index].is_ascii_alphanumeric() || chars[index] == '_') {
            name.push(chars[index]);
            index += 1;
        }
        if braced {
            if chars.get(index) != Some(&'}') {
                return Some(raw[start..].chars().take(16).collect());
            }
            index += 1;
        }
        if name.is_empty() {
            continue;
        }
        let upper = name.to_ascii_uppercase();
        if upper != "VOL" && upper != "APPSHARE" {
            return Some(upper);
        }
    }
    None
}

fn contains_var(raw: &str, name: &str) -> bool {
    raw.to_ascii_uppercase().contains(&format!("${{{name}}}"))
        || raw.to_ascii_uppercase().contains(&format!("${name}"))
}

fn replace_var(raw: &str, name: &str, value: &str) -> String {
    if value.is_empty() {
        return raw.to_owned();
    }
    let upper = raw.to_ascii_uppercase();
    let mut out = String::with_capacity(raw.len());
    let mut cursor = 0usize;
    for pattern in [format!("${{{name}}}"), format!("${name}")] {
        while let Some(found) = upper[cursor..].find(&pattern) {
            let begin = cursor + found;
            out.push_str(&raw[cursor..begin]);
            out.push_str(value);
            cursor = begin + pattern.len();
        }
        if cursor >= raw.len() {
            break;
        }
    }
    out.push_str(&raw[cursor..]);
    out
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
    let dirs = resolve_with(&raw, state);
    state.cache_dirs(dirs.clone());
    dirs
}

/// 按表达式解析数据目录（空串走默认表达式，展开失败回退启动配置）。
pub fn resolve_with(raw: &str, state: &AppState) -> SiteDirs {
    let trimmed = raw.trim();
    if !trimmed.is_empty() && unknown_vars(trimmed).is_some() {
        return SiteDirs::from_config(state);
    }
    let expression = if trimmed.is_empty() {
        DEFAULT_DATA_ROOT_VAR.to_owned()
    } else {
        trimmed.to_owned()
    };
    let vol = detect_vol();
    match expand(&expression, vol.as_deref()) {
        Some(root) => SiteDirs::with_root(root, trimmed.to_owned(), vol),
        None => SiteDirs::from_config(state),
    }
}

/// 读取备份目录：空串走默认表达式，展开失败回退 `data_dir/backups`。
pub async fn resolve_backup(state: &AppState) -> PathBuf {
    let raw = settings::load(&state.db)
        .await
        .ok()
        .and_then(|flat| flat.get(BACKUP_DIR_KEY).cloned())
        .unwrap_or_default();
    resolve_backup_with(&raw, state)
}

/// 备份目录解析（同步版本，供快照路径使用）。
pub fn resolve_backup_with(raw: &str, state: &AppState) -> PathBuf {
    let trimmed = raw.trim();
    let expression = if trimmed.is_empty() {
        DEFAULT_BACKUP_VAR.to_owned()
    } else {
        trimmed.to_owned()
    };
    let fallback = state.config.paths.data_dir.join("backups");
    expand(&expression, detect_vol().as_deref()).unwrap_or(fallback)
}

/// 判定绝对路径：目标平台是 Linux，但开发机可能是 Windows，
/// 这里把 `/` 开头的 POSIX 路径也一并认作绝对路径，避免本机调试时被误判为相对路径。
fn is_absolute_any(trimmed: &str) -> bool {
    trimmed.starts_with('/') || Path::new(trimmed).is_absolute()
}

/// 把设置里的字符串解析成绝对路径；空值或相对路径一律当作「未设置」。
pub fn parse_data_root(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if unknown_vars(trimmed).is_some() {
        return None;
    }
    let vol = detect_vol();
    expand(trimmed, vol.as_deref())
}

/// 校验目录表达式：变量合法、能展开成绝对路径，必要时能创建、能写入。
///
/// 空字符串表示「恢复默认表达式」，直接放行。
pub fn validate_dir(raw: &str, label: &str, writable: bool) -> Result<(), CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    if let Some(name) = unknown_vars(trimmed) {
        return Err(CoreError::Validation(format!(
            "{label}里的变量 `${{{name}}}` 不支持，可用变量为 ${{VOL}} 与 ${{APPSHARE}}"
        )));
    }
    let vol = detect_vol();
    let Some(path) = expand(trimmed, vol.as_deref()) else {
        return Err(CoreError::Validation(format!(
            "{label}无法解析为绝对路径：{trimmed}。可写绝对路径（如 /vol1/@appshare/OneSite），或用变量 ${{APPSHARE}}/OneSite；本机未识别到存储卷时请直接填绝对路径"
        )));
    };
    if !writable {
        return Ok(());
    }
    std::fs::create_dir_all(&path).map_err(|err| {
        CoreError::Validation(format!("无法创建{label} {}：{err}", path.display()))
    })?;
    let probe = path.join(format!(".onesite-write-test-{}", std::process::id()));
    std::fs::write(&probe, b"ok").map_err(|err| {
        CoreError::Validation(format!("{label} {} 不可写：{err}", path.display()))
    })?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

/// 兼容旧调用：校验数据根目录。
pub fn validate_data_root(raw: &str, writable: bool) -> Result<(), CoreError> {
    validate_dir(raw, "数据目录", writable)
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

    #[test]
    fn variables_expand_against_vol() {
        let vol = PathBuf::from("/vol2");
        assert_eq!(
            expand("${APPSHARE}/OneSite", Some(&vol)),
            Some(PathBuf::from("/vol2/@appshare/OneSite"))
        );
        assert_eq!(
            expand("$VOL/sites", Some(&vol)),
            Some(PathBuf::from("/vol2/sites"))
        );
        // 认不到卷时不展开，避免拼出 `/ @appshare` 这种怪路径。
        assert!(expand("${APPSHARE}/OneSite", None).is_none());
    }

    #[test]
    fn unknown_variable_is_reported() {
        assert_eq!(unknown_vars("${HOME}/x").as_deref(), Some("HOME"));
        assert_eq!(unknown_vars("${APPSHARE}/x"), None);
        assert_eq!(unknown_vars("/vol1/plain"), None);
    }

    #[test]
    fn expression_falls_back_to_config_when_unresolvable() {
        // 直接用纯绝对路径时不应依赖本机卷探测结果。
        assert!(validate_dir("/tmp/onesite-test-dir", "数据目录", false).is_ok());
    }
}
