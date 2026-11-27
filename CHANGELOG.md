# 变更日志

格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [语义化版本](https://semver.org/lang/zh-CN/)。

## [0.1.0] - 2026-11-27

首个可发布的 Rust 重写版本（fnOS 原生应用 fpk）。

### 新增

- workspace 双 crate 结构：`onesite-core`（配置、领域模型、口令与令牌）+ `onesite-server`（axum 0.8 主二进制）。
- 配置层：`config.toml` + `ONESITE_*` 环境变量覆盖，支持数据/站点/压缩包目录分离。
- 日志与可观测性：`tracing` 结构化日志，`GET /api/healthz` 返回版本、schema 版本、活跃会话数与运行时长。
- 会话鉴权：`/api/auth/{login,logout,me,password}`，`HttpOnly; SameSite=Lax` Cookie，登录失败统一 `invalid_credentials` 防账号枚举。
- 口令安全：argon2 散列；首次启动生成一次性随机口令，仅打印到终端与日志，不落盘。
- 数据层：rusqlite（bundled libsqlite3）+ `user_version` 版本化迁移 v1，建表 `users`/`sessions`/`categories`/`sites`/`settings`/`click_stats`/`audit_logs`，开启 WAL、`busy_timeout=5000ms`、`foreign_keys=ON`，首启预置 6 个默认分类。
- 业务接口：站点、分类与点击统计；统一响应信封 `{"ok":true,"data":...}` / `{"ok":false,"error":{...}}`。
- 前端：Svelte 5 + Vite 6 + TypeScript，产物经 `web/scripts/sync-assets.mjs` 同步到 `crates/onesite-server/assets/` 并由 `rust-embed` 编译期嵌入，运行时零磁盘依赖。
- 打包链路：`tools/build_fpk.py` 出 fnOS fpk（`service_port=8790`、`native_app=true`、`checksum` 为 `app.tgz` 的 md5），musl 静态二进制由 `tools/zigcc-musl.bat` 包装 `zig cc` 交叉编译。
- 升级兼容：首次启动自动迁移 2.x 的 `data/db.json`（备份为 `db.json.bak-<时间戳>`，幂等）。

### 说明

- 2.x（Java 版）源码与产物保留下级目录，本版本构建过程不读写其中任何文件；fpk 模板静态资源只读复用。
- 仓库不提交前端产物与本地构建日志，克隆后需先执行 `npm ci && npm run build`。

[0.1.0]: http://192.168.31.112:3001/ike/onesite/releases/tag/v0.1.0
