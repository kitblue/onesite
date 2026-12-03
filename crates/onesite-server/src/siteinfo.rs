//! 站点运行态探测：判断每个站点的「性质」「运行状态」「支持程度」与资源包类型。
//!
//! 后台站点表格需要一眼看出「这个站点到底是什么、能不能打开、我们支不支持」，
//! 光有技术标签不够。这里对站点目录做一次有界只读扫描（条目数、深度、读取字节都设上限），
//! 结合入口页面内容与特征文件判定包类型，输出稳定的小写枚举值 + 中文标签供前端渲染。

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde_json::{json, Value};

/// 识别规则版本。
///
/// 只要扩充了识别能力（新增资源包 / 框架 / 支持程度判定），就必须把这个数字加一：
/// 升级启动时 `recognition` 会据此对既有站点重扫一遍，把「以前判为不支持、
/// 现在其实能跑」的站点刷新出来；技术指纹缓存也会一并清空。
pub const RULES_VERSION: u32 = 3;

/// 单站点扫描条目上限，避免大目录拖慢后台列表。
const MAX_SCAN_ENTRIES: usize = 4_000;
/// 扫描深度上限（相对站点根）。
const MAX_SCAN_DEPTH: usize = 3;
/// 入口页面读取上限，够判断 head 里的特征即可。
const MAX_HEAD_BYTES: usize = 32 * 1024;

/// 站点运行态探测结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteInfo {
    /// 站点性质：`external` / `static` / `spa` / `multipage` / `app` / `source` / `empty` / `missing`。
    pub kind: String,
    pub kind_label: String,
    /// 运行状态：`serving` / `no_entry` / `not_built` / `no_dir` / `empty` / `external`。
    pub runtime: String,
    pub runtime_label: String,
    /// 支持程度：`supported` / `partial` / `unsupported`。
    pub support: String,
    pub support_label: String,
    /// 一句话说明（原因或建议），空串表示无需额外解释。
    pub detail: String,
    /// 识别到的资源包类型（如 `vite`、`flutter`、`wasm`），未知为空。
    pub pack: String,
    pub pack_label: String,
    /// 实际入口文件（相对站点根）。
    pub entry: Option<String>,
    pub files: i64,
    pub bytes: i64,
}

impl SiteInfo {
    fn new(
        kind: &str,
        kind_label: &str,
        runtime: &str,
        runtime_label: &str,
        support: &str,
        support_label: &str,
    ) -> Self {
        Self {
            kind: kind.to_owned(),
            kind_label: kind_label.to_owned(),
            runtime: runtime.to_owned(),
            runtime_label: runtime_label.to_owned(),
            support: support.to_owned(),
            support_label: support_label.to_owned(),
            detail: String::new(),
            pack: String::new(),
            pack_label: String::new(),
            entry: None,
            files: 0,
            bytes: 0,
        }
    }

    fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    /// 转成前端直接可用的 JSON 片段。
    pub fn to_json(&self) -> Value {
        json!({
            "kind": self.kind,
            "kind_label": self.kind_label,
            "runtime": self.runtime,
            "runtime_label": self.runtime_label,
            "support": self.support,
            "support_label": self.support_label,
            "detail": self.detail,
            "pack": self.pack,
            "pack_label": self.pack_label,
            "entry": self.entry,
            "files": self.files,
            "bytes": self.bytes,
        })
    }
}

/// 把探测结果附加到站点 JSON 的 `site_info` 字段。
pub fn attach(mut value: Value, info: &SiteInfo) -> Value {
    if let Some(obj) = value.as_object_mut() {
        obj.insert("site_info".to_owned(), info.to_json());
    }
    value
}

/// 外链站点（不托管静态文件）的固定结论。
fn external() -> SiteInfo {
    SiteInfo::new(
        "external",
        "外部链接",
        "external",
        "由目标站点提供服务",
        "supported",
        "支持",
    )
    .with_detail("仅做入口跳转，不由 OneSite 托管页面")
}

/// 探测单个站点。
///
/// `slug` 为空表示该站点没有绑定静态托管；否则在 `sites_dir/<slug>` 下扫描。
pub fn probe(sites_dir: &Path, slug: &str, index_file: &str) -> SiteInfo {
    let slug = slug.trim();
    if slug.is_empty() || slug == "0" {
        return external();
    }
    let root = sites_dir.join(slug);
    if !root.is_dir() {
        let mut info = SiteInfo::new(
            "missing",
            "托管目录缺失",
            "no_dir",
            "无法运行",
            "unsupported",
            "不支持",
        );
        info.detail = format!("未找到托管目录 sites/{slug}，请重新导入");
        return info;
    }

    let scan = Scan::run(&root, index_file);
    let mut info = classify(&scan, index_file);
    info.files = scan.files as i64;
    info.bytes = scan.bytes as i64;
    info.entry = scan.entry.clone();
    info
}

/// 一次有界扫描的产物。
struct Scan {
    /// 相对路径（小写、统一 `/` 分隔）。
    paths: HashSet<String>,
    files: usize,
    bytes: u64,
    /// 入口文件相对路径（若存在）。
    entry: Option<String>,
    /// 入口文件头部内容（小写）。
    head: String,
    /// 扫描是否被条目上限截断。
    truncated: bool,
}

impl Scan {
    fn run(root: &Path, index_file: &str) -> Self {
        let mut scan = Self {
            paths: HashSet::new(),
            files: 0,
            bytes: 0,
            entry: None,
            head: String::new(),
            truncated: false,
        };
        let mut queue: Vec<(std::path::PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
        let mut visited = 0usize;
        while let Some((dir, depth)) = queue.pop() {
            if visited >= MAX_SCAN_ENTRIES {
                scan.truncated = true;
                break;
            }
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for item in entries.flatten() {
                visited += 1;
                if visited >= MAX_SCAN_ENTRIES {
                    scan.truncated = true;
                    break;
                }
                let name = item.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    continue;
                }
                let path = item.path();
                let Ok(meta) = item.metadata() else {
                    continue;
                };
                if meta.is_dir() {
                    if depth < MAX_SCAN_DEPTH {
                        queue.push((path, depth + 1));
                    }
                    continue;
                }
                scan.files += 1;
                scan.bytes += meta.len();
                if let Ok(rel) = path.strip_prefix(root) {
                    let rel = rel
                        .to_string_lossy()
                        .replace('\\', "/")
                        .to_ascii_lowercase();
                    if rel == index_file.to_ascii_lowercase() && scan.entry.is_none() {
                        scan.entry = Some(rel.clone());
                        scan.head = read_head(&path);
                    }
                    scan.paths.insert(rel);
                }
            }
        }
        scan
    }

    fn any(&self, needle: &str) -> bool {
        self.paths.iter().any(|path| path.contains(needle))
    }

    /// 顶层目录是否存在（用「有以 `dir/` 开头但没有更深层同名文件」近似）。
    fn has_dir(&self, dir: &str) -> bool {
        let dir = format!("{}/", dir.to_ascii_lowercase());
        self.paths.iter().any(|path| path.starts_with(&dir))
    }
}

fn read_head(path: &Path) -> String {
    let Ok(bytes) = fs::read(path) else {
        return String::new();
    };
    let slice = &bytes[..bytes.len().min(MAX_HEAD_BYTES)];
    String::from_utf8_lossy(slice).to_ascii_lowercase()
}

/// 依据扫描结果给出性质 / 运行 / 支持结论。
fn classify(scan: &Scan, index_file: &str) -> SiteInfo {
    let entry_missing = scan.entry.is_none();
    let pack = detect_pack(scan);
    let source_like = entry_missing && looks_like_source_tree(scan);
    let entry_is_source = scan.head.contains("%base_url%")
        || scan.head.contains("src=\"/src/")
        || scan.head.contains("src='./src/")
        || scan.head.contains(".tsx\"")
        || scan.head.contains(".jsx\"");

    let mut info;

    if entry_missing && source_like {
        info = SiteInfo::new(
            "source",
            "前端源码工程",
            "client_build",
            "浏览器端构建",
            "partial",
            "浏览器端可运行",
        );
        info.detail =
            "目录里是未构建的前端源码（含 src/ 与配置文件）：服务器不装 Node，访问时由浏览器现场转译打包，依赖走 CDN"
                .to_owned();
    } else if entry_missing && scan.files == 0 {
        info = SiteInfo::new(
            "empty",
            "空目录",
            "empty",
            "无内容",
            "unsupported",
            "不支持",
        );
        info.detail = "托管目录为空，请重新导入资源包".to_owned();
    } else if entry_missing {
        let nested = nested_html(scan);
        info = SiteInfo::new(
            "static",
            "静态资源包",
            "no_entry",
            "缺少入口文件",
            "partial",
            "部分支持",
        );
        info.detail = match nested {
            Some(path) => {
                format!("站点根下没有 {index_file}，但 {path} 存在；建议把该目录内容放回站点根")
            }
            None => format!("站点根下没有 {index_file}，也没有可用的 html 页面"),
        };
    } else if entry_is_source {
        info = SiteInfo::new(
            "source",
            "前端源码工程",
            "client_build",
            "浏览器端构建",
            "partial",
            "浏览器端可运行",
        );
        info.detail =
            "入口页面引用的是前端源码（Vite / TypeScript / JSX）：访问时由浏览器用 esbuild-wasm 现场转译打包，无需服务器构建"
                .to_owned();
    } else {
        let (kind, kind_label) = if is_app_pack(pack.0) {
            ("app", "单页应用（框架产物）")
        } else if scan.has_dir("assets") || scan.has_dir("static") || scan.has_dir("_next") {
            ("spa", "单页应用")
        } else if html_count(scan) > 1 {
            ("multipage", "多页静态站")
        } else {
            ("static", "单页静态站")
        };
        info = SiteInfo::new(kind, kind_label, "serving", "可运行", "supported", "支持");
        if scan.truncated {
            info.detail = "目录较大，探测只覆盖前若干条目，结论按已扫描部分给出".to_owned();
        }
    }

    info.pack = pack.0.to_owned();
    info.pack_label = pack.1.to_owned();
    // 有服务端运行时依赖的包，即便有入口也不能算「支持」，避免误判为可运行。
    if info.support == "supported" {
        if let Some((support, label)) = pack_support(&info.pack) {
            info.support = support.to_owned();
            info.support_label = label.to_owned();
        }
    }
    if !info.pack.is_empty() && info.detail.is_empty() && needs_note(&info.pack) {
        info.detail = pack_note(&info.pack).to_owned();
    }
    info
}

fn html_count(scan: &Scan) -> usize {
    scan.paths
        .iter()
        .filter(|path| path.ends_with(".html") || path.ends_with(".htm"))
        .count()
}

/// 找根层之外的 html，用于提示入口位置不对。
fn nested_html(scan: &Scan) -> Option<String> {
    let mut hits: Vec<&String> = scan
        .paths
        .iter()
        .filter(|path| {
            (path.ends_with("/index.html") || path.ends_with("/index.htm")) && path.contains('/')
        })
        .collect();
    hits.sort();
    hits.first().map(|path| (*path).clone())
}

/// 目录里像不像未构建的前端工程。
fn looks_like_source_tree(scan: &Scan) -> bool {
    let has_src = scan.has_dir("src") || scan.has_dir("app") || scan.has_dir("pages");
    let has_manifest = scan
        .paths
        .iter()
        .any(|path| path == "package.json" || path.ends_with("/package.json"));
    let has_config = scan.paths.iter().any(|path| {
        let name = path.rsplit('/').next().unwrap_or(path);
        name.starts_with("vite.config")
            || name.starts_with("next.config")
            || name.starts_with("nuxt.config")
            || name.starts_with("astro.config")
            || name.starts_with("svelte.config")
            || name.starts_with("webpack.config")
            || name.starts_with("tsconfig")
    });
    has_config || (has_src && has_manifest)
}

/// 识别资源包类型：返回（小写标识，中文标签）。
///
/// 判定顺序遵循「越具体越靠前」：游戏引擎与文档站的指纹放在框架兜底与 `.wasm` 兜底之前，
/// 否则 Vite/WebAssembly 这类宽泛特征会把它们全部吞掉。
fn detect_pack(scan: &Scan) -> (&'static str, &'static str) {
    let head = scan.head.as_str();

    // —— 前端框架产物 ——
    if scan.has_dir("_next") || head.contains("/_next/static") {
        return ("next", "Next.js 产物");
    }
    if scan.has_dir("_nuxt") || head.contains("/_nuxt/") {
        return ("nuxt", "Nuxt 产物");
    }
    if scan.has_dir("_app/immutable") || head.contains("/_app/immutable") {
        return ("sveltekit", "SvelteKit 产物");
    }
    if scan.has_dir("_astro") || head.contains("/_astro/") {
        return ("astro", "Astro 产物");
    }
    if scan.has_dir("page-data") || head.contains("/page-data/") {
        return ("gatsby", "Gatsby 产物");
    }

    // —— H5 游戏引擎与运行时 ——
    if scan.any("unityloader.js") || scan.any(".data.unityweb") || scan.any("build/unity") {
        return ("unity", "Unity WebGL 应用");
    }
    if head.contains("cocos")
        || scan.any("cocos-js/")
        || (scan.any("application.js")
            && (scan.any("assets/internal") || scan.any("src/settings.json")))
    {
        return ("cocos", "Cocos Creator 游戏");
    }
    if scan.any("c3runtime.js") || scan.any("workermain.js") {
        return ("construct", "Construct 游戏");
    }
    if scan.any("gdjs/") || scan.any("gd.js") {
        return ("gdevelop", "GDevelop 游戏");
    }
    if scan.any("laya.min.js") || scan.any("laya.js") || scan.any("fileconfig.json") {
        return ("layaair", "LayaAir 游戏");
    }
    if scan.any("egret.min.js") || scan.any("egret.js") || scan.any("libs/egret") {
        return ("egret", "Egret 游戏");
    }
    if scan.any("rpg_core.js") || scan.any("rpg_managers.js") || scan.any("data/system.json") {
        return ("rpgmaker", "RPG Maker 游戏");
    }
    if scan.any("renpy/") || head.contains("renpy") || scan.any("renpy.js") {
        return ("renpy", "Ren'Py Web 视觉小说");
    }
    if scan.any("emulator.min.js") || scan.any("emulatorjs") {
        return ("emulatorjs", "EmulatorJS 模拟器");
    }
    if scan.any("ruffle.js") || scan.any(".swf") {
        return ("ruffle", "Ruffle Flash 播放器");
    }
    if scan.any(".pck") || head.contains("godot") {
        return ("godot", "Godot 引擎导出");
    }

    // —— 图形与游戏库产物 ——
    if scan.any("playcanvas") {
        return ("playcanvas", "PlayCanvas 应用");
    }
    if scan.any("babylon.js") || scan.any("babylon.max.js") {
        return ("babylon", "Babylon.js 3D 应用");
    }
    if scan.any("three.min.js") || scan.any("three.module.js") || scan.any("three.core.js") {
        return ("three", "Three.js 3D 应用");
    }
    if scan.any("phaser.min.js") || scan.any("phaser.js") || scan.any("phaser-arcade") {
        return ("phaser", "Phaser 游戏");
    }
    if scan.any("pixi.min.js") || scan.any("pixi.js") || scan.any("pixi.mjs") {
        return ("pixi", "PixiJS 应用");
    }

    // —— 文档站与知识库导出 ——
    if scan.any("site_libs/") {
        return ("quarto", "Quarto 站点");
    }
    if scan.any("_sources/") && (scan.any("_static/") || scan.any("_sphinx")) {
        return ("jupyterbook", "Jupyter Book");
    }
    if scan.any("_static/") && (scan.any("objects.inv") || scan.any("searchindex.js")) {
        return ("sphinx", "Sphinx 文档");
    }
    if scan.any("book.js") && scan.any("searchindex.js") {
        return ("mdbook", "mdBook 文档");
    }
    if head.contains("docsify") || scan.any("docsify.min.js") {
        return ("docsify", "Docsify 文档");
    }
    if head.contains("vitepress") || (scan.has_dir("assets/chunks") && scan.any("vp-")) {
        return ("vitepress", "VitePress 文档");
    }
    if scan.any("docusaurus") || head.contains("docusaurus") {
        return ("docusaurus", "Docusaurus 文档");
    }
    if scan.any("gitbook/") || scan.any("_book/") {
        return ("gitbook", "GitBook 文档");
    }
    if scan.any("/_files/") || scan.any("notion") {
        return ("notion", "Notion 导出");
    }
    if head.contains("reveal.js") || scan.any("dist/reveal") {
        return ("reveal", "reveal.js 演示文档");
    }
    if head.contains("hexo") {
        return ("hexo", "Hexo 站点");
    }
    if head.contains("jekyll") {
        return ("jekyll", "Jekyll 站点");
    }
    if head.contains("hugo") {
        return ("hugo", "Hugo 站点");
    }
    if head.contains("vuepress") {
        return ("vuepress", "VuePress 文档");
    }
    if head.contains("mkdocs") {
        return ("mkdocs", "MkDocs 文档");
    }

    // —— 需要服务端运行时的应用（静态导出不完整） ——
    if scan.any("_stcore/") || head.contains("streamlit") {
        return ("streamlit", "Streamlit 应用");
    }
    if scan.any("dash_renderer") || scan.any("_dash-layout") {
        return ("dash", "Dash 应用");
    }
    if head.contains("shiny") && scan.any("shared/") {
        return ("shiny", "Shiny 应用");
    }
    if scan.any("_observablehq/") || head.contains("observablehq") {
        return ("observable", "Observable 笔记本");
    }

    // —— 纯前端可视化 / 图表库（手写静态站的主力技术栈）——
    if scan.any("echarts.min.js") || scan.any("echarts.js") || head.contains("echarts") {
        return ("echarts", "ECharts 可视化");
    }
    if scan.any("leaflet.js") || scan.any("leaflet-src.js") || head.contains("leaflet") {
        return ("leaflet", "Leaflet 地图");
    }
    if scan.any("maplibre") || scan.any("mapbox-gl") {
        return ("maplibre", "MapLibre / Mapbox 地图");
    }
    if scan.any("d3.v") || scan.any("d3.min.js") || head.contains("d3js.org") {
        return ("d3", "D3 数据可视化");
    }
    if scan.any("chart.umd") || scan.any("chart.min.js") {
        return ("chartjs", "Chart.js 图表");
    }
    // —— 轻量前端增强（几乎无构建产物特征）——
    if head.contains("alpinejs") || scan.any("alpinejs") {
        return ("alpine", "Alpine.js 站点");
    }
    if head.contains("htmx") || scan.any("htmx.min.js") {
        return ("htmx", "htmx 站点");
    }

    // —— 通用兜底 ——
    if scan.any("flutter.js") || scan.any("main.dart.js") {
        return ("flutter", "Flutter Web 应用");
    }
    if scan.any("_framework/blazor.boot.json") {
        return ("blazor", "Blazor WebAssembly 应用");
    }
    if scan.any("pyodide.js") {
        return ("pyodide", "Pyodide（浏览器内 Python）");
    }
    if scan.any("pdf.worker.js") || scan.any("viewer.html") {
        return ("pdfjs", "PDF.js 阅读器");
    }
    if scan.any("index-") && head.contains("type=\"module\"") && scan.has_dir("assets") {
        return ("vite", "Vite 产物");
    }
    if scan.any(".wasm") {
        return ("wasm", "WebAssembly 应用");
    }
    ("", "")
}

/// 框架 / 引擎产物：性质归为「单页应用（框架产物）」。
fn is_app_pack(pack: &str) -> bool {
    matches!(
        pack,
        "next"
            | "nuxt"
            | "sveltekit"
            | "astro"
            | "gatsby"
            | "vite"
            | "vitepress"
            | "flutter"
            | "unity"
            | "cocos"
            | "construct"
            | "gdevelop"
            | "layaair"
            | "egret"
            | "rpgmaker"
            | "renpy"
            | "emulatorjs"
            | "godot"
            | "playcanvas"
            | "babylon"
            | "three"
            | "phaser"
            | "pixi"
            | "streamlit"
            | "dash"
            | "shiny"
            | "observable"
            | "blazor"
    )
}

/// 这些包类型需要额外条件或存在兼容性注意点，列表里给一句说明。
fn needs_note(pack: &str) -> bool {
    !pack_note(pack).is_empty()
}

/// 需要降低支持等级（静态托管跑不完整）的包类型。
fn pack_support(pack: &str) -> Option<(&'static str, &'static str)> {
    match pack {
        "streamlit" | "dash" | "shiny" => Some(("partial", "部分支持")),
        _ => None,
    }
}

fn pack_note(pack: &str) -> &'static str {
    match pack {
        "wasm" | "flutter" | "blazor" | "pyodide" => {
            "依赖 WebAssembly，需浏览器支持且 MIME 正确（OneSite 已内置 application/wasm）"
        }
        "unity" => {
            "Unity WebGL 依赖 WebAssembly 与 Brotli 预压缩资源，体积大、首次加载慢；多线程包需开启跨源隔离"
        }
        "godot" => "Godot 导出依赖 WebGL2 与 .pck 资源包，资源已按 octet-stream 下发",
        "renpy" => "Ren'Py Web 依赖 WebAssembly 与跨源隔离（COOP/COEP），建议在托管设置中开启",
        "emulatorjs" => "模拟器多线程核心依赖跨源隔离（COOP/COEP），单线程核心可直接运行",
        "cocos" | "construct" | "gdevelop" | "layaair" | "egret" | "rpgmaker" => {
            "H5 游戏资源包，二进制资源按 octet-stream 下发；若白屏请检查资源路径大小写与子目录入口"
        }
        "phaser" | "pixi" | "three" | "babylon" | "playcanvas" => {
            "基于 WebGL 的 H5 应用，无服务端依赖，可直接运行"
        }
        "echarts" | "d3" | "chartjs" => "纯前端图表库渲染，图表数据随包携带，可离线浏览",
        "leaflet" | "maplibre" => {
            "地图库依赖瓦片底图：包内自带瓦片可离线浏览，使用在线底图时无网络会显示空白底图"
        }
        "alpine" | "htmx" => "轻量前端增强脚本，直接由静态资源驱动页面交互",
        "ruffle" => "Ruffle 在浏览器内运行 Flash 内容，需 ruffle.js 与 .swf 同目录",
        "next" | "nuxt" | "sveltekit" | "astro" | "gatsby" | "vite" | "vitepress" => {
            "前端构建产物，路由与静态资源前缀已按站点前缀改写；如出现 404 请确认导出时使用了相对路径（base: './'）"
        }
        "streamlit" => "Streamlit 静态导出缺少服务端运行时，交互功能不可用",
        "dash" => "Dash 静态导出需要 Python 服务端回调，静态托管只能展示外壳",
        "shiny" => "Shiny 应用依赖 R/Python 服务端会话，静态托管只能展示外壳",
        "notion" => "Notion 导出页面为多个 html + _files 资源目录，相对链接可直接访问",
        "reveal" => "reveal.js 演示文档为纯静态资源，可直接放映",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_root(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("onesite-siteinfo-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("创建临时目录");
        root
    }

    fn write(path: &Path, body: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("创建父目录");
        }
        fs::write(path, body).expect("写文件");
    }

    #[test]
    fn external_site_without_slug() {
        let info = probe(Path::new("/nonexistent"), "", "index.html");
        assert_eq!(info.kind, "external");
        assert_eq!(info.support, "supported");
    }

    #[test]
    fn missing_dir_is_unsupported() {
        let root = temp_root("missing");
        let info = probe(&root, "demo", "index.html");
        assert_eq!(info.kind, "missing");
        assert_eq!(info.support, "unsupported");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn plain_static_site_is_supported() {
        let root = temp_root("static");
        write(&root.join("demo/index.html"), "<h1>hi</h1>");
        write(&root.join("demo/app.css"), "body{}");
        let info = probe(&root, "demo", "index.html");
        assert_eq!(info.kind, "static");
        assert_eq!(info.runtime, "serving");
        assert_eq!(info.support, "supported");
        assert_eq!(info.files, 2);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn vite_product_is_detected_as_spa() {
        let root = temp_root("vite");
        write(
            &root.join("demo/index.html"),
            "<script type=\"module\" src=\"/s/demo/assets/index-abc.js\"></script>",
        );
        write(&root.join("demo/assets/index-abc.js"), "console.log(1)");
        let info = probe(&root, "demo", "index.html");
        assert_eq!(info.pack, "vite");
        assert_eq!(info.kind, "app");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn source_project_is_client_build() {
        let root = temp_root("source");
        write(&root.join("demo/package.json"), "{}");
        write(&root.join("demo/vite.config.ts"), "export default {}");
        write(&root.join("demo/src/main.tsx"), "console.log(1)");
        let info = probe(&root, "demo", "index.html");
        assert_eq!(info.kind, "source");
        assert_eq!(info.runtime, "client_build");
        assert_eq!(info.support, "partial");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn source_entry_is_client_build() {
        let root = temp_root("source-entry");
        write(
            &root.join("demo/index.html"),
            "<script type=\"module\" src=\"/src/main.tsx\"></script>",
        );
        let info = probe(&root, "demo", "index.html");
        assert_eq!(info.runtime, "client_build");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn nested_entry_is_partial() {
        let root = temp_root("nested");
        write(&root.join("demo/visualization/index.html"), "<h1>hi</h1>");
        let info = probe(&root, "demo", "index.html");
        assert_eq!(info.runtime, "no_entry");
        assert_eq!(info.support, "partial");
        assert!(info.detail.contains("visualization/index.html"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cocos_game_pack_is_app() {
        let root = temp_root("cocos");
        write(
            &root.join("demo/index.html"),
            "<canvas id=\"GameCanvas\"></canvas>\n<script src=\"src/settings.json\"></script>",
        );
        write(&root.join("demo/application.js"), "cc.game.run()");
        write(&root.join("demo/assets/internal/config.json"), "{}");
        let info = probe(&root, "demo", "index.html");
        assert_eq!(info.pack, "cocos");
        assert_eq!(info.kind, "app");
        assert_eq!(info.support, "supported");
        assert!(!info.detail.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn unity_pack_gets_note() {
        let root = temp_root("unity");
        write(
            &root.join("demo/index.html"),
            "<script src=\"build/unity.loader.js\"></script>",
        );
        write(&root.join("demo/build/unity.data.unityweb"), "data");
        let info = probe(&root, "demo", "index.html");
        assert_eq!(info.pack, "unity");
        assert!(info.detail.contains("WebAssembly"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn streamlit_export_is_partial() {
        let root = temp_root("streamlit");
        write(
            &root.join("demo/index.html"),
            "<title>Streamlit</title><script src=\"_stcore/static/js/index.js\"></script>",
        );
        write(
            &root.join("demo/_stcore/static/js/index.js"),
            "console.log(1)",
        );
        let info = probe(&root, "demo", "index.html");
        assert_eq!(info.pack, "streamlit");
        assert_eq!(info.support, "partial");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn phaser_game_is_detected_before_generic_wasm() {
        let root = temp_root("phaser");
        write(
            &root.join("demo/index.html"),
            "<script src=\"phaser.min.js\"></script><script src=\"assets/index-hash.js\"></script>",
        );
        write(&root.join("demo/phaser.min.js"), "x");
        write(&root.join("demo/assets/index-hash.js"), "x");
        let info = probe(&root, "demo", "index.html");
        assert_eq!(info.pack, "phaser");
        assert_eq!(info.kind, "app");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn wasm_pack_gets_note() {
        let root = temp_root("wasm");
        write(&root.join("demo/index.html"), "<h1>hi</h1>");
        write(&root.join("demo/game.wasm"), "wasm");
        let info = probe(&root, "demo", "index.html");
        assert_eq!(info.pack, "wasm");
        assert!(!info.detail.is_empty());
        let _ = fs::remove_dir_all(&root);
    }
}
