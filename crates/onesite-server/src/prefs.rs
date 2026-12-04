//! 运行期生效设置：后台设置项 > config.toml / 环境变量 > 内置默认值。
//!
//! 「0 = 不限制」「留空 = 跟随启动配置」等约定统一在这里解释，
//! 业务层只拿最终数值，避免各处再出现无法在后台修改的硬编码上限。

use std::collections::BTreeMap;

use crate::archive::ExtractLimits;
use crate::state::AppState;
use crate::store::settings;

/// 图标上传默认上限（KB）。
pub const ICON_MAX_KB_DEFAULT: u64 = 512;
/// 图标上传的后台可配置上限（KB），路由层按它给请求体留余量。
pub const ICON_MAX_KB_CAP: u64 = 16 * 1024;
/// 图标上传路由的请求体上限：配置上限 + 1MB multipart 余量。
pub const ICON_UPLOAD_BODY_LIMIT: usize = (ICON_MAX_KB_CAP as usize + 1024) * 1024;

/// 备份导入默认上限（MB）。
pub const BACKUP_IMPORT_MB_DEFAULT: u64 = 64;
/// 日志滚动默认上限（MB）。
pub const LOG_MAX_MB_DEFAULT: u64 = 8;

/// 打赏收款码上传上限（KB）：固定值，不开放为设置项，
/// 避免为一张收款码再加一个后台字段；4MB 足够容纳手机原图。
pub const DONATION_QR_MAX_KB: u64 = 4096;
/// 打赏收款码上传路由的请求体上限：上限 + 1MB multipart 余量。
pub const DONATION_QR_BODY_LIMIT: usize = (DONATION_QR_MAX_KB as usize + 1024) * 1024;

fn parse_u64(flat: &BTreeMap<String, String>, key: &str) -> Option<u64> {
    flat.get(key).and_then(|raw| raw.trim().parse::<u64>().ok())
}

fn parse_bool(flat: &BTreeMap<String, String>, key: &str) -> Option<bool> {
    match flat.get(key)?.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

async fn flat(state: &AppState) -> BTreeMap<String, String> {
    settings::load(&state.db).await.unwrap_or_default()
}

/// 生效的会话 / Cookie / 代理头配置。
#[derive(Debug, Clone, Copy)]
pub struct SecurityPrefs {
    pub session_ttl_hours: i64,
    pub cookie_secure: bool,
    pub trust_proxy_headers: bool,
}

/// 读取安全相关设置；设置项留空时回退到启动配置。
pub async fn security(state: &AppState) -> SecurityPrefs {
    let flat = flat(state).await;
    let session_ttl_hours = parse_u64(&flat, "security.session_ttl_hours")
        .filter(|hours| *hours > 0)
        .map(|hours| hours.min(i64::MAX as u64) as i64)
        .unwrap_or(state.config.auth.session_ttl_hours);
    SecurityPrefs {
        session_ttl_hours,
        cookie_secure: parse_bool(&flat, "security.cookie_secure")
            .unwrap_or(state.config.auth.cookie_secure),
        trust_proxy_headers: parse_bool(&flat, "security.trust_proxy_headers")
            .unwrap_or(state.config.server.trust_proxy_headers),
    }
}

/// 是否读取反向代理头记录客户端 IP。
pub async fn trust_proxy_headers(state: &AppState) -> bool {
    security(state).await.trust_proxy_headers
}

/// 站点导入 zip 的体积上限（字节）；`None` 表示不限制。
pub async fn upload_limit_bytes(state: &AppState) -> Option<u64> {
    let flat = flat(state).await;
    let mb = parse_u64(&flat, "hosting.max_upload_mb").unwrap_or(state.config.limits.max_upload_mb);
    (mb > 0).then(|| mb.saturating_mul(1024 * 1024))
}

/// 图标上传的单张上限（字节）。
pub async fn icon_max_bytes(state: &AppState) -> usize {
    let kb = parse_u64(&flat(state).await, "appearance.icon_max_kb")
        .unwrap_or(ICON_MAX_KB_DEFAULT)
        .clamp(1, ICON_MAX_KB_CAP);
    (kb * 1024) as usize
}

/// 备份导入上限（字节）；`None` 表示不限制。
pub async fn backup_import_limit(state: &AppState) -> Option<u64> {
    let mb =
        parse_u64(&flat(state).await, "backup.max_import_mb").unwrap_or(BACKUP_IMPORT_MB_DEFAULT);
    (mb > 0).then(|| mb.saturating_mul(1024 * 1024))
}

/// 解压限制；设置填 0 表示不限制，留空则使用内置默认值。
pub async fn unzip_limits(state: &AppState) -> ExtractLimits {
    let flat = flat(state).await;
    ExtractLimits {
        max_entries: match parse_u64(&flat, "hosting.unzip_max_entries") {
            Some(0) => None,
            Some(value) => Some(value as usize),
            None => Some(crate::archive::MAX_ENTRIES),
        },
        max_entry_size: match parse_u64(&flat, "hosting.unzip_max_file_mb") {
            Some(0) => None,
            Some(mb) => Some(mb.saturating_mul(1024 * 1024)),
            None => Some(crate::archive::MAX_ENTRY_SIZE),
        },
        max_total_size: match parse_u64(&flat, "hosting.unzip_max_total_mb") {
            Some(0) => None,
            Some(mb) => Some(mb.saturating_mul(1024 * 1024)),
            None => Some(crate::archive::MAX_TOTAL_SIZE),
        },
    }
}

/// 日志滚动上限（字节），取值 1–4096 MB。
pub async fn log_max_bytes(state: &AppState) -> u64 {
    let mb = parse_u64(&flat(state).await, "advanced.log_max_mb")
        .unwrap_or(LOG_MAX_MB_DEFAULT)
        .clamp(1, 4096);
    mb.saturating_mul(1024 * 1024)
}

/// 把设置里的日志上限同步给全局日志写入器（启动与修改设置时调用）。
pub async fn apply_log_settings(state: &AppState) {
    crate::logging::set_max_bytes(log_max_bytes(state).await);
}
