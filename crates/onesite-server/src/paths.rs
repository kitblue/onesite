//! 站点、导入包与备份目录解析。
//!
//! 目录支持「变量 + 绝对路径」两种写法。变量按飞牛（fnOS）应用中心注入的环境变量
//! 在运行时展开，因此同一份配置装在不同卷号（`/vol1`、`/vol2`）的机器上都能直接用：
//!
//! - `${VOL}`：存储卷根，如 `/vol1`（`TRIM_APPDEST_VOL` → `ONESITE_VOL` → 探测）；
//! - `${APPSHARE}`：应用共享目录 `/vol{n}/@appshare/OneSite`（飞牛「我的应用数据/OneSite」），
//!   由 `config/resource` 的 `data-share` 声明、安装时自动创建；运行期以飞牛下发的
//!   `TRIM_DATA_SHARE_PATHS` 为准，取不到时才按「卷根 + 共享名」拼；
//! - `${APPSHARE_ROOT}`：卷内共享根 `${VOL}/@appshare`；
//! - `${APPDATA}`：应用数据目录 `/vol{n}/@appdata/onesite`（`TRIM_PKGVAR`，升级保留）；
//! - `${APPDEST}`：应用安装目录 `/vol{n}/@appcenter/onesite`（`TRIM_APPDEST`，升级整体替换）；
//! - `${APPHOME}`：用户数据目录 `/vol{n}/@apphome/onesite`（`TRIM_PKGHOME`，升级保留）。
//!
//! 目录来源优先级：
//! 1. 后台设置 [`DATA_ROOT_KEY`]（`hosting.data_root`）：站点落 `<root>/sites`、
//!    导入包落 `<root>/zips`；
//! 2. 未设置时按 [`DEFAULT_DATA_ROOT_VAR`]（`${APPSHARE}`）展开；
//! 3. 变量展开失败（非飞牛环境且认不到 `/vol*`）时回退到启动配置
//!    （`ONESITE_HOME` / `ONESITE_SITES_DIR` / `ONESITE_ZIPS_DIR`）。
//!
//! 备份目录同理：默认 [`DEFAULT_BACKUP_VAR`]（`${APPSHARE}/backups`），
//! 展开失败回退到 `data_dir/backups`。
//!
//! 设置里留空即表示「按默认表达式」，界面上同时给出表达式与展开后的本机实际路径；
//! 不把展开结果写回设置，换卷或迁移后仍能自动跟随。
//!
//! 解析结果缓存在 [`AppState`] 里，设置写入后由设置接口调用
//! [`crate::state::AppState::invalidate_dirs`] 让下一次请求重新解析。

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use onesite_core::config::Config;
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

/// 应用共享目录变量（飞牛 `data-share` 目录，安装后即实际路径）。
pub const APPSHARE_VAR: &str = "${APPSHARE}";

/// 卷内共享根变量（`${VOL}/@appshare`）。
pub const APPSHARE_ROOT_VAR: &str = "${APPSHARE_ROOT}";

/// 应用数据目录变量（`TRIM_PKGVAR`，升级保留）。
pub const APPDATA_VAR: &str = "${APPDATA}";

/// 应用安装目录变量（`TRIM_APPDEST`，升级整体替换）。
pub const APPDEST_VAR: &str = "${APPDEST}";

/// 用户数据目录变量（`TRIM_PKGHOME`，升级保留）。
pub const APPHOME_VAR: &str = "${APPHOME}";

/// 应用名，与 manifest 的 `appname` 一致：安装目录/数据目录为 `@appcenter|@appdata|@apphome/onesite`。
pub const APP_NAME: &str = "onesite";

/// 共享目录名，与 `config/resource` 的 `data-share.name` 一致：`@appshare/OneSite`。
///
/// 飞牛按声明在安装时创建 `/vol{n}/@appshare/OneSite`，运行期再经
/// `TRIM_DATA_SHARE_PATHS` 把实际路径下发给进程；这里只是拿不到环境变量时的兜底拼法。
pub const SHARE_NAME: &str = "OneSite";

/// 数据目录默认表达式（未设置时使用）：应用共享目录本身。
pub const DEFAULT_DATA_ROOT_VAR: &str = "${APPSHARE}";

/// 0.1.6 及更早版本写入的默认数据目录表达式，读到即视为「未自定义」并迁移。
pub const LEGACY_DATA_ROOT_VAR: &str = "${APPSHARE}/OneSite";

/// 备份目录默认表达式（未设置时使用）。
pub const DEFAULT_BACKUP_VAR: &str = "${APPSHARE}/backups";

/// 探测卷号时的上限（`/vol24` 封顶，再多也不像真实卷号）。
const MAX_VOL_PROBE: u32 = 24;

/// 目录表达式里允许出现的变量名（与飞牛环境变量一一对应）。
const SUPPORTED_VARS: [&str; 6] = [
    "VOL",
    "APPSHARE",
    "APPSHARE_ROOT",
    "APPDATA",
    "APPDEST",
    "APPHOME",
];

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
/// 判定顺序：`TRIM_APPDEST_VOL` / `ONESITE_VOL` 环境变量 → 由 `TRIM_APPDEST` /
/// `TRIM_PKGVAR` 反推 `/vol<N>` → 首个含 `@appshare` 的 `/vol<N>` → 卷号最小的 `/vol<N>`。
/// 非 Unix 环境（开发机）不猜，直接返回 `None`。
pub fn detect_vol() -> Option<PathBuf> {
    static CACHE: OnceLock<Option<PathBuf>> = OnceLock::new();
    CACHE.get_or_init(probe_vol).clone()
}

fn probe_vol() -> Option<PathBuf> {
    for key in ["TRIM_APPDEST_VOL", "ONESITE_VOL"] {
        if let Ok(raw) = std::env::var(key) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                let path = PathBuf::from(trimmed);
                if path.is_dir() {
                    return Some(path);
                }
            }
        }
    }
    // 框架没直接给卷根时，从应用目录反推：/vol{n}/@appcenter/onesite → /vol{n}
    for key in ["TRIM_APPDEST", "TRIM_PKGVAR"] {
        if let Some(path) = env_first(key) {
            if let Some(vol) = vol_of(&path) {
                if vol.is_dir() {
                    return Some(vol);
                }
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

/// 飞牛「应用设置 → 授权目录」下发到进程的路径列表。
///
/// 飞牛把用户在应用设置里授权的共享目录用 `:` 拼成 `TRIM_DATA_ACCESSIBLE_PATHS`
/// 交给启动脚本，再随环境传给本进程。这些目录不在 `data-share` 声明的
/// `${APPSHARE}` 之下，只以站点目录为根的后台目录浏览自然看不到它们——这正是
/// 「飞牛里授权了目录，但导入站点 → 服务器目录里看不到」的原因。
///
/// 非飞牛环境（本机调试）可用 `ONESITE_ACCESSIBLE_PATHS` 覆盖，便于排查。
pub fn accessible_dirs() -> Vec<PathBuf> {
    let raw = ["ONESITE_ACCESSIBLE_PATHS", "TRIM_DATA_ACCESSIBLE_PATHS"]
        .into_iter()
        .find_map(|key| {
            std::env::var(key)
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or_default();

    let mut seen = std::collections::HashSet::new();
    split_path_list(&raw)
        .into_iter()
        // 授权目录一定是挂载点下的绝对路径；相对路径没有可解释的锚点，直接丢弃。
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .filter(|path| seen.insert(path.clone()))
        .collect()
}

/// 拆分环境变量里的路径清单。
///
/// 飞牛（Linux）用 `:` 拼接，Windows 本机调试用 `;` 更自然；两种都接受。Windows 上
/// 若误按 `:` 拆分，`C:\sites` 会被切成 `C` 和 `\sites`，因此遇到单字母片段时把它
/// 当作盘符与后继片断重新拼回，避免盘符路径被静默丢弃。
fn split_path_list(raw: &str) -> Vec<String> {
    let separator = if raw.contains(';') { ';' } else { ':' };
    let parts: Vec<&str> = raw
        .split(separator)
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();

    if separator != ':' || !cfg!(windows) {
        return parts.into_iter().map(str::to_string).collect();
    }

    let mut merged = Vec::with_capacity(parts.len());
    let mut drive = String::new();
    for part in parts {
        let is_drive = part.len() == 1 && part.chars().all(|c| c.is_ascii_alphabetic());
        if is_drive {
            drive.push_str(part);
            drive.push(':');
            continue;
        }
        let mut full = String::new();
        full.push_str(&drive);
        full.push_str(part);
        drive.clear();
        merged.push(full);
    }
    if !drive.is_empty() {
        merged.push(drive);
    }
    merged
}

/// 读取路径类环境变量的首个值（飞牛的 `TRIM_DATA_SHARE_PATHS` 用 `:` 分隔多项）。
fn env_first(key: &str) -> Option<PathBuf> {
    let raw = std::env::var(key).ok()?;
    split_path_list(&raw).into_iter().next().map(PathBuf::from)
}

/// 从 `/vol{n}/@appcenter/onesite` 这类路径里取出卷根 `/vol{n}`。
fn vol_of(path: &Path) -> Option<PathBuf> {
    for component in path.components() {
        let std::path::Component::Normal(part) = component else {
            continue;
        };
        let Some(name) = part.to_str() else { continue };
        let Some(digits) = name.strip_prefix("vol") else {
            continue;
        };
        if !digits.is_empty() && digits.chars().all(|item| item.is_ascii_digit()) {
            return Some(Path::new("/").join(name));
        }
    }
    None
}

/// 应用共享目录 `/vol{n}/@appshare/OneSite`（进程内只探测一次）。
///
/// 判定顺序：`ONESITE_APPSHARE` 显式覆盖 → 飞牛下发的 `TRIM_DATA_SHARE_PATHS`
/// （`data-share` 声明的目录，安装时已建好）→ `${VOL}/@appshare/OneSite` 兜底。
pub fn appshare_dir() -> Option<PathBuf> {
    static CACHE: OnceLock<Option<PathBuf>> = OnceLock::new();
    CACHE.get_or_init(probe_appshare).clone()
}

fn probe_appshare() -> Option<PathBuf> {
    if let Ok(raw) = std::env::var("ONESITE_APPSHARE") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    if let Some(share) = env_first("TRIM_DATA_SHARE_PATHS") {
        return Some(share);
    }
    let vol = detect_vol()?;
    Some(vol.join("@appshare").join(SHARE_NAME))
}

/// 卷内共享根 `/vol{n}/@appshare`。
pub fn appshare_root_dir() -> Option<PathBuf> {
    static CACHE: OnceLock<Option<PathBuf>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            let share = appshare_dir()?;
            match share.parent() {
                Some(parent) => Some(parent.to_path_buf()),
                None => detect_vol().map(|vol| vol.join("@appshare")),
            }
        })
        .clone()
}

/// 应用数据目录 `/vol{n}/@appdata/onesite`（`TRIM_PKGVAR`，升级保留）。
pub fn appdata_dir() -> Option<PathBuf> {
    static CACHE: OnceLock<Option<PathBuf>> = OnceLock::new();
    CACHE.get_or_init(|| env_first("TRIM_PKGVAR")).clone()
}

/// 应用安装目录 `/vol{n}/@appcenter/onesite`（`TRIM_APPDEST`，升级整体替换）。
pub fn appdest_dir() -> Option<PathBuf> {
    static CACHE: OnceLock<Option<PathBuf>> = OnceLock::new();
    CACHE.get_or_init(|| env_first("TRIM_APPDEST")).clone()
}

/// 用户数据目录 `/vol{n}/@apphome/onesite`（`TRIM_PKGHOME`，升级保留）。
pub fn apphome_dir() -> Option<PathBuf> {
    static CACHE: OnceLock<Option<PathBuf>> = OnceLock::new();
    CACHE.get_or_init(|| env_first("TRIM_PKGHOME")).clone()
}

/// 变量展开所需的路径上下文（首访问探测一次）。
#[derive(Debug, Clone, Default)]
pub struct PathCtx {
    pub vol: Option<PathBuf>,
    pub appshare: Option<PathBuf>,
    pub appshare_root: Option<PathBuf>,
    pub appdest: Option<PathBuf>,
    pub appdata: Option<PathBuf>,
    pub apphome: Option<PathBuf>,
}

/// 当前进程的路径上下文。
pub fn context() -> &'static PathCtx {
    static CACHE: OnceLock<PathCtx> = OnceLock::new();
    CACHE.get_or_init(|| PathCtx {
        vol: detect_vol(),
        appshare: appshare_dir(),
        appshare_root: appshare_root_dir(),
        appdest: appdest_dir(),
        appdata: appdata_dir(),
        apphome: apphome_dir(),
    })
}

/// 以指定卷派生上下文（测试与「换卷试算」用）。
fn context_for(vol: Option<&Path>) -> PathCtx {
    let base = context();
    match vol {
        None => base.clone(),
        Some(vol) if base.vol.as_deref() == Some(vol) => base.clone(),
        Some(vol) => PathCtx {
            vol: Some(vol.to_path_buf()),
            appshare: Some(vol.join("@appshare").join(SHARE_NAME)),
            appshare_root: Some(vol.join("@appshare")),
            appdest: Some(vol.join("@appcenter").join(APP_NAME)),
            appdata: Some(vol.join("@appdata").join(APP_NAME)),
            apphome: Some(vol.join("@apphome").join(APP_NAME)),
        },
    }
}

/// 展开目录变量，返回绝对路径；变量无法展开时返回 `None`。
pub fn expand(raw: &str, vol: Option<&Path>) -> Option<PathBuf> {
    let ctx = context_for(vol);
    expand_with(raw, &ctx)
}

/// 按给定上下文展开（变量值来自飞牛环境变量，缺一个就整体判失败，不猜半截路径）。
fn expand_with(raw: &str, ctx: &PathCtx) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if unknown_vars(trimmed).is_some() {
        return None;
    }
    let mut text = trimmed.to_owned();
    let slots: [(&str, Option<&PathBuf>); 6] = [
        ("APPSHARE_ROOT", ctx.appshare_root.as_ref()),
        ("APPSHARE", ctx.appshare.as_ref()),
        ("APPDEST", ctx.appdest.as_ref()),
        ("APPDATA", ctx.appdata.as_ref()),
        ("APPHOME", ctx.apphome.as_ref()),
        ("VOL", ctx.vol.as_ref()),
    ];
    for (name, value) in slots {
        if !contains_var(&text, name) {
            continue;
        }
        let value = value?;
        let mut value_text = value.to_string_lossy().to_string();
        while value_text.len() > 1 && value_text.ends_with('/') {
            value_text.pop();
        }
        text = replace_var(&text, name, &value_text);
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
        if !SUPPORTED_VARS.contains(&upper.as_str()) {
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

/// 归一化设置里的目录表达式。
///
/// 空串表示「按默认表达式」；0.1.6 及更早写入的旧默认 `${APPSHARE}/OneSite`
/// 语义上等同默认（数据目录已改为应用共享目录本身），一并当作未设置处理。
pub fn normalize_expression(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(LEGACY_DATA_ROOT_VAR) {
        return String::new();
    }
    trimmed.to_owned()
}

/// 按表达式解析数据目录（空串走默认表达式，展开失败回退启动配置）。
pub fn resolve_with(raw: &str, state: &AppState) -> SiteDirs {
    let normalized = normalize_expression(raw);
    let trimmed = normalized.as_str();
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
    let normalized = normalize_expression(raw);
    let trimmed = normalized.as_str();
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
            "{label}里的变量 `${{{name}}}` 不支持，可用变量为 ${{VOL}} / ${{APPSHARE}} / ${{APPSHARE_ROOT}} / ${{APPDATA}} / ${{APPDEST}} / ${{APPHOME}}"
        )));
    }
    let vol = detect_vol();
    let Some(path) = expand(trimmed, vol.as_deref()) else {
        return Err(CoreError::Validation(format!(
            "{label}无法解析为绝对路径：{trimmed}。可写绝对路径（如 /vol2/@appshare/OneSite），或用变量 ${{APPSHARE}}；本机未识别到存储卷时请直接填绝对路径"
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

/// 数据库文件名。
pub const DB_FILE_NAME: &str = "onesite.db";
/// 数据库在共享目录下的子目录名：`${APPSHARE}/db/onesite.db`。
pub const DB_SUBDIR: &str = "db";

/// 准备数据库文件落点：默认放进 `${APPSHARE}/db/onesite.db`。
///
/// 优先级：
/// 1. `ONESITE_DB_PATH` 显式指定 → 原样使用，不做任何搬迁；
/// 2. 能解析出 `${APPSHARE}` → `<APPSHARE>/db/onesite.db`；
/// 3. 非飞牛环境（认不到共享目录）→ 保留启动配置里的 `database.path`。
///
/// 首次切到新落点时会先把旧位置的数据库搬过去：复制后校验字节数，旧文件改名加
/// `.migrated-<unix 秒>` 后缀留在原处，出问题可以直接回滚。返回的说明文字用于启动日志。
pub fn prepare_database(config: &mut Config) -> Result<Option<String>, CoreError> {
    if env_first("ONESITE_DB_PATH").is_some() {
        return Ok(None);
    }
    let Some(share) = appshare_dir() else {
        return Ok(None);
    };
    let target = share.join(DB_SUBDIR).join(DB_FILE_NAME);
    let previous = config.database.path.clone();
    if previous == target {
        return Ok(None);
    }
    if target.is_file() {
        // 已经在新落点（例如上一轮已完成搬迁），旧文件留作备份，不再覆盖。
        config.database.path = target;
        return Ok(None);
    }
    if !previous.is_file() {
        config.database.path = target.clone();
        return Ok(Some(format!(
            "数据库落点切换为 {}（首次启动，暂无需要搬迁的旧库）",
            target.display()
        )));
    }

    let Some(parent) = target.parent() else {
        return Err(CoreError::Config(format!(
            "数据库落点不是合法路径：{}",
            target.display()
        )));
    };
    std::fs::create_dir_all(parent).map_err(|err| {
        CoreError::Config(format!("无法创建数据库目录 {}：{err}", parent.display()))
    })?;
    std::fs::copy(&previous, &target).map_err(|err| {
        CoreError::Config(format!(
            "搬迁数据库 {} → {} 失败：{err}（原文件未改动）",
            previous.display(),
            target.display()
        ))
    })?;
    // WAL / SHM 一起搬，避免已提交但未 checkpoint 的事务丢失。
    for suffix in ["-wal", "-shm"] {
        let from = PathBuf::from(format!("{}{suffix}", previous.display()));
        if from.is_file() {
            let to = PathBuf::from(format!("{}{suffix}", target.display()));
            let _ = std::fs::copy(&from, &to);
        }
    }
    let from_size = std::fs::metadata(&previous).map(|meta| meta.len()).unwrap_or(0);
    let to_size = std::fs::metadata(&target).map(|meta| meta.len()).unwrap_or(0);
    if from_size == 0 || from_size != to_size {
        let _ = std::fs::remove_file(&target);
        return Err(CoreError::Config(format!(
            "数据库搬迁校验失败：{}（{from_size} 字节）→ {}（{to_size} 字节），已放弃搬迁、保留原文件",
            previous.display(),
            target.display()
        )));
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|dur| dur.as_secs())
        .unwrap_or(0);
    let kept = PathBuf::from(format!("{}.migrated-{stamp}", previous.display()));
    std::fs::rename(&previous, &kept).map_err(|err| {
        CoreError::Config(format!(
            "数据库已复制到 {}，但旧文件改名失败：{err}（新落点可正常使用）",
            target.display()
        ))
    })?;
    config.database.path = target.clone();
    Ok(Some(format!(
        "数据库已搬迁到 {}，原文件保留为 {}",
        target.display(),
        kept.display()
    )))
}

/// 兼容旧调用：校验数据根目录。
pub fn validate_data_root(raw: &str, writable: bool) -> Result<(), CoreError> {
    validate_dir(raw, "数据目录", writable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_path_list_handles_both_separators() {
        assert_eq!(
            split_path_list("/vol1/share:/vol2/media"),
            vec!["/vol1/share".to_string(), "/vol2/media".to_string()]
        );
        assert_eq!(
            split_path_list("/vol1/share; /vol2/media"),
            vec!["/vol1/share".to_string(), "/vol2/media".to_string()]
        );
    }

    /// Windows 下盘符自带冒号，若按 `:` 拆分会被切成 `C` 与 `\sites`，必须拼回。
    #[cfg(windows)]
    #[test]
    fn split_path_list_keeps_windows_drive_letters() {
        assert_eq!(
            split_path_list(r"C:\sites;D:\media"),
            vec![r"C:\sites".to_string(), r"D:\media".to_string()]
        );
        assert_eq!(
            split_path_list(r"C:\sites:D:\media"),
            vec![r"C:\sites".to_string(), r"D:\media".to_string()]
        );
    }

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

    /// 断言用：把平台分隔符统一成 `/`，让同一套期望值在 Linux 飞牛与 Windows 都能跑。
    fn shown(path: Option<PathBuf>) -> Option<String> {
        path.map(|path| path.to_string_lossy().replace('\\', "/"))
    }

    fn sample_ctx() -> PathCtx {
        let vol = PathBuf::from("/vol2");
        PathCtx {
            appshare: Some(vol.join("@appshare").join(SHARE_NAME)),
            appshare_root: Some(vol.join("@appshare")),
            appdest: Some(vol.join("@appcenter").join(APP_NAME)),
            appdata: Some(vol.join("@appdata").join(APP_NAME)),
            apphome: Some(vol.join("@apphome").join(APP_NAME)),
            vol: Some(vol),
        }
    }

    #[test]
    fn variables_expand_against_volumes() {
        let ctx = sample_ctx();
        // `${APPSHARE}` 就是飞牛 data-share 目录，不再自己拼 `OneSite` 后缀。
        assert_eq!(
            shown(expand_with("${APPSHARE}", &ctx)).as_deref(),
            Some("/vol2/@appshare/OneSite")
        );
        assert_eq!(
            shown(expand_with("${APPSHARE}/backups", &ctx)).as_deref(),
            Some("/vol2/@appshare/OneSite/backups")
        );
        assert_eq!(
            shown(expand_with("${APPSHARE_ROOT}/other", &ctx)).as_deref(),
            Some("/vol2/@appshare/other")
        );
        assert_eq!(
            shown(expand_with("${APPDATA}/backups", &ctx)).as_deref(),
            Some("/vol2/@appdata/onesite/backups")
        );
        assert_eq!(
            shown(expand_with("${APPDEST}/var", &ctx)).as_deref(),
            Some("/vol2/@appcenter/onesite/var")
        );
        assert_eq!(
            shown(expand_with("${APPHOME}/data", &ctx)).as_deref(),
            Some("/vol2/@apphome/onesite/data")
        );
        assert_eq!(
            shown(expand_with("$VOL/sites", &ctx)).as_deref(),
            Some("/vol2/sites")
        );
    }

    #[test]
    fn volume_variables_need_a_detected_volume() {
        let ctx = PathCtx::default();
        assert!(expand_with("${APPSHARE}", &ctx).is_none());
        assert!(expand_with("${VOL}/sites", &ctx).is_none());
        assert_eq!(
            expand_with("/data/onesite", &ctx),
            Some(PathBuf::from("/data/onesite"))
        );
    }

    #[test]
    fn legacy_default_expression_is_treated_as_unset() {
        assert_eq!(normalize_expression(""), "");
        assert_eq!(normalize_expression("   "), "");
        assert_eq!(normalize_expression(LEGACY_DATA_ROOT_VAR), "");
        assert_eq!(normalize_expression("${APPSHARE}"), "${APPSHARE}");
        assert_eq!(normalize_expression("/vol2/data"), "/vol2/data");
    }

    #[test]
    fn volume_root_is_read_from_app_paths() {
        assert_eq!(
            shown(vol_of(Path::new("/vol3/@appcenter/onesite"))).as_deref(),
            Some("/vol3")
        );
        assert_eq!(
            shown(vol_of(Path::new("/mnt/vol12/@appdata/onesite"))).as_deref(),
            Some("/vol12")
        );
        assert_eq!(vol_of(Path::new("/mnt/data")), None);
    }

    #[test]
    fn unknown_variable_is_reported() {
        assert_eq!(unknown_vars("${HOME}/x").as_deref(), Some("HOME"));
        assert_eq!(unknown_vars("${APPSHARE}/x"), None);
        assert_eq!(unknown_vars("${APPSHARE_ROOT}/x"), None);
        assert_eq!(unknown_vars("/vol1/plain"), None);
    }

    #[test]
    fn expression_falls_back_to_config_when_unresolvable() {
        // 直接用纯绝对路径时不应依赖本机卷探测结果。
        assert!(validate_dir("/tmp/onesite-test-dir", "数据目录", false).is_ok());
    }
}
