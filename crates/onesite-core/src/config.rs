//! 配置装配：默认值 → `config.toml` → 环境变量覆盖。
//!
//! 环境变量前缀统一为 `ONESITE_`，便于在 systemd / fpk 启动脚本中注入。

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::CoreError;

/// 默认监听端口（与 2.x 保持一致，方便 frontend 无缝切换）。
pub const DEFAULT_PORT: u16 = 8790;
/// 默认会话 Cookie 名。
pub const DEFAULT_COOKIE_NAME: &str = "onesite_sid";
/// 默认会话有效期（小时）：30 天。
pub const DEFAULT_SESSION_TTL_HOURS: i64 = 720;
/// 首次启动自动创建的管理员账号名。
pub const DEFAULT_ADMIN_USERNAME: &str = "admin";

/// 站点导入 zip 的默认体积上限（MB）。0 表示不限制，运行期可由设置项覆盖。
pub const DEFAULT_MAX_UPLOAD_MB: u64 = 4096;

/// 完整配置。
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub server: ServerConfig,
    pub database: DatabaseConfig,
    pub auth: AuthConfig,
    pub paths: PathsConfig,
    /// 上传与资源限制。
    pub limits: LimitsConfig,
}

/// HTTP 服务相关配置。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerConfig {
    /// 监听地址，`0.0.0.0` 表示对所有网卡开放（fnOS 内网访问需要）。
    pub bind: String,
    pub port: u16,
    /// 是否信任 `X-Forwarded-For` / `X-Real-IP`（默认关闭，反代场景再开）。
    pub trust_proxy_headers: bool,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind: "0.0.0.0".to_owned(),
            port: DEFAULT_PORT,
            trust_proxy_headers: false,
        }
    }
}

/// SQLite 相关配置。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DatabaseConfig {
    /// 数据库文件路径，相对路径以进程工作目录为基准。
    pub path: PathBuf,
}

impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            path: PathBuf::from("data/onesite.db"),
        }
    }
}

/// 鉴权相关配置。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuthConfig {
    /// 会话有效期（小时）。
    pub session_ttl_hours: i64,
    /// 会话 Cookie 名。
    pub cookie_name: String,
    /// 是否只在 HTTPS 下发送 Cookie（HTTP 反代前置 TLS 时打开）。
    pub cookie_secure: bool,
    /// 首次启动创建的管理员用户名。
    pub admin_username: String,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            session_ttl_hours: DEFAULT_SESSION_TTL_HOURS,
            cookie_name: DEFAULT_COOKIE_NAME.to_owned(),
            cookie_secure: false,
            admin_username: DEFAULT_ADMIN_USERNAME.to_owned(),
        }
    }
}

/// 站点数据目录配置。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PathsConfig {
    /// 数据根目录（数据库、图标缓存等）。
    pub data_dir: PathBuf,
    /// 站点静态目录根。
    pub sites_dir: PathBuf,
    /// 站点 zip 包目录。
    pub zips_dir: PathBuf,
}

impl Default for PathsConfig {
    fn default() -> Self {
        Self {
            data_dir: PathBuf::from("data"),
            sites_dir: PathBuf::from("sites"),
            zips_dir: PathBuf::from("zips"),
        }
    }
}

/// 上传与资源限制配置。
///
/// `max_upload_mb = 0` 表示不限制；设置项 `hosting.max_upload_mb` 可在运行时覆盖本配置。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LimitsConfig {
    /// 单次站点导入 zip 的体积上限（MB），0 表示不限制。
    pub max_upload_mb: u64,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            max_upload_mb: DEFAULT_MAX_UPLOAD_MB,
        }
    }
}

impl Config {
    /// 装配配置：读取 `config.toml`（若存在），再用环境变量覆盖，最后校验。
    ///
    /// `path` 为 `None` 时跳过文件读取，仅使用默认值 + 环境变量。
    pub fn load(path: Option<&Path>) -> Result<Self, CoreError> {
        let mut config = match path {
            Some(file) => {
                let raw = fs::read_to_string(file)?;
                Self::from_toml_str(&raw)?
            }
            None => Self::default(),
        };
        config.apply_env(|key| std::env::var(key).ok())?;
        config.validate()?;
        Ok(config)
    }

    /// 从 TOML 文本解析配置（不读环境变量），主要用于测试与热加载前的校验。
    pub fn from_toml_str(raw: &str) -> Result<Self, CoreError> {
        toml::from_str(raw)
            .map_err(|err| CoreError::Config(format!("解析 config.toml 失败：{err}")))
    }

    /// 应用环境变量覆盖。`get` 注入便于在测试中模拟环境。
    pub fn apply_env<F>(&mut self, get: F) -> Result<(), CoreError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let lookup = |key: &str| {
            get(key)
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };

        // ONESITE_HOME 只描述"应用数据根"，data/db/sites/zips 从中派生；
        // 后续更细粒度的 ONESITE_DB_PATH / ONESITE_*_DIR 仍然可以逐项覆盖它，
        // 这样 fpk 启动脚本只需要传一个根路径即可保持与 2.x 相同的目录布局。
        if let Some(value) = lookup("ONESITE_HOME") {
            let home = PathBuf::from(value);
            self.database.path = home.join("data").join("onesite.db");
            self.paths.data_dir = home.join("data");
            self.paths.sites_dir = home.join("sites");
            self.paths.zips_dir = home.join("zips");
        }

        if let Some(value) = lookup("ONESITE_BIND") {
            self.server.bind = value;
        }
        if let Some(value) = lookup("ONESITE_PORT") {
            self.server.port = value.parse::<u16>().map_err(|_| {
                CoreError::Config(format!("环境变量 ONESITE_PORT 不是合法端口：{value}"))
            })?;
        }
        if let Some(value) = lookup("ONESITE_TRUST_PROXY_HEADERS") {
            self.server.trust_proxy_headers = parse_bool(&value, "ONESITE_TRUST_PROXY_HEADERS")?;
        }
        if let Some(value) = lookup("ONESITE_DB_PATH") {
            self.database.path = PathBuf::from(value);
        }
        if let Some(value) = lookup("ONESITE_SESSION_TTL_HOURS") {
            self.auth.session_ttl_hours = value.parse::<i64>().map_err(|_| {
                CoreError::Config(format!(
                    "环境变量 ONESITE_SESSION_TTL_HOURS 不是合法整数：{value}"
                ))
            })?;
        }
        if let Some(value) = lookup("ONESITE_COOKIE_NAME") {
            self.auth.cookie_name = value;
        }
        if let Some(value) = lookup("ONESITE_COOKIE_SECURE") {
            self.auth.cookie_secure = parse_bool(&value, "ONESITE_COOKIE_SECURE")?;
        }
        if let Some(value) = lookup("ONESITE_ADMIN_USERNAME") {
            self.auth.admin_username = value;
        }
        if let Some(value) = lookup("ONESITE_DATA_DIR") {
            self.paths.data_dir = PathBuf::from(value);
        }
        if let Some(value) = lookup("ONESITE_SITES_DIR") {
            self.paths.sites_dir = PathBuf::from(value);
        }
        if let Some(value) = lookup("ONESITE_ZIPS_DIR") {
            self.paths.zips_dir = PathBuf::from(value);
        }
        if let Some(value) = lookup("ONESITE_MAX_UPLOAD_MB") {
            self.limits.max_upload_mb = value.parse::<u64>().map_err(|_| {
                CoreError::Config(format!(
                    "环境变量 ONESITE_MAX_UPLOAD_MB 不是合法整数：{value}"
                ))
            })?;
        }

        Ok(())
    }

    /// 基础合法性校验，避免带着明显错误的配置启动。
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.server.bind.trim().is_empty() {
            return Err(CoreError::Config("server.bind 不能为空".to_owned()));
        }
        if self.server.port == 0 {
            return Err(CoreError::Config("server.port 不能为 0".to_owned()));
        }
        if self.database.path.as_os_str().is_empty() {
            return Err(CoreError::Config("database.path 不能为空".to_owned()));
        }
        if self.auth.session_ttl_hours <= 0 {
            return Err(CoreError::Config(
                "auth.session_ttl_hours 必须为正整数".to_owned(),
            ));
        }
        if !is_valid_cookie_name(&self.auth.cookie_name) {
            return Err(CoreError::Config(format!(
                "auth.cookie_name 含非法字符：{}",
                self.auth.cookie_name
            )));
        }
        if self.auth.admin_username.trim().is_empty() {
            return Err(CoreError::Config("auth.admin_username 不能为空".to_owned()));
        }
        Ok(())
    }

    /// 会话有效期（秒）。
    pub fn session_ttl_secs(&self) -> i64 {
        self.auth.session_ttl_hours.saturating_mul(3600)
    }

    /// 监听地址字符串，形如 `0.0.0.0:8790`。
    pub fn bind_addr(&self) -> String {
        format!("{}:{}", self.server.bind, self.server.port)
    }
}

fn parse_bool(value: &str, key: &str) -> Result<bool, CoreError> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        other => Err(CoreError::Config(format!(
            "{key} 需要布尔值（true/false），实际为：{other}"
        ))),
    }
}

/// 按 RFC 6265 的 cookie-name 字符集校验，避免写出非法响应头。
fn is_valid_cookie_name(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_design_document() {
        let config = Config::default();
        assert_eq!(config.server.port, 8790);
        assert_eq!(config.server.bind, "0.0.0.0");
        assert_eq!(config.auth.cookie_name, "onesite_sid");
        assert_eq!(config.auth.session_ttl_hours, 720);
        assert_eq!(config.bind_addr(), "0.0.0.0:8790");
        assert_eq!(config.session_ttl_secs(), 720 * 3600);
        assert!(config.validate().is_ok());
    }

    #[test]
    fn toml_file_layer_overrides_defaults() {
        let raw = r#"
[server]
port = 9000
bind = "127.0.0.1"

[auth]
session_ttl_hours = 24
cookie_secure = true

[paths]
sites_dir = "/vol1/sites"
"#;
        let config = Config::from_toml_str(raw).expect("toml 应能解析");
        assert_eq!(config.server.port, 9000);
        assert_eq!(config.server.bind, "127.0.0.1");
        assert_eq!(config.auth.session_ttl_hours, 24);
        assert!(config.auth.cookie_secure);
        assert_eq!(config.paths.sites_dir, PathBuf::from("/vol1/sites"));
        // 未在文件里出现的字段仍取默认值
        assert_eq!(config.database.path, PathBuf::from("data/onesite.db"));
    }

    #[test]
    fn env_layer_overrides_file_layer() {
        let mut config = Config::from_toml_str("[server]\nport = 9000\n").expect("toml 应能解析");
        config
            .apply_env(|key| match key {
                "ONESITE_PORT" => Some("9100".to_owned()),
                "ONESITE_COOKIE_SECURE" => Some("yes".to_owned()),
                "ONESITE_DB_PATH" => Some("/vol1/data/onesite.db".to_owned()),
                "ONESITE_SESSION_TTL_HOURS" => Some("48".to_owned()),
                _ => None,
            })
            .expect("环境变量应能应用");
        assert_eq!(config.server.port, 9100);
        assert!(config.auth.cookie_secure);
        assert_eq!(config.auth.session_ttl_hours, 48);
        assert_eq!(config.database.path, PathBuf::from("/vol1/data/onesite.db"));
        assert!(config.validate().is_ok());
    }

    #[test]
    fn onesite_home_derives_data_paths() {
        let mut config = Config::default();
        config
            .apply_env(|key| match key {
                "ONESITE_HOME" => Some("/usr/local/@appdata/onesite".to_owned()),
                "ONESITE_PORT" => Some("8790".to_owned()),
                _ => None,
            })
            .expect("ONESITE_HOME 应能应用");
        assert_eq!(
            config.database.path,
            PathBuf::from("/usr/local/@appdata/onesite/data/onesite.db")
        );
        assert_eq!(
            config.paths.data_dir,
            PathBuf::from("/usr/local/@appdata/onesite/data")
        );
        assert_eq!(
            config.paths.sites_dir,
            PathBuf::from("/usr/local/@appdata/onesite/sites")
        );
        assert_eq!(
            config.paths.zips_dir,
            PathBuf::from("/usr/local/@appdata/onesite/zips")
        );
        assert!(config.validate().is_ok());
    }

    #[test]
    fn detailed_env_overrides_onesite_home() {
        let mut config = Config::default();
        config
            .apply_env(|key| match key {
                "ONESITE_HOME" => Some("/data/onesite".to_owned()),
                "ONESITE_DB_PATH" => Some("/vol1/custom/onesite.db".to_owned()),
                "ONESITE_SITES_DIR" => Some("/vol2/sites".to_owned()),
                _ => None,
            })
            .expect("细粒度变量应覆盖派生值");
        assert_eq!(
            config.database.path,
            PathBuf::from("/vol1/custom/onesite.db")
        );
        assert_eq!(config.paths.sites_dir, PathBuf::from("/vol2/sites"));
        assert_eq!(config.paths.zips_dir, PathBuf::from("/data/onesite/zips"));
    }

    #[test]
    fn blank_env_values_are_ignored() {
        let mut config = Config::default();
        config
            .apply_env(|key| match key {
                "ONESITE_PORT" => Some("   ".to_owned()),
                _ => None,
            })
            .expect("空值应被忽略");
        assert_eq!(config.server.port, 8790);
    }

    #[test]
    fn invalid_env_values_are_rejected() {
        let mut config = Config::default();
        let port_err = config
            .apply_env(|key| (key == "ONESITE_PORT").then(|| "8ab".to_owned()))
            .expect_err("非法端口应报错");
        assert!(port_err.to_string().contains("ONESITE_PORT"));

        let mut config = Config::default();
        let bool_err = config
            .apply_env(|key| (key == "ONESITE_COOKIE_SECURE").then(|| "maybe".to_owned()))
            .expect_err("非法布尔值应报错");
        assert!(bool_err.to_string().contains("ONESITE_COOKIE_SECURE"));
    }

    #[test]
    fn zero_ttl_is_rejected_by_validate() {
        let mut config = Config::default();
        config
            .apply_env(|key| (key == "ONESITE_SESSION_TTL_HOURS").then(|| "0".to_owned()))
            .expect("0 属于合法整数，交由 validate 拦截");
        assert_eq!(config.auth.session_ttl_hours, 0);
        assert!(config.validate().is_err());
    }

    #[test]
    fn invalid_cookie_name_is_rejected() {
        let mut config = Config::default();
        config.auth.cookie_name = "bad name;".to_owned();
        assert!(config.validate().is_err());
    }

    #[test]
    fn load_reads_config_file_from_disk() {
        let dir = std::env::temp_dir().join("onesite-core-config-test");
        fs::create_dir_all(&dir).expect("创建临时目录");
        let file = dir.join("config.toml");
        fs::write(&file, "[server]\nport = 8899\n").expect("写入临时配置");
        let config = Config::load(Some(&file)).expect("应能加载配置文件");
        assert_eq!(config.server.port, 8899);
        let _ = fs::remove_file(&file);
    }
}
