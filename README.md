# OneSite

跑在飞牛 fnOS 上的建站与导航应用。把一个压缩包交给它，它还原成一个能直接打开的网站，并自动出现在导航首页；团队常用的站点集中在一处，按分类摆放，点开即用。后台的设置项、分类图标与候选图标全部存在一个 SQLite 数据库文件里，数据目录里只留站点文件和上传的压缩包，看得见的都是你的东西。

## 它用来做什么

- 手里做好的静态页、演示站、H5 小游戏，不必再折腾 Web 服务器和目录权限，上传即上线。
- 团队入口散落在聊天记录里，换个人就找不到；统一收进导航页，支持搜索、分类、图标与点击统计。
- 站点打不开时，后台能看到它用的语言、框架、构建工具，以及文件真实落在哪个目录。

## 一个正在运行的实例

本文所有截图都来自一台真实在跑的机器：`http://192.168.31.112:8790/`（飞牛 fnOS 上的私有部署，局域网访问，当前版本 **0.1.31**）。这台机器上已经收了 **62 个站点、7 个分类**（历史 7 / 学习 3 / 文学 1 / 娱乐 16 / 轻游戏 35），下面按用户实际看到的界面走一遍。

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

手机上自动切成双列紧凑卡片，`390×844` 一屏能看 6 张，筛选与视图控件仍然可用：

![门户首页 · 移动端](docs/screenshots/portal-mobile.png)

### 点开一个站点

每个站点都有稳定地址 `/s/<slug>/`，由站点名称生成、改名不改地址。截图里点开的是 `/s/huaxiajinian/`——一个纯静态的多页站，包内引用在建站时已被改写成站点前缀，因此不需要额外配置任何 Web 服务器：

![静态站点页面](docs/screenshots/site-page.png)

### 后台：站点、分类、令牌都在一个数据库里

`/admin` 进去是同一个 SPA。首次登录强制改口令，之后只显示密码框（账号固定为 `admin`）。

![后台登录](docs/screenshots/admin-login.png)

登录后的站点管理页：左侧是概览 / 站点 / 分类 / 管理员 / 设置 / API 令牌 / 数据目录 / 日志 / 备份，站点列表可按分类与可见性筛选，顶部直接给出站点总数、门户可见数、置顶数与「不支持或部分支持」数量——最后一项就是排查站点打不开的入口。

![后台站点管理](docs/screenshots/admin-sites.png)

## 主要能力

- **上传即建站**：zip 或服务器目录导入，自动拆掉多余的一层根目录，把包内的绝对/相对引用改写为站点地址，建完直接给链接。
- **站点类型不挑**：静态 HTML、SPA、Vite/React/Vue 构建产物、H5 游戏（Unity/Godot 导出）都能跑，常见游戏资源类型都有对应 MIME。
- **上传大小可控**：设置里改上传上限，默认 4096MB，填 0 不限制，改完即时生效。
- **导航门户**：站点建好自动进入导航页，支持搜索、分类、自定义图标与点击统计。
- **分类图标自选**：分类的图标在后台直接看得到图形，新建或编辑分类时从候选面板里挑；面板里除了内置图标，还能上传自己的候选图标，候选图标与站点图标一样存在数据库里。
- **数据目录页统一设置备份与恢复**：后台「数据目录」页统一管理数据根目录、备份目录与备份导入上限（MB，填 0 不限制）；备份目录点「浏览」在服务器上选文件夹，界面显示解析后的真实路径，也能一键恢复默认，不再对着 `${APPSHARE}` 这类变量猜；设置页里重复的「备份与恢复」分组已移除，创建 / 下载 / 恢复快照仍在「备份」页。
- **打赏支持**：门户顶栏与后台顶栏都常驻「打赏」入口，两处渲染同一个按钮组件 `web/src/lib/components/DonateButton.svelte`（咖啡杯图标 + 「打赏」文案，尺寸、边框、悬停与聚焦态一致，手机端统一收起文案只留图标），点击弹出同一个 `DonationDialog`，直接显示由代码内置载荷在运行时合成重建的微信收款码——构建期 `tools/gen_qr_pixels.py` 把源图 `assets-src/donation_poster.png` 编成**两层载荷** `web/src/lib/assets/donationQrPixels.ts`：① 背景层把二维码所在整块区域（原框四周各外扩 60px 的纯白留白）抹平后按 WebP q90 有损压缩，127,950 B；② 二维码层从原图解出收款链接后以 **H 级纠错**（约 30% 冗余，原图是 Q 级约 25%）**重绘码面**，保留原中心的圆形绿色 logo（30% 冗余足以覆盖约 26% 的遮挡），按 WebP **无损**保存，13,484 B。运行时 `web/src/lib/qrPixels.ts` 把两段 base64 解成位图（`createImageBitmap(Blob)`，旧浏览器回退到 `<img>` + blob URL），在离屏 canvas 上按原位叠加，再用 `putImageData` 按构建期尺寸写回位图，并对四周 0.25%（位图上 5px）做 alpha 抗锯齿。码点由整数模块直接生成、叠加时同尺寸贴合，全程没有重采样插值，因此码面比原图缩放更锐利、中心 logo 附近没有杂色噪点，扫码纠错等级也从 Q 提升到 H。合成与羽化只做一次，结果模块内缓存、放大层复用同一份 `ImageData`，全程不引用任何图片文件、前端产物中也不含任何图片。两层载荷合计约 141 KB（base64 约 189 KB），单独切 chunk（gzip 约 143 KB）只在打开弹层时动态加载，比原「整幅 RGBA 像素载荷」方案（1.87 MB / gzip 1.41 MB）减少约 92%。独立打赏页 `web/donate.html` 由 `npm run build:donate` 打成单文件 `web/dist-donate/donate.html`（JS 与 CSS 全部内联，可直接放到任意静态托管独立发布），站内 `/donate` 由 SPA 路由复用同一份 `Donate.svelte` 视图、不加载门户与后台脚本。换图只需替换 `assets-src/donation_poster.png`，执行 `python tools/gen_qr_pixels.py` 重新生成二维码层、`python tools/gen_screen_lut.py` 重算显示器屏内画面 LUT（两者 `--check` 均可校验生成结果与源图一致）后再构建。0.1.28 起独立打赏页在新版海报上叠加动效：二维码层按 441px 码面、9 模块静区生成，绿底与白卡改由 SVG `mask` 挖空（不再用 `fill-rule="evenodd"` 自交路径，避免斜三角压住码面）；运行时 `qrPixels.ts` 先扫静区脏点，脏则用白卡重铺，必要时再加一层纯白保护方框自愈。
- **后台设置按用途分组**：设置页按「站点信息 → 外观与门户 → 上传与存储限制 → 访问与安全 → 日志与运维」五组组织，同一用途的设置集中在一组：体积与条目类上限（zip 上传、解压单文件/总大小/文件数、图标上传、压缩包留存）全部归入「上传与存储限制」，访问策略与登录会话、反向代理配置归入「访问与安全」；原先重复且门户并未读取的「默认视图」已删除，前端失效的打赏配置封装一并移除，后端配置键与已保存的值保持不变。
- **设置只存数据库**：站点信息、后台设置与图标都存在数据根目录下的数据库文件里，设置页和分类页不再往数据目录里散落配置文件与图片；分类图标、站点图标与站点 Logo 上传时自动缩放到合适尺寸（长边 64–256px）再入库。
- **技术信息与存储位置**：站点详情给程序语言、框架、构建工具、数据库、标准与 H5/3D 特征，可一键重新探测；存储页列出站点与上传目录的真实路径。
- **数据目录项显示数据库类型**：后台「数据目录」下方直接显示引擎与版本，例如 `SQLite 3.53.2 · schema v8 · 4.0 KiB`。
- **前台列表模式带描述列**：图标 / 名称地址 / 描述 / 置顶 / 分类 / 访问次数 / 箭头，描述单行省略、悬停看全文；手机上门户为双列紧凑卡片，390×844 一屏可见 6 张站点卡。
- **新增站点网址自动识别**：新增站点时填入网址，停顿约 700ms 自动请求 `POST /api/sites/probe-url`，服务端抓取该页面的标题、描述与图标并回填名称 / 描述 / 图标；只填空字段，已手填的内容不会被覆盖，编辑已有站点时不触发。
- **分类图标选择窗口可关闭**：右上角关闭按钮、点遮罩、按 Esc 与「收起」四条路径一致。
- **默认账号 admin / 默认口令 onesite666**，首次登录强制修改口令。后台登录页只显示密码输入框（账号固定为 `admin`，无需填写），下方只留一句说明：「默认密码为 onesite666。忘记密码：在飞牛应用中心对该应用执行升级（勾选「恢复默认密码」）即可。」

> 本目录为当前版本源码；2.x 的源码与构建产物保留在 `../`，本目录不读写其中任何文件。

## 安装：添加第三方应用源

安装包不在应用中心自带市场里，需要先把本仓库根目录的源索引（`fnpack.json`）添加为第三方应用源，之后即可像普通应用一样搜索、安装、升级。

1. 打开飞牛 fnOS 桌面，进入「应用中心」。
2. 进入「应用中心 → 设置 → 第三方应用源」（入口在应用中心的设置里），点「添加」。
3. 名称随意填写（例如 `ike-onesite`），地址填下面这条：

   ```
   http://192.168.31.112:3001/ike/onesite/raw/branch/main/fnpack.json
   ```

4. 保存后回到应用中心搜索「OneSite」，安装 0.1.4；之后新版本直接在源里升级，无需重装。

补充说明：

- 该源索引只是仓库根目录下的一个静态 JSON，安装包直链指向 Gitea Release 资产，任何能访问这台 Gitea 的设备都可添加。
- 源内同时登记 `x86` 与 `arm` 两个平台的 0.1.31，飞牛按设备架构自动挑选对应安装包。
- 源内容由仓库维护，改 `fnpack.json` 并提交 main 即生效，服务端不提供任何源接口。

## 目录结构

```
onesite/                         # 仓库根（原 v3 目录已提升为正式目录）
├── Cargo.toml                   # workspace 根（resolver 2，edition 2021）
├── config.toml                  # 运行配置示例（默认值即生产默认）
├── crates/
│   ├── onesite-core/            # 纯逻辑层：配置、领域模型、口令、令牌
│   └── onesite-server/          # 主二进制：axum + SQLite + 会话鉴权
│       ├── assets/              # 前端产物（npm run build 生成，编译期 rust-embed 嵌入）
│       └── src/                 # main/lib/state/error/assets.rs、api/、auth/、store/（含版本化迁移）、tests/
├── web/                         # Svelte 5 + Vite 前端（scripts/sync-assets.mjs 同步产物）
├── fnos/                        # fpk 骨架（manifest / ICON / cmd / config / wizard / ui），打包时只读复用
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
cd C:\Users\ike\Documents\我的工程\onesite
cargo run --release                       # 读取 ./config.toml
cargo run --release -- D:\etc\onesite.toml  # 指定配置文件
```

首次启动（库中无用户）时自动创建管理员，口令固定为默认值：

| 项 | 值 |
| --- | --- |
| 管理员账号 | `admin` |
| 默认口令 | `onesite666` |
| 首次登录 | 必须修改口令后才能进入后台（`must_change_password`） |

改密接口为 `POST /api/auth/password`，改密后默认口令即失效。部署到公网前请务必先完成改密。

### 忘记管理员口令

口令在库里是单向哈希，只能重置、不能反查。两条路任选其一：

| 方式 | 做法 | 结果 |
| --- | --- | --- |
| 应用中心 | 对该应用执行「升级」或重装（保留数据），在向导的「管理员密码」一步选「恢复默认密码」 | 账号固定 `admin`、口令回到 `onesite666`，旧登录会话全部失效 |
| 终端 | 先停服务，再执行 `onesite-server --reset-password`（可带配置文件路径） | 同上 |

管理员用户名固定为 `admin`，不可自定义、也不允许新建其它账号：重置只把 `admin` 的口令改回默认值并置 `must_change_password`，登录后必须先改密才能进后台。
在飞牛上手工执行时沿用应用目录：`sudo <APPDEST>/bin/onesite-server --reset-password`（`APPDEST/bin` 下即为服务端二进制，数据目录由 `ONESITE_HOME` 决定，可在 `var/onesite.env` 里确认）。

需要换成自定口令时，重置前设置 `ONESITE_INITIAL_PASSWORD`（至少 8 位且不能是 `12345678`、`password` 之类的弱口令）；口令不合法时重置会直接失败退出，不会落库。

### 环境变量（优先级高于配置文件）

`ONESITE_BIND`、`ONESITE_PORT`、`ONESITE_TRUST_PROXY_HEADERS`、`ONESITE_DB_PATH`、
`ONESITE_SESSION_TTL_HOURS`、`ONESITE_COOKIE_NAME`、`ONESITE_COOKIE_SECURE`、
`ONESITE_DATA_DIR`、`ONESITE_SITES_DIR`、`ONESITE_ZIPS_DIR`、
`ONESITE_ACCESSIBLE_PATHS`。

`ONESITE_ACCESSIBLE_PATHS` 用来在本机调试时模拟飞牛下发的授权目录（多目录用 `;` 或 `:` 分隔）；
飞牛运行时由平台通过 `TRIM_DATA_ACCESSIBLE_PATHS` 自动注入，无需手工配置。

日志级别用 `RUST_LOG`（默认 `onesite_server=info,onesite_core=info`）。

## 能力清单

- **站点地址自动生成**：新建与导入站点不再要求填写托管路径（slug），访问地址 `/s/<slug>/` 由系统按站点名称生成，同名自动追加序号；编辑站点不再改动已生效的地址，避免改名后链接失效。
- **zip 自动建站**：上传 zip（或填服务器目录）后安全解压到 `sites_dir/<slug>/`，自动剥离单层根目录、把包内绝对/相对引用改写到 `/s/<slug>/`，成功后直接返回可访问链接，后台提示条内可「打开站点 / 复制链接」。
- **站点类型无限制**：静态 HTML、SPA、Vite/React/Vue 构建产物、H5 游戏（`data/mem/pck/unityweb/glb/gltf/ktx2/wasm` 等都有对应 MIME，不会因类型未知被浏览器拒绝执行）。
- **上传上限可配**：设置 → 站点托管 → 上传上限（MB），默认 4096，填 `0` 表示不限制；改动即时生效，无需重启；另有 `hosting.keep_zip` 决定建站后是否保留原始压缩包。
- **技术信息展示**：站点详情/编辑弹窗展示「技术信息」分组（程序语言、框架、构建工具、数据库、标准与 H5/3D 特征），支持一键重新探测（`GET /api/sites/{id}?refresh=1`），悬停标签可见证据文件。
- **第三方应用源索引**：仓库根放静态 `fnpack.json`（`http://192.168.31.112:3001/ike/onesite/raw/branch/main/fnpack.json`，添加方法见上文「安装」章节），飞牛「应用中心 - 设置 - 第三方应用源」填该地址即可识别并安装本应用，安装包直链指向 Gitea Release；OneSite 服务自身不提供任何源接口。
- **资源存放位置可查**：`GET /api/storage/paths` 与后台「存储」页列出站点目录、数据目录、上传临时目录、源包目录的真实路径，并说明为何在飞牛「我的应用数据」里看不到 zip 与解压产物。
- **导入失败更可诊断**：连接中断、413、401/403 分别给出针对性处置建议，不再统一报「网络异常」。

## 接口

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/healthz` | `{"ok":true,"version":"0.1.0","name":"onesite","schema_version":1,"sessions_active":N,"uptime_secs":N}`；DB 不可用返回 503 |
| POST | `/api/auth/login` | `{"username","password"}` → 写会话，下发 `HttpOnly; SameSite=Lax; Path=/` Cookie |
| POST | `/api/auth/logout` | 删除当前会话并清 Cookie（`Max-Age=0`） |
| GET | `/api/auth/me` | 当前用户；未登录返回 401 `unauthorized` |
| POST | `/api/auth/password` | `{"current_password","new_password"}`，成功后 `must_change_password=0` |
| POST | `/api/sites/import` | `multipart/form-data`：`file`（.zip，上限取设置项 `hosting.max_upload_mb`，默认 4096MB，填 0 不限）+ 可选 `title`/`description`/`is_visible`（站点地址由系统按标题自动生成，同名自动追加序号，不接受手工指定）；安全解压到站点目录、自动改写包内引用为 `/s/{slug}/` 前缀，返回站点记录与解压统计（`files`/`bytes`/`rewritten`/`skipped_count`） |
| GET | `/api/sites/{id}?refresh=1` | 站点详情；`refresh=1` 重扫站点目录刷新「技术指纹」（程序语言、框架、构建工具、数据库、标准、H5/3D 特征） |
| GET | `/api/storage/paths` | 返回站点、数据、上传与源包的真实磁盘路径，附带飞牛授权目录清单（`authorized_dirs`，含是否已挂载）与「我的应用数据」可见性说明 |
| GET | `/api/storage/tree?path=&root=` | 后台目录浏览：`root` 取 `data`（站点托管目录）、`appshare`（应用共享目录）、`appshare_root`（共享卷根）、`authorized{N}`（飞牛授权目录，只读）；响应带 `roots` 便于前端切换根目录 |
| GET | `/api/tokens` | 列出已签发的 API 令牌（回显名称、`osat_xxxxxxxx` 前缀与完整明文，鉴权哈希不外露） |
| POST | `/api/tokens` | `{"name","scopes":["read","write"],"expires_in_days"}` → 响应带明文令牌，之后也能在列表里再次查看 |
| DELETE | `/api/tokens/{id}` | 吊销令牌，立即失效 |
| GET | `/api/donation` | 管理员读打赏收款码元信息（`custom`/`content_type`/`size`/`updated_at`/`url`/`max_kb`），不含图片字节 |
| POST | `/api/donation/qr` | 管理员 + CSRF，multipart 字段 `file`（也兼容 `image`/`qr`）上传或更换收款码；图片写入数据库 BLOB，上限 4MB |
| DELETE | `/api/donation/qr` | 管理员 + CSRF，清除自有收款码，回到内置默认图 |
| GET | `/donation/qr` | 匿名只读图片出口：有自有图输出库内字节（`no-cache`），否则输出编译期内置默认图；接口保留兼容，前台打赏弹层已改为代码内嵌像素数据 + canvas 2D `putImageData` 重建、不再读取此出口 |
| GET | `/`、`/admin` | 内嵌静态页（`assets/`） |

响应统一信封：成功 `{"ok":true,"data":...}`，失败 `{"ok":false,"error":{"code","message"}}`。
登录失败统一返回 `invalid_credentials`（不区分账号不存在与口令错误，避免账号枚举）。

### API 令牌（给 AI 助手与脚本用）

后台「身份与权限 → API 令牌」签发，或在 Cookie 会话下调用 `POST /api/tokens`。拿到 `osat_...`
明文后，任何支持自定义请求头的工具（Claude / Cursor / 自写脚本）都能直接管理站点，无需
模拟登录、无需处理 CSRF。明文与哈希一起存在库里，忘了可以随时回列表点「查看」复制：

```bash
# 读：列站点
curl -H "Authorization: Bearer osat_xxx" http://<host>:8790/api/sites
# 写：改站点描述
curl -X PUT -H "Authorization: Bearer osat_xxx" -H "Content-Type: application/json" \
  -d '{"title":"示例","url":"http://example.com","description":"新的描述"}' \
  http://<host>:8790/api/sites/14
```

- **权限**：`read` 只读；`write` 含读写（自动附带 `read`）。只读令牌发写请求返回 `403`。
- **CSRF**：带 `Authorization: Bearer` 的请求由服务端标记为令牌来源并跳过 CSRF 校验；Cookie 会话的写操作仍必须带 `X-CSRF-Token`。
- **有效期**：`expires_in_days` 填 0 表示长期有效，上限 3650 天；列表里的「最近使用」写 `last_used_at`。
- **吊销**：删除即失效，下一次请求返回 `401`。
- **明文可回看**：`api_tokens.token_value` 保存完整令牌，后台「查看」直接显示并可一键复制；鉴权仍按 `token_hash` 匹配。由于是不可逆凭据，`onesite.db` 等同敏感文件，别随意外传。
- **防自繁殖**：令牌本身不能签发或吊销令牌（`403`），避免一次泄露后被无限续期；令牌管理只走后台会话。

### 数据表（`user_version` 版本化迁移，当前 v8）

`users`、`sessions`、`categories`、`sites`、`settings`、`click_stats`、`audit_logs`、`api_tokens`、`icon_library`、`donation_qr`。
SQLite 开启 `WAL`、`busy_timeout=5000ms`、`foreign_keys=ON`；首启自动预置 6 个默认分类。
`api_tokens` 同时存 SHA-256 哈希（鉴权用）与明文 `token_value`（后台查看用，v6 之前的历史行为 `NULL`），吊销时优先删除记录，历史使用时间落在 `last_used_at`。
`icon_library`（v7）与 `donation_qr`（v8）存放图片二进制：分类候选图标与打赏收款码都不落盘，`data` 目录里不会多出图片文件；`donation_qr` 固定单行（`id=1`），删行即回到内置默认图。

## 配合 Marvis 等 AI 助手管理站点

后台每个动作背后都是一个 JSON 接口，所以「管理站点」不必由人点鼠标：把地址和一枚令牌交给 AI 助手，剩下的用自然语言说就行。

### 为什么适合交给 AI

- **接口齐、信封统一**：成功 `{"ok":true,"data":...}`，失败 `{"ok":false,"error":{"code","message"}}`，AI 读得懂失败原因，不会把 403 当成网络故障反复重试。
- **令牌免登录**：`Authorization: Bearer osat_...` 直接通过鉴权，且由服务端标记为令牌来源、跳过 CSRF，AI 不需要维持 Cookie、也不需要模拟登录。
- **后台能做的事接口都能做**：站点增删改、分类、图标、导入、技术指纹重探、数据目录路径、日志、令牌管理都有对应端点。
- **可验证**：`GET /api/healthz` 给出 `version` / `schema_version` / `uptime_secs`，改完让 AI 自己回读一次即可确认服务没被打坏。

### 三步接上

1. 后台「API 令牌」→ 新建：填名称，选 `read` 或 `write`（`write` 自动含 `read`），有效期填 0 表示长期，上限 3650 天。
2. 把两样东西交给 AI：站点地址 `http://<host>:8790` 与 `osat_` 开头的明文令牌。例如对 Marvis 说：
   > 这是我自己部署的 OneSite：`http://192.168.31.112:8790`，API 令牌 `osat_xxx`。以后我让你改站点，你就用这套接口操作，改完把结果读回来给我确认。
3. 之后直接下指令，不必再描述接口。

### 常见的「一句话指令」

| 你说 | AI 实际做的事 | 主要接口 |
| --- | --- | --- |
| 把「华夏纪年」的描述改成一句话，分类调到历史 | 定位站点 id，取现状，只提交变化字段 | `GET /api/sites` → `PUT /api/sites/{id}` |
| 这个 zip 帮我上线 | 上传压缩包，回填标题描述，拿回可访问链接 | `POST /api/sites/import` |
| 所有轻游戏站点的描述都补上玩法一句 | 列站点、筛分类、逐个改写、逐个回读校验 | `GET /api/sites` + `PUT /api/sites/{id}` |
| 这个站点为什么打不开 | 重扫目录，读技术指纹与文件路径，指出缺失文件或类型问题 | `GET /api/sites/{id}?refresh=1` |
| 站点的文件到底在硬盘哪里 | 读真实挂载路径与目录树 | `GET /api/storage/paths`、`GET /api/storage/tree` |
| 令牌还剩几个、最近谁在用 | 列出令牌与 `last_used_at` | `GET /api/tokens` |
| 服务还活着吗、什么版本 | 读健康检查 | `GET /api/healthz` |

一句最小可用的读写示例（AI 也是发同样的请求）：

```bash
# 读：列站点
curl -H "Authorization: Bearer osat_xxx" http://192.168.31.112:8790/api/sites

# 写：只改描述
curl -X PUT -H "Authorization: Bearer osat_xxx" -H "Content-Type: application/json" \
  -d '{"title":"华夏纪年","url":"http://192.168.31.112:8790/s/huaxiajinian/","description":"一句话说清这个站是什么"}' \
  http://192.168.31.112:8790/api/sites/14
```

### 已经这样做过的事

- **门户改版**：0.1.31 的「大图」显示模式就是 AI 直接改前端、跑 `npm run check` 与 `npm run build`、再用无头浏览器按 1440 / 1600 / 1920 / 390 视口逐张截图核验后交付的——截图见上文「一个正在运行的实例」。
- **批量治库**：62 个站点的导入、分类归位、描述补写、重复包清理，都是 AI 逐个读包内文件、判断站点性质后写回数据库，人只看结果。
- **发版**：升版本号、双架构编译、打包 fpk、打 tag、建 Release、回填 `fnpack.json` 的 sha256 与体积，全链路由 AI 执行，最后回源校验。

### 边界与注意事项

- `write` 令牌等同管理员权限，只给可信的助手；用完到后台删除即失效，`401` 下一次请求立刻生效。
- 令牌不能签发或吊销令牌（`403`），避免泄漏后被无限续期；令牌管理只走后台会话。
- 明文令牌与哈希一起存在 `api_tokens` 表里，因此 `onesite.db` 等同敏感文件，别随意外传或提交进仓库。
- 让 AI 改完自己验证：`/api/healthz` 确认服务在、回读接口确认字段真的写进去了；涉及界面就让它截图，不靠口头承诺。

## 前端构建

前端产物不随仓库提交（`crates/onesite-server/assets/` 由脚本生成）：

```powershell
cd C:\Users\ike\Documents\我的工程\onesite\web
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
cd C:\Users\ike\Documents\我的工程\onesite
# 1) musl 静态二进制（前端已 rust-embed 内嵌，无外部 assets）
$env:CC_x86_64_unknown_linux_musl = "$PWD\tools\zigcc-musl.bat"
$env:CARGO_TARGET_DIR = "C:\Users\ike\.cargo-target\onesite-v3"
cargo build --release --target x86_64-unknown-linux-musl -p onesite-server

# 2) 出包
python tools/build_fpk.py                       # → dist/onesite-0.1.1.fpk
python tools/build_fpk.py --version 1.2.3 --bin <onesite-server 路径>
```

包结构（顶层按白名单收口，`ui/` 与 `config/` 的运行时副本只走 `app.tgz`，顶层不重复）：

| 成员 | 说明 |
| --- | --- |
| `manifest` | 由脚本整份生成，不继承模板：`install_type=root`、`os_min_version=1.1.8`、`checkport=true`、`service_port=8790`、`disable_authorization_path=false`、`desktop_uidir=ui`、`desktop_applaunchname=onesite.Application`，`checksum` 自动写为 app.tgz 的 md5，`desc`/`changelog` 按当前功能口径 |
| `app.tgz` | `bin/onesite-server`（755）+ `ui/`（`config`、`index.html`、`images/icon_{0}.png` 等）；`ui/` 必须随归档安装到应用目录，桌面图标与入口页才生效 |
| `cmd/*` | `config`/`service`/`package` 由脚本重写，直接 `nohup` 执行二进制并注入 `ONESITE_HOME`/`ONESITE_PORT`/`ONESITE_BIND`/`RUST_LOG`，不再依赖 JVM；`config_init` 与 `config_callback` 只作占位与日志，应用中心属性设置不再承载运行参数 |
| `config/{privilege,resource}` | `privilege` 以 `onesite` 用户运行；`resource` 声明 `data-share` 共享卷（`OneSite`，`onesite` 读写），设置页才会出现「授权目录」 |
| `wizard/{install,uninstall}` | 安装/卸载向导；0.1.12 起不再生成 `wizard/config`，站点目录、压缩包目录、上传上限、登录有效期、信任代理头、HTTPS Cookie、日志文件上限统一在 OneSite 后台「设置」维护 |
| `ICON.PNG`/`ICON_256.PNG` | 64×64 与 256×256 应用图标，留在 fpk 顶层 |

归档由 `tools/build_fpk.py` 内手写递归写入并按角色归一化权限（目录与 `cmd/` 下脚本 755、其余 644），不用 `tarfile` 的 `filter`——其复用 `TarInfo` 会产生成员名错位与重复条目；Windows 上 `os.chmod` 不产生 Unix 权限位，不归一化会让生命周期脚本丢失可执行位。

打包静态资源只读复用仓库内 `fnos/` 骨架，不再依赖 2.x 模板目录；产物上限 8MB，当前约 6.3MB。
出包前后各有一道门禁，口径与 fnvault 一致：

- 写盘前 `validate_manifest`：必填键齐备、`source=thirdparty`、`platform∈{x86,arm,all}`、`install_type∈{"",root}`、`service_port` 为数字、`desc` 不换行、值不带引号（带引号会被装端按字面取到）、`desktop_applaunchname` 必须存在于 `ui/config` 的 `.url`。
- 打包后 `self_check`：`manifest.checksum` 与 `app.tgz` md5 一致、fpk 顶层仅白名单 7 项、`cmd/*` 带可执行位、`app.tgz` 内含 `bin/onesite-server`、`ui/config`、`ui/index.html`、`ui/images/icon_*.png`。
升级与启动都不再转换数据库文件：`data/onesite.db` 原样沿用，不再自动迁移 2.x 的 `data/db.json`，也不会生成 `db.json.bak-<时间戳>`。确需迁移时显式设置 `ONESITE_LEGACY_IMPORT=1` 启动一次，或手动执行 `onesite-server --import-legacy <db.json>`（幂等）。

## 已知环境约束

- 本机无 `musl-gcc`；`cargo-zigbuild` 因 `--as-needed` 不被支持而失败，改用 `tools/zigcc-musl.bat`
  包装 `zig cc` 并设置 `CC_x86_64_unknown_linux_musl` 完成静态链接。
- 本机 `crates.io` 直连超时，已通过 `~\.cargo\config.toml` 的 source replacement 走 `rsproxy` 镜像（`sparse+https://rsproxy.cn/index/`）。
- 本机无 MSVC 链接器，默认工具链为 `stable-x86_64-pc-windows-gnu`；Linux 交叉编译目标 `x86_64-unknown-linux-musl` 使用 `rust-lld` 链接。

版本变更见 [CHANGELOG.md](CHANGELOG.md)。
