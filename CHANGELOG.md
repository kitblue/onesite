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

## [0.1.35] - 2026-12-07
0.1.35: 接入飞牛统一网关，访问地址改为 /app/onesite，不再额外占用端口；源索引与安装包直链回到 GitHub。① 入口配置改为 gatewayPrefix /app/onesite 与 gatewaySocket onesite.sock，manifest 去掉 service_port、checkport 置 false，安装要求 os_min_version 1.1.3100；② 服务端新增 base_path 模块，从 FNNAS_GATEWAY_PREFIX 派生部署前缀，路由按前缀 nest，入口 HTML 的 base href 与运行时脚本、站点托管地址、图标地址均随前缀改写；③ 服务端支持 unix socket 直服，网关模式下默认不再 bind TCP 端口，本机调试需显式设置 ONESITE_ALLOW_TCP=1；④ 前端按 document.baseURI 派生 appBase，路由、API、站点链接与后台跳转全部走前缀，Vite 构建改相对基址；⑤ fnpack.json 的 homepage、图标、维护者与分发地址改为 GitHub 仓库，下载直链指向 GitHub Release，README 应用源与访问说明同步更新。

## [0.1.34] - 2026-12-07
0.1.34: 大图模式补齐焦点与按下反馈、手机端列表与大图更紧凑、README 截图与游戏小节更新。① 门户大图模式的图标格子新增键盘焦点描边与柔和光环，按下时整格轻微收缩并带强调色底纹，图标随手势放大或回弹，格子本身不位移避免整片网格抖动，遵循 prefers-reduced-motion 时只保留颜色变化；② 手机端压缩每项上下间隔：列表行高由 46px 收至 36px，首屏可见条目由 6 条增至 9 条，图标 48→30、标题与地址降一号字并收一行；大图模式卡片高度由 119px 收至 102px，首屏可见卡片由 6 个增至 10 个，站点名收成单行省略；桌面大图间距同步收紧，卡片 151→147、间距 6→4；③ 安装与升级界面依旧不展示「更新详情」，manifest 不写 changelog 行，保持 0.1.33 起的干净安装向导；④ README 全部界面截图换成 2 倍像素密度版本，并新增 H5 小游戏画面小节。

## [0.1.33] - 2026-12-07
0.1.33: 前后台页面宽度统一、列表滚动浮现动画、打赏说明句行序修正、安装界面不再展示更新详情。① 后台限宽方式由「容器宽度 + 侧栏 + 两侧留白」改为与门户同宽，整框限宽到 --container-max，切换前台与后台时页面左右留白一致，内容列因侧栏存在比门户窄一个侧栏宽度，主区与页眉水平内边距 space-7→space-6；② 门户列表视图逐条进入视口时浮现，0.42s 淡入上移、40ms 阶梯延迟，遵循 prefers-reduced-motion 直接关闭，网格与大图模式不受影响；③ 打赏弹层与独立页的说明句回到标题下方，弹层只保留一句「如果这个项目帮到了你，欢迎扫码请我喝杯咖啡。」，不再重复；④ 安装与升级界面不再展示「更新详情」，manifest 不再写 changelog 行，应用中心不再按版本列出更新说明，历史记录只保留在本文件。

## [0.1.32] - 2026-12-07
0.1.32: 门户与后台页眉入口统一为纯图标按钮。① 门户页眉「管理后台」由强调色文字按钮改为纯图标按钮，只留滑块图形，桌面 36×36、移动端 30×30，与主题切换按钮同规格，文案改由 aria-label 与 title 承载；② 后台页眉右侧新增「查看门户」房子图标按钮（34×34），与页眉其他图标按钮同源样式，一键回到前台门户；③ 移除后台侧栏左下角的「查看门户」按钮及其 .ad-side__foot 样式，侧栏收起时也不再留出底部空位。

## [0.1.31] - 2026-12-06
0.1.31: 门户新增「大图」显示模式。① 门户视图切换在网格、列表之外新增第三种「大图」，只显示站点图标与名称，地址、描述、分类、点击量、置顶角标与跳转箭头全部隐藏；② 图标盒宽度跟随卡片内容区、按 1:1 保持正方形，图片占盒 88%、contain 不裁切，PC 端卡宽 112px、行列间距 6px、内边距 6px 4px，移动端卡宽 88px、间距 2px，图标随卡片自然放大；③ 网格按固定卡宽自动排布并左对齐，不再等分拉伸，超宽屏内容区放不下时自动收敛列数，各断点均无横向溢出；④ 视图偏好写入 localStorage（键 onesite.portal.view-mode），刷新后沿用，非法值回落网格模式。

## [0.1.30] - 2026-12-06
0.1.30: 门户首页去装饰标签、打赏放大层更大更稳。① 门户首页 hero 区域删除「OneSite · 站点导航」胶囊小标签及其圆点、两处样式与窄屏覆盖，标题上间距同步归零，首屏不再有多余留白；② 打赏放大层接近满屏：宽度上限 1680px→1920px、高度按 92dvh→94dvh 折算，手机端 82dvh→88dvh，点开即实打实的大图；③ 放大层新增 0.18s 缩放淡入，并遵循 prefers-reduced-motion 直接关闭；④ 屏内滚动代码与咖啡热气改用全局动画时间原点，卡片与放大层两份实例共用同一时间轴，放大瞬间不再从头重播、两层特效始终同帧。

## [0.1.29] - 2026-12-06
- **打赏页整体缩小**：`web/src/routes/Donate.svelte` 卡片宽度上限由 1200px 收到 1040px，桌面宽屏下卡片不再横向撑满，右侧留白回归。
- **放大层同步缩小**：`web/src/lib/components/DonationDialog.svelte` 放大层宽度上限由 1400px 收到 1200px，与卡片比例一致。
- **放大层特效跟随**：放大层新增定位框 `.pt-donate-zoom__frame`，位图 `canvas` 与叠加层 `DonateSceneFx` 都铺满该框，`overflow: hidden` 加 `border-radius: inherit` 让圆角裁剪与卡片一致；屏内滚动代码与咖啡热气在放大态继续按自己的动画运行，不再只剩一张静态位图。窄屏断点的等比规则同步改到 `.pt-donate-zoom__frame` 上，避免替换元素与叠加层尺寸打架。
- **验证**：`npm run check` 0 错误 0 告警，`npm run build` 与 `npm run build:donate` 均通过；桌面 1440×900 与手机 390×844 视口截图确认卡片与放大层尺寸收窄后二维码仍可直接扫出收款链接。

## [0.1.28] - 2026-12-06
- **打赏页收款码不再被遮挡**：绿底与白卡改为 SVG `mask` 挖空，删掉原来的 `fill-rule="evenodd"` 自交路径。该自交路径在真实渲染中把绿底画成两块斜向三角，压住二维码右上与左下两角；现在挖空区与白板几何同源（`mask id={uid}-plate-cut` 白底矩形减 `PLATE_PATH`），任意尺寸下二维码都完整可见。
- **收款码放大并统一微信配色**：码面由 343px 提到 441px、静区由 7 个模块提到 9 个（实测 4.67 模块），白板 `PLATE_BOX` 同步扩到 525.50×566，占用更大绿色区域且码更醒目；配色统一为微信标准绿 `#07c160`、码点纯黑、标题与白卡纯白、品牌文字 `#191919`，重绘自检 `qr_size=441` / `code_pixel_equal=true` / `full_decode_ok=true` / `scaled_decode_ok=true`。
- **运行期静区自检与两级自愈**：`web/src/lib/qrPixels.ts` 新增 `quietZoneDirty()` 与 `repairQuietZone()`，合成前只扫码面外扩一圈的局部像素，非白比例超过 0.4% 时先用 `PLATE_BOX` 圆角白板重铺再贴回码层，仍脏则用码面加静区的纯白硬保护兜底；把阈值强制改为 `-1` 做故障注入，两级路径均修复并扫码成功，恢复 `0.004` 后构建无告警。
- **显示器内滚动文字缩小**：`DonateSceneFx.svelte` 行高 27→19、字号 24→17，代码落在屏幕可见区内，不再压到显示器边框。
- **咖啡热气更明显**：热气改为双层——模糊雾层 `#uid-steam` 与不模糊亮芯 `#uid-steam-core`（宽度 4.5/5/4.5），峰值不透明度 0.92、位移由 `translateY(10px)` 到 `-24px`，`prefers-reduced-motion` 下保持 0.62 可见；放大裁剪确认三缕热气清晰。
- **删除打赏页多余文字**：移除顶部「打赏支持」标题、下方「点击图片可放大 · 微信扫一扫，感谢你的支持」提示与页脚「OneSite · 路由导航核心」，页面只保留「如果这个项目帮到了你，欢迎扫码请我喝杯咖啡。」一句说明。
- **验证**：`npm run check` 0 errors 0 warnings；`npm run build` 169 modules、`npm run build:donate` 生成单文件 `donate.html`（257.1 KB / 263,546 B）；Edge 无头 1440×900 与 390×844 截图控制台无错误，桌面与手机码图均直接解出 `wxp://f2f0OL3NvdgCK0tWFLqmOETStOCaYqqo99...`，白板绿色占比桌面 0.0204、手机 0.0260。

## [0.1.27] - 2026-12-05
- **后台移动端右侧空白修复**：960px 以下的列模板改到真正的网格容器上。原来 `@media (max-width: 960px)` 把 `grid-template-columns: minmax(0,1fr)` 写在 `.ad-shell` 上，但 `.ad-shell` 不是 grid 容器，真正承载「左列 + 内容」网格的是 `.ad-frame`；而 960px 以下 `.ad-side` 已改为 `position: fixed` 的抽屉，却仍占着一列车位，`.ad-frame` 计算出的列模板为 `244px 116px`，`.ad-main`、`.ad-top`、`.ad-content` 右边界只到 244px，360px 屏幕右侧空出约 116px。现在列模板落到 `.ad-frame`，窄屏 `--ad-frame-gutter` 保持 0，正文铺满整宽。
- **概览页快捷按钮不再被裁切**：560px 以下的 `.ad-chips` 由横向滚动改为 `flex-wrap: wrap`（`overflow-x: visible`、`padding-bottom: 0`），「查看日志」「修改设置」等按钮完整显示，不再被横向滚动区推出可视范围。
- **实测验证**：9 个后台视图（概览 / 站点 / 分类 / 用户 / 令牌 / 存储 / 日志 / 备份 / 设置）× 6 个宽度（360 / 390 / 414 / 600 / 768 / 960）共 54 组真实浏览器实测，`document.documentElement.scrollWidth` 与视口宽度全部相等，横向溢出 0 组、越界元素 0 个；概览、站点、用户三页在 360px 下 `.ad-main` 与 `.ad-content` 左右边界均为 0 与 360；桌面端 1024 / 1280 / 1440 / 1920 仍为 244px 侧栏 + 内容两列，1920 外壳宽 1916px（1632 内容 + 244 侧栏 + 两侧各 20px 留白），布局无回归。

## [0.1.26] - 2026-12-05
- **收款码改双层载荷**：打赏收款码从「整幅 RGBA 像素逐点还原」改为「背景层 + 二维码层」两层载荷。背景层把二维码所在区域（原框四周各外扩 60px 的纯白留白）抹平后按 WebP q90 压缩，127,950 B；二维码层用同一收款链接以 H 级纠错重绘 49×49 模块码面、保留原中心圆形 logo，按 WebP 无损保存，13,484 B。载荷总量由 1,874,192 B 降到 141,434 B（-92.4%），构建 chunk 由 1,873,299 B 降到 190,377 B（gzip 143.52 kB），前端产物中依然不含任何图片文件。
- **扫码纠错从 Q 提升到 H**：重绘码面纠错等级 H（约 30% 冗余，足以覆盖约 26% 的中心 logo 遮挡），模块内容与源图完全一致；整页渲染截图直接解码成功并报告 EC=H，码面单独缩到 80px 仍可直接解出，原 Q 级码在同样 80px 直解失败。
- **码面画质提升**：码点由整数模块直接生成、叠加时同尺寸贴合，全程无重采样插值，中心 logo 周围不再有缩放产生的杂色噪点；除被重建的图案区外，画面与原图 PSNR 45.93 dB，浏览器真实画布像素与构建期合成结果逐像素一致（最大通道差 0）。
- **运行时改造**：`web/src/lib/qrPixels.ts` 改为 `createImageBitmap(Blob)`（旧浏览器回退 `<img>` + blob URL）解码两层载荷、离屏 canvas 按原位合成、`putImageData` 写回位图，保留四周 0.25%（5px）alpha 抗锯齿；两层载荷合计 base64 约 189 KB，`web/vite.config.ts` 撤掉 `chunkSizeWarningLimit: 2048` 的放宽。
- **后台移动端紧凑布局**：窄屏断点下把宽表格由横向滚动改为逐行折叠的紧凑卡片行（隐藏表头、行内 flex 换行、按列语义隐藏低优先级列，站点表只留名称 + 关键状态 + 操作，操作按钮整组靠右、放不下时换行而不被挤扁），同时压缩页面标题、工具栏、卡片、分页与统计块的纵向留白；弹窗在 720px 以下限高 `calc(100vh - 32px)`，底部按钮区允许换行并复位为自然排列，不再溢出可视区。
- **新增站点网址自动识别**：后台新增站点时填入 `http(s)` 地址，停顿 700ms 自动请求 `POST /api/sites/probe-url`，服务端只做一次 GET（5 秒超时、最多 5 次跳转、私网地址一律拒绝）抓取页面标题、描述与 favicon 并回填名称 / 描述 / 图标；回填只填空字段，用户已手填的内容与上一次自动填入的值都不会被覆盖，编辑已有站点时不触发识别；结果以「已自动填入名称 / 描述 / 图标」或「没有从该网址读到新的信息，请手动填写。」提示。
- **移除站点管理页头部刷新按钮**：站点列表随进入页面、增删改与分页自动刷新，页面头部只保留「导入站点」与「新增站点」，窄屏下按钮不再挤压标题。

## [0.1.25] - 2026-12-05
- **打赏收款码边缘过渡**：重建像素时按边缘衰减做 alpha 融合，四角完全透明，外沿 alpha 由 0 平滑升到 255，弹层与独立页不再出现硬边框；主体区与原图逐像素比对最大偏差 1，偏差大于 1 的像素占比 0%。
- **弹层与独立页同时显现**：收款码、动态咖啡图标与文案同帧可见，实测可见空白帧 0；弹层首可见帧浅色 133ms、深色 69ms，独立页首帧 97–121ms。
- **动态彩色咖啡图标**：`web/src/lib/components/DonateCoffeeArt.svelte` 改为内联 SVG，杯体、液面与热气分路径动画，不新增任何静态资源；弹层约 117×117，独立页桌面 148×148、移动 116×116。
- **打赏按钮去文字**：`web/src/lib/components/DonateButton.svelte` 只保留 32×32 图标，`aria-label` 与 `title` 保留「打赏支持」，桌面与移动端表现一致。
- **前台 logo 与应用一致**：`web/src/lib/components/BrandMark.svelte` 改为与应用图标同款的内联 SVG，门户 `Portal.svelte`、后台 `Admin.svelte` 与 favicon（`web/index.html`、`web/donate.html`）三处统一。

## [0.1.24] - 2026-12-05
- **打赏收款码渲染方案回退到 canvas 2D**：`web/src/lib/qrPixels.ts` 保持「解压反过滤 → `putImageData`」单一实现，删除 WebGPU 设备探测与 WGSL 全屏着色器、WebGL2 / WebGL1 上下文与着色器编译、`QrBackend` / `QrPaintResult` 类型以及 GPU → WebGL → 2D 的回退链；模块只导出 `loadQrImageData()` 与 `paintQrInto(canvas)`，重复绘制复用同一份缓存的 `ImageData`。全程不使用 `<img>`、`Image`、`createImageBitmap` 或任何图片文件，也不请求任何图片资源。
- **打赏页独立发布**：新增独立入口 `web/donate.html`、独立入口脚本 `web/src/donate-main.ts`（只挂载 `Donate.svelte` 与主题样式，不加载门户/后台）、独立构建配置 `web/vite.donate.config.ts`（`inlineDynamicImports` + 单文件内联插件把 JS/CSS 塞回 HTML、去掉外链 script/stylesheet/modulepreload，只保留 `dist-donate/donate.html` 一个产物），新增脚本 `npm run build:donate`；站内 `/donate` 继续由 SPA 路由渲染同一份视图，后端 `/donate` 与旧 `/donation/qr` 出口兼容保留。
- **后台新建/编辑站点弹窗可关闭**：弹窗右上角新增关闭按钮（`aria-label` 随新增/编辑切换「关闭新增站点窗口」/「关闭编辑站点窗口」，`title` 为「关闭（Esc）」，保存中禁用），点遮罩空白处关闭，按 Esc 关闭（保存中忽略 Esc 并阻止默认行为），底部「取消」同样走同一个 `closeForm()`。
- **弹窗配色随主题适配**：`.ad-dialog` 的背景、边框、阴影、标题与副标题全部改用设计令牌（`--bg-elevated`、`--border`、`--shadow-xl`、`--text`、`--text-muted`），明暗主题各取一套值，弹窗内不保留任何硬编码颜色，深色模式下文字与背景对比正常、不再出现看不清的问题。
- **后台左列与中间内容一起居中**：后台外壳 `.ad-frame` 最大宽度改为 `--container-max + 侧栏宽 + 双侧 gutter`，整体 `margin: 0 auto` 居中，侧栏不再贴屏幕左边缘；中间内容 `.ad-content` 仍以 `--container-max` 为上限居中，随视口收窄自动退化为抽屉布局（`gutter` 归零）。

## [0.1.23] - 2026-12-04
- **清理无调用方的废弃代码（前端）**：删除 3 个零引用导出——`lib/image.ts` 的 `ICON_MAX_EDGE`、`lib/siteLink.ts` 的 `siteAbsoluteUrl()`、`lib/tech.ts` 的 `techSummary()`；`lib/api.ts`、`lib/image.ts`、`lib/tech.ts`、`lib/theme.ts`、`lib/types.ts`、`lib/stores/toast.ts`、`routes/admin/tabs.ts` 共 7 个文件里 13 个仅在文件内使用的符号（`readCsrfToken`、`SiteQuery`、`IconUpload`、`NormalizeIconOptions`、`TECH_GROUPS`、`TechGroupView`、`resolveColor`、`Role`、`PortalSettings`、`ToastKind`、`ToastItem`、`GROUP_ORDER`、`TAB_KEYS`）去掉多余 `export`；删除从未被任何组件或页面引用的 `lib/components/Drawer.svelte`。
- **删除 CSS 死规则与未使用设计令牌**：逐条核对选择器在 Svelte 模板、TS 字符串与后端模板中的实际出现次数（动态拼接的 `ad-badge--err`、`ad-statusbar__dot--*`、`os-toast--*` 等按前缀识别后保留），删除 67 条永不匹配的规则（`components.css` 40 条、`admin-ui.css` 25 条、`base.css` 2 条）；删除 `tokens.css` 中 15 个无人引用的令牌（`--accent-tint`、`--accent-ring`、`--card-hover-border`、`--container-pad`、`--duration-slow`、`--ease-in-out`、`--ease-spring`、`--hairline`、`--space-0`、`--space-12`、`--space-14`、`--space-20`、`--text-4xl`、`--text-inverse`、`--z-base`）及 `lib/theme.ts` 里对应的 `--accent-ring` 写入。
- **清理无调用方的废弃代码（后端）**：删除 `onesite-server/src/paths.rs` 中从不被读取的 6 个环境变量名常量（`VOL_VAR`、`APPSHARE_VAR`、`APPSHARE_ROOT_VAR`、`APPDATA_VAR`、`APPDEST_VAR`、`APPHOME_VAR`）与 `tech.rs` 中无人调用的批量缓存读取函数 `cached_many()`（连同因此失效的 `HashMap` 导入），并把 `store/tokens.rs` 与 `lib.rs` 两处冗余闭包改为直接传函数引用。
- **打赏旧接口封装复核**：前端 `api.ts` 的打赏接口封装、`DonationQr` / `PortalDonation` 类型已无任何引用，确认在 0.1.22 已删除且本轮无残留；后端 `/api/donation`、`/api/donation/qr`、`/donation/qr` 与 `donation.*` 配置键、`donation_qr` 表按兼容承诺保留，未作改动。
- **门户与后台内容宽度统一**：`--container-max` 由 1360px 提到 1632px（约加宽 20%），后台 `.ad-content` 由「不限宽铺满」改为与门户同一个最大宽度居中，宽表仍由 `.ad-table-wrap` 横向滚动兜底；1920×1080 实测前后台内容宽均为 1632px，门户网格列数由 5 列增至 6 列。
- **门户卡片与移动端密度优化**：卡片内边距 16→12px、间距 8→6px、图标 64→52px、封面图 52→42px，页脚 30→20.8px，描述由 2 行增至 3 行（描述区 37.2→54px）；移动端顶栏 60→46px、搜索框 46→38px、分类 chip 32→26px、Hero 内边距 12px→8px。390×844 一屏可见约 10 张卡片，1920×1080 首屏可见卡片由 11 张增至 18 张。
- **打赏弹层随显示器尺寸自适应**：弹层宽度改为三重约束取小（宽屏上限 1400px、左右安全边距、按可用视口高度与收款码 16:9 比例反推），收款码容器锁定 `aspect-ratio:16/9`、图片按比例铺满不裁切；放大层上限提到 1680px / 92dvh，窄屏断点由 480px 调整为 640px。实测 1920×1080 弹层 1400×897、360×640 弹层 344×283，均未越出视口且无内部滚动。
- **校验结果**：`npm run check` 0 errors 0 warnings（含 `--fail-on-warnings`），`npm run build` 成功且零告警，产物 `index` 232.25 kB、`qrPixels` 1.44 kB、像素数据 chunk 1,873.30 kB（gzip 1,414.97 kB，仅打开打赏弹层时动态加载）、CSS 80.13 kB，产物中不再包含任何图片文件；`cargo check --all-targets` 与 `cargo clippy --all-targets` 均 0 警告。
- **打赏收款码改为内嵌像素数据 + canvas 重建（不再打包图片）**：前端移除对 webp 图片的打包依赖，源图移到 `assets-src/donation_qr.webp` 仅作构建期输入；新增 `tools/gen_qr_pixels.py`，把源图编码为「逐行 PNG 风格过滤（filter 0-4）+ zlib deflate + base64」的压缩负载（2048×1152 RGB，7,077,888 字节原始像素压到 1,393,273 字节，base64 1,857,700 字符），生成 `web/src/lib/assets/donationQrPixels.ts`；新增 `web/src/lib/qrPixels.ts`，运行时用 `DecompressionStream('deflate')` 解压、按过滤类型反向还原，组装 RGBA 后用 `putImageData` 画进 canvas，全程不经过任何图片解码器（不用 `Image` / `createImageBitmap` / `<img>`）。`DonationDialog` 的 `<img>` 全部换成 `<canvas>`（卡片图与放大图共用同一份 ImageData，动态 import，只在打开弹层时加载），放大层改用 `aspect-ratio` 维持 16:9，不再依赖 `object-fit`。
- **像素级还原验证**：用 esbuild 把运行时模块打成 IIFE，在 Edge 无头浏览器（CDP）里真实绘制 canvas 后读回 `ImageData`，与浏览器自带 webp 解码器解码的源图逐像素比对——2048×1152 共 2,359,296 像素，差异像素 0、最大通道差 0，两侧 RGBA 的 SHA-256 同为 `61e643ca35aceeb746d6381cb8ac8f329cb6c76a2f1d12e9e481dae3283ceaa9`；Python 侧 `tools/gen_qr_pixels.py --check` 亦为 `pixel_equal: true`、`diff_bytes: 0`。构建配置显式声明 `chunkSizeWarningLimit: 2048`，说明该 1.9MB 像素数据 chunk 是有意为之且不在首屏加载。

## [0.1.22] - 2026-12-04
- **前后台打赏入口统一为同一个按钮组件**：新增 `web/src/lib/components/DonateButton.svelte`，门户顶栏与后台顶栏都渲染它，图标统一为咖啡杯（`Icon name="coffee"`）、文案统一为「打赏」、尺寸（32px 高胶囊）、边框、悬停与聚焦描边一致，移动端（≤480px）统一收起文案只留图标；门户原先自建的打赏入口、弹层、放大层与约 190 行专属样式全部删除，改为复用已有的 `DonationDialog`，两个入口都保留 `data-testid` 便于回归（门户 `donate-btn`、后台 `admin-donate-btn`），收款码仍为内置固定图，不读后台配置。
- **后台设置结构重设计（7 组 → 5 组，按用途归并）**：新分组为「站点信息」（站点名称 / 站点简介 / 备案号 / 页脚文案）、「外观与门户」（主题模式 / 品牌主色 / 站点 Logo / 显示统计数量）、「上传与存储限制」（zip 上传上限 / 解压单文件·总大小·文件数上限 / 图标上传上限 / 保留上传的压缩包）、「访问与安全」（默认首页文件 / 单页应用回退 / 跨域隔离 / 登录有效期 / Cookie Secure / 信任反向代理头）、「日志与运维」（日志文件上限）。归并逻辑：外观与门户同属「对外观感」合并；原「上传与解压」与「站点访问」同属「站点如何上线与被访问」，其中所有体积/条目类上限整体收进「上传与存储限制」，「图标上传上限」从外观组移入同组以便统一调整；访问策略与登录会话/反代配置同属「能否访问」，合并为「访问与安全」。删减项：移除「门户展示」中的「默认视图」（`portal.default_view`）——门户自身提供网格/列表切换，后台再设默认值属重复配置且门户代码并未读取该键；同时删除前端已失效的打赏配置封装 `api.ts` 的 `getDonationQr` / `uploadDonationQr` / `clearDonationQr`、`DonationQr` 类型与 `types.ts` 的 `PortalDonation`，因门户已固定使用内置收款码，这些字段恒不生效。保留项与理由：`general.icp`（境内访问合规展示）、`hosting.unzip_max_entries`（防 zip 炸弹）、`hosting.cross_origin_isolation`（WASM 多线程需要）、`security.*` 三键（可在不改启动配置文件的前提下做覆盖，下拉「跟随启动配置」保留配置文件为最终真值）、`appearance.icon_max_kb`（大 Logo 站点需要，故归并而非删除）。全部后端配置键、已保存的值、`/api/settings` 读写契约与 `/api/donation*` 接口均保持不变，仅调整前端展示归属与名称。
- **备份与恢复设置并入「数据目录」页**：后台「数据目录」页新增「备份与恢复」卡片，统一管理备份目录（点「浏览」在服务器上选目录、界面显示解析后的真实路径、支持一键恢复默认跟随默认表达式）与备份导入上限（MB，填 0 不限制），保存后即时生效；设置页删除与之重复的「备份与恢复」分组、`dir` 字段类型与目录选择弹窗，配置键 `backup.dir` / `backup.max_import_mb` 及已保存的值保持不变。备份页「超出导入上限」的提示改为指向「数据目录 → 备份与恢复 → 备份导入上限（MB）」，「数据目录」标签页的检索关键词补上「备份 / 备份目录 / 导入上限」。
- **后台登录页说明精简为一句**：表单下方不再展开账号固定规则、`ONESITE_INITIAL_PASSWORD` 取值口径与 `onesite-server --reset-password` 用法，只保留「默认密码为 onesite666。忘记密码：在飞牛应用中心对该应用执行升级（勾选「恢复默认密码」）即可。」，README 相关描述同步。

## [0.1.21] - 2026-12-04
- **设置页移除打赏分组**：后台设置页删除「打赏」分组及其标题、说明、收款码上传/更换/清除界面与相关字段类型；后端 `/api/donation*` 接口与 `donation_qr` 表保留兼容，但前台不再读取。
- **打赏弹层改为固定内置收款码**：门户与后台的打赏弹层不再读取后台任何配置，直接显示随前端一起打包的内置收款码 `web/src/lib/assets/donation_qr.webp`（构建后为 `assets/donation_qr-<hash>.webp`，随 `rust-embed` 编进二进制），标题固定「打赏支持」、说明固定为「如果这个项目帮到了你，欢迎扫码请我喝杯咖啡。」；门户与后台顶栏的打赏入口始终显示，点击即弹出该图，原图整幅不裁切不缩放，点图可全屏放大。换图只需替换这张源图后重新构建。
- **后台设置项重组**：设置页由 7 组重排为 8 组——「站点信息」（站点名称 / 站点简介 / 备案号 / 页脚文案）、「外观与品牌」（主题模式 / 品牌主色 / 站点 Logo / 图标上传上限）、「门户展示」（显示统计数量 / 默认视图）、「上传与解压」（zip 上传上限 / 解压单文件·总大小·文件数上限 / 保留上传的压缩包）、「站点访问」（默认首页文件 / 单页应用回退 / 跨域隔离）、「安全与访问控制」（登录有效期 / Cookie Secure / 信任反向代理头）、「备份与恢复」（备份目录 / 备份导入上限）、「日志与运维」（日志文件上限）。原「基础信息」更名为「站点信息」，解压类上限从「站点托管」拆到「上传与解压」，站点访问策略独立成组，字段名改为面向用户的表述（如「站点描述」→「站点简介」、「主题主色」→「品牌主色」），配置键不变、已保存的值不受影响。
- **默认密码改为 `onesite666`**：首启默认口令与 `DEFAULT_ADMIN_PASSWORD` 由 `123456` 改为 `onesite666`，`--reset-password` 重置后的目标口令同步；后端注释、启动日志、CLI 帮助、README、`fnpack.json` 应用描述、`fnos/manifest` 与打包脚本的安装/升级向导文案一并更新为「账号固定 admin / 口令回到 `onesite666`」。
- **后台登录页只保留密码输入框**：删除账号输入框，固定以内置管理员 `admin` 提交；表单下方说明写清「账号固定 `admin` 无需填写 / 默认密码 `onesite666` / 用 `ONESITE_INITIAL_PASSWORD` 指定过初始密码则以启动日志为准 / 登录后必须先改密」，忘记密码说明同步为恢复后的默认密码。
- **「恢复默认密码」口径统一**：安装与升级向导、CLI 帮助与后台「管理员」页统一为「恢复默认密码」（账号固定 `admin`，不再出现「恢复默认账户和密码」或自定义用户名），恢复后默认密码为 `onesite666`、旧会话全部失效、登录后强制改密。

## [0.1.20] - 2026-12-04
- **后台用户管理收敛为唯一管理员**：`POST /api/users`（创建用户）接口与前端「创建用户」入口、角色选择、多账号列表全部移除；`GET /api/users` 只返回内置 `admin`，`POST /api/users/{id}/reset-password` 只允许改 `admin` 的密码（其它账号返回 `403 admin_only`）。后台导航改名为「管理员」，概览页快捷入口改为「修改管理员密码」，全站不再出现「创建用户」。
- **站点重识别改为逐项触发**：移除站点列表页头的「重识别当前页」批量入口与 `recognizePage()` 循环请求，保留每行「重新识别」，同一时间只识别一行，不重复请求。
- **「恢复默认管理员」改为「恢复默认密码」**：CLI 参数 `--reset-admin` 改为 `--reset-password`，安装/升级向导字段 `wizard_reset_admin` 改为 `wizard_reset_password`、向导步骤改称「管理员密码」；管理员用户名固定为 `admin`，不再允许通过 `ONESITE_ADMIN_USERNAME` 或 `config.toml` 自定义（填其它值启动校验直接报错），`store::admin::reset_admin` 改为 `reset_password` 且只处理 `admin`。
- **打赏支持**：后台设置新增最后一组「打赏」，含启用开关、标题（≤40 字）、说明文字（≤300 字）与微信收款码图片的上传 / 更换 / 清除 / 预览，改动即时生效、无需再点保存。收款码以 BLOB 存进 `onesite.db` 新增的 `donation_qr` 表（schema v8，固定单行 `id=1`），数据目录不落任何图片文件；匿名只读出口 `GET /donation/qr` 同时服务后台预览与门户弹层，未上传时回落到编译期内置的默认 webp 图。门户在启用时顶栏出现「打赏」入口，点击弹出收款码，支持点遮罩与 Esc 关闭。
- **打赏弹层改为放大窗口、整幅原图不缩放**：不再裁切或缩放收款码，图片按原始比例 `object-fit: contain` 整幅显示（`width:100%; height:auto`），弹层卡片尺寸由 340px 放大到 `min(720px, 96vw)`、内边距 24px，靠加大窗口容纳完整图片；去掉 `loading="lazy"` 改为 `decoding="async"`，保留加载中与加载失败重试提示；点击图片铺满视口看大图（桌面最长边 1200px、移动端 94vw/80dvh），再点任意处或按 Esc 关闭（Esc 先关大图再关弹层）。
- **分类图标选择窗口可关闭**：新增右上角固定关闭按钮，与遮罩点击、Esc 键、「收起」按钮共用同一条关闭路径，面板打开时才拦截 Esc，不影响页面其它快捷键。
- **用户上传图标自动缩放**：分类图标、站点图标与站点 Logo 入库前统一缩放，长边超 256px 压到 256px、小于 64px 放大到 64px，避免几十 MB 原图撑大数据库，也避免小图在页面上糊成一片。
- **后台顶栏新增打赏入口**：后台顶栏与门户一致显示「打赏」按钮（`donation.enabled` 为 false 时不显示），弹层复用前台同一套收款码与大图查看逻辑。
- **数据目录项下显示数据库类型**：后台「数据目录」设置项下方新增「数据库类型」，展示引擎与 SQLite 版本、schema 版本与库文件大小（如 `SQLite 3.53.2 · schema v8 · 4.0 KiB`），后端 `storage` 接口补 `engine` / `sqlite_version` / `schema_version` / `size_bytes` 字段。
- **门户列表模式新增描述列**：列表模式列结构改为 图标 / 名称地址 / 描述 / 置顶 / 分类 / 访问次数 / 箭头，描述列单行省略、悬停看全文。
- **移动版一屏显示更多站点**：640px 以下门户由单列改为双列紧凑卡片，图标 36px、内边距 10px、间距收窄，390×844 视口一屏可见 6 张站点卡（原为 1 张）。

### 变更
- **仓库目录提升为正式版**：`v3/` 目录整体上移到 `onesite/` 根，仓库根即正式源码目录，不再保留版本目录层级；README 中的运行、前端与打包路径同步更新，目录结构图补入 `fnos/`。
- **打包链路自包含**：`tools/build_fpk.py` 的模板来源由外部 2.x 目录 `../fpk/onesite` 改为仓库内 `fnos/`（manifest / ICON / ui / config / wizard / cmd），打包不再依赖历史版本目录，模板仍只读不改。

### 移除
- 删除 1.x / 2.x 遗留内容：旧 Java 源码 `src/`、旧构建脚本 `tools/`、旧模板与历史安装包 `fpk/`、编译产物 `build_check/`、空的 `dist/`，以及根目录旧 `README.md` 与 `temp_build205.txt`。

## [0.1.19] - 2026-12-03
### 新增
- **忘记管理员口令可恢复**：新增 `onesite-server --reset-password`。有既有管理员时把口令恢复为默认值并置回 `admin`、强制下次登录改密、清空其登录会话；没有则按固定账号 `admin` 新建。口令来源优先级为显式参数 > `ONESITE_INITIAL_PASSWORD` > 当时默认口令，注入口令必须通过强度校验，默认口令与首次安装口径一致。只处理内置账号 `admin`，不允许新建或改动其它账号。
- **应用中心安装/升级向导可直接恢复**：打包脚本新增 `wizard_reset_password` 选项，安装向导「管理员密码」步骤与新增的升级向导均可勾选「恢复默认密码」；`cmd/package` 在 `install_callback`、`upgrade_callback` 里先停服务再调用 `--reset-password`，逐行写日志，失败不阻断安装或升级。
- **后台主题色预置**：`web/src/lib/theme.ts` 新增 `ACCENT_PRESETS` 与 `applyAccent`，设置页预置色板点击即保存并实时生效，后台刷新时按已保存值应用。

### 变更
- **后台版本号只留一处**：移除登录页与侧栏底部的版本显示及对应样式，仅保留顶栏 `v{appVersion}`，避免多份版本号不同步。
- **数据目录页精简**：移除「根目录」与目录浏览区域，只保留统计卡、目录设置、真实位置与授权目录。
- **导入站点选包交互统一**：本地 zip 选择改为服务器目录选择风格（隐藏 file input + 「选择本地 zip」按钮 + 只读路径框），与服务器目录导入体验一致。
- **门户卡片区独立滚动**：`web/src/routes/Portal.svelte` 增加 `.pt-scroll` 滚动容器，滚轮在卡片区滚动时不再带动整页，无需先选中卡片。

### 修复
- 清理发版产物：删除废弃视图副本、构建日志、调试脚本与 `.bak` 备份文件，源码树不带临时文件。

## [0.1.18] - 2026-12-03
### 新增
- **后台显示运行版本**：顶栏、侧栏底部与登录页现在直接显示当前运行版本号，数据取自 `GET /api/healthz`（后端 `CARGO_PKG_VERSION`，与安装包同源）。接口取不到时留空不显示，不给假版本。
- **前端 API 层补充健康检查**：`web/src/lib/api.ts` 新增 `HealthPayload` 类型与 `api.healthz()`。

### 变更
- **后台内容区不再限宽**：`.ad-content` 由 `max-width: var(--container-max)` 改为 `max-width: none`，宽屏下表格与表单用满可用宽度；门户仍保留 `--container-max` 不受影响。
- **后台表格不换行**：`.ad-table td` 增加 `white-space: nowrap`，列宽不足由 `.ad-table-wrap` 横向滚动承担；`.ad-cell-sub` 改为单行省略并以 `title` 悬浮显示全文（移除 `.ad-cell-sub--clamp`），站点列表的路径、性质、支持详情与审计表对象、详情列同步补充 `title`。
- **门户首屏压缩**：`.pt-hero__inner` 上下内边距由 `clamp(36px,5vw,56px) / clamp(28px,3.5vw,40px)` 收紧为 `clamp(16px,2.2vw,24px) / clamp(12px,1.6vw,18px)`；标题、简介、统计条上间距下调；搜索框高度 54px → 48px；工具栏外边距与统计卡内边距同步压缩，`≤960px`、`≤640px` 断点保持一致。

## [0.1.17] - 2026-12-03
### 新增
- **站点分类自动识别**：新建与导入站点时按标题、描述、访问路径打分推断分类，新增 `crates/onesite-server/src/categorize.rs`，描述命中权重高于名称权重，低于阈值不强行归类；覆盖导入保留原有分类。
- **站点信息识别加强**：技术指纹新增 ECharts、Leaflet、MapLibre / Mapbox GL、D3、Chart.js、Alpine.js、htmx（`RULES_VERSION` 升到 3）；标题清洗新增去括号噪声与去描述性尾巴；缺简介时回退 README 摘要，缺图标时回退页面 logo 链接。
- **后台一键重识别**：站点列表新增单站「重新识别」，调用 `POST /api/sites/{id}/recognize` 按新规则刷新名称、简介、分类与技术信息，避免老站点停留在旧规则结果。

### 变更
- **门户适配站点较多的场景**：门户不再下发没有可见站点的空分类；站点达到 18 个以上时按分类自动分组；新增排序「默认顺序 / 最常访问 / 最近入库 / 按名称」；卡片摘要与网格渲染复用同一套逻辑。

## [0.1.16] - 2026-12-03
### 变更
- **复制按钮补齐兜底**：后台常用局域网 http 地址访问（如 `http://192.168.31.112:8790`），这类非安全上下文里浏览器不提供 `navigator.clipboard`，复制按钮原来点了没有任何反应。现在统一走 `web/src/lib/clipboard.ts`：优先 Clipboard API，不可用时退回隐藏 textarea + `execCommand('copy')`，失败明确提示手动选中。
- **API 令牌列表可直接复制**：列表每行新增「复制」，不用先点「查看」；复制成功按钮短暂显示「已复制」，签发卡与详情弹窗的复制结果同样有反馈。
- **数据目录页路径复制有反馈**：「真实存放位置」表格里的复制按钮复用同一套兜底，成功后提示「路径已复制」。
- **数据库固定放在共享目录**：SQLite 文件固定落在 `@appshare/OneSite/db/onesite.db`，不再随应用安装目录（升级可能被替换）或数据根目录变化，升级不会丢站点与后台设置。首次启动新版本时自动把旧库搬过去：先复制、校验字节数、`-wal`/`-shm` 一并处理，再把旧文件改名为 `onesite.db.migrated-<时间戳>` 留在原处，出问题可直接回滚。`ONESITE_DB_PATH` 环境变量仍可强制指定其他位置。
- **数据目录页补充说明**：「真实存放位置」注明数据库固定在共享目录 `db/` 下、不随数据根目录变化。

## [0.1.15] - 2026-12-03
### 变更
- **API 令牌可随时查看**：令牌明文与 SHA-256 哈希一起落库（新增 `token_value` 列，迁移 `user_version=6`）。后台「身份与权限 → API 令牌」列表新增「查看」，弹窗直接显示完整 `osat_...`、权限、创建时间、最近使用与有效期，支持一键复制，不用再在签发那一刻抢着保存；0.1.14 及更早签发的令牌只有哈希、查不回明文，需吊销后重新签发。
- **数据目录页显示配置文件位置**：`/api/storage/paths` 新增 `db_file`，「数据目录 → 真实存放位置」增加「配置文件（数据库）」一行。站点元信息、后台设置、令牌、统计都存在这个 SQLite 文件里，备份或迁移直接取它即可。
- **后台设置去掉重复的数据目录字段**：「站点托管」分组不再显示数据目录根路径，「数据目录」页保持唯一入口。

### 修复
- 「数据目录」等页面里无内边距卡片的标题栏文字贴住卡片边框、被 `overflow:hidden` 裁掉一截，现补上内边距、浅底与分隔线，标题完整显示。

## [0.1.14] - 2026-12-03
### 新增
- **API 令牌（给 AI 助手与脚本用）**：后台「身份与权限 → API 令牌」可签发 `osat_...` 令牌，用 `Authorization: Bearer` 直接调用 `/api/sites` 等接口管理站点，无需模拟登录、无需 CSRF；支持 `read` / `write` 权限、有效期与吊销，只读令牌发写请求返回 `403`，令牌本身不能签发或吊销令牌。配套新增数据表 `api_tokens`（迁移 `user_version=5`）、接口 `GET|POST /api/tokens`、`DELETE /api/tokens/{id}`，明文令牌只在创建响应出现一次，库中仅存 SHA-256 哈希与前缀。
- **飞牛授权目录可浏览**：飞牛「应用设置 → 授权目录」下发的目录（`TRIM_DATA_ACCESSIBLE_PATHS`）现在作为只读根出现在「导入站点 → 服务器目录」的根目录下拉中，可直接从授权目录挑选 zip 或站点目录导入，不再只能看到应用自己的站点托管目录；`/api/storage/paths` 增加 `authorized_dirs` 清单（含是否已挂载），后台「存储」页新增「飞牛授权目录」卡片，未下发时给出重新授权的提示。

### 修复
- 授权目录解析兼容两种分隔符：同时支持 `;` 与 `:`，并识别 Windows 盘符路径（`C:\sites` 不再被按冒号错误拆成两段），本机调试与飞牛 Linux 运行时行为一致。
- 目录浏览接口不再因某个根目录缺失就整体报错，改为返回 `missing=true` 与可用根列表，前端切换到不存在（例如授权已撤销）的根时给出明确提示。

## [0.1.13] - 2026-12-02
### 新增
- 站点图标一键识别：后台编辑站点时可扫描该站点自身目录，按 web manifest 图标、页面 `<link rel="icon">`、根目录 favicon 等常见文件的顺序列出候选，点选即复制进 `icons/` 并回填图标地址；配套接口 `GET /api/sites/{id}/icon-candidates`、`GET|POST /api/sites/{id}/icon-candidates/{index}`，读取候选不落盘，只有选用时才写入。

### 变更
- 图标设置界面重做：改为 64×64 实际显示效果预览，区分「已设置 / 未设置」，识别、上传、粘贴、清除按使用顺序排列，支持整块区域拖放图片，错误提示与操作结果分开展示，超限大小直接拦在前端。
- 前台门户卡片图标放大至 64×64、图片 52×52，站点名称由单行省略改为最多两行换行，列表视图图标同步放大。

## [0.1.12] - 2026-12-02
### 变更
- 运行设置并入后台：飞牛应用中心属性设置不再提供运行参数项，移除配置向导 `wizard/config` 与 `cmd/config_callback` 回写逻辑，安装与升级也不再生成 `onesite.settings`、不再预建 `sites` / `zips` / `tmp-unzip` 目录；站点目录、上传上限、登录有效期、反向代理与 HTTPS 选项、日志文件上限统一在后台「设置」维护。
- 升级不动数据库：启动与升级默认不再把 2.x 的 `data/db.json` 自动迁移，数据目录不再出现 `db.json.bak-<时间戳>` 备份；3.x 的 `onesite.db` 原样沿用，`--help` 与升级回调文案同步更新。确需迁移时显式设置 `ONESITE_LEGACY_IMPORT=1` 启动一次，或手动执行 `--import-legacy <db.json>`。

## [0.1.11] - 2026-12-02
### 新增
- 导入支持覆盖现有站点：导入弹窗可选择目标站点，替换该站点全部文件并重扫技术指纹，保留地址（slug）、图标、分类与排序；落盘失败会自动回滚旧目录。
- 服务器目录导入支持 zip：目录浏览器可直接选中服务器上的 .zip，由服务端解压建站，源压缩包保持原样。

### 变更
- 删除站点同步清理磁盘资源：移除站点记录后一并删除解压目录 `<data>/sites/<slug>/` 与导入归档包 `<data>/zips/<slug>.zip`，不再残留孤儿文件；外链站点无本地文件，仅删除记录。
- 建站资源包自动识别：名称与描述取自网页标题、meta、manifest、README、package.json，图标取自 favicon、manifest 图标与页面 link，识别结果直接显示在门户卡片。
- 托管站点链接与访问入口解耦：统一保存站内路径 `/s/<slug>/`，换 IP、域名或反向代理后依然有效；复制链接自动补全当前访问地址，后台编辑时锁定站点地址。
- 导入弹窗精简为「上传 zip / 服务器目录」两种方式，移除服务端源码构建入口；未构建的源码工程仍由浏览器端运行时完成编译。
- zip 资源兼容性加强：容忍 Windows 反斜杠、大小写入口（`INDEX.HTML` / `index.htm`）、百分号编码与含空格引用；越权路径与 `.git`、`node_modules` 等目录自动跳过，不再导致整包导入失败。
- 覆盖导入时名称、描述、分类留空即沿用目标站点，避免误改；后台统一使用新的设计令牌与组件样式，移除旧版样式表。

## [0.1.10] - 2026-12-02
### 变更
- 前台站点卡片紧凑化：图标与标题、站点地址同排，卡片内边距与高度压缩；桌面端由一行 4 张增至 5 张。
- 卡片显示内容调整：新增站点地址副标题（`/s/<slug>/` 或去协议后的外链域名），不再对空简介统一显示「暂无描述」；有简介时才展示，并保留分类、访问数与置顶标记。
- 标题在窄卡片中最多显示两行，悬停可看完整文本；骨架屏同步改为新布局。
- 响应式断点同步收紧：960px 以下最小列宽 200px，1280px 以上 230px。

## [0.1.9] - 2026-12-02
### 变更
- 门户首页视觉重做：Hero 增加眉标与点阵背景，统计合并为玻璃面板，站点卡片补充分类、点击数、悬浮箭头与顶部渐变条；空态与骨架屏适配明暗主题。
- 管理后台视觉重做：侧栏按「工作台 / 内容管理 / 系统维护」分组，顶栏与品牌标识强化，登录页改为双栏品牌场景；站点列表、表单、徽标、弹窗等组件的悬停与聚焦态统一。
- 设计令牌细化：新增品牌渐变、玻璃表面、分层阴影和统一焦点环；明暗主题的派生色跟随后台自定义主色。

### 修复
- 主题切换按钮图标方向反了：暗色模式显示月亮、浅色模式显示太阳。
- 开发服务器 `/s` 代理会误吞 `/src/*`，导致本地预览白屏；现收窄为 `/s/`，并补充 `/icons/` 代理与 `ONESITE_API_TARGET` 环境变量。

## [0.1.8] - 2026-12-02
### 新增
- 站点图标支持三种录入方式：直接粘贴图片、上传本地文件、填写网络地址；图标文件统一存放在数据目录 `icons/`，单文件上限 512KB，仅接受 PNG / JPEG / WEBP / GIF / SVG / ICO。
- 未构建的源码工程可直接建站：入口为 `.ts/.tsx/.jsx` 或 `/src/*.js` 的 Vite / TypeScript 工程，上传后由访问者浏览器现场完成转译与打包，服务端不安装 Node、不读取也不编译任何源码。
- 运行时资源随程序内嵌（`/runtime/source-runtime.js`、`/runtime/esbuild.wasm`），匿名只读、长缓存、`wasm` 正确 MIME；内网环境可用环境变量 `ONESITE_RUNTIME_CDN` 指向自建依赖镜像。
- 浏览器端能力覆盖：相对导入自动补扩展名（含 `/index.*`）、裸模块按 `package.json` 版本从 CDN 解析、CSS 编译后注入、图片/字体/模型/wasm 转 data URL、`?raw` / `?url` / `?inline` 以及 `.glsl/.vert/.frag`。

### 变更
- 源码工程的支持结论由「不支持」改为「浏览器端可运行」，站点列表与详情直接给出该状态，不再提示先本地构建再上传。
- 数据目录与备份目录设置项默认展示展开后的真实路径，去掉多余说明文字。

### 已知限制
- Vue / Svelte 单文件组件、Vite 私有语法（`import.meta.glob`、`?worker` 等）与 `.env` 的 `VITE_*` 变量暂不支持，页面会给出明确提示。
- 依赖较多的源码工程首次打开需要等待浏览器编译完成，编译在主线程执行。

## [0.1.7] - 2026-12-02
### 变更
- 目录变量对齐飞牛应用规范：`${APPSHARE}` 改为取飞牛下发的 `TRIM_DATA_SHARE_PATHS`（即「我的应用数据/OneSite」），`${VOL}` 优先取 `TRIM_APPDEST_VOL`，取不到再从 `TRIM_APPDEST` / `TRIM_PKGVAR` 反推卷根；新增 `${APPSHARE_ROOT}`、`${APPDATA}`、`${APPDEST}`、`${APPHOME}` 四个变量，分别对应 `TRIM_PKGVAR` / `TRIM_APPDEST` / `TRIM_PKGHOME`。
- 默认数据目录由 `${APPSHARE}/OneSite` 改为 `${APPSHARE}`：共享目录本身已经叫 OneSite，不再重复拼一层。
- 共享目录名统一为 `OneSite`（与 `config/resource` 的 data-share 声明一致），修掉环境变量缺失时兜底拼成小写目录的问题。

### 新增
- 旧版本写进设置的默认表达式（`${APPSHARE}/OneSite`）自动视为未自定义，升级后按新默认解析，无需手动改设置。
- 后台数据目录页同时展示变量表达式与本机解析出的真实路径，并列出全部 6 个可用变量及其对应的框架环境变量。

## [0.1.6] - 2026-12-02
### 新增
- 数据目录与备份目录改为可设置项：均支持 `${VOL}`、`${APPSHARE}` 变量，默认 `${APPSHARE}/OneSite` 与 `${APPSHARE}/backups`；默认数据卷自动探测（不再写死 vol1），保存后即时生效，可一键恢复默认。
- 站点列表新增「性质 / 运行 / 支持」三列：识别站点形态（静态 / 多页 / SPA / 框架）、资源包类型（前端框架产物、游戏引擎、文档站、数据可视化等），并给出支持程度（支持 / 部分支持 / 不支持）与处置提示；Streamlit、Dash、Shiny 等依赖服务端运行时的包标为部分支持。
- 升级后自动重新识别既有站点：识别规则版本变化时，启动后台重扫全部站点，刷新支持程度、清空过期的技术指纹缓存，并把结论变化的站点写入审计日志；规则版本未变则直接跳过，重复启动不会重复扫盘。
- zip 建站自动命名：优先取源码工程名 / manifest / 包内标题，中英混排取英文部分，纯中文转拼音，重名自动追加序号。
- 压缩包内唯一入口目录自动提升，建站出来即根路径可访问；同名杂项冲突时保留根层文件继续搬迁。
- 上传限制放宽到单文件 256MB、总量 2GB，并扩充 MIME（pmtiles/pbf/parquet/arrow/duckdb/onnx/tflite/gguf/jsonl/3D 模型/压缩包/字幕等）。
- 导入未构建的源码工程（Vite 等）时给出明确提示，避免上传后只看到空白页。

### 变更
- 路径改写按资源类型分治（HTML / CSS / JS）：JS 只改写资源字符串，不再误伤 `"/"`、`split("/")` 等语言结构。
- 前台门户精简：站点卡片只保留图标、名称与简介，去掉技术标签、域名与详情抽屉。
- 技术指纹扩充：新增 Cocos、LayaAir、Phaser、Babylon、PlayCanvas、Godot、Unity、Ren'Py、Streamlit 等框架与 PMTiles、deck.gl、DuckDB-WASM、ONNX Runtime Web 等库的识别。

### 修复
- 后台「服务器目录」导入框的占位文案不再被当作模板表达式解析，类型检查恢复通过。

## [0.1.5] - 2026-11-28
### 新增
- 静态站响应头补齐 Web 服务器语义：新增 CORS（ACAO/ACAM/ACAH/ACEH/Max-Age 与 CORP）、OPTIONS 预检 204，跨域站点与带 Range 的预检不再被浏览器拦截。
- 新增设置项 hosting.cross_origin_isolation（默认关闭）：开启后输出 COOP same-origin + COEP require-corp，满足 SharedArrayBuffer / WASM 多线程类 H5 游戏的隔离开关需求。
- 传输压缩：挂载 gzip + br 压缩层，文本类资源自动压缩，206 分段、图片、模型、音视频等已压缩资源跳过。
- 缓存策略分级：html/json 等入口文件 no-cache，js/css/wasm 等指纹资源 3600s，图片字体等 604800s。
- 支持 If-Range：ETag 强校验与 HTTP-date 校验均可，资源变更后退回完整 200，避免续传拿到新旧混杂内容。

### 修复
- If-Modified-Since 协商缓存此前永远命中不了 304：文件 mtime 带亚秒，比较前未按 HTTP-date 秒精度对齐，客户端回传同一秒的 Last-Modified 仍被判为已更新；现已对齐到秒。
- 静态站目录不再外泄版本库与敏感文件：拦截 .git/.svn/.env/*.pem/*.key 等相对路径，越权访问返回 404。
- 补充 wasm/glb/gltf/ktx2/pck/unityweb 等 MIME，H5 与 3D 站点不再因 MIME 缺失而加载失败。

## [0.1.4] - 2026-11-28
### 变更
- 站点地址由系统按站点名称自动生成，同名站点自动追加序号，新建与导入表单不再提供「托管路径」输入项。
- 编辑站点不再改动已生效的访问地址，避免改名后 /s/{slug}/ 链接失效。
- 应用源索引修正为 V2 规范，飞牛第三方应用源可直接识别。

## [0.1.3] - 2026-11-27

### 新增
- 上传上限解除硬编码 250MB：新增设置项 `hosting.max_upload_mb`（默认 4096，填 `0` 不限），路由层 `DefaultBodyLimit` 跟随该值即时生效，前端导入页与错误提示同步读取。
- zip 建站成功后自动给出站点链接：导入结果 `site.url` 直接渲染为可点击地址，并提供「打开站点」「复制链接」，站点同时出现在导航页。
- 站点详情新增技术信息：`site_tech` 表缓存目录扫描结果（程序语言、框架、构建工具、数据库、标准、H5/3D 特征），`GET /api/sites/{id}?refresh=1` 可重扫，后台编辑弹窗按分组渲染标签并可悬停看证据文件。
- 静态站与 H5 游戏支持：扩充托管 MIME 表（`wasm`/`data`/`mem`/`pck`/`unityweb`/`glb`/`gltf`/`ktx2`/`astc`/`basis`/`webmanifest`/`vtt`/`atlas`/`fnt` 等）。
- 第三方应用源索引：仓库根提供静态 `fnpack.json`，飞牛「应用中心 - 设置 - 第三方应用源」填 `.../raw/branch/main/fnpack.json` 即可识别并安装本应用，安装包直链指向 Gitea Release；服务端不提供源接口（`/fnpack.json`、`/api/source/*` 均未实现）。
- 新增 `GET /api/storage/paths` 并注册路由：返回站点、数据、上传真实目录，并说明飞牛「我的应用数据」看不到 zip 与解压产物的原因（站点落在应用私有数据目录，只有 `data-share` 卷对外可见）。

### 变更
- 导入失败提示细化：连接中断指向上传上限与「服务器目录」导入，413 提示调大上限，401/403 提示重新登录，不再统一显示「网络异常，请检查服务是否在运行」。
- 版本号同步至 0.1.3。

## [0.1.2] - 2026-11-27

### 修复
- 安装后桌面图标不生成：`ui/`（`config`、`index.html`、`images/icon_{0}.png`）此前只放在 fpk 顶层、未进入 `app.tgz`，安装端不会装到应用目录；现由打包脚本生成并随 `app.tgz` 安装，桌面图标与入口页可正常点击进入。
- 应用中心设置项不显示：`config/resource` 补齐 `data-share` 共享卷声明（共享卷名 `OneSite`，`onesite` 用户可读写），并置 `disable_authorization_path="false"`，设置页才出现「授权目录」，可授权站点目录与压缩包目录。

### 变更
- `manifest` 生成对齐 fnvault 包的无引号形态：按 `key<pad>= value` 逐行写入、列宽统一到最长键，值一律不加引号（此前写成 `appname="onesite"`，装端按字面取到带引号的值，桌面入口与设置项都靠 appname 关联，因而都不生效）；`checksum` 固定为最后一行。
- `changelog` 改为每版本一行（`0.1.2: …` / `0.1.1: …` / `0.1.0: …`），不再把整段历史压进一段文案，应用中心按行展示更新说明；`desc` 同步为当前功能口径，不再继承模板里 v2.0.x 的旧文案。
- 键集收敛为飞牛标准键：`appname`、`version`、`display_name`、`desc`、`source`、`platform`、`os_min_version`、`maintainer(_url)`、`distributor(_url)`、`install_type`、`ctl_stop`、`checkport`、`service_port`、`disable_authorization_path`、`desktop_uidir`、`desktop_applaunchname`、`checksum`；去掉 `native_app`、`helpurl` 等非标准键。
- `config/resource` 精简为只声明 `data-share`（共享卷 `OneSite`，`onesite` 可读写），与 fnvault 的 resource 同构，`systemd-unit`、`cpu`、`memory` 等无需声明项去掉。
- 桌面入口 `ui/config` 的 `.url` 键集对齐 fnvault：只保留 `title`、`icon`、`type`、`protocol`、`port`、`url`、`allUsers`，去掉多余的 `desc`；`ui/index.html` 与 fnvault 一致加 `meta refresh url=/`，点开图标即跳门户，同时保留手动入口链接。
- 运行时把「授权目录」结果（`TRIM_DATA_ACCESSIBLE_PATHS`）与共享卷路径（`TRIM_DATA_SHARE_PATHS`）一并透传给服务进程。
- 打包新增门禁：写盘前校验 `manifest`（必填键、`source=thirdparty`、`platform` 取值、`service_port` 为数字、值不带引号、`desktop_applaunchname` 必须存在于 `ui/config` 的 `.url`），打包后自检（`checksum` 与 `app.tgz` md5 一致、顶层白名单、`cmd/*` 可执行位、`app.tgz` 内含 `bin/onesite-server`、`ui/config`、`ui/index.html`、`ui/images/icon_*.png`）。
- 归档改为脚本内手写递归写入（不再用 `tarfile` 的 `filter`，其复用 `TarInfo` 会导致成员名错位与重复条目），fpk 顶层按白名单收口：`manifest`、`ICON.PNG`、`ICON_256.PNG`、`app.tgz`、`cmd/`、`config/`、`wizard/`。
- 版本号同步至 `0.1.2`（程序内 `CARGO_PKG_VERSION` 与 `manifest` 一致）。

## [0.1.1] - 2026-11-27

### 新增
- 桌面图标：manifest 声明 `desktop_uidir=ui` / `desktop_applaunchname=onesite.Application`，飞牛桌面点击图标直接进入门户；`app/ui/config` 图标标题、描述与端口 8790 随包下发。
- 应用中心「常规设置」：新增 `wizard/config` 配置向导与 `cmd/config_init`、`cmd/config_callback` 生命周期脚本，可调整站点目录、压缩包目录、登录有效期、反向代理头信任、Cookie 仅 HTTPS、日志级别；保存后自动重启生效，留空表示沿用当前值，非法路径直接拒绝并回显原因。
- zip 上传建站（后端）：`POST /api/sites/import` multipart 上传，安全解压并自动改写包内资源引用路径后上线；拒绝 zip slip、绝对路径与盘符穿越，限制包体 256MB / 条目 5000 / 单条目 64MB / 解压总量 512MB，过滤可执行与 `.htaccess`、`web.config` 等敏感文件，先解压到暂存目录再原子换入，失败不留半成品。
- zip 上传建站（后台）：站点管理新增「上传 zip 建站」入口，可选择压缩包并填写名称、托管路径、分类与门户显示，带上传进度、取消与按错误码分类的提示；原有表单建站方式保留。

### 变更
- 首启口令固定为 `admin` / 默认口令并强制首次登录改密，不再随机生成；安装说明、应用介绍与变更说明统一只讲功能并写明默认口令。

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

- 2.x（Java 版）源码与产物已于 0.1.20 清理，仓库只保留单一 3.x 代码树；打包静态资源只读复用仓库内 `fnos/`。
- 仓库不提交前端产物与本地构建日志，克隆后需先执行 `npm ci && npm run build`。

*（内容由AI生成，仅供参考）*

