---
AIGC:
    Label: "1"
    ContentProducer: 001191440300708461136T1XGW3
    ProduceID: c22f6cabeb81ef772bd174490b74951b_23184c86ea0411f1a20652540072b1e8
    ReservedCode1: +Qc562dXiEGZQrKD0Sgm8nLzCHmfgoKjqJTvAx4TUA+UBI2WoHKs9bODg9wWQQpDphOUSBpAra/rFUhhRSFGQVY8vd0Y1+0xc+a7uuxGf96Ky18/USwWDPvhz+42iyN0kPWk6ZcpKcKyLVwOesVCKN46BQ+CL+itdfGL+mEsd4O5dJg6xQZXfE/pgy4=
    ContentPropagator: 001191440300708461136T1XGW3
    PropagateID: c22f6cabeb81ef772bd174490b74951b_23184c86ea0411f1a20652540072b1e8
    ReservedCode2: +Qc562dXiEGZQrKD0Sgm8nLzCHmfgoKjqJTvAx4TUA+UBI2WoHKs9bODg9wWQQpDphOUSBpAra/rFUhhRSFGQVY8vd0Y1+0xc+a7uuxGf96Ky18/USwWDPvhz+42iyN0kPWk6ZcpKcKyLVwOesVCKN46BQ+CL+itdfGL+mEsd4O5dJg6xQZXfE/pgy4=
---

# 变更日志

格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [语义化版本](https://semver.org/lang/zh-CN/)。

## [0.1.1] - 2026-11-27

### 新增
- 桌面图标：manifest 声明 `desktop_uidir=ui` / `desktop_applaunchname=onesite.Application`，飞牛桌面点击图标直接进入门户；`app/ui/config` 图标标题、描述与端口 8790 随包下发。
- 应用中心「常规设置」：新增 `wizard/config` 配置向导与 `cmd/config_init`、`cmd/config_callback` 生命周期脚本，可调整站点目录、压缩包目录、登录有效期、反向代理头信任、Cookie 仅 HTTPS、日志级别；保存后自动重启生效，留空表示沿用当前值，非法路径直接拒绝并回显原因。
- zip 上传建站（后端）：`POST /api/sites/import` multipart 上传，安全解压并自动改写包内资源引用路径后上线；拒绝 zip slip、绝对路径与盘符穿越，限制包体 256MB / 条目 5000 / 单条目 64MB / 解压总量 512MB，过滤可执行与 `.htaccess`、`web.config` 等敏感文件，先解压到暂存目录再原子换入，失败不留半成品。
- zip 上传建站（后台）：站点管理新增「上传 zip 建站」入口，可选择压缩包并填写名称、托管路径、分类与门户显示，带上传进度、取消与按错误码分类的提示；原有表单建站方式保留。

### 变更
- 首启口令固定为 `admin` / `123456` 并强制首次登录改密，不再随机生成；安装说明、应用介绍与变更说明统一只讲功能并写明默认口令。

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
- 上传建站：`POST /api/sites/import` 接收 multipart zip 包，安全解压到站点目录并自动生成站点记录。
  - 解压防护：拒绝 `../`、绝对路径与盘符越权条目（zip slip），限制包体 256MB、条目数 5000、单条目 64MB、解压总量 512MB，过滤可执行文件与 `.htaccess`/`web.config` 等敏感配置。
  - 路径修正：改写 HTML/XHTML/SVG 与 CSS/JS 中的根绝对引用、相对引用、`srcset`、内联 `style` 与 `url()`，统一挂到 `/s/{slug}/` 前缀，保留 query/hash 与外部链接；自动剥离单层包装目录。
  - 站点生成：自动生成 slug 与标题（可显式指定），落库后即可通过 `/s/{slug}/` 直接访问。
  - 管理后台入口：站点管理页新增「上传 zip 建站」，可选择本地压缩包并填写名称、分类、托管路径（留空自动生成），上传过程显示进度且可取消，失败时按原因提示（路径冲突、包内无首页文件、超出体积上限等），导入成功后自动刷新站点列表；原有表单建站方式保留。

### 说明

- 2.x（Java 版）源码与产物保留下级目录，本版本构建过程不读写其中任何文件；fpk 模板静态资源只读复用。
- 仓库不提交前端产物与本地构建日志，克隆后需先执行 `npm ci && npm run build`。

[0.1.0]: http://192.168.31.112:3001/ike/onesite/releases/tag/v0.1.0
*（内容由AI生成，仅供参考）*

[0.1.1]: http://192.168.31.112:3001/ike/onesite/releases/tag/v0.1.1
