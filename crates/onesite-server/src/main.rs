//! OneSite 3.0 服务端入口。
//!
//! 启动顺序：日志 → 配置 → 数据库（含迁移与首启引导）→ 监听。
//! 首次启动若库中无用户，会创建管理员 `admin`（初始口令 `123456`），
//! 该账号带“首登强制改口令”标记，改完口令才能使用后台。

use std::path::PathBuf;
use std::process::ExitCode;

use onesite_core::config::Config;
use onesite_server::{build_router, init};
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

/// 未设置 `RUST_LOG` 时的默认过滤规则。
const DEFAULT_LOG_FILTER: &str = "onesite_server=info,onesite_core=info";

/// 初始化日志：同时写标准输出与 `data_dir/logs/onesite.log`。
fn init_tracing(log_file: Option<PathBuf>) {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_LOG_FILTER));

    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_level(true);

    match log_file {
        Some(path) => {
            let writer = onesite_server::logging::TeeWriter::new(path);
            builder.with_writer(writer).with_ansi(false).init();
        }
        None => builder.init(),
    }
}

/// 把 panic 记进日志，而不是只留在标准输出里。
///
/// 打包后后台是用 nohup 起的，标准输出的 panic 信息一旦丢失，用户只能看到
/// 前端「上传连接中断」；这里在解包钩子里补一条 error 日志，便于事后定位。
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        error!(target: "onesite_server::panic", panic = %info, "捕获到未预期的 panic");
        default_hook(info);
    }));
}

#[tokio::main]
async fn main() -> ExitCode {
    install_panic_hook();
    let raw_args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let args = match onesite_server::cli::parse(raw_args) {
        Ok(args) => args,
        Err(err) => {
            eprintln!("参数错误：{err}");
            eprintln!();
            eprint!("{}", onesite_server::cli::USAGE);
            return ExitCode::FAILURE;
        }
    };
    if args.help {
        print!("{}", onesite_server::cli::USAGE);
        return ExitCode::SUCCESS;
    }
    if args.version {
        println!("onesite-server {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }

    let config_path = args.config_path.clone();
    // 配置先加载，日志才能落到数据目录；配置不可用时退回纯标准输出。
    let mut config = match Config::load(config_path.as_deref()) {
        Ok(config) => config,
        Err(err) => {
            eprintln!("配置加载失败：{err}");
            return ExitCode::FAILURE;
        }
    };
    // 数据库默认落在共享目录 `${APPSHARE}/db/onesite.db`，首次切换时把旧库搬过来并保留原文件。
    match onesite_server::paths::prepare_database(&mut config) {
        Ok(Some(note)) => println!("{note}"),
        Ok(None) => {}
        Err(err) => {
            eprintln!("数据库落点迁移失败：{err}");
            return ExitCode::FAILURE;
        }
    }
    let log_file = onesite_server::logging::ensure_log_dir(&config.paths.data_dir)
        .map_err(|err| eprintln!("日志目录不可用，日志仅输出到标准输出：{err}"))
        .ok();
    init_tracing(log_file);

    // `--import-legacy`：迁移完即退出，不监听端口，便于升级脚本里串行执行。
    if let Some(source) = args.import_legacy.clone() {
        return match onesite_server::import_legacy(&config, &source).await {
            Ok(report) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_owned())
                );
                println!("迁移前后对比：{}", report.compare_line());
                if report.skipped {
                    println!("注意：本次未做改动，原因见 skip_reason。");
                }
                if !report.users_need_reset.is_empty() {
                    println!("需重置口令的用户：{}", report.users_need_reset.join(", "));
                }
                ExitCode::SUCCESS
            }
            Err(err) => {
                error!(error = %err, "2.x 数据迁移失败");
                ExitCode::FAILURE
            }
        };
    }

    // `--reset-admin`：恢复完即退出，供安装 / 升级向导与终端手工找回口令使用。
    if args.reset_admin {
        return match onesite_server::reset_admin(&config).await {
            Ok(outcome) => {
                println!("管理员已恢复：{}", outcome.summary());
                println!("登录账号：{}", outcome.username);
                println!("登录口令：{}", outcome.temp_password);
                println!("首次登录后必须先修改口令，改完才能进入后台。");
                if !outcome.other_admins.is_empty() {
                    println!(
                        "注意：库里还有其它管理员（{}），本次未做任何改动。",
                        outcome.other_admins.join(", ")
                    );
                }
                info!(
                    username = %outcome.username,
                    action = outcome.action.as_str(),
                    sessions_revoked = outcome.sessions_revoked,
                    "管理员口令已恢复"
                );
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("恢复管理员失败：{err}");
                error!(error = %err, "恢复管理员失败");
                ExitCode::FAILURE
            }
        };
    }

    match run(config).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            error!(error = %err, "服务启动失败");
            ExitCode::FAILURE
        }
    }
}

async fn run(config: Config) -> Result<(), Box<dyn std::error::Error>> {
    let (state, report) = init(&config).await?;

    if let (Some(username), Some(password)) = (&report.created_admin, &report.temp_password) {
        // 同时写日志与标准输出：容器 / systemd 场景下都能第一时间看到。
        println!();
        println!("================ OneSite 首次启动 ================");
        println!("管理员账号：{username}");
        println!("初始口令：{password}");
        println!("首次登录后必须先修改口令，改完才能进入后台。");
        println!("==================================================");
        println!();
        warn!(username = %username, "已创建默认管理员账号（初始口令 123456），登录后请立即修改");
    }

    if let Some(legacy) = &report.legacy_import {
        if !legacy.skipped {
            println!("2.x 数据迁移：{}", legacy.compare_line());
        }
    }

    let addr = config.bind_addr();
    let listener = tokio::net::TcpListener::bind(&addr).await?;

    info!(
        addr = %addr,
        version = env!("CARGO_PKG_VERSION"),
        schema_version = report.schema_version,
        preset_categories = report.preset_categories,
        "OneSite 3.0 服务已启动"
    );

    axum::serve(listener, build_router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    info!("服务已退出");
    Ok(())
}

/// 等待 Ctrl+C 或 SIGTERM（`systemctl stop` / 容器 stop）。
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = tokio::signal::ctrl_c().await {
            error!(error = %err, "监听 Ctrl+C 失败");
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(err) => error!(error = %err, "监听 SIGTERM 失败"),
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => info!("收到 Ctrl+C，准备退出"),
        _ = terminate => info!("收到 SIGTERM，准备退出"),
    }
}
