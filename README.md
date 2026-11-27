# OneSite 0.1.0（Rust 重构）

fnOS 原生应用 OneSite 的 Rust 重写版。P0–P4 阶段已完成：工程骨架、配置、日志、健康检查、SQLite 迁移、会话鉴权、站点/分类/统计业务接口与 Svelte 5 全新 UI 均已落地，可产出 fpk 安装包。

> 2.x 的全部源码与构建产物保留在 `../`（`src/OneSite.java`、`fpk/`、`dist/` 等），本目录不读写其中任何文件。

## 目录结构

```
v3/                              # 仓库根
├── Cargo.toml                   # workspace 根（resolver 2，edition 2021）
├── config.toml                  # 运行配置示例（默认值即生产默认）
├── crates/
│   ├── onesite-core/            # 纯逻辑层：配置、领域模型、口令、令牌
│   └── onesite-server/          # 主二进制：axum + SQLite + 会话鉴权
│       ├── assets/              # 前端产物（npm run build 生成，编译期 rust-embed 嵌入）
│       └── src/                 # main/lib/state/error/assets.rs、api/、auth/、store/（含版本化迁移）、tests/
├── web/                         # Svelte 5 + Vite 前端（scripts/sync-assets.mjs 同步产物）
├── tools/build_fpk.py           # fpk 打包脚本（--version / --bin）
└── dist/                        # fpk 产物目录（不入库）
```

## 依赖

| 用途 | crate |
| --- | --- |
| HTTP | `axum 0.8` |
| 异步运行时 | `tokio`（rt-multi-thread / macros / net / signal / time） |
| 序列化 | `serde`、`serde_json` |
| 数据库 | `rusqlite`（`bundled`，自带 libsqlite3，无需系统依赖） |
| 口令散列 | `argon2` |
| 日志 | `tracing`、`tracing-subscriber`（env-filter） |
| 时间 | `time` |
| 错误 | `thiserror` |
| 随机数 | `rand` |
| 静态资源 | `rust-embed` |

## 运行

```powershell
cd C:\Users\ike\Documents\我的工程\onesite\v3
cargo run --release                       # 读取 ./config.toml
cargo run --release -- D:\etc\onesite.toml  # 指定配置文件
```

首次启动（库中无用户）时自动创建管理员，口令固定为默认值：

| 项 | 值 |
| --- | --- |
| 管理员账号 | `admin` |
| 默认口令 | `123456` |
| 首次登录 | 必须修改口令后才能进入后台（`must_change_password`） |

改密接口为 `POST /api/auth/password`，改密后默认口令即失效。部署到公网前请务必先完成改密。

### 环境变量（优先级高于配置文件）

`ONESITE_BIND`、`ONESITE_PORT`、`ONESITE_TRUST_PROXY_HEADERS`、`ONESITE_DB_PATH`、
`ONESITE_SESSION_TTL_HOURS`、`ONESITE_COOKIE_NAME`、`ONESITE_COOKIE_SECURE`、
`ONESITE_ADMIN_USERNAME`、`ONESITE_DATA_DIR`、`ONESITE_SITES_DIR`、`ONESITE_ZIPS_DIR`。

日志级别用 `RUST_LOG`（默认 `onesite_server=info,onesite_core=info`）。

## 接口

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/healthz` | `{"ok":true,"version":"0.1.0","name":"onesite","schema_version":1,"sessions_active":N,"uptime_secs":N}`；DB 不可用返回 503 |
| POST | `/api/auth/login` | `{"username","password"}` → 写会话，下发 `HttpOnly; SameSite=Lax; Path=/` Cookie |
| POST | `/api/auth/logout` | 删除当前会话并清 Cookie（`Max-Age=0`） |
| GET | `/api/auth/me` | 当前用户；未登录返回 401 `unauthorized` |
| POST | `/api/auth/password` | `{"current_password","new_password"}`，成功后 `must_change_password=0` |
| POST | `/api/sites/import` | `multipart/form-data`：`file`（.zip，≤256MB）+ 可选 `title`/`slug`/`description`/`is_visible`；安全解压到站点目录、自动改写包内引用为 `/s/{slug}/` 前缀，返回站点记录与解压统计（`files`/`bytes`/`rewritten`/`skipped_count`） |
| GET | `/`、`/admin` | 内嵌静态页（`assets/`） |

响应统一信封：成功 `{"ok":true,"data":...}`，失败 `{"ok":false,"error":{"code","message"}}`。
登录失败统一返回 `invalid_credentials`（不区分账号不存在与口令错误，避免账号枚举）。

### 数据表（`user_version` 版本化迁移，当前 v1）

`users`、`sessions`、`categories`、`sites`、`settings`、`click_stats`、`audit_logs`。
SQLite 开启 `WAL`、`busy_timeout=5000ms`、`foreign_keys=ON`；首启自动预置 6 个默认分类。

## 前端构建

前端产物不随仓库提交（`crates/onesite-server/assets/` 由脚本生成）：

```powershell
cd C:\Users\ike\Documents\我的工程\onesite\v3\web
npm ci
npm run build          # vite build + sync-assets：dist → crates/onesite-server/assets
```

未执行本步骤时 `cargo build` 仍可成功，但内嵌静态页为空。

## 质量门禁

```powershell
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --all
```

## 打包（fpk）

```powershell
cd C:\Users\ike\Documents\我的工程\onesite\v3
# 1) musl 静态二进制（前端已 rust-embed 内嵌，无外部 assets）
$env:CC_x86_64_unknown_linux_musl = "$PWD\tools\zigcc-musl.bat"
$env:CARGO_TARGET_DIR = "C:\Users\ike\.cargo-target\onesite-v3"
cargo build --release --target x86_64-unknown-linux-musl -p onesite-server

# 2) 出包
python tools/build_fpk.py                       # → dist/onesite-0.1.1.fpk
python tools/build_fpk.py --version 1.2.3 --bin <onesite-server 路径>
```

包结构：`manifest`（`service_port=8790`、`native_app=true`、`desktop_uidir=ui`、
`desktop_applaunchname=onesite.Application`、`checksum` 自动写为 app.tgz 的 md5）、
`cmd/*`（`config`/`service`/`package` 由脚本重写，直接 `nohup` 执行二进制并注入
`ONESITE_HOME`/`ONESITE_PORT`/`ONESITE_BIND`/`RUST_LOG`，不再依赖 JVM；`config_init` 与
`config_callback` 承载应用中心「常规设置」的读取与回写）、
`config/{privilege,resource}`、`app/ui/{config,images}` + `app.tgz`（tgz 内只有 `bin/onesite-server`，权限 755）、
`wizard/{install,config,uninstall}`、`ICON.PNG`/`ICON_256.PNG`。

打包时按角色归一化归档权限（`cmd/` 下脚本与各目录 755、其余文件 644），因为 Windows 上
`os.chmod` 不产生 Unix 权限位，不归一化会让安装端生命周期脚本丢失可执行位。

模板静态资源只读复用 `../fpk/onesite`，不修改 2.x 目录；产物上限 8MB，当前约 2.0MB。
升级安装时首次启动自动迁移 `data/db.json`（备份 `db.json.bak-<时间戳>`，幂等）。

## 已知环境约束

- 本机无 `musl-gcc`；`cargo-zigbuild` 因 `--as-needed` 不被支持而失败，改用 `tools/zigcc-musl.bat`
  包装 `zig cc` 并设置 `CC_x86_64_unknown_linux_musl` 完成静态链接。
- 本机 `crates.io` 直连超时，已通过 `~\.cargo\config.toml` 的 source replacement 走 `rsproxy` 镜像（`sparse+https://rsproxy.cn/index/`）。
- 本机无 MSVC 链接器，默认工具链为 `stable-x86_64-pc-windows-gnu`；Linux 交叉编译目标 `x86_64-unknown-linux-musl` 使用 `rust-lld` 链接。

版本变更见 [CHANGELOG.md](CHANGELOG.md)。
