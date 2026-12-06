#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""OneSite fpk 打包脚本（单二进制，无外部运行时依赖）。

用法：
    python tools/build_fpk.py                        # 产物 dist/onesite-<version>-x86.fpk
    python tools/build_fpk.py --version 3.0.1
    python tools/build_fpk.py --arch arm             # 产物 dist/onesite-<version>-arm.fpk
    python tools/build_fpk.py --bin <onesite-server 路径>

要点：
    * --arch 同时决定二进制来源（x86 / arm 的 musl 产物）、manifest 的 platform
      与包名后缀，构建前需分别交叉编译两个架构，不能复用改名；
    * 只读复用项目内 fnos/ 骨架（manifest / ICON / ui / config / wizard / cmd），
      不修改模板本身；
    * cmd/config、cmd/service、cmd/package、cmd/config_init、cmd/config_callback、
      wizard/{install,config} 由本脚本重写；
    * app.tgz 内放 bin/onesite-server 与 ui/（config + index.html + images），
      与 fnvault 一致：桌面图标由应用目录下的 ui/images 渲染，只放 fpk 顶层不会安装；
    * manifest 整份由本脚本重写（不继承模板旧文案）：version / checksum / desc /
      changelog / os_min_version / disable_authorization_path 全部显式声明，
      service_port=8790、desktop_uidir=ui + desktop_applaunchname=onesite.Application。
"""
import argparse
import hashlib
import io
import json
import os
import re
import shutil
import sys
import tarfile

HERE = os.path.dirname(os.path.abspath(__file__))
PROJ = os.path.dirname(HERE)
TEMPLATE = os.path.join(PROJ, "fnos")
STAGE = os.path.join(PROJ, "build", "fpk")
DIST = os.path.join(PROJ, "dist")
TARGET_BINS = {
    "x86": os.path.expanduser(
        "~/.cargo-target/onesite-v3/x86_64-unknown-linux-musl/release/onesite-server"
    ),
    "arm": os.path.expanduser(
        "~/.cargo-target/onesite-v3/aarch64-unknown-linux-musl/release/onesite-server"
    ),
}
DEFAULT_ARCH = "x86"
DEFAULT_BIN = TARGET_BINS[DEFAULT_ARCH]
MTIME = 1700000000
MAX_FPK_BYTES = 8 * 1024 * 1024
DEFAULT_VERSION = "3.0.0"
DESKTOP_APP = "onesite.Application"

# 应用中心列表与桌面图标共用的对外介绍：只讲功能，不描述实现方式。
MANIFEST_DESC = (
    "上传压缩包即可自动建站上线，自动改写包内资源引用，静态站、SPA、Vue/React 产物与 H5 游戏"
    "都能直接运行，上传上限可在设置中调整；站点建好自动进入导航门户，支持搜索、分类、图标与"
    "点击统计；后台可看站点技术信息、管理分类与用户、调整常规设置、查看存储路径；支持飞牛"
    "桌面图标一键进入。默认账号 admin，默认口令 onesite666，首次登录需修改口令。"
)

# 对齐 fnvault 的更新说明形态：每个版本一行 `x.y.z: 说明`，应用中心与商店按行展示
MANIFEST_CHANGELOGS = [
    "0.1.32: 门户与后台页眉入口统一为纯图标按钮。① 门户页眉「管理后台」由强调色文字按钮改为纯图标按钮，只留滑块图形，桌面 36×36、移动端 30×30，与主题切换按钮同规格，文案改由 aria-label 与 title 承载；② 后台页眉右侧新增「查看门户」房子图标按钮（34×34），与页眉其他图标按钮同源样式，一键回到前台门户；③ 移除后台侧栏左下角的「查看门户」按钮及其 .ad-side__foot 样式，侧栏收起时也不再留出底部空位。",
    "0.1.31: 门户新增「大图」显示模式。① 门户视图切换在网格、列表之外新增第三种「大图」，只显示站点图标与名称，地址、描述、分类、点击量、置顶角标与跳转箭头全部隐藏；② 图标盒宽度跟随卡片内容区、按 1:1 保持正方形，图片占盒 88%、contain 不裁切，PC 端卡宽 112px、行列间距 6px、内边距 6px 4px，移动端卡宽 88px、间距 2px，图标随卡片自然放大；③ 网格按固定卡宽自动排布并左对齐，不再等分拉伸，超宽屏内容区放不下时自动收敛列数，各断点均无横向溢出；④ 视图偏好写入 localStorage（键 onesite.portal.view-mode），刷新后沿用，非法值回落网格模式。",
    "0.1.30: 门户首页去装饰标签、打赏放大层更大更稳。① 门户首页 hero 区域删除「OneSite · 站点导航」胶囊小标签及其圆点、两处样式与窄屏覆盖，标题上间距同步归零，首屏不再有多余留白；② 打赏放大层接近满屏：宽度上限 1680px→1920px、高度按 92dvh→94dvh 折算，手机端 82dvh→88dvh，点开即实打实的大图；③ 放大层新增 0.18s 缩放淡入，并遵循 prefers-reduced-motion 直接关闭；④ 屏内滚动代码与咖啡热气改用全局动画时间原点，卡片与放大层两份实例共用同一时间轴，放大瞬间不再从头重播、两层特效始终同帧。",
    "0.1.29: 打赏页整体缩小与放大层特效跟随。① 门户打赏卡片宽度上限 1200px→1040px，桌面上更收束；② 弹层放大层宽度上限 1400px→1200px，与卡片同步缩小；③ 放大层新增定位框 .pt-donate-zoom__frame，位图 canvas 与叠加层 DonateSceneFx（屏内滚动代码、咖啡热气）同框铺满、按卡片圆角裁剪，放大后动画继续独立运行，不再出现只有静态位图、特效不跟随的情况。",
    "0.1.28: 打赏页收款码遮挡修复、码面放大与动效调整。① 二维码遮挡根治：绿底与白卡改由 SVG mask 挖空，删除 fill-rule=evenodd 的自交路径（真实渲染中形成两块斜向三角压住二维码右上与左下），挖空区与白板几何同源，任意尺寸都不再遮挡。② 码面由 343px 放大到 441px、静区 9 模块（实测 4.67），白板扩到 525.5×566 占更大绿色区域；配色统一微信标准绿 #07c160、码点纯黑、白卡纯白、品牌文字 #191919，重绘自检 qr_size=441、整页与缩放解码均通过。③ 新增运行期静区自检与两级自愈：合成前扫码面外扩圈像素，非白比例超 0.4% 先按圆角白板重铺、仍脏则用纯白硬保护兜底；阈值改 -1 做故障注入，两级均修复且扫码正常。④ 显示器内滚动文字行高 27→19、字号 24→17，不再压边框。⑤ 咖啡热气改双层（模糊雾层 + 不模糊亮芯），峰值 0.92、位移 10px→-24px，动态更明显。⑥ 删除打赏页顶部标题、下方提示与页脚两行字，只保留一句说明。验证：check 0 错误 0 告警，桌面 1440×900 与手机 390×844 截图无控制台错误，两端码图均直接解出收款链接。",
    "0.1.27: 后台移动端右侧空白修复。① 窄屏列模板改到真正的网格容器：960px 以下的 grid-template-columns: minmax(0,1fr) 原来写在非 grid 容器 .ad-shell 上，真正承载左列与内容的 .ad-frame 仍按 244px 116px 排布，侧栏已转为 fixed 抽屉却继续占一列车位，导致内容右边界只到 244px、360px 屏幕右侧空出约 116px；现列模板落到 .ad-frame 并把 gutter 归零，窄屏内容铺满整宽。② 560px 以下概览页 .ad-chips 改为 flex-wrap: wrap，快捷按钮不再被横向滚动区推出、完整显示。验证：9 个后台视图 × 6 个宽度共 54 组实测横向溢出 0、越界元素 0；桌面 1024–1920 仍为侧栏 + 内容两列，布局无回归。",
    "0.1.26: 打赏码双层载荷、后台移动端紧凑布局与新增站点网址识别。① 打赏收款码改双层载荷：背景层按边缘衰减做 alpha 融合后 WebP q90 压缩为 127,950 B，二维码层按 H 级纠错重绘 49×49 模块码面、保留中心 logo 并无损保存为 13,484 B，载荷总量由 1,874,192 B 降到 141,434 B（-92.4%），构建 chunk 由 1,873,299 B 降到 190,377 B，前端产物仍不含任何图片文件。② 扫码纠错由 Q 提升到 H（约 30% 冗余），整页截图直解报告 EC=H，码面缩到 80px 仍可解出。③ 后台移动端紧凑布局：窄屏下宽表格折叠为紧凑卡片行并按列语义隐藏低优先级列，压缩标题、工具栏、卡片与分页留白，弹窗限高、底部按钮区换行复位。④ 新增站点填入网址后自动识别：请求 POST /api/sites/probe-url 抓取页面标题、描述与图标并回填，只填空字段、不覆盖已手填内容，编辑已有站点不触发；站点管理页移除头部刷新按钮。",
    "0.1.25: 打赏页显示优化与前台标识统一。① 打赏收款码边缘过渡：重建像素时按边缘衰减做 alpha 融合，四角完全透明、外沿由 0 平滑升到 255，不再出现硬边；主体区与原图逐像素比对最大偏差 1，偏差大于 1 的像素占比 0%。② 打赏弹层与独立页改为同时显现：收款码、咖啡图标与文案同帧可见，实测可见空白帧 0；弹层首可见帧浅色 133ms、深色 69ms，独立页首帧 97–121ms。③ 打赏图标改为内联动态彩色咖啡 SVG，杯体、液面与热气分路径动画，不新增任何静态资源；弹层约 117×117，独立页桌面 148×148、移动 116×116。④ 打赏按钮去掉文字只留 32×32 图标，aria-label 与 title 保留「打赏支持」，桌面与移动端一致。⑤ 前台 logo 改为与应用图标同款的内联 SVG，门户、后台与 favicon 三处统一。",
    "0.1.24: 打赏页独立发布、打赏弹窗与后台布局收尾。① 打赏收款码渲染回退到 canvas 2D：web/src/lib/qrPixels.ts 保持「解压反过滤 → putImageData」单一实现，删除 WebGPU 设备探测与 WGSL 全屏着色器、WebGL2 / WebGL1 上下文与着色器编译、QrBackend / QrPaintResult 类型及 GPU → WebGL → 2D 回退链，弹层与独立页去掉标记渲染后端的 data-backend 属性；全程不用 img / Image / createImageBitmap，也不加载任何图片文件。② 打赏页独立发布：新增 web/donate.html、donate-main.ts、vite.donate.config.ts 与 npm run build:donate，产出单文件 dist-donate/donate.html（JS/CSS 全内联，可独立部署），站内 /donate 复用同一视图。③ 后台新建/编辑站点弹窗新增右上角关闭按钮、遮罩点击关闭、Esc 关闭（保存中禁用），弹窗配色全部改用主题令牌、深浅色模式文字对比正常。④ 后台外壳按「侧栏宽 + 内容最大宽 + 双侧留白」整体居中，左列不再贴屏幕边缘。",
    "0.1.23: 废弃代码清零、打赏收款码改为代码内嵌像素、页面加宽与密度优化。① 清理无调用方代码：前端删除 3 个零引用导出（ICON_MAX_EDGE、siteAbsoluteUrl、techSummary）、7 个文件里 13 个仅文件内使用的多余 export 与从未被引用的 Drawer.svelte 组件，逐条核对选择器实际使用情况后删除 67 条永不匹配的 CSS 规则与 15 个无人引用的设计令牌（含 theme.ts 对应写入），动态拼接的类名按前缀识别后保留；后端删除 6 个从不读取的环境变量名常量与无人调用的批量缓存函数 cached_many，修正两处冗余闭包，check 与 clippy 均 0 警告。② 门户与后台内容宽度统一为 1632px（原 1360px，约加宽 20%），后台不再铺满整屏，而是与门户同样的最大宽度居中。③ 门户卡片与移动端密度优化：卡片内边距、间距与页脚收紧，图标 64→52px，描述由 2 行增至 3 行；移动端顶栏 60→46px、搜索框 46→38px、分类 chip 32→26px，390×844 一屏可见约 10 张卡片，1920×1080 首屏由 11 张增至 18 张。④ 打赏弹层随显示器尺寸自适应：宽屏上限 1400px，按视口宽高与收款码 16:9 比例双向收敛，图片按比例铺满不裁切，放大层上限 1680px，窄屏断点改为 640px。⑤ 打赏旧接口封装复核：前端打赏 API 封装与类型已无引用且无残留，后端 /api/donation* 接口、donation.* 配置键与 donation_qr 表按兼容承诺保留。⑥ 打赏收款码改为代码内嵌像素数据、canvas 重建：源图只作构建输入，构建期由 tools/gen_qr_pixels.py 编成「逐行过滤 + zlib deflate + base64」的压缩像素代码（1,393,273 字节），运行时用 DecompressionStream 解压后 putImageData 画进 canvas，全程不经任何图片解码器，弹层的 img 全部换成 canvas，像素数据单独切 chunk 只在打开弹层时加载；Edge 无头浏览器实测 2048×1152 共 2,359,296 像素与原图逐像素比对差异 0、RGBA SHA-256 一致，前端产物不再含任何图片文件。",
    "0.1.22: 打赏入口统一、设置重设计与备份问答合并。① 前后台打赏入口统一为同一个按钮组件 DonateButton，图标（咖啡杯）、文案「打赏」、尺寸、边框与悬停态一致，移动端统一只留图标；门户自建打赏入口、弹层与专属样式全部删除，改用共用 DonationDialog，收款码仍为内置固定图。② 后台设置由 7 组重设计为 5 组：站点信息 / 外观与门户 / 上传与存储限制 / 访问与安全 / 日志与运维，体积与条目类上限统一归入「上传与存储限制」，访问策略与登录会话类归入「访问与安全」；删减未生效的「默认视图」与前端失效的打赏配置封装，后端配置键与已保存的值全部保持不变。③ 后台「数据目录」页新增「备份与恢复」卡片，统一管理备份目录与备份导入上限（MB），设置页删除重复的分组、dir 字段类型与目录选择弹窗，配置键 backup.dir / backup.max_import_mb 兼容。④ 备份页提示改为指向「数据目录 → 备份与恢复 → 备份导入上限（MB）」，数据目录标签页关键词补备份相关词。⑤ 后台登录页说明精简为一句：默认密码 onesite666，忘记密码在飞牛应用中心升级并勾选「恢复默认密码」。",
    "0.1.21: 后台设置重组与登录简化。① 后台设置页由 7 组重排为 8 组：站点信息 / 外观与品牌 / "
    "门户展示 / 上传与解压 / 站点访问 / 安全与访问控制 / 备份与恢复 / 日志与运维，每项补用途说明，"
    "字段名改为面向用户的表述，配置键不变、已保存的值不受影响；设置页不再展示「打赏」分组。"
    "② 默认口令改为 onesite666："
    "首启默认口令、--reset-password 重置后的口令同步，安装/升级向导、CLI 帮助、README 与 "
    "fnpack 应用描述口径统一。③ 后台登录页只保留密码输入框，账号固定 admin 无需填写，"
    "表单下方写明默认口令、自定义初始口令的取值口径与找回方式。④ 打赏弹层改为固定展示随前端"
    "打包的内置收款码，不再读取后台配置，标题与说明为固定文案，门户与后台顶栏入口始终可用。",
    "0.1.20: 账号口径收敛与后台交互细化。① 后台用户管理只保留唯一内置管理员 admin："
    "取消新增用户、角色选择与多账号列表，仅可修改 admin 的口令，前端入口与后端接口同步收敛，"
    "概览页也不再出现「创建用户」。② 站点管理取消「重识别当前页」批量入口，改为站点列表"
    "每项单独「重新识别」，同一时间只识别一行，不会重复请求。③ 安装与 CLI 的「恢复默认管理员」"
    "改为「恢复默认密码」：用户名固定 admin 不可自定义，命令改为 onesite-server --reset-password。",
    "0.1.19: 忘记管理员口令可自助恢复与界面精简。① 新增 onesite-server --reset-password："
    "有既有管理员时直接改口令并置回 admin、强制下次登录改密、清空其登录会话，没有则按固定账号 "
    "admin 新建；只影响内置账号 admin，口令优先级为显式参数 > ONESITE_INITIAL_PASSWORD "
    "> 默认 onesite666，注入口令需通过强度校验。② 应用中心安装向导「管理员账号」步骤与升级向导"
    "都可勾选「恢复默认密码」，安装与升级回调里先停服务再执行，失败不阻断安装或升级。"
    "③ 后台设置新增主题色预置色板，点一下即时保存并生效。④ 后台版本号只保留顶栏一处，"
    "移除登录页与侧栏重复版本号；数据目录页去掉「根目录」浏览区；导入站点的本地 zip 选择改为"
    "服务器目录风格；门户卡片区改为独立滚动，滚动卡片不再带动整页。",
    "0.1.18: 版本号可见与界面留白优化。① 后台顶栏直接显示当前运行版本，取自 /api/healthz，"
    "与实际安装包同源。② 后台内容区取消最大宽度限制，宽屏不再留白；表格单元格不换行，"
    "长路径与长描述单行省略、悬浮看全文。③ 门户首屏压缩，搜索框高度由 54px 降到 48px。",
    "0.1.17: 站点分类自动识别与门户优化。① 新建与导入站点按标题、描述、路径自动推断分类。"
    "② 技术识别新增 ECharts、Leaflet、MapLibre/Mapbox、D3、Chart.js、Alpine.js、htmx，"
    "缺简介与图标时回退 README 摘要与页面 logo。③ 站点列表新增单站「重新识别」，按新规则刷新单站信息。"
    "④ 门户不再显示空分类，站点 18 个以上自动按分类分组，可切换默认顺序 / 最常访问 / 最近入库 / 名称排序。",
    "0.1.16: 复制按钮补齐与数据库位置固定。① API 令牌的复制按钮补齐兜底：局域网 http 访问时"
    "浏览器不提供剪贴板接口，复制原来点了没反应，现在自动退回选中复制并在失败时提示手动选中；"
    "列表每行也能直接复制，成功显示「已复制」。② 数据目录页路径复制同样生效并给出提示。"
    "③ 数据库固定放在共享目录 @appshare/OneSite/db/onesite.db，不再随应用安装目录变化，"
    "升级后首次启动自动搬迁旧库并保留原文件，升级不丢站点与设置。",
    "0.1.15: 令牌可查看与设置页显示优化。① API 令牌明文改为与哈希一起保存，后台「API 令牌」"
    "列表新增「查看」，弹窗显示完整令牌、权限、创建时间、最近使用与有效期，可一键复制，"
    "不必在签发时抢着保存（0.1.14 及更早签发的令牌需吊销后重签）。② 数据目录页「真实存放位置」"
    "新增「配置文件（数据库）」，一眼看到站点元信息与后台设置存在哪个文件，方便备份迁移。"
    "③ 后台「站点托管」去掉重复的数据目录字段。④ 修复：无内边距卡片标题文字贴边被裁切。",
    "0.1.14: API 令牌与飞牛授权目录。① 后台新增「API 令牌」：签发 osat_ 令牌后在请求头"
    "带 Bearer 即可调用接口管理站点，免登录、免 CSRF，支持只读 / 读写两档权限与随时吊销，"
    "方便 Claude、Cursor 等 AI 工具直接维护站点。② 飞牛「应用设置 → 授权目录」授权过的目录"
    "现在作为只读根出现在「导入站点 → 服务器目录」的下拉里，可直接从授权目录挑选压缩包或"
    "站点目录导入。③ 修复：授权目录路径在 Windows 盘符下被错误拆分，浏览器切换根目录时"
    "不再整体报错，改在存储页与弹窗里提示未挂载。",
    "0.1.13: 图标设置与站点信息优化。① 站点图标一键识别：编辑站点时可扫描站点自身目录，"
    "按 web manifest、页面 link 图标、根目录 favicon 的顺序列出候选，点一下即复制采用，"
    "不用再手工找图。② 图标设置界面重做：实际显示效果预览、已设置状态提示，识别、上传、"
    "粘贴、清除排列更顺手，支持整块拖放，错误提示单独展示。③ 前台门户卡片图标放大，"
    "站点名称支持两行换行，长名称不再被截断。",
    "0.1.12: 运行设置并入后台，升级不再动数据库。① 应用中心属性设置里不再出现运行参数："
    "移除 wizard/config 配置向导与常规设置回写逻辑，站点目录、上传上限、登录有效期、"
    "反向代理、HTTPS Cookie 等统一在后台「设置」维护，改完即时生效。② 应用数据目录不再"
    "生成 onesite.settings 设置文件，安装与升级只确保目录存在，不再预建 sites / zips / "
    "tmp-unzip 空目录。③ 升级与启动都不再转换数据库：取消首启自动导入 2.x 的 data/db.json，"
    "不再产生 db.json.bak-* 备份文件；确需迁移时用 ONESITE_LEGACY_IMPORT=1 启动一次，"
    "或手动执行 onesite-server --import-legacy <db.json>。",
    "0.1.11: 资源包导入与站点链接完善。① 导入支持覆盖现有站点：替换全部文件并重扫技术指纹，"
    "保留地址、图标、分类与排序，失败自动回滚。② 服务器目录导入支持直接选择 .zip。③ 建站资源包"
    "自动识别名称、描述与图标，直接显示在门户卡片。④ 托管站点统一保存站内路径 /s/<slug>/，换域名"
    "或反代后链接仍有效，复制链接补全当前访问地址。⑤ 导入弹窗仅保留上传 zip 与服务器目录两种方式，"
    "移除服务端源码构建入口。⑥ zip 兼容性加强：反斜杠、大小写入口、百分号编码与空格路径，危险条目"
    "与 .git、node_modules 等目录自动跳过。",
    "0.1.10: 前台站点卡片紧凑化。① 图标与标题、站点地址同排，去掉重复的「暂无描述」占位，"
    "有简介时才展示；标题在窄卡片中最多两行。② 新增站点地址副标题，保留分类、访问数与置顶标记。"
    "③ 卡片内边距与高度压缩，桌面端一行由 4 张增至 5 张；骨架屏与响应式断点同步调整。",
    "0.1.9: 门户与后台界面重做。① 门户 Hero 增加眉标与点阵背景，统计合并为玻璃面板，站点"
    "卡片补充分类、点击数、悬浮箭头与顶部渐变条。② 后台侧栏按工作台、内容管理、系统维护分组，"
    "顶栏与品牌标识强化，登录页改为双栏品牌场景。③ 明暗主题统一设计令牌、阴影层级、焦点环与"
    "组件微交互，修复主题切换图标方向。④ 修复开发代理误吞 /src 导致预览白屏。",
    "0.1.8: 未构建的前端源码工程可直接建站。① 入口为 .ts/.tsx/.jsx 或 /src/*.js 的 Vite、"
    "TypeScript 工程，上传后由访问者浏览器现场转译打包，NAS 上不安装 Node、不做编译。② 站点"
    "支持结论由「不支持」改为「浏览器端可运行」，列表与详情直接显示。③ 相对导入自动补扩展名，"
    "裸模块按依赖版本从 CDN 解析，CSS 自动注入，图片与模型等资源自动内联。④ 站点图标支持粘贴、"
    "本地上传、网络地址三种方式。⑤ 数据目录设置默认显示真实路径。",
    "0.1.7: 目录路径按飞牛应用规范对齐。① 目录变量不再自己拼装：${APPSHARE} 取飞牛下发的"
    "TRIM_DATA_SHARE_PATHS（我的应用数据/OneSite），${VOL} 取 TRIM_APPDEST_VOL，并新增 "
    "${APPSHARE_ROOT} / ${APPDATA} / ${APPDEST} / ${APPHOME} 四个变量。② 默认数据目录由 "
    "${APPSHARE}/OneSite 改为 ${APPSHARE}，不再重复拼共享名。③ 旧版本写入的默认表达式自动迁移，"
    "无需手动改设置。④ 数据目录页同时展示变量表达式与本机展开后的真实路径。",
    "0.1.6: 升级自动重识别与目录可配置。① 升级后自动按新规则重扫既有站点，以前判为不支持、"
    "现在能跑的站点会自动转为支持，同时刷新技术信息缓存，变化写入审计日志。② 数据目录与备份"
    "目录可在后台设置，支持 ${VOL}、${APPSHARE} 变量，默认数据卷自动探测，不再写死 vol1。"
    "③ 站点列表新增「性质 / 运行 / 支持」，可识别站点形态与资源包类型（前端框架、游戏引擎、"
    "文档站、数据可视化等），并给出支持程度与处置提示。④ zip 建站自动命名：英文优先、纯中文"
    "转拼音、重名加序号；包内唯一入口目录自动提升。⑤ 路径改写按 HTML/CSS/JS 分治，不再误伤 "
    "JS 里的 \"/\" 与 split(\"/\")。⑥ 上传放宽到单文件 256MB、总量 2GB，并补充模型、时序库、"
    "3D 模型、字幕等 MIME。⑦ 前台门户精简为图标、名称与简介。",
    "0.1.5: 静态站托管对齐 Web 服务器语义。① 响应头补齐 CORS（ACAO/ACAM/ACAH/ACEH/"
    "Max-Age）与 CORP，OPTIONS 预检返回 204，跨域站点与带 Range 的预检不再被浏览器拦截。"
    "② 新增设置项 hosting.cross_origin_isolation（默认关闭），开启后输出 COOP same-origin + "
    "COEP require-corp，满足 SharedArrayBuffer / WASM 多线程类 H5 游戏的隔离开关需求。"
    "③ 挂载 gzip + br 压缩层，文本资源自动压缩，206 分段、图片、模型、音视频等已压缩资源跳过。"
    "④ 缓存策略分级：html/json 等入口文件 no-cache，js/css/wasm 等指纹资源 3600s，"
    "图片字体等 604800s。⑤ 支持 If-Range：ETag 强校验与 HTTP-date 校验均可，资源变更后"
    "退回完整 200。⑥ 静态站目录不再外泄版本库与敏感文件，拦截 .git/.svn/.env/*.pem/*.key 等，"
    "越权访问返回 404。⑦ 补充 wasm/glb/gltf/ktx2/pck/unityweb 等 MIME。"
    "⑧ 修复 If-Modified-Since 协商缓存：mtime 带亚秒导致回传同一秒 Last-Modified 仍判为已更新、"
    "永远命中不了 304，现已按 HTTP-date 秒精度对齐。",
    "0.1.4: 建站地址全自动。① 站点地址由系统按站点名称自动生成，同名站点自动追加序号，"
    "后台新建与导入表单不再提供「托管路径」输入项。② 编辑站点不再改动已生效的访问地址，"
    "避免改名后 /s/{slug}/ 链接失效。③ 应用源自检修正：fnpack.json 补齐 schema_version、"
    "source_info、run_as、service_port、icon_url 等 V2 必需字段，飞牛第三方应用源可直接识别。",
    "0.1.3: 上传上限与站点能力完善。① 新增设置项 hosting.max_upload_mb（默认 4096，填 0 不限），"
    "不再硬编码 250MB，改完即时生效。② zip 建站成功后直接给出站点链接，可打开或复制，站点同时"
    "进入导航页。③ 站点详情新增技术信息（程序语言、框架、构建工具、数据库、标准、H5/3D 特征），"
    "支持一键重新探测。④ 扩充托管 MIME，完善静态站与 H5 游戏（wasm/pck/unityweb/glb/ktx2 等）"
    "支持。⑤ 仓库根提供静态 fnpack.json 源索引，飞牛第三方应用源填该地址即可识别安装本应用，"
    "应用自身不对外提供任何源接口。⑥ 新增 /api/storage/paths，可在后台"
    "查看站点、数据与上传的真实目录。⑦ 导入失败提示按连接中断、超限、未登录分别给出处置建议。",
    "0.1.2: 修复安装后桌面图标不生成、应用中心设置项不显示。① ui/（config、index.html、"
    "images/icon_{0}.png）此前只放在 fpk 顶层、未进 app.tgz，安装端不会装到应用目录，"
    "现在随 app.tgz 一起安装，桌面图标点开即进导航页。② config/resource 只保留 data-share "
    "共享卷声明（OneSite，onesite 读写），配合 disable_authorization_path=false，设置页才出现"
    "「授权目录」；授权结果经 TRIM_DATA_ACCESSIBLE_PATHS 下发并在保存后重启生效。"
    "③ manifest 改为飞牛规范的无引号 `key = value` 形态、checksum 尾行，字段值不再被当成带引号"
    "字符串，桌面入口与商店信息按实际值匹配。④ 版本号与 CHANGELOG 同步到 0.1.2。",
    "0.1.1: 桌面图标与应用中心常规设置。① manifest 声明 desktop_uidir=ui 与 "
    "desktop_applaunchname=onesite.Application。② 新增 wizard/config 配置向导与 "
    "cmd/config_init、config_callback 生命周期脚本，可改站点目录、压缩包目录、登录有效期、"
    "反代信任头、HTTPS Cookie、日志级别。③ 后端新增 zip 上传建站 /api/sites/import，安全解压并"
    "自动改写包内引用路径。④ 后台站点管理新增「上传 zip 建站」入口。",
    "0.1.0: 首个可安装版本。Rust 重写主体落地：SQLite 迁移、会话鉴权、站点/分类/统计接口与 "
    "Svelte 5 前端；首启预置 6 个默认分类，固定初始口令 admin/onesite666 并强制首次登录改密。",
]

UI_TITLE = "OneSite 导航"
UI_DESC = "建站托管 + 团队导航 + 管理后台"

# 桌面入口页：飞牛从应用目录 ui/index.html 打开桌面图标，缺它会打不开
UI_INDEX_HTML = """<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>__TITLE__</title>
<meta http-equiv="refresh" content="0; url=/">
<style>
html,body{height:100%;margin:0;background:#0f172a;color:#e2e8f0;
font:15px/1.7 -apple-system,"Segoe UI","PingFang SC","Microsoft YaHei",sans-serif}
.box{height:100%;display:flex;flex-direction:column;align-items:center;
justify-content:center;gap:10px;text-align:center;padding:24px}
.b{font-size:20px;font-weight:600}
a{color:#38bdf8;text-decoration:none;border:1px solid #38bdf8;
border-radius:8px;padding:8px 18px;margin-top:8px}
a:hover{background:#38bdf8;color:#0f172a}
</style>
</head>
<body>
<div class="box">
<div class="b">__TITLE__</div>
<div>__DESC__</div>
<a href="/">进入 OneSite</a>
</div>
</body>
</html>
"""

# 与 fnvault 同构：声明共享卷，应用设置页才会出现「授权目录」项
RESOURCE = json.dumps(
    {
        "data-share": {
            "shares": [
                {"name": "OneSite", "permission": {"rw": ["onesite"]}}
            ]
        },
    },
    ensure_ascii=False,
    indent=4,
) + "\n"

# fpk 顶层只允许这些条目（ui/ 与 config/ 的运行时副本走 app.tgz，顶层不再重复）
TOP_ITEMS = ("manifest", "ICON.PNG", "ICON_256.PNG", "app.tgz", "cmd", "config", "wizard")

CONFIG = """#!/bin/bash
# OneSite 运行参数：只保留启动必需品与框架下发变量。
# 站点目录、上传上限、登录有效期、反代/HTTPS、日志文件上限一律在 OneSite 后台「设置」里维护，
# 应用中心不再提供这些配置项，也不再往应用数据目录写设置文件。
APPDEST="${TRIM_APPDEST:-$(cd "$(dirname "$0")/.." && pwd)}"
APP_HOME="${TRIM_PKGVAR:-${APPDEST}/var}"
APP_BIN="${APPDEST}/bin/onesite-server"
APP_PID_FILE="${APP_HOME}/onesite.pid"
LOG_DIR="${APP_HOME}/logs"
LOG_FILE="${LOG_DIR}/onesite.log"
ENV_FILE="${APP_HOME}/onesite.env"
APP_PORT="${TRIM_SERVICE_PORT:-8790}"
APP_BIND="${ONESITE_BIND:-0.0.0.0}"
# 共享目录由 config/resource 的 data-share 声明，框架通过 TRIM_DATA_SHARE_PATHS 下发；
# 应用设置页「授权目录」的结果经 TRIM_DATA_ACCESSIBLE_PATHS 下发（同 fnvault 口径）
DATA_SHARE_PATHS="${TRIM_DATA_SHARE_PATHS:-}"
DATA_ACCESSIBLE_PATHS="${TRIM_DATA_ACCESSIBLE_PATHS:-}"
# 共享目录根（形如 /vol1/@appshare/OneSite）：后台默认数据目录即 ${APPSHARE}
DATA_SHARE_ROOT="${DATA_SHARE_PATHS%%:*}"
SVC_QUIET=""
# 仅保留排查用途：临时调日志级别可在启动环境里给 ONESITE_LOG_LEVEL
ONESITE_LOG_LEVEL="${ONESITE_LOG_LEVEL:-}"
export ONESITE_LOG_LEVEL
"""

SERVICE = """#!/bin/bash

process_status() {
    [ -r "${APP_PID_FILE}" ] || return 1
    pid=$(cat "${APP_PID_FILE}" 2>/dev/null | tr -d '[:space:]')
    [ -n "${pid}" ] || return 1
    kill -0 "${pid}" 2>/dev/null || return 1
    return 0
}

start_app() {
    check_layout
    if process_status; then
        print_log "onesite already running (pid=$(cat "${APP_PID_FILE}"))"
        return 0
    fi
    rm -f "${APP_PID_FILE}"
    if [ ! -x "${APP_BIN}" ]; then
        print_log "error: application binary not executable: ${APP_BIN}"
        return 1
    fi
    rotate_log "${LOG_FILE}"
    cd "${APP_HOME}" || return 1
    export ONESITE_HOME="${APP_HOME}"
    export ONESITE_PORT="${APP_PORT}"
    export ONESITE_BIND="${APP_BIND}"
    # 日志级别不再由应用中心配置；仅在排查时通过启动环境给 ONESITE_LOG_LEVEL 覆盖
    if [ -n "${ONESITE_LOG_LEVEL}" ]; then
        export RUST_LOG="onesite_server=${ONESITE_LOG_LEVEL},onesite_core=${ONESITE_LOG_LEVEL}"
    fi
    export RUST_LOG="${RUST_LOG:-info}"
    if [ -n "${DATA_SHARE_PATHS}" ]; then
        export TRIM_DATA_SHARE_PATHS="${DATA_SHARE_PATHS}"
    fi
    if [ -n "${DATA_ACCESSIBLE_PATHS}" ]; then
        export TRIM_DATA_ACCESSIBLE_PATHS="${DATA_ACCESSIBLE_PATHS}"
    fi
    nohup "${APP_BIN}" >>"${LOG_FILE}" 2>&1 &
    pid=$!
    echo "${pid}" >"${APP_PID_FILE}"
    i=0
    while [ "${i}" -lt 20 ]; do
        sleep 1
        kill -0 "${pid}" 2>/dev/null || break
        i=$((i + 1))
    done
    if process_status; then
        print_log "onesite started port=${APP_PORT} pid=${pid} home=${APP_HOME}"
        return 0
    fi
    print_log "onesite failed to start, see ${LOG_FILE}"
    rm -f "${APP_PID_FILE}"
    return 1
}

stop_app() {
    if ! process_status; then
        rm -f "${APP_PID_FILE}"
        print_log "onesite not running"
        return 0
    fi
    pid=$(cat "${APP_PID_FILE}" 2>/dev/null | tr -d '[:space:]')
    kill "${pid}" 2>/dev/null
    i=0
    while [ "${i}" -lt 15 ]; do
        kill -0 "${pid}" 2>/dev/null || break
        sleep 1
        i=$((i + 1))
    done
    if kill -0 "${pid}" 2>/dev/null; then
        kill -9 "${pid}" 2>/dev/null || true
    fi
    rm -f "${APP_PID_FILE}"
    print_log "onesite stopped (pid=${pid})"
    return 0
}

status_app() {
    if process_status; then
        print_log "onesite running (pid=$(cat "${APP_PID_FILE}"))"
        return 0
    fi
    print_log "onesite stopped"
    return 3
}

start_all() { start_app; }
stop_all() { stop_app; }
status_all() { status_app; }
"""

PACKAGE = """#!/bin/bash
. "$(dirname "$0")/config"
. "$(dirname "$0")/common"

ensure_layout() {
    mkdir -p "${APP_HOME}" "${LOG_DIR}" "${APP_HOME}/data" "${APP_HOME}/data/icons" 2>/dev/null || true
    chmod 700 "${APP_HOME}" "${LOG_DIR}" "${APP_HOME}/data" 2>/dev/null || true
    if [ ! -f "${ENV_FILE}" ]; then
        {
            echo "# OneSite 运行参数，修改后重启应用生效"
            echo "# ONESITE_BIND 监听地址，默认 0.0.0.0；ONESITE_LOG_LEVEL 临时调日志级别"
            echo "ONESITE_BIND=${APP_BIND}"
        } >"${ENV_FILE}"
    fi
    chmod 600 "${ENV_FILE}" 2>/dev/null || true
}

report_dirs() {
    if [ -n "${DATA_SHARE_PATHS}" ]; then
        print_log "share root from TRIM_DATA_SHARE_PATHS=${DATA_SHARE_PATHS}"
    else
        print_log "share root not provided by framework, fallback to app data dir"
    fi
    print_log "app data dir: ${APP_HOME}"
    print_log "binary:       ${APP_BIN}"
    print_log "portal:       http://<nas-ip>:${APP_PORT}/"
    print_log "admin:        http://<nas-ip>:${APP_PORT}/admin"
    print_log "站点目录、上传上限、登录有效期、反代/HTTPS、日志文件上限统一在后台「设置」里改，不写入应用中心属性设置"
    print_log "默认账号 admin / 默认口令 onesite666，首次登录后必须先修改口令"
}

# 忘记后台口令时的找回通道：只有安装/升级向导里明确勾选才会执行，
# 后台不提供任何未鉴权的重置入口。重置失败不阻断安装或升级。
maybe_reset_password() {
    if [ "${wizard_reset_password:-false}" != "true" ]; then
        print_log "管理员账号保持现状：未勾选恢复默认密码"
        return 0
    fi
    if [ ! -x "${APP_BIN}" ]; then
        print_log "跳过恢复默认密码：找不到可执行文件 ${APP_BIN}"
        return 0
    fi
    # 先停服务，避免重置会话时与运行中的进程抢写数据库
    stop_all >/dev/null 2>&1 || true
    new_password="${wizard_admin_password:-}"
    if [ -n "${new_password}" ]; then
        case "${new_password}" in
            *[[:space:]]*)
                print_log "自定义口令不能包含空白字符，改用默认口令 onesite666"
                new_password=""
                ;;
        esac
    fi
    if [ -n "${new_password}" ] && [ "${#new_password}" -lt 8 ]; then
        print_log "自定义口令少于 8 位，改用默认口令 onesite666"
        new_password=""
    fi
    reset_output=$(
        cd "${APP_HOME}" || exit 1
        export ONESITE_HOME="${APP_HOME}"
        export ONESITE_PORT="${APP_PORT}"
        export ONESITE_BIND="${APP_BIND}"
        if [ -n "${DATA_SHARE_PATHS}" ]; then
            export TRIM_DATA_SHARE_PATHS="${DATA_SHARE_PATHS}"
        fi
        if [ -n "${DATA_ACCESSIBLE_PATHS}" ]; then
            export TRIM_DATA_ACCESSIBLE_PATHS="${DATA_ACCESSIBLE_PATHS}"
        fi
        if [ -n "${new_password}" ]; then
            export ONESITE_INITIAL_PASSWORD="${new_password}"
        fi
        "${APP_BIN}" --reset-password 2>&1
    )
    reset_status=$?
    printf '%s\\n' "${reset_output}" | while IFS= read -r line; do
        if [ -n "${line}" ]; then
            print_log "reset-password: ${line}"
        fi
    done
    if [ "${reset_status}" -eq 0 ]; then
        print_log "口令已恢复为默认值：用固定账号 admin 与上面的口令登录后台，登录后必须立即修改口令"
    else
        print_log "恢复默认密码失败（退出码 ${reset_status}），安装/升级继续；也可手动执行 ${APP_BIN} --reset-password"
    fi
    return 0
}

install_init() {
    step_log "install_init"
    ensure_layout
}

install_callback() {
    step_log "install_callback"
    ensure_layout
    maybe_reset_password
    report_dirs
}

upgrade_init() {
    step_log "upgrade_init"
    stop_all >/dev/null 2>&1 || true
}

# 升级只替换程序本体：/vol<n>/@appcenter/onesite 整体换新，
# ${APPDATA}、${APPHOME} 与共享目录原样保留。这里刻意不做数据迁移、
# 不生成备份文件、不改写数据库，只确保目录存在并打印现状。
upgrade_callback() {
    step_log "upgrade_callback"
    ensure_layout
    maybe_reset_password
    report_dirs
    print_log "升级完成：数据库（data/onesite.db）与站点目录未做任何转换或备份"
    if [ -f "${APP_HOME}/onesite.settings" ]; then
        print_log "检测到旧版设置文件 ${APP_HOME}/onesite.settings：新版本已不再读取，可自行删除；若曾在那里改过站点目录，请在后台「设置」重新填写"
    fi
}

uninstall_init() {
    step_log "uninstall_init"
    stop_all >/dev/null 2>&1 || true
}

uninstall_callback() {
    step_log "uninstall_callback"
    stop_all >/dev/null 2>&1 || true
    if [ "${wizard_delete_data:-false}" = "true" ]; then
        if [ -n "${APP_HOME}" ] && [ -d "${APP_HOME}" ]; then
            rm -rf "${APP_HOME}"
            print_log "application data removed: ${APP_HOME}"
        fi
        if [ -n "${DATA_SHARE_PATHS}" ]; then
            for d in $(echo "${DATA_SHARE_PATHS}" | tr ':' ' '); do
                if [ -n "${d}" ] && [ -d "${d}" ]; then
                    rm -rf "${d}"
                    print_log "shared data removed: ${d}"
                fi
            done
        fi
    fi
}
"""


CONFIG_INIT = """#!/bin/bash
# 属性设置变更前回调：OneSite 不再暴露运行设置项，这里只记录日志，不动任何数据
DIR="$(cd "$(dirname "$0")" && pwd)"
. "${DIR}/config"
. "${DIR}/common"

step_log "config_init"
mkdir -p "${APP_HOME}" "${LOG_DIR}" 2>/dev/null || true
print_log "属性设置变更：运行参数统一由 OneSite 后台「设置」维护，本次不写入任何配置"
exit 0
"""

CONFIG_CALLBACK = """#!/bin/bash
# 属性设置变更后回调：不再写设置文件、不再重启服务。
# 后台设置改动由 OneSite 自身落库并即时生效，避免应用中心覆盖用户配置。
DIR="$(cd "$(dirname "$0")" && pwd)"
. "${DIR}/config"
. "${DIR}/common"

step_log "config_callback"
print_log "属性设置无运行参数可保存；请在 OneSite 后台「设置」里调整站点目录、上传与安全选项"
exit 0
"""


WIZARD_INSTALL = [
    {
        "stepTitle": "安装说明",
        "items": [
            {
                "type": "tips",
                "helpText": (
                    "OneSite 用一个应用完成三件事：把静态站点压缩包一键建成可访问的网站、"
                    "为团队提供统一导航门户、为管理员提供后台管理。安装后可从飞牛桌面图标直接进入门户。"
                    "服务端口 8790，门户 http://<nas-ip>:8790/ ，管理后台 http://<nas-ip>:8790/admin 。"
                    "默认账号 admin，默认口令 onesite666，首次登录后必须先修改口令才能进入后台。"
                    "建站：把静态站点 zip 上传到后台，或放进压缩包目录，系统会自动扫描、解压并修正"
                    "资源引用路径后上线，带动画、多级目录、哈希路由的站点可直接使用。"
                    "导航门户支持搜索、分类、自定义图标与点击统计。"
                    "后台提供站点、分类、用户、设置与备份管理；数据库、图标与日志保存在应用数据目录，"
                    "卸载时默认保留。"
                    "站点目录、上传上限、登录有效期、反向代理与 HTTPS 等运行参数全部在 OneSite 后台"
                    "「设置」里调整，改完即时生效；应用中心只负责安装、升级与卸载，不再提供运行设置项。"
                    "升级只替换程序本体，数据库与站点目录原样保留，不做格式转换。"
                    "建议可用内存 ≥ 256MB。"
                ),
            }
        ],
    },
    {
        "stepTitle": "管理员密码",
        "items": [
            {
                "type": "tips",
                "helpText": (
                    "重装时若选择了保留数据目录，内置管理员 admin 及其口令会继续沿用。"
                    "忘记后台口令时，可在这里选择恢复默认密码：账号固定为 admin，口令回到 onesite666。"
                    "恢复会立刻让该账号的旧登录会话失效，登录后必须先改口令才能进后台；"
                    "只想沿用现有账号时保持默认选项即可。"
                ),
            },
            {
                "type": "radio",
                "field": "wizard_reset_password",
                "label": "是否恢复默认密码（忘记后台口令时使用，账号固定 admin）",
                "options": [
                    {
                        "label": "保持现状：沿用现有管理员账号与口令（推荐）",
                        "value": "false",
                    },
                    {"label": "恢复默认密码：账号固定 admin / 口令回到 onesite666", "value": "true"},
                ],
                "rules": [{"required": True, "message": "请选择如何处理管理员账号"}],
            },
        ],
    },
]

WIZARD_UPGRADE = [
    {
        "stepTitle": "升级说明",
        "items": [
            {
                "type": "tips",
                "helpText": (
                    "升级只替换程序本体：数据库、已部署站点、zip 包与图标全部原样保留，"
                    "不做格式转换，也不生成备份文件。"
                    "若已忘记后台口令，可在下一步选择恢复默认密码（账号固定 admin，口令回到 onesite666）；"
                    "不需要时保持默认选项即可，账号与口令不会有任何变化。"
                ),
            }
        ],
    },
    {
        "stepTitle": "管理员密码",
        "items": [
            {
                "type": "tips",
                "helpText": (
                    "仅在忘记后台口令时使用：恢复后内置账号 admin 的口令变回 onesite666，"
                    "原有登录会话立即失效，登录后必须先改口令才能进后台。"
                ),
            },
            {
                "type": "radio",
                "field": "wizard_reset_password",
                "label": "是否恢复默认密码（忘记后台口令时使用，账号固定 admin）",
                "options": [
                    {"label": "保持现状：不动管理员账号与口令（推荐）", "value": "false"},
                    {"label": "恢复默认密码：账号固定 admin / 口令回到 onesite666", "value": "true"},
                ],
                "rules": [{"required": True, "message": "请选择是否恢复默认密码"}],
            },
        ],
    },
]


def log(msg):
    print("[build_fpk] " + msg, flush=True)


def write_script(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(text)
    os.chmod(path, 0o755)


def copy_file(src, dst, mode=None):
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    shutil.copyfile(src, dst)
    if mode is not None:
        os.chmod(dst, mode)


def prepare_stage(version):
    """生成打包暂存目录：复用 fnos/ 骨架的静态资源，重写 3.0 启动脚本。"""
    if not os.path.isdir(TEMPLATE):
        raise SystemExit("模板目录不存在: %s" % TEMPLATE)
    os.makedirs(STAGE, exist_ok=True)

    # 1) 静态资源直接取自模板（模板只读，不做任何修改）
    copy_file(os.path.join(TEMPLATE, "manifest"), os.path.join(STAGE, "manifest"), 0o644)
    for icon in ("ICON.PNG", "ICON_256.PNG"):
        copy_file(os.path.join(TEMPLATE, icon), os.path.join(STAGE, icon), 0o644)
    for sub in ("config", "wizard", "cmd"):
        src = os.path.join(TEMPLATE, sub)
        if os.path.isdir(src):
            shutil.copytree(src, os.path.join(STAGE, sub), dirs_exist_ok=True)

    # 2) 模板 fpk 目录里遗留的旧 jar / 旧 tgz 不参与新包：跳过即可（不复制、不删除）
    # 3) 3.0 启动脚本
    # 模板 common 里的 resolve_java_opts 在 3.0 已无意义，用空实现覆盖（不改模板文件）
    common_path = os.path.join(STAGE, "cmd", "common")
    with open(common_path, encoding="utf-8") as fh:
        common = fh.read()
    if "resolve_java_opts" in common:
        common = re.sub(r"\nresolve_java_opts\(\) \{.*?\n\}\n", "\n", common, flags=re.S)
        write_script(common_path, common)

    write_script(os.path.join(STAGE, "cmd", "config"), CONFIG)
    write_script(os.path.join(STAGE, "cmd", "config_init"), CONFIG_INIT)
    write_script(os.path.join(STAGE, "cmd", "config_callback"), CONFIG_CALLBACK)
    write_script(os.path.join(STAGE, "cmd", "service"), SERVICE)
    write_script(os.path.join(STAGE, "cmd", "package"), PACKAGE)
    write_script(
        os.path.join(STAGE, "wizard", "install"),
        json.dumps(WIZARD_INSTALL, ensure_ascii=False, indent=2) + "\n",
    )
    # 升级向导：只在框架支持 wizard/upgrade 时生效，用来提供「忘记口令」的找回入口。
    # 不支持的框架会忽略该文件，升级行为与之前一致。
    write_script(
        os.path.join(STAGE, "wizard", "upgrade"),
        json.dumps(WIZARD_UPGRADE, ensure_ascii=False, indent=2) + "\n",
    )
    # 不再生成 wizard/config：应用中心属性设置里不再出现运行参数项，
    # 站点目录、上传上限、登录有效期、反代/HTTPS 等全部移到 OneSite 后台「设置」。
    # 旧构建残留必须删掉，否则模板拷过来的历史文件会被打进包里。
    legacy_wizard_config = os.path.join(STAGE, "wizard", "config")
    if os.path.exists(legacy_wizard_config):
        os.remove(legacy_wizard_config)

    # 4) 运行时 ui/：桌面图标与入口页，随 app.tgz 装到应用目录
    build_ui()

    # 5) 共享卷声明：应用设置页的「授权目录」依赖 data-share
    res_path = os.path.join(STAGE, "config", "resource")
    os.makedirs(os.path.dirname(res_path), exist_ok=True)
    with open(res_path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(RESOURCE)
    os.chmod(res_path, 0o644)
    return STAGE


def build_ui():
    """生成运行时 ui/：桌面图标读 ui/images，入口页读 ui/index.html。"""
    ui = os.path.join(STAGE, "_ui")
    img = os.path.join(ui, "images")
    os.makedirs(img, exist_ok=True)
    src_dir = os.path.join(TEMPLATE, "ui", "images")
    copy_file(os.path.join(src_dir, "icon_64.png"), os.path.join(img, "icon_64.png"), 0o644)
    copy_file(os.path.join(src_dir, "icon_256.png"), os.path.join(img, "icon_256.png"), 0o644)
    # 飞牛按 icon_{0}.png 取图，另备 64/256 与 appname 命名的兜底文件名
    copy_file(os.path.join(src_dir, "icon_64.png"), os.path.join(img, "64.png"), 0o644)
    copy_file(os.path.join(src_dir, "icon_256.png"), os.path.join(img, "256.png"), 0o644)
    copy_file(os.path.join(src_dir, "icon_256.png"), os.path.join(img, "onesite.png"), 0o644)
    copy_file(os.path.join(src_dir, "icon_256.png"), os.path.join(img, "icon_onesite.png"), 0o644)

    html = UI_INDEX_HTML.replace("__TITLE__", UI_TITLE).replace("__DESC__", UI_DESC)
    with open(os.path.join(ui, "index.html"), "w", encoding="utf-8", newline="\n") as fh:
        fh.write(html)

    cfg_src = os.path.join(TEMPLATE, "ui", "config")
    data = json.load(open(cfg_src, encoding="utf-8")) if os.path.isfile(cfg_src) else {".url": {}}
    app = data.setdefault(".url", {}).setdefault(DESKTOP_APP, {})
    app["title"] = UI_TITLE
    app["icon"] = "images/icon_{0}.png"
    app["type"] = "url"
    app["protocol"] = "http"
    app["port"] = "8790"
    app["url"] = "/"
    # 对齐 fnvault 的 .url 键集（title/icon/type/protocol/port/url/allUsers），不写额外字段
    app.pop("desc", None)
    with open(os.path.join(ui, "config"), "w", encoding="utf-8", newline="\n") as fh:
        json.dump(data, fh, ensure_ascii=False, indent=4)
        fh.write("\n")
    return ui


def _tar_mode(arcname):
    """目录 755、cmd/ 与 bin/ 下脚本 755、其余 644，统一 root:root。"""
    return 0o755 if arcname.startswith(("cmd/", "bin/")) else 0o644


def _tar_dir(tar, arcname):
    info = tarfile.TarInfo(arcname)
    info.type = tarfile.DIRTYPE
    info.mode = 0o755
    info.mtime = MTIME
    info.uid = info.gid = 0
    info.uname = info.gname = "root"
    tar.addfile(info)


def _tar_add(tar, fs_path, arcname):
    """按 fnvault 归档风格递归写入，不用 tarfile 的 filter（会复用 TarInfo 导致成员名错位）。"""
    if os.path.isdir(fs_path):
        _tar_dir(tar, arcname)
        for name in sorted(os.listdir(fs_path)):
            _tar_add(tar, os.path.join(fs_path, name), arcname + "/" + name)
        return
    info = tarfile.TarInfo(arcname)
    info.size = os.path.getsize(fs_path)
    info.mode = _tar_mode(arcname)
    info.mtime = MTIME
    info.uid = info.gid = 0
    info.uname = info.gname = "root"
    with open(fs_path, "rb") as fh:
        tar.addfile(info, fh)


def build_app_tgz(bin_path):
    target = os.path.join(STAGE, "app.tgz")
    with tarfile.open(target, "w:gz", compresslevel=9) as tar:
        # bin/onesite-server：单二进制，无外部运行时依赖
        _tar_dir(tar, "bin")
        _tar_add(tar, bin_path, "bin/onesite-server")
        # ui/：桌面图标与入口页必须随程序归档装到应用目录，只放 fpk 顶层不会安装
        _tar_add(tar, os.path.join(STAGE, "_ui"), "ui")
    return target


def md5_of(path):
    h = hashlib.md5()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 256), b""):
            h.update(chunk)
    return h.hexdigest()


def manifest_fields(version, checksum, platform=DEFAULT_ARCH):
    """飞牛标准键集（对齐 fnvault 的 fnos/manifest 形态）：值不加引号，
    checksum 固定为最后一行；disable_authorization_path=false 才会出现「授权目录」。
    platform 与本次打包的架构一致，不能把单架构二进制标成 all。"""
    return [
        ("appname", "onesite"),
        ("version", version),
        ("display_name", UI_TITLE),
        ("desc", MANIFEST_DESC),
        ("source", "thirdparty"),
        ("platform", platform),
        ("os_min_version", "1.1.8"),
        ("maintainer", "ike"),
        ("maintainer_url", "https://github.com/kitblue"),
        ("distributor", "ike"),
        ("distributor_url", "https://github.com/kitblue"),
        ("install_type", "root"),
        ("ctl_stop", "true"),
        ("checkport", "true"),
        ("service_port", "8790"),
        ("disable_authorization_path", "false"),
        ("desktop_uidir", "ui"),
        ("desktop_applaunchname", DESKTOP_APP),
    ]


def update_manifest(version, checksum, platform=DEFAULT_ARCH):
    """按 `key<pad>= value` 写盘；changelog 每版本一行，checksum 必须是最后一行。"""
    path = os.path.join(STAGE, "manifest")
    fields = manifest_fields(version, checksum, platform)
    width = max(len(k) for k, _ in fields) + 1
    lines = ["%s= %s" % (k.ljust(width), v) for k, v in fields]
    for text in MANIFEST_CHANGELOGS:
        lines.append("%s= %s" % ("changelog".ljust(width), text))
    lines.append("%s= %s" % ("checksum".ljust(width), checksum))
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write("\n".join(lines) + "\n")


def parse_manifest(text):
    kv = {}
    for raw in text.splitlines():
        line = raw.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        key, value = line.split("=", 1)
        kv[key.strip()] = value.strip()
    return kv


def validate_manifest(kv, ui_config):
    errs = []
    for key in ("appname", "version", "display_name", "desc", "source", "platform",
                "service_port", "desktop_uidir", "desktop_applaunchname", "checksum"):
        if not kv.get(key):
            errs.append("manifest 缺少必填字段：%s" % key)
    if kv.get("source") != "thirdparty":
        errs.append("manifest source 必须为 thirdparty，当前为 %r" % kv.get("source"))
    if kv.get("platform") not in ("x86", "arm", "all"):
        errs.append("manifest platform 只能取 x86 / arm / all，当前为 %r" % kv.get("platform"))
    if kv.get("install_type", "") not in ("", "root"):
        errs.append("manifest install_type 只能为空或 root，当前为 %r" % kv.get("install_type"))
    if not kv.get("service_port", "").isdigit():
        errs.append("manifest service_port 必须是数字，当前为 %r" % kv.get("service_port"))
    if any(ch in "\n\r" for ch in kv.get("desc", "")):
        errs.append("manifest desc 不能换行")
    launch = kv.get("desktop_applaunchname", "")
    if launch and launch not in json.dumps(ui_config):
        errs.append("desktop_applaunchname=%s 在 ui/config 的 .url 中不存在" % launch)
    for key, value in kv.items():
        if value.startswith('"') or value.endswith('"'):
            errs.append("manifest 字段 %s 的值带了引号，飞牛会按字面解析" % key)
    if errs:
        raise SystemExit("manifest 校验失败：\n  - " + "\n  - ".join(errs))


def self_check(fpk, app_tgz, checksum):
    """产物自检：checksum、顶层白名单、cmd 可执行位、ui/ 已进 app.tgz。"""
    members = []
    with tarfile.open(fpk) as tar:
        members = [m.name for m in tar.getmembers()]
        kv = parse_manifest(tar.extractfile("manifest").read().decode("utf-8"))
        if kv.get("checksum") != checksum:
            raise SystemExit("自检失败：manifest checksum 与 app.tgz md5 不一致")
        top = {m.split("/")[0] for m in members}
        extra = top - set(TOP_ITEMS)
        if extra:
            raise SystemExit("自检失败：fpk 顶层出现白名单外成员 %s" % sorted(extra))
        for name in ("cmd/config", "cmd/service", "cmd/package", "cmd/main"):
            info = tar.getmember(name)
            if not info.mode & 0o111:
                raise SystemExit("自检失败：%s 缺少可执行位" % name)
        if any(m.startswith("ui/") for m in members):
            raise SystemExit("自检失败：fpk 顶层不应再放 ui/，请确认 ui 只走 app.tgz")
    with tarfile.open(fileobj=io.BytesIO(app_tgz)) as tar:
        names = [m.name for m in tar.getmembers()]
        for need in ("bin/onesite-server", "ui/config", "ui/index.html"):
            if need not in names:
                raise SystemExit("自检失败：app.tgz 缺少 %s（桌面图标与入口页依赖它）" % need)
        if not any(n.startswith("ui/images/icon_") for n in names):
            raise SystemExit("自检失败：app.tgz 缺少 ui/images/icon_*.png")
    log("自检通过：checksum 一致、顶层 %d 项、app.tgz 含 ui/" % len(set(m.split('/')[0] for m in members)))


def build_fpk(version, platform=DEFAULT_ARCH):
    os.makedirs(DIST, exist_ok=True)
    fpk = os.path.join(DIST, "onesite-%s-%s.fpk" % (version, platform))
    with tarfile.open(fpk, "w:gz", compresslevel=9) as tar:
        for name in TOP_ITEMS:
            src = os.path.join(STAGE, name)
            if not os.path.exists(src):
                raise SystemExit("fpk 缺少顶层成员: %s" % name)
            _tar_add(tar, src, name)
    return fpk


def main(argv=None):
    ap = argparse.ArgumentParser(description="打包 OneSite 3.0 fpk")
    ap.add_argument("--version", default="0.1.0", help="包版本号，默认 0.1.0")
    ap.add_argument(
        "--arch",
        choices=sorted(TARGET_BINS),
        default=DEFAULT_ARCH,
        help="目标架构，决定二进制来源、manifest platform 与包名后缀，默认 x86",
    )
    ap.add_argument("--bin", default="", help="musl 静态二进制路径，缺省按 --arch 推断")
    args = ap.parse_args(argv)

    bin_path = os.path.abspath(os.path.expanduser(args.bin or TARGET_BINS[args.arch]))
    if not os.path.isfile(bin_path):
        raise SystemExit("二进制不存在: %s" % bin_path)
    with open(bin_path, "rb") as fh:
        head = fh.read(4)
    if head != b"\x7fELF":
        raise SystemExit("不是 Linux ELF 文件（需 musl 交叉编译产物）: %s" % bin_path)

    log("binary: %s (%.2f MB) arch=%s" % (bin_path, os.path.getsize(bin_path) / 1048576.0, args.arch))
    prepare_stage(args.version)
    app_tgz = build_app_tgz(bin_path)
    checksum = md5_of(app_tgz)
    update_manifest(args.version, checksum, args.arch)
    log("app.tgz md5=%s size=%.2f MB" % (checksum, os.path.getsize(app_tgz) / 1048576.0))

    with open(os.path.join(STAGE, "manifest"), encoding="utf-8") as fh:
        kv = parse_manifest(fh.read())
    with open(os.path.join(STAGE, "_ui", "config"), encoding="utf-8") as fh:
        ui_config = json.load(fh)
    validate_manifest(kv, ui_config)
    if kv.get("platform") != args.arch:
        raise SystemExit("manifest platform=%r 与 --arch=%r 不一致" % (kv.get("platform"), args.arch))

    fpk = build_fpk(args.version, args.arch)
    size = os.path.getsize(fpk)
    log("fpk: %s (%.2f MB)" % (fpk, size / 1048576.0))
    if size > MAX_FPK_BYTES:
        raise SystemExit("fpk 体积超出 8MB 上限: %d bytes" % size)
    self_check(fpk, open(app_tgz, "rb").read(), checksum)
    log("done")
    return 0


if __name__ == "__main__":
    sys.exit(main())
