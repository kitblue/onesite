//! 站点技术指纹：扫描托管目录，识别页面用的语言、框架、数据库、HTML 标准等特征。
//!
//! 用途是给导航详情页补一栏「技术信息」，让人一眼看出这个站是纯静态 HTML、
//! 还是 Vue/React 打包的 SPA、有没有后端语言与数据库。
//!
//! 两条设计约束：
//!
//! - **只读、有界**：遍历条数、深度、单文件读取量都有上限，畸形目录不会把请求拖死；
//! - **按指纹缓存**：目录的文件数/总字节/最新修改时间拼成 `digest` 存进 `site_tech`，
//!   目录没动过就直接用缓存，避免每次打开详情页都重扫一遍。
//!
//! 探测结论是「证据 + 结论」成对的标签，前端不用再推导，也方便排查误判。

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::state::AppState;
use crate::store::{Db, DbResultExt};

/// 单次扫描最多统计的文件/目录条数，超出后停止深入（只影响精度，不影响正确性）。
const MAX_ENTRIES: usize = 6000;
/// 相对路径层级上限，`assets/js/chunk-1.js` 这类三层足够，再深的多半是依赖目录。
const MAX_DEPTH: usize = 4;
/// 单个文本文件读取上限（index.html / package.json 正常都在几十 KB）。
const MAX_TEXT_BYTES: u64 = 512 * 1024;
/// 配置类文件只需看开头这几 KB 的关键字。
const MAX_SNIFF_BYTES: u64 = 16 * 1024;
/// 跳过这些目录：版本库与压缩包自带的元数据目录，不含任何页面线索。
const SKIP_DIRS: &[&str] = &[".git", ".svn", "__MACOSX", ".DS_Store", "node_modules"];

/// 一条技术特征。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TechTag {
    /// 分类：`language` / `framework` / `build` / `database` / `standard` / `feature` / `kind`
    pub group: String,
    /// 展示名，如 `Vue 3`、`SQLite`、`HTML5`
    pub label: String,
    /// 判定依据，如 `package.json: vue`，便于人工复核
    pub evidence: String,
}

impl TechTag {
    fn new(group: &str, label: impl Into<String>, evidence: impl Into<String>) -> Self {
        Self {
            group: group.to_owned(),
            label: label.into(),
            evidence: evidence.into(),
        }
    }
}

/* ---------------- 目录扫描 ---------------- */

/// 扫描过程中收集到的素材：路径清单 + 少量关键文件内容。
#[derive(Default)]
struct Scan {
    /// 小写相对路径 → 原始文件名（用于后缀判定）
    files: BTreeMap<String, String>,
    /// 目录下 html 文件数量（含一层子目录）
    html_files: Vec<String>,
    /// 根目录（或一层）index.html 的正文
    index_html: String,
    /// package.json 全文（可能有多个，按路径排序取第一个有效的）
    package_json: String,
    /// 配置文件里嗅探到的关键字来源：`文件名: 内容`
    config_hits: Vec<(String, String)>,
    /// zip 里带的 SQL 脚本
    sql_files: Vec<String>,
    /// 是否达到遍历上限
    truncated: bool,
}

impl Scan {
    /// 是否存在指定后缀的文件（不含点）。
    fn has_ext(&self, ext: &str) -> Option<&str> {
        let suffix = format!(".{ext}");
        self.files
            .iter()
            .find(|(path, _)| path.ends_with(&suffix))
            .map(|(path, _)| path.as_str())
    }

    /// 是否存在文件名恰好等于 `name` 的文件（任意层级）。
    fn find_name(&self, name: &str) -> Option<&str> {
        self.files
            .iter()
            .find(|(path, _)| path.rsplit('/').next() == Some(name))
            .map(|(path, _)| path.as_str())
    }

    /// 所有路径拼起来的可搜索文本，用于判断引用了哪个库。
    fn joined_paths(&self) -> String {
        self.files.keys().cloned().collect::<Vec<_>>().join("\n")
    }
}

/// 读文本文件头部，读不到就当空串（文件被删、权限不足都不影响探测）。
fn read_head(path: &Path, limit: u64) -> String {
    let Ok(meta) = std::fs::metadata(path) else {
        return String::new();
    };
    if !meta.is_file() {
        return String::new();
    }
    let take = meta.len().min(limit);
    let Ok(bytes) = std::fs::read(path) else {
        return String::new();
    };
    let slice = &bytes[..bytes.len().min(take as usize)];
    String::from_utf8_lossy(slice).to_string()
}

/// 递归收集目录线索。所有上限都在这里兜住。
fn scan_dir(root: &Path) -> Scan {
    let mut scan = Scan::default();
    let mut queue: Vec<(PathBuf, String, usize)> = vec![(root.to_path_buf(), String::new(), 0)];
    let mut seen = 0usize;

    while let Some((dir, prefix, depth)) = queue.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                scan.truncated = true;
                break;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                if depth < MAX_DEPTH && !SKIP_DIRS.contains(&name.as_str()) {
                    queue.push((path, rel, depth + 1));
                }
                continue;
            }
            if !meta.is_file() {
                continue;
            }

            let lower = rel.to_lowercase();
            scan.files.insert(lower.clone(), name.clone());

            if lower.ends_with(".html") || lower.ends_with(".htm") {
                scan.html_files.push(lower.clone());
                let is_index = matches!(
                    lower.as_str(),
                    "index.html" | "index.htm" | "dist/index.html" | "public/index.html"
                );
                if is_index && scan.index_html.len() < MAX_TEXT_BYTES as usize {
                    scan.index_html = read_head(&path, MAX_TEXT_BYTES);
                }
            }
            if lower.ends_with("package.json") && scan.package_json.is_empty() {
                scan.package_json = read_head(&path, MAX_TEXT_BYTES);
            }
            if lower.ends_with(".sql") && scan.sql_files.len() < 8 {
                scan.sql_files.push(lower.clone());
            }
            // 配置类文件只嗅探关键字，决定后端语言与数据库类型。
            let sniff = matches!(
                name.to_ascii_lowercase().as_str(),
                ".env"
                    | ".env.local"
                    | "config.php"
                    | "config.inc.php"
                    | "wp-config.php"
                    | "configuration.php"
                    | "config.js"
                    | "config.json"
                    | "appsettings.json"
                    | "application.yml"
                    | "application.yaml"
                    | "docker-compose.yml"
                    | "docker-compose.yaml"
            );
            if sniff && scan.config_hits.len() < 12 {
                let text = read_head(&path, MAX_SNIFF_BYTES).to_lowercase();
                scan.config_hits.push((lower.clone(), text));
            }
        }
        if scan.truncated {
            break;
        }
    }

    scan
}

/// 目录指纹：文件数 + 总字节 + 最新 mtime。任一项变化都视为需要重扫。
fn digest_of(root: &Path) -> String {
    let mut queue: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    let mut count: u64 = 0;
    let mut bytes: u64 = 0;
    let mut newest: u64 = 0;
    let mut seen = 0usize;

    while let Some((dir, depth)) = queue.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                break;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                if depth < MAX_DEPTH
                    && !SKIP_DIRS.contains(&entry.file_name().to_string_lossy().as_ref())
                {
                    queue.push((entry.path(), depth + 1));
                }
                continue;
            }
            count += 1;
            bytes = bytes.saturating_add(meta.len());
            if let Ok(modified) = meta.modified() {
                if let Ok(epoch) = modified.duration_since(std::time::UNIX_EPOCH) {
                    newest = newest.max(epoch.as_secs());
                }
            }
        }
    }

    let mut hasher = DefaultHasher::new();
    (count, bytes, newest, seen as u64).hash(&mut hasher);
    format!("{:x}-{count}-{bytes}-{newest}", hasher.finish())
}

/* ---------------- 特征判定 ---------------- */

/// 前端框架的信号词：`(匹配词, 展示名)`，按 `package.json` 依赖名与页面引用两种形态命中。
const FRAMEWORKS: &[(&str, &str)] = &[
    ("nuxt", "Nuxt"),
    ("next", "Next.js"),
    ("@sveltejs/kit", "SvelteKit"),
    ("svelte", "Svelte"),
    ("astro", "Astro"),
    ("solid-js", "Solid"),
    ("vue", "Vue"),
    ("react", "React"),
    ("preact", "Preact"),
    ("alpinejs", "Alpine.js"),
    ("ember-source", "Ember"),
    ("angular", "Angular"),
    ("lit", "Lit"),
    ("stimulus", "Stimulus"),
    // H5 游戏引擎与浏览器内应用框架：这类包往往没有显式框架依赖，只能靠引擎特征词命中。
    ("cocos", "Cocos Creator"),
    ("egret", "Egret"),
    ("laya", "LayaAir"),
    ("phaser", "Phaser"),
    ("pixi", "PixiJS"),
    ("babylon", "Babylon.js"),
    ("playcanvas", "PlayCanvas"),
    ("godot", "Godot"),
    ("unityloader", "Unity WebGL"),
    ("renpy", "Ren'Py"),
    ("rpg_core", "RPG Maker"),
    ("emulatorjs", "EmulatorJS"),
    ("ruffle", "Ruffle"),
    ("streamlit", "Streamlit"),
    ("dash_renderer", "Dash"),
    ("pyodide", "Pyodide"),
];

/// 页面里常见的可视化/工具库，地图站、历史图谱站基本都会用到其中之一。
const LIBRARIES: &[(&str, &str)] = &[
    ("leaflet", "Leaflet"),
    ("maplibre", "MapLibre GL"),
    ("mapbox-gl", "Mapbox GL"),
    ("openlayers", "OpenLayers"),
    ("ol.js", "OpenLayers"),
    ("cesium", "Cesium"),
    ("three", "Three.js"),
    ("echarts", "ECharts"),
    ("d3", "D3.js"),
    ("chart.js", "Chart.js"),
    ("highcharts", "Highcharts"),
    ("plotly", "Plotly"),
    ("jquery", "jQuery"),
    ("bootstrap", "Bootstrap"),
    ("tailwind", "Tailwind CSS"),
    ("animate.css", "Animate.css"),
    ("aos", "AOS"),
    ("swiper", "Swiper"),
    ("gsap", "GSAP"),
    ("marked", "Marked"),
    ("katex", "KaTeX"),
    ("mathjax", "MathJax"),
    // 3D / 游戏 / 数据可视化 / 多媒体运行时：静态资源包里高频出现。
    ("babylon", "Babylon.js"),
    ("playcanvas", "PlayCanvas"),
    ("pmtiles", "PMTiles"),
    ("deck.gl", "deck.gl"),
    ("duckdb", "DuckDB-WASM"),
    ("onnxruntime", "ONNX Runtime Web"),
    ("transformers", "Transformers.js"),
    ("tensorflow", "TensorFlow.js"),
    ("pdf.worker", "PDF.js"),
    ("reveal.js", "reveal.js"),
    ("hls.js", "hls.js"),
    ("howler", "Howler.js"),
    ("mermaid", "Mermaid"),
    ("lodash", "Lodash"),
    ("font-awesome", "Font Awesome"),
    ("anime.js", "anime.js"),
];

/// 数据库关键字：配置片段里出现即认定（顺序有讲究，mysql 先于 sql 之类不存在的重叠）。
const DATABASES: &[(&str, &str)] = &[
    ("postgres", "PostgreSQL"),
    ("pgsql", "PostgreSQL"),
    ("mysql", "MySQL"),
    ("mariadb", "MariaDB"),
    ("mongodb", "MongoDB"),
    ("mongo", "MongoDB"),
    ("sqlite", "SQLite"),
    ("redis", "Redis"),
    ("sqlserver", "SQL Server"),
    ("oracle", "Oracle"),
    ("clickhouse", "ClickHouse"),
];

/// 后端语言的判定依据：后缀与特征文件名。
fn detect_languages(scan: &Scan, tags: &mut Vec<TechTag>) {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut push = |lang: &'static str, evidence: String, seen: &mut BTreeSet<&'static str>| {
        if seen.insert(lang) {
            tags.push(TechTag::new("language", lang, evidence));
        }
    };

    if let Some(path) = scan.has_ext("php") {
        push("PHP", path.to_owned(), &mut seen);
    }
    if let Some(path) = scan.has_ext("aspx").or_else(|| scan.has_ext("asp")) {
        push("ASP.NET", path.to_owned(), &mut seen);
    }
    if let Some(path) = scan.has_ext("jsp").or_else(|| scan.has_ext("java")) {
        push("Java", path.to_owned(), &mut seen);
    }
    if let Some(path) = scan.has_ext("py") {
        push("Python", path.to_owned(), &mut seen);
    }
    if let Some(path) = scan.has_ext("rb") {
        push("Ruby", path.to_owned(), &mut seen);
    }
    if scan.find_name("go.mod").is_some() {
        push("Go", "go.mod".to_owned(), &mut seen);
    }
    if scan.find_name("cargo.toml").is_some() {
        push("Rust", "Cargo.toml".to_owned(), &mut seen);
    }
    if let Some(path) = scan.has_ext("ts").or_else(|| scan.has_ext("tsx")) {
        push("TypeScript", path.to_owned(), &mut seen);
    }

    // 一个后端语言都没命中，说明是纯前端产物，把这条也明确写出来。
    if seen.is_empty() {
        if let Some(path) = scan.has_ext("js") {
            tags.push(TechTag::new("language", "JavaScript", path.to_owned()));
        } else if let Some(path) = scan.has_ext("css") {
            tags.push(TechTag::new("language", "HTML + CSS", path.to_owned()));
        }
    }
}

fn detect_frameworks(scan: &Scan, tags: &mut Vec<TechTag>) {
    let deps = scan.package_json.to_lowercase();
    let html = scan.index_html.to_lowercase();
    let mut seen: BTreeSet<&str> = BTreeSet::new();

    for (needle, label) in FRAMEWORKS {
        if seen.contains(label) {
            continue;
        }
        let in_pkg = !deps.is_empty() && deps.contains(&format!("\"{needle}\""));
        let in_html = html.contains(needle);
        if !in_pkg && !in_html {
            continue;
        }
        seen.insert(label);
        let evidence = if in_pkg {
            format!("package.json 依赖 {needle}")
        } else {
            format!("index.html 引用 {needle}")
        };
        tags.push(TechTag::new("framework", *label, evidence));
    }

    // 构建工具单独归类，避免和前端框架混在一起显示。
    if deps.contains("\"vite\"") {
        tags.push(TechTag::new("build", "Vite", "package.json 依赖 vite"));
    } else if deps.contains("\"webpack\"") {
        tags.push(TechTag::new(
            "build",
            "webpack",
            "package.json 依赖 webpack",
        ));
    } else if deps.contains("\"parcel\"") {
        tags.push(TechTag::new("build", "Parcel", "package.json 依赖 parcel"));
    } else if deps.contains("\"rollup\"") {
        tags.push(TechTag::new("build", "Rollup", "package.json 依赖 rollup"));
    }

    // 资源路径带内容哈希（app.4f7c1a.js）是打包产物的典型特征。
    let hashed = scan
        .files
        .keys()
        .find(|path| is_hashed_asset(path))
        .cloned();
    if let Some(path) = hashed {
        tags.push(TechTag::new(
            "build",
            "构建产物",
            format!("文件名带内容哈希：{path}"),
        ));
    }
}

/// `xxx.4f7c1a9e.js` 这种 6~12 位十六进制短哈希。
fn is_hashed_asset(path: &str) -> bool {
    let Some((stem, ext)) = path.rsplit_once('.') else {
        return false;
    };
    if !matches!(ext, "js" | "css") {
        return false;
    }
    let Some((_, hash)) = stem.rsplit_once('.') else {
        return false;
    };
    (6..=16).contains(&hash.len()) && hash.chars().all(|c| c.is_ascii_hexdigit())
}

fn detect_libraries(scan: &Scan, tags: &mut Vec<TechTag>) {
    let deps = scan.package_json.to_lowercase();
    let html = scan.index_html.to_lowercase();
    let paths = scan.joined_paths();
    let mut seen: BTreeSet<&str> = BTreeSet::new();

    for (needle, label) in LIBRARIES {
        if seen.contains(label) {
            continue;
        }
        let in_pkg = !deps.is_empty() && deps.contains(&format!("\"{needle}"));
        let in_html = html.contains(needle);
        let in_path = paths.contains(needle);
        if !in_pkg && !in_html && !in_path {
            continue;
        }
        seen.insert(label);
        let evidence = if in_pkg {
            format!("package.json 依赖 {needle}")
        } else if in_html {
            format!("index.html 引用 {needle}")
        } else {
            format!("目录内含 {needle} 资源")
        };
        tags.push(TechTag::new("feature", *label, evidence));
    }
}

fn detect_database(scan: &Scan, tags: &mut Vec<TechTag>) {
    let mut seen: BTreeSet<&str> = BTreeSet::new();

    // 1) 配置文件里的连接串关键字
    for (name, text) in &scan.config_hits {
        for (needle, label) in DATABASES {
            if seen.contains(label) || !text.contains(needle) {
                continue;
            }
            seen.insert(label);
            tags.push(TechTag::new(
                "database",
                *label,
                format!("{name} 出现 {needle}"),
            ));
        }
    }

    // 2) 随包带的 SQL 脚本
    if let Some(path) = scan.sql_files.first() {
        let label = format!("SQL 脚本（{} 个）", scan.sql_files.len());
        tags.push(TechTag::new("database", label, format!("随包文件 {path}")));
    }

    // 3) SQLite 库文件本身
    if let Some(path) = scan
        .has_ext("sqlite")
        .or_else(|| scan.has_ext("sqlite3"))
        .or_else(|| scan.has_ext("db"))
    {
        if seen.insert("SQLite") {
            tags.push(TechTag::new(
                "database",
                "SQLite",
                format!("随包数据库文件 {path}"),
            ));
        }
    }

    // 4) WordPress 这类成品站，配置文件名本身就是证据
    if let Some(path) = scan.find_name("wp-config.php") {
        if seen.insert("MySQL") {
            tags.push(TechTag::new(
                "database",
                "MySQL",
                format!("WordPress 配置 {path}"),
            ));
        }
    }

    if tags.iter().all(|tag| tag.group != "database") {
        tags.push(TechTag::new(
            "database",
            "无数据库（纯静态）",
            "未发现配置/脚本/库文件中的数据库痕迹",
        ));
    }
}

fn detect_standard(scan: &Scan, tags: &mut Vec<TechTag>) {
    let html = scan.index_html.to_lowercase();
    if html.contains("<!doctype html") {
        tags.push(TechTag::new(
            "standard",
            "HTML5",
            "index.html 声明 HTML5 doctype",
        ));
    }
    if html.contains("name=\"viewport\"") || html.contains("name='viewport'") {
        tags.push(TechTag::new(
            "standard",
            "移动端适配",
            "index.html 声明 viewport",
        ));
    }
    if scan.find_name("manifest.json").is_some() || scan.find_name("manifest.webmanifest").is_some()
    {
        tags.push(TechTag::new("standard", "PWA 清单", "存在 manifest 文件"));
    }
    if scan.find_name("sw.js").is_some() || scan.find_name("service-worker.js").is_some() {
        tags.push(TechTag::new(
            "standard",
            "Service Worker",
            "存在 sw.js / service-worker.js",
        ));
    }
    if scan.find_name("_headers").is_some() || scan.find_name("netlify.toml").is_some() {
        tags.push(TechTag::new(
            "standard",
            "平台部署配置",
            "存在 _headers / netlify.toml",
        ));
    }

    // 页面类型：单页应用 / 多页静态 / 单文件
    let html_count = scan.html_files.len();
    if html_count <= 1 && !scan.index_html.is_empty() {
        let kind = if scan.files.len() > 1 {
            "单页应用（SPA）"
        } else {
            "单文件页面"
        };
        tags.push(TechTag::new(
            "kind",
            kind,
            format!("共 {html_count} 个 html，{} 个文件", scan.files.len()),
        ));
    } else if html_count > 1 {
        tags.push(TechTag::new(
            "kind",
            "多页静态站",
            format!("共 {html_count} 个 html"),
        ));
    }
}

/// 扫描目录并给出技术标签（同步实现，调用方负责放进阻塞线程）。
pub fn detect(root: &Path) -> Vec<TechTag> {
    let scan = scan_dir(root);
    let mut tags: Vec<TechTag> = Vec::new();
    detect_languages(&scan, &mut tags);
    detect_frameworks(&scan, &mut tags);
    detect_libraries(&scan, &mut tags);
    detect_database(&scan, &mut tags);
    detect_standard(&scan, &mut tags);
    tags
}

/* ---------------- 数据库缓存 ---------------- */

/// 直接落库（不做 digest 判断），供 `ensure` 内部使用。
fn write_cache(db: &Db, site_id: i64, digest: String, payload: String) {
    let now = onesite_core::model::now_unix();
    // 缓存写失败不影响探测结果，记日志即可。
    let result = db.with_conn(move |conn| {
        conn.execute(
            "INSERT INTO site_tech (site_id, digest, payload, updated_at) VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(site_id) DO UPDATE SET digest = excluded.digest, \
             payload = excluded.payload, updated_at = excluded.updated_at",
            rusqlite::params![site_id, digest, payload, now],
        )
        .db()?;
        Ok(())
    });
    if let Err(err) = result {
        tracing::warn!(site_id, error = %err, "写入技术指纹缓存失败");
    }
}

/// 读取缓存。
fn read_cache(db: &Db, site_id: i64) -> Option<(String, Vec<TechTag>)> {
    let row: Option<(String, String)> = db
        .with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT digest, payload FROM site_tech WHERE site_id = ?1")
                .db()?;
            let mut rows = stmt.query(rusqlite::params![site_id]).db()?;
            match rows.next().db()? {
                Some(row) => Ok(Some((row.get(0).db()?, row.get(1).db()?))),
                None => Ok(None),
            }
        })
        .ok()
        .flatten();
    let (digest, payload) = row?;
    let tags: Vec<TechTag> = serde_json::from_str(&payload).ok()?;
    Some((digest, tags))
}

/// 清空全部技术指纹缓存，返回删除条数。
///
/// 识别规则版本变化后旧结论一律过期（见 [`crate::recognition`]），
/// 清掉后由后台按需重扫，避免展示过时的框架 / 语言标签。
pub async fn clear_all(db: &Db) -> usize {
    db.run_blocking(|conn| {
        let affected = conn.execute("DELETE FROM site_tech", []).db()?;
        Ok(affected)
    })
    .await
    .unwrap_or_default()
}

/// 取某个站点的技术标签，必要时扫描并刷新缓存。
///
/// `slug` 为空（外链站点）或目录不存在时返回空列表，不产生缓存记录。
pub async fn ensure(state: &AppState, site_id: i64, slug: &str) -> Vec<TechTag> {
    ensure_inner(state, site_id, slug, false).await
}

/// 忽略 digest 缓存，强制重新扫描目录（后台「重新探测」按钮用）。
pub async fn rescan(state: &AppState, site_id: i64, slug: &str) -> Vec<TechTag> {
    ensure_inner(state, site_id, slug, true).await
}

async fn ensure_inner(state: &AppState, site_id: i64, slug: &str, force: bool) -> Vec<TechTag> {
    if slug.trim().is_empty() {
        return Vec::new();
    }
    let dir = crate::paths::resolve(state).await.sites_dir.join(slug);
    let db = state.db.clone();

    let probe_dir = dir.clone();
    let site = site_id.to_owned();
    let tasks = tokio::task::spawn_blocking(move || {
        if !probe_dir.is_dir() {
            return None;
        }
        let digest = digest_of(&probe_dir);
        if !force {
            if let Some((cached_digest, tags)) = read_cache(&db, site) {
                if cached_digest == digest {
                    return Some(tags);
                }
            }
        }
        let tags = detect(&probe_dir);
        match serde_json::to_string(&tags) {
            Ok(payload) => write_cache(&db, site, digest, payload),
            Err(err) => tracing::warn!(site_id = site, error = %err, "序列化技术指纹失败"),
        }
        Some(tags)
    })
    .await;

    match tasks {
        Ok(Some(tags)) => tags,
        Ok(None) => Vec::new(),
        Err(err) => {
            tracing::warn!(site_id, error = %err, "扫描站点目录失败");
            Vec::new()
        }
    }
}

/// 批量读取已缓存的标签（门户首屏用，不触发扫描）。
pub async fn cached_many(db: &Db, ids: &[i64]) -> HashMap<i64, Vec<TechTag>> {
    let mut out = HashMap::new();
    if ids.is_empty() {
        return out;
    }
    let ids = ids.to_vec();
    let rows: Vec<(i64, String)> = match db
        .run_blocking(move |conn| {
            let placeholders = std::iter::repeat_n("?", ids.len())
                .collect::<Vec<_>>()
                .join(",");
            let sql =
                format!("SELECT site_id, payload FROM site_tech WHERE site_id IN ({placeholders})");
            let mut stmt = conn.prepare(&sql).db()?;
            let mut rows = stmt.query(rusqlite::params_from_iter(ids.iter())).db()?;
            let mut out = Vec::new();
            while let Some(row) = rows.next().db()? {
                out.push((row.get(0).db()?, row.get(1).db()?));
            }
            Ok(out)
        })
        .await
    {
        Ok(rows) => rows,
        Err(err) => {
            tracing::warn!(error = %err, "读取技术指纹缓存失败");
            return out;
        }
    };

    for (site_id, payload) in rows {
        if let Ok(tags) = serde_json::from_str::<Vec<TechTag>>(&payload) {
            out.insert(site_id, tags);
        }
    }
    out
}

/// 把标签挂到站点 JSON 上（对象才插入，其它形态原样返回）。
pub fn attach(mut value: Value, tags: &[TechTag]) -> Value {
    if let Value::Object(map) = &mut value {
        map.insert(
            "tech".to_owned(),
            serde_json::to_value(tags).unwrap_or(Value::Array(Vec::new())),
        );
    }
    value
}
