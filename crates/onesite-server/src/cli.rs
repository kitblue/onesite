//! 命令行参数解析。
//!
//! 只支持三种形态，保持「一个二进制、零依赖参数库」：
//! - `onesite-server [配置文件]`：正常启动，第一个非选项参数视为配置文件路径
//!   （沿用 2.x 的约定，便于 fpk 里的 `cmd/service` 脚本平滑替换）；
//! - `onesite-server --import-legacy <db.json 路径> [配置文件]`：只做 2.x 数据迁移后退出；
//! - `onesite-server --reset-password [配置文件]`：把内置管理员 `admin` 的口令恢复为默认值后退出
//!   （由安装 / 升级向导调用，用于“忘了后台口令”找回；用户名固定 admin，不可自定义）；
//! - `onesite-server --help` / `--version`：打印用法。

use std::ffi::OsString;
use std::path::PathBuf;

/// 解析后的命令行参数。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Args {
    /// 配置文件路径；`None` 表示使用当前目录下的默认 `config.toml`。
    pub config_path: Option<PathBuf>,
    /// 一次性迁移 2.x `db.json` 后退出。
    pub import_legacy: Option<PathBuf>,
    /// 一次性把内置管理员 admin 的口令恢复为默认值后退出。
    pub reset_password: bool,
    /// 打印用法后退出。
    pub help: bool,
    /// 打印版本后退出。
    pub version: bool,
}

/// 用法说明。
pub const USAGE: &str = "\
OneSite 3.0 服务端

用法：
  onesite-server [配置文件]
  onesite-server --import-legacy <db.json> [配置文件]
  onesite-server --reset-password [配置文件]

选项：
  --import-legacy <路径>  从 2.x 的 data/db.json 导入数据后退出（导入前会备份为 db.json.bak-<时间戳>）
  --reset-password        把内置管理员 admin 的口令恢复为默认口令（onesite666）后退出；用户名固定为 admin，
                          不创建、不改动其它账号。恢复后必须立即修改口令，旧会话会全部失效。
                          安装 / 升级向导勾选“恢复默认密码”时自动调用，也可在终端手动执行：
                          onesite-server --reset-password（建议先停服务，避免与运行中的进程抢写数据库）
  -h, --help              显示本帮助
  -V, --version           显示版本号

说明：
  3.x 升级与启动都不会转换数据库文件：数据目录里的 onesite.db 原样沿用，
  不会把 2.x 的 data/db.json 自动迁移，也不会产生 db.json.bak-* 之类的备份文件。
  确需迁移 2.x 数据时，显式加环境变量 ONESITE_LEGACY_IMPORT=1 启动一次
  （要求数据库里还没有任何用户），或手动执行 --import-legacy <db.json>。
  迁移是幂等的，重复执行不会产生重复数据。
";

/// 解析命令行参数；遇到非法组合返回中文报错信息。
pub fn parse<I>(args: I) -> Result<Args, String>
where
    I: IntoIterator<Item = OsString>,
{
    let mut parsed = Args::default();
    let mut iter = args.into_iter();
    let mut positional: Vec<PathBuf> = Vec::new();

    while let Some(arg) = iter.next() {
        let text = arg.to_string_lossy().to_string();
        match text.as_str() {
            "--import-legacy" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--import-legacy 需要一个 db.json 路径".to_owned())?;
                if parsed.import_legacy.is_some() {
                    return Err("--import-legacy 只能指定一次".to_owned());
                }
                parsed.import_legacy = Some(PathBuf::from(value));
            }
            "--reset-password" => parsed.reset_password = true,
            "-h" | "--help" => parsed.help = true,
            "-V" | "--version" => parsed.version = true,
            other if other.starts_with("--import-legacy=") => {
                let value = other.trim_start_matches("--import-legacy=").to_owned();
                if value.is_empty() {
                    return Err("--import-legacy 需要一个 db.json 路径".to_owned());
                }
                parsed.import_legacy = Some(PathBuf::from(value));
            }
            other if other.starts_with('-') && other != "-" => {
                return Err(format!("未知选项：{other}"));
            }
            _ => positional.push(PathBuf::from(arg)),
        }
    }

    if positional.len() > 1 {
        return Err(format!(
            "只接受一个配置文件路径，实际给了 {} 个",
            positional.len()
        ));
    }
    if parsed.reset_password && parsed.import_legacy.is_some() {
        return Err("--reset-password 不能与 --import-legacy 同时使用".to_owned());
    }
    parsed.config_path = positional.into_iter().next();
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args_of(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    #[test]
    fn parses_plain_config_path() {
        let parsed = parse(args_of(&["config.toml"])).expect("应解析成功");
        assert_eq!(parsed.config_path, Some(PathBuf::from("config.toml")));
        assert!(parsed.import_legacy.is_none());
        assert!(!parsed.help);
    }

    #[test]
    fn parses_import_legacy_with_config() {
        let parsed = parse(args_of(&[
            "--import-legacy",
            "/opt/onesite/data/db.json",
            "/opt/onesite/config.toml",
        ]))
        .expect("应解析成功");
        assert_eq!(
            parsed.import_legacy,
            Some(PathBuf::from("/opt/onesite/data/db.json"))
        );
        assert_eq!(
            parsed.config_path,
            Some(PathBuf::from("/opt/onesite/config.toml"))
        );
    }

    #[test]
    fn parses_reset_password() {
        let parsed = parse(args_of(&["--reset-password"])).expect("应解析成功");
        assert!(parsed.reset_password);
        assert!(parsed.config_path.is_none());
        let with_config =
            parse(args_of(&["--reset-password", "/opt/onesite/config.toml"])).expect("应解析成功");
        assert!(with_config.reset_password);
        assert_eq!(
            with_config.config_path,
            Some(PathBuf::from("/opt/onesite/config.toml"))
        );
        assert!(parse(args_of(&["--reset-password", "--import-legacy", "db.json"])).is_err());
    }

    #[test]
    fn parses_equals_form_and_flags() {
        let parsed = parse(args_of(&["--import-legacy=db.json", "--version"])).expect("应解析成功");
        assert_eq!(parsed.import_legacy, Some(PathBuf::from("db.json")));
        assert!(parsed.version);
        assert!(parse(args_of(&["--help"])).expect("应解析成功").help);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse(args_of(&["--import-legacy"])).is_err());
        assert!(parse(args_of(&["--import-legacy="])).is_err());
        assert!(parse(args_of(&["--nope"])).is_err());
        assert!(parse(args_of(&["a.toml", "b.toml"])).is_err());
        assert!(parse(args_of(&[
            "--import-legacy",
            "a.json",
            "--import-legacy",
            "b.json"
        ]))
        .is_err());
    }
}
