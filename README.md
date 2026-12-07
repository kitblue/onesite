# OneSite

跑在飞牛 fnOS 上的建站与导航应用。把一个压缩包交给它，它还原成一个能直接打开的网站，并自动出现在导航首页；团队常用的站点集中在一处，按分类摆放，点开即用。后台的设置项与图标都存在一个 SQLite 数据库文件里，数据目录里只留站点文件与上传的压缩包。

## 它解决什么

- 静态页、演示站、H5 小游戏不必再折腾 Web 服务器和目录权限，上传即上线。
- 团队入口不再散落在聊天记录里，统一收进导航页：搜索、分类、图标、点击统计都有。
- 站点打不开时，后台能看到它用的语言、框架与文件真实所在目录。
- 后台每个动作都有对应接口，因此整套管理可以交给 AI 助手，人只验收结果。

## 界面一览

下面几张图取自一套真实部署（飞牛 fnOS 上的私有实例，版本 **0.1.34**）。为保护实例内容，截图里的站点名称、地址、描述与各项统计数字都已做模糊处理，只保留界面结构与控件位置；图片按 2 倍像素密度截取（桌面 2880×1800、手机 1170×2532），点开放大也清晰。

### 门户首页：一个入口看全部站点

打开根路径 `/` 就是门户。顶部只留三样东西——站点标识、打赏入口、主题切换，「管理后台」放在最右，日常不会被误点。下面一排是分类筛选，再下面是搜索框（`Ctrl+K` 聚焦）、排序方式和视图切换；页脚标注数据更新时间。

![门户首页 · 网格模式](docs/screenshots/portal-grid.png)

同一份数据有三种看法，视图偏好写进 `localStorage`，刷新后沿用：

| 视图 | 适用场景 | 卡片内容 |
| --- | --- | --- |
| 网格 | 默认，图标为主、一眼扫完 | 图标 + 名称 + 地址 + 描述 + 点击量 + 置顶角标 |
| 列表 | 站点多、需要按描述找 | 单列，描述独占一行，悬停看全文 |
| 大图 | 图标辨识度高、只想起哪点哪 | 只显示图标与名称，隐藏地址、描述、分类与角标，一屏塞下最多卡片 |

![门户首页 · 列表模式](docs/screenshots/portal-list.png)

![门户首页 · 大图模式](docs/screenshots/portal-large.png)

手机上自动切成双列紧凑卡片，筛选、排序与视图切换仍在首屏内，往下滑看全部站点：

![门户首页 · 移动端](docs/screenshots/portal-mobile.png)

每个站点都有稳定地址 `/s/<slug>/`，按站点名称生成、改名不改地址；静态站、SPA 与 H5 游戏共用同一个前缀，不需要额外配置 Web 服务器。

### H5 小游戏：传上去就能玩

游戏包和普通站点走同一条链路：上传 zip、剥离多余根目录、落到 `/s/<slug>/`，门户里生成一张卡片，点开就是游戏画面。canvas、WebGL 与音频资源的 MIME 都已对齐，不需要另建 Web 服务器，也不用装客户端。

下面三个包走的是同一条托管链路，画面是点开后的实际运行状态：

![内置游戏 · 植物大战僵尸网页版](docs/screenshots/game-pvz.jpg)

「植物大战僵尸 · 网页版」——纯前端 canvas 塔防，草坪、植物卡槽与阳光数值都在一屏内。

![内置游戏 · 鹈鹕骑自行车](docs/screenshots/game-pelican.jpg)

「鹈鹕骑自行车」——低多边形风格的 3D 骑行，操作提示与相机模式都圈在游戏内。

![内置游戏 · 卢梅山道赛车](docs/screenshots/game-uno.jpg)

「卢梅山道 · 赛车」——赛道计时赛，起跑线、观众与地形都是实时渲染，不依赖后端。

### 后台：站点、分类、令牌都在一个数据库里

`/admin` 进去是同一个 SPA。首次登录强制改口令，之后只显示密码框（账号固定为 `admin`）。

![后台登录](docs/screenshots/admin-login.png)

登录后的站点管理页：左侧是概览 / 站点 / 分类 / 管理员 / 设置 / API 令牌 / 数据目录 / 日志 / 备份，站点列表可按分类与可见性筛选，顶部直接给出站点总数、门户可见数、置顶数与「不支持或部分支持」数量——最后一项就是排查站点打不开的入口。

![后台站点管理](docs/screenshots/admin-sites.png)

给 AI 助手用的令牌在「API 令牌」页签发：填名称、选权限、设有效期，明文在创建与查看时可复制。

![后台 API 令牌](docs/screenshots/admin-tokens.png)

## 配合 Marvis 等 AI 助手辅助管理站点

后台的每个动作背后都是一个 JSON 接口，所以「管理站点」不必由人点鼠标：把站点地址和一枚 API 令牌交给 AI 助手，之后用自然语言下指令，读写、排查与批量维护都交给它，人只验收结果。

### 为什么值得交给 AI

- **接口齐、信封统一**：成功 `{"ok":true,"data":...}`，失败 `{"ok":false,"error":{"code","message"}}`。错误码可读，助手能分清是权限不足（`403`）还是目标不存在（`404`），不会把失败当网络抖动反复重试。
- **令牌免登录**：`Authorization: Bearer osat_...` 直接通过鉴权，服务端把这类请求标记为令牌来源并跳过 CSRF，助手不必维持 Cookie，也不用模拟登录流程。
- **后台能做的接口都能做**：站点增删改、分类与排序、图标、zip 导入、技术指纹重探、真实存储路径、日志、备份、令牌管理都有对应端点，不需要绕过接口去点界面。
- **可自证**：`GET /api/healthz` 返回 `version` / `schema_version` / `uptime_secs` / `sessions_active`，改完回读一次接口与健康检查，就能证明「真的写进去了」而不只是「说写进去了」。


### 常见的「一句话指令」

| 你说 | AI 实际做的事 | 主要接口 |
| --- | --- | --- |
| 把某个站点的描述改成一句话，分类调到历史 | 按名称定位站点、取现状，只提交变化的字段 | `GET /api/sites` → `PUT /api/sites/{id}` |
| 这个 zip 帮我上线 | 上传压缩包、回填标题描述、返回可访问链接 | `POST /api/sites/import` |
| 某一类的站点描述都补上一句玩法 | 列站点、筛分类、逐个改写、逐个回读校验 | `GET /api/sites` + `PUT /api/sites/{id}` |
| 这个站点为什么打不开 | 重扫目录、读技术指纹与文件路径，指出缺失文件或类型问题 | `GET /api/sites/{id}?refresh=1` |
| 站点文件到底在硬盘哪里 | 读真实挂载路径与目录树 | `GET /api/storage/paths`、`GET /api/storage/tree` |
| 把重复导入的包清掉 | 比对名称与路径、列出候选，确认后删除多余记录 | `GET /api/sites` → `DELETE /api/sites/{id}` |
| 令牌还剩几个、最近谁在用 | 列出令牌与 `last_used_at` | `GET /api/tokens` |
| 服务还活着吗、什么版本 | 读健康检查 | `GET /api/healthz` |

## 主要能力

- **上传即建站**：zip 或服务器目录导入，自动剥离多余的一层根目录、把包内引用改写为 `/s/<slug>/`，建完直接给链接。
- **站点类型不挑**：静态 HTML、SPA、Vite/React/Vue 构建产物、H5 游戏（Unity / Godot 导出）都有对应 MIME，不会因类型未知被浏览器拒绝。
- **地址稳定**：`/s/<slug>/` 按站点名称生成、同名自动追加序号，改名不改地址，链接不会失效。
- **导航门户**：网格 / 列表 / 大图三种视图，搜索（`Ctrl+K`）、分类筛选、自定义图标、置顶与点击统计，手机端自动双列紧凑。
- **技术指纹**：站点详情给出程序语言、框架、构建工具与 H5/3D 特征，可一键重新探测，用于排查站点打不开。
- **新增站点自动识别**：填网址后自动抓取页面标题、描述与图标回填，只填空字段，不覆盖手填内容。

## 安装

安装包不在应用中心自带市场里，需要先把仓库根目录的源索引 `fnpack.json` 添加为第三方应用源：

1. 飞牛桌面 →「应用中心 → 设置 → 第三方应用源」→ 添加。
2. 名称随意（例如 `onesite`），地址填：

   ```
   https://raw.githubusercontent.com/kitblue/onesite/main/fnpack.json
   ```

3. 保存后回应用中心搜索「OneSite」安装；之后新版本直接在源里升级。

源内同时登记 `x86` 与 `arm` 两个平台，飞牛按设备架构自动挑选对应安装包；安装包直链指向 GitHub 的 Release 资产（[releases 页面](https://github.com/kitblue/onesite/releases)）。仓库也在自建 Gitea 上留了一份内网镜像，内网安装把上面的源地址换成 Gitea 仓库根目录的 `fnpack.json` 即可。

## 首次启动

安装好后从飞牛桌面图标进入，访问地址是 `https://<飞牛地址>/app/onesite`（后台在 `/app/onesite/admin`）：应用走飞牛统一网关，经 unix socket 转发请求，**不额外占用端口**。首次启动自动创建管理员，账号固定、不支持多账号：

| 项 | 值 |
| --- | --- |
| 账号 | `admin` |
| 默认口令 | `onesite666` |

口令在库里是单向哈希，忘记只能重置：在应用中心对该应用执行升级（勾选「恢复默认密码」），或停服务后执行 `onesite-server --reset-password`。重置后默认口令即恢复，旧登录会话全部失效。部署到公网前务必先改密。

## 接口

响应统一信封：成功 `{"ok":true,"data":...}`，失败 `{"ok":false,"error":{"code","message"}}`。

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/healthz` | 健康检查：`version` / `schema_version` / `uptime_secs` / `sessions_active` |
| GET | `/api/sites` | 站点列表，含分类、可见性、技术指纹 |
| POST | `/api/sites/import` | 上传 zip 建站，返回站点记录与解压统计 |
| PUT | `/api/sites/{id}` | 更新站点字段，只提交变化项 |
| DELETE | `/api/sites/{id}` | 删除站点 |
| GET | `/api/sites/{id}?refresh=1` | 重扫站点目录，刷新技术指纹 |
| GET | `/api/storage/paths` | 站点、数据、上传与源包的真实磁盘路径 |
| GET / POST / DELETE | `/api/tokens` | 列出、签发、吊销 API 令牌（`osat_...`） |

鉴权两条路：后台 Cookie 会话（写操作需带 `X-CSRF-Token`），或 `Authorization: Bearer osat_...` 令牌（免登录、免 CSRF）。令牌权限分 `read` 与 `write`（`write` 含 `read`），有效期填 0 表示长期、上限 3650 天，删除即失效；令牌自身不能签发或吊销令牌。

## 开发

```powershell
cd <仓库路径>/web && npm ci && npm run build    # 前端产物同步到 crates/onesite-server/assets
cargo run --release                              # 本地启动，读取 ./config.toml
python tools/build_fpk.py --version 1.2.3 --bin <onesite-server 路径>   # 打包 fpk
```

技术栈：axum 0.8 + rusqlite（bundled，无需系统 SQLite）+ Svelte 5 / Vite；前端产物编译期由 `rust-embed` 内嵌，运行时不依赖外部资源文件。数据表走版本化迁移，当前 `schema v8`。

版本变更见 [CHANGELOG.md](CHANGELOG.md)。
