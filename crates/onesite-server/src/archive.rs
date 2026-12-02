//! zip 包建站：安全解压 + 包内资源引用路径修正。
//!
//! 设计要点：
//! - **解压安全**：条目路径先归一化（拒绝绝对路径、盘符、`..` 穿越、控制字符），
//!   同时限制条目数、单条目大小与解压总量，避免 zip bomb；可执行文件与系统元数据一律跳过。
//! - **路径修正**：站点以 `/s/{slug}/` 前缀托管，包内写死的根绝对路径（`/assets/app.js`）
//!   在解压时改写为 `/s/{slug}/assets/app.js`；相对引用（`assets/app.js`、`../img/a.png`）
//!   则先相对当前文件目录解析，**只有目标文件确实存在**时才改写，避免误伤路由与脚本字符串。
//! - **纯逻辑**：本模块不触碰数据库与 HTTP，全部函数可在单元测试内直接驱动。

use std::collections::HashSet;
use std::fs;
use std::io::{Read, Seek, Write};
use std::path::{Component, Path, PathBuf};

/// 压缩包内条目数上限。
pub const MAX_ENTRIES: usize = 5_000;
/// 单个条目解压后大小上限（字节）。
pub const MAX_ENTRY_SIZE: u64 = 256 * 1024 * 1024;
/// 全部条目解压后总量上限（字节）。
pub const MAX_TOTAL_SIZE: u64 = 2 * 1024 * 1024 * 1024;
/// 参与引用路径改写的单文件大小上限（字节），超过则原样保留。
const MAX_REWRITE_SIZE: u64 = 4 * 1024 * 1024;

/// 解压限制（来自后台设置，`None` 表示不限制）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtractLimits {
    pub max_entries: Option<usize>,
    pub max_entry_size: Option<u64>,
    pub max_total_size: Option<u64>,
}

impl Default for ExtractLimits {
    fn default() -> Self {
        Self {
            max_entries: Some(MAX_ENTRIES),
            max_entry_size: Some(MAX_ENTRY_SIZE),
            max_total_size: Some(MAX_TOTAL_SIZE),
        }
    }
}

/// 一律跳过的可执行 / 脚本类扩展名（站点只需静态资源，不需要任何可执行内容）。
///
/// 注意：`.wasm` / `.pck` / `.data` / `.unityweb` / `.mem` 等 WebAssembly 与游戏引擎资源
/// 不在拦截名单内 —— 它们是 Unity WebGL、Godot、Cocos、Ren'Py、EmulatorJS 等类型站点的
/// 运行必需文件，误拦会导致站点白屏。
const BLOCKED_EXTENSIONS: &[&str] = &[
    "exe", "dll", "sys", "scr", "com", "pif", "cpl", "msi", "msp", "ocx", "drv", "so", "dylib",
    "bat", "cmd", "ps1", "psm1", "psd1", "vbs", "vbe", "wsf", "wsh", "hta", "jar", "class", "sh",
    "bash", "zsh", "csh", "py", "pyc", "pyo", "pl", "rb", "php", "php3", "php4", "php5", "phtml",
    "cgi", "asp", "aspx", "ashx", "jsp", "jspx", "apk", "so.1",
];

/// 一律跳过的配置 / 元数据文件名（小写比较）。
const BLOCKED_NAMES: &[&str] = &[".htaccess", ".htpasswd", "web.config", ".user.ini"];

/// 需要做标记级引用修正的扩展名。
const MARKUP_EXTENSIONS: &[&str] = &["html", "htm", "xhtml", "svg"];

/// 解压 / 校验阶段的错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveError {
    /// 压缩包内没有任何可用的静态文件。
    Empty,
    /// 不是合法的 zip 包。
    NotZip,
    /// 条目数超限。
    TooManyEntries { count: usize, limit: usize },
    /// 单条目解压后超限。
    EntryTooLarge { name: String, limit: u64 },
    /// 解压总量超限。
    ArchiveTooLarge { bytes: u64, limit: u64 },
    /// 条目路径不安全（穿越 / 绝对路径 / 盘符）。
    UnsafePath(String),
    /// 缺少入口文件。
    MissingIndex(String),
    /// 文件系统或 zip 解析错误。
    Io(String),
}

impl std::fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => write!(f, "压缩包内没有可用的静态文件"),
            Self::NotZip => write!(f, "文件不是有效的 zip 压缩包"),
            Self::TooManyEntries { count, limit } => {
                write!(f, "压缩包条目过多（{count}，上限 {limit}）")
            }
            Self::EntryTooLarge { name, limit } => {
                write!(
                    f,
                    "压缩包内文件 `{name}` 解压后超过 {} MB 上限",
                    limit / (1024 * 1024)
                )
            }
            Self::ArchiveTooLarge { bytes, limit } => {
                write!(
                    f,
                    "压缩包解压总量超过 {} MB 上限（已累计 {bytes} 字节）",
                    limit / (1024 * 1024)
                )
            }
            Self::UnsafePath(name) => {
                write!(f, "压缩包内路径不安全，已拒绝：{name}")
            }
            Self::MissingIndex(name) => {
                write!(f, "压缩包根目录缺少入口文件 `{name}`")
            }
            Self::Io(msg) => write!(f, "解压失败：{msg}"),
        }
    }
}

impl std::error::Error for ArchiveError {}

impl From<std::io::Error> for ArchiveError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

/// 入口目录探测深度：`repo/visualization/index.html` 这类结构已足够覆盖。
const ENTRY_PROBE_DEPTH: usize = 3;

/// 静态资源类扩展名：用来判断一个根路径「像不像文件」。
const ASSET_EXTENSIONS: &[&str] = &[
    "html",
    "htm",
    "xhtml",
    "css",
    "js",
    "mjs",
    "cjs",
    "json",
    "jsonc",
    "map",
    "xml",
    "txt",
    "md",
    "csv",
    "vtt",
    "yaml",
    "yml",
    "toml",
    "proto",
    "svg",
    "png",
    "jpg",
    "jpeg",
    "gif",
    "webp",
    "avif",
    "ico",
    "bmp",
    "apng",
    "jxl",
    "tif",
    "tiff",
    "woff",
    "woff2",
    "ttf",
    "otf",
    "eot",
    "ttc",
    "mp3",
    "mp4",
    "webm",
    "wav",
    "ogg",
    "m4a",
    "aac",
    "flac",
    "opus",
    "pdf",
    "wasm",
    "zip",
    "glb",
    "gltf",
    "ktx2",
    "bin",
    "geojson",
    "topojson",
    "webmanifest",
    "hdr",
    "exr",
    "usdz",
    "pvr",
    "pkm",
    "atlas",
    "fnt",
    "drc",
    "basis",
    "pck",
    "data",
    "mem",
    "unityweb",
];

/// 路径是否带静态资源特征（`/img/a.png` 是，`/` 不是）。
pub fn looks_like_asset_path(path: &str) -> bool {
    let Some((_, ext)) = path.rsplit_once('.') else {
        return false;
    };
    if ext.is_empty() || ext.len() > 6 || ext.contains('/') {
        return false;
    }
    ASSET_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
}

/// 引用改写策略：同一段路径在不同载体里的可信度并不一样。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RefPolicy {
    /// HTML / SVG 属性：`href="/"`、`src="/img/a.png"` 都是真实站点路径。
    Markup,
    /// CSS：`url(/x)` 里的根路径就是资源路径。
    Css,
    /// JS 字符串：裸 `"/"` 多半是分隔符或路由键（`path.split("/")`、`case "/"`）。
    Script,
}

impl RefPolicy {
    fn allows_bare_root(self) -> bool {
        !matches!(self, Self::Script)
    }

    fn allows_relative(self) -> bool {
        !matches!(self, Self::Script)
    }

    /// 这个根路径是否值得改写。
    ///
    /// JS 里只认「带资源扩展名且站点里真有这个文件」的路径：`"/"`、`"/docs/"`
    /// 这类值在脚本里通常是字符串处理逻辑，改写会把功能改坏。
    fn accepts_root_path(self, path: &str, files: &HashSet<String>) -> bool {
        match self {
            Self::Markup | Self::Css => true,
            Self::Script => {
                if path.ends_with('/') || path.contains(' ') {
                    return false;
                }
                let rel = path.trim_start_matches('/');
                looks_like_asset_path(rel) && key_exists(files, &path_key(Path::new(rel)))
            }
        }
    }
}

/// 解压结果摘要。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtractReport {
    /// 实际写入的文件数。
    pub files: usize,
    /// 实际写入的总字节数。
    pub bytes: u64,
    /// 应用了引用路径修正的文件数。
    pub rewritten: usize,
    /// 被跳过的条目（含原因）。
    pub skipped: Vec<String>,
    /// 入口文件所在的子目录（相对站点根）；`None` 表示入口就在站点根。
    pub entry_dir: Option<String>,
    /// 面向用户的导入提示（源码未构建、入口被提升等）。
    pub warnings: Vec<String>,
}

/// 归一化 zip 条目路径：`Ok(None)` 表示目录 / 空条目，应跳过。
pub fn normalize_entry(raw: &str) -> Result<Option<PathBuf>, ArchiveError> {
    let unified = raw.replace('\\', "/");
    let trimmed = unified.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.len() > 1024 {
        return Err(ArchiveError::UnsafePath(raw.to_owned()));
    }
    if trimmed.chars().any(|ch| ch.is_control()) {
        return Err(ArchiveError::UnsafePath(raw.to_owned()));
    }
    if trimmed.starts_with('/') {
        return Err(ArchiveError::UnsafePath(raw.to_owned()));
    }
    // Windows 盘符（`C:/x`、`C:x`）被视为绝对路径。
    if trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':' {
        return Err(ArchiveError::UnsafePath(raw.to_owned()));
    }
    let mut out = PathBuf::new();
    for segment in trimmed.split('/') {
        match segment {
            "" | "." => continue,
            ".." => return Err(ArchiveError::UnsafePath(raw.to_owned())),
            seg if seg.contains(':') => return Err(ArchiveError::UnsafePath(raw.to_owned())),
            seg => out.push(seg),
        }
    }
    if out.as_os_str().is_empty() {
        return Ok(None);
    }
    // 双保险：归一化结果只能由普通相对段组成。
    if out
        .components()
        .any(|comp| !matches!(comp, Component::Normal(_)))
    {
        return Err(ArchiveError::UnsafePath(raw.to_owned()));
    }
    Ok(Some(out))
}

/// 系统 / 打包工具生成的元数据，直接跳过。
pub fn is_ignored(path: &Path) -> bool {
    // 版本库与依赖目录对托管毫无用处，整棵跳过，避免白白解压上万个文件。
    for comp in path.components() {
        if let Component::Normal(part) = comp {
            let lower = part.to_string_lossy().to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "__macosx" | ".git" | ".svn" | ".hg" | "node_modules"
            ) {
                return true;
            }
        }
    }
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_string()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    if matches!(lower.as_str(), ".ds_store" | "thumbs.db" | "desktop.ini") {
        return true;
    }
    // macOS 资源分叉文件（`._index.html`）。
    name.starts_with("._")
}

/// 可执行文件 / 服务端脚本 / 敏感配置，一律不落盘。
pub fn is_blocked_executable(path: &Path) -> bool {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_string()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    if BLOCKED_NAMES.contains(&lower.as_str()) {
        return true;
    }
    match path.extension() {
        Some(ext) => {
            let ext = ext.to_string_lossy().to_ascii_lowercase();
            BLOCKED_EXTENSIONS.contains(&ext.as_str())
        }
        None => false,
    }
}

/// 判断所有条目是否共享唯一顶层目录（打包时常见的 `dist/...` 结构）。
pub fn has_single_root(paths: &[PathBuf]) -> bool {
    let mut root: Option<std::ffi::OsString> = None;
    for path in paths {
        let mut comps = path.components();
        let Some(Component::Normal(head)) = comps.next() else {
            return false;
        };
        if comps.next().is_none() {
            // 存在顶层散文件，不能剥离。
            return false;
        }
        match &root {
            None => root = Some(head.to_os_string()),
            Some(existing) if existing != head => return false,
            _ => {}
        }
    }
    root.is_some()
}

/// 是否需要对该文件做引用路径修正。
pub fn needs_rewrite(path: &Path) -> bool {
    matches!(extension(path).as_deref(), Some(ext) if is_text_extension(ext))
}

fn is_text_extension(ext: &str) -> bool {
    MARKUP_EXTENSIONS.contains(&ext) || matches!(ext, "css" | "js" | "mjs" | "cjs")
}

fn extension(path: &Path) -> Option<String> {
    path.extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
}

/// 解压 `reader` 到 `dest`，并把包内引用路径改写为 `prefix` 前缀形式。
///
/// `prefix` 形如 `/s/{slug}`，`index_file` 为站点入口文件（通常 `index.html`）。
/// 调用方需保证 `dest` 是刚创建的临时目录，失败时自行清理。
/// 使用内置默认限制；后台可配置的限制走 [`extract_with_limits`]。
pub fn extract<R: Read + Seek>(
    reader: R,
    dest: &Path,
    prefix: &str,
    index_file: &str,
) -> Result<ExtractReport, ArchiveError> {
    extract_with_limits(reader, dest, prefix, index_file, ExtractLimits::default())
}

/// 与 [`extract`] 相同，但按调用方给定的限制执行。
pub fn extract_with_limits<R: Read + Seek>(
    reader: R,
    dest: &Path,
    prefix: &str,
    index_file: &str,
    limits: ExtractLimits,
) -> Result<ExtractReport, ArchiveError> {
    let mut zip = zip::ZipArchive::new(reader).map_err(|_| ArchiveError::NotZip)?;
    if zip.is_empty() {
        return Err(ArchiveError::Empty);
    }
    if let Some(limit) = limits.max_entries {
        if zip.len() > limit {
            return Err(ArchiveError::TooManyEntries {
                count: zip.len(),
                limit,
            });
        }
    }

    // 第一轮：规划条目（只读元信息，不落盘）。
    let mut planned: Vec<(usize, PathBuf, u64)> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    let mut declared_total: u64 = 0;
    for index in 0..zip.len() {
        {
            let file = zip
                .by_index(index)
                .map_err(|err| ArchiveError::Io(err.to_string()))?;
            if file.is_dir() {
                continue;
            }
            let raw_name = file.name().to_owned();
            // 单个坏条目只跳过，不让整包导入失败；不安全路径绝不落盘。
            let rel = match normalize_entry(&raw_name) {
                Ok(Some(rel)) => rel,
                Ok(None) => continue,
                Err(_) => {
                    skipped.push(format!("{raw_name}（路径不安全）"));
                    continue;
                }
            };
            if is_ignored(&rel) {
                skipped.push(format!("{raw_name}（系统元数据）"));
                continue;
            }
            if is_blocked_executable(&rel) {
                skipped.push(format!("{raw_name}（可执行文件或配置文件）"));
                continue;
            }
            declared_total = declared_total.saturating_add(file.size());
            if let Some(limit) = limits.max_total_size {
                if declared_total > limit {
                    return Err(ArchiveError::ArchiveTooLarge {
                        bytes: declared_total,
                        limit,
                    });
                }
            }
            planned.push((index, rel, file.size()));
        }
    }

    if planned.is_empty() {
        return Err(ArchiveError::Empty);
    }

    let paths: Vec<PathBuf> = planned.iter().map(|(_, rel, _)| rel.clone()).collect();
    let strip_root = has_single_root(&paths);

    fs::create_dir_all(dest)?;

    // 第二轮：落盘（带实际字节数二次限制）。
    let mut written_files: Vec<PathBuf> = Vec::new();
    let mut keys: HashSet<String> = HashSet::new();
    let mut bytes: u64 = 0;

    for (index, rel, _) in planned {
        let target_rel = if strip_root {
            rel.components().skip(1).collect::<PathBuf>()
        } else {
            rel
        };
        if target_rel.as_os_str().is_empty() {
            continue;
        }
        let out_path = dest.join(&target_rel);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut entry = zip
            .by_index(index)
            .map_err(|err| ArchiveError::Io(err.to_string()))?;
        // Unix 符号链接条目直接跳过，避免解压出指向包外的链接。
        if let Some(mode) = entry.unix_mode() {
            if mode & 0o170000 == 0o120000 {
                skipped.push(format!("{}（符号链接）", entry.name()));
                continue;
            }
        }
        let mut out = fs::File::create(&out_path)?;
        let entry_name = entry.name().to_owned();
        let written = copy_entry(&mut entry, &mut out, &entry_name, limits.max_entry_size)?;
        out.flush()?;
        bytes = bytes.saturating_add(written);
        if let Some(limit) = limits.max_total_size {
            if bytes > limit {
                return Err(ArchiveError::ArchiveTooLarge { bytes, limit });
            }
        }
        keys.insert(path_key(&target_rel));
        written_files.push(target_rel);
    }

    // 站点可能整个沉在一个子目录里（`repo-main/visualization/index.html`）：根下没有
    // 入口时先尝试唯一的入口目录，确实找不到才报错，避免把可用的站点判死。
    // Windows 打包常见 `INDEX.HTML` / `index.htm`：先把变体改名为配置的入口名再判定。
    if alias_entry_files(dest, index_file) {
        rebuild_index(dest, &mut keys, &mut written_files);
    }
    let entry_dir = if key_exists(&keys, index_file) {
        None
    } else {
        match lift_entry_dir(dest, index_file) {
            Some(dir) => {
                rebuild_index(dest, &mut keys, &mut written_files);
                Some(dir)
            }
            None => return Err(ArchiveError::MissingIndex(index_file.to_owned())),
        }
    };

    // 第三轮：包内引用路径修正。
    let mut rewritten = 0usize;
    for rel in &written_files {
        if !needs_rewrite(rel) {
            continue;
        }
        let path = dest.join(rel);
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.len() > MAX_REWRITE_SIZE {
            continue;
        }
        let Ok(body) = fs::read_to_string(&path) else {
            continue;
        };
        let dir = rel.parent().map(path_key).unwrap_or_default();
        let updated = rewrite_document(rel, &body, prefix, &dir, &keys);
        if updated != body {
            fs::write(&path, updated)?;
            rewritten += 1;
        }
    }

    let mut warnings = build_warnings(dest, index_file);
    if let Some(dir) = &entry_dir {
        warnings.push(format!(
            "入口文件在子目录 `{dir}` 中，已自动提升到站点根，访问 / 即可打开。"
        ));
    }

    Ok(ExtractReport {
        files: written_files.len(),
        bytes,
        rewritten,
        skipped,
        entry_dir,
        warnings,
    })
}

/// 识别「这是源码工程而不是构建产物」这类让站点白屏的情况。
///
/// OneSite 只托管静态文件，浏览器不能执行 TS/TSX，`%BASE_URL%` 也只是 Vite 的
/// 占位符。与其让用户对着白屏猜，不如在导入时直接说清楚。
fn build_warnings(root: &Path, index_file: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let entry = root.join(index_file);
    let mut source_entry = false;
    if let Ok(body) = fs::read_to_string(&entry) {
        let head: String = body.chars().take(16_384).collect();
        source_entry = head.contains("%BASE_URL%")
            || head.contains("src=\"/src/")
            || head.contains("src=\"src/")
            || head.contains(".tsx\"")
            || head.contains(".jsx\"");
    }
    if source_entry {
        out.push(
            "入口页面引用的是前端源码（Vite / TypeScript / JSX），浏览器无法直接运行：\
             请在本地构建（如 npm install && npm run build）后，把产物目录（dist / build）\
             的内容重新打包上传。"
                .to_owned(),
        );
    } else if has_vite_config(root, 2) {
        out.push(
            "站点内存在 vite.config，判断为未构建的 Vite 工程；如果页面打不开，\
             请上传 build 后的产物目录。"
                .to_owned(),
        );
    }
    out
}

/// 探测 `vite.config.*`，深度受限并跳过依赖目录。
///
/// 单看 `package.json` 会误伤产物包（很多站点把源码配置一起打进来），
/// 而 `vite.config` 出现在产物里的概率极低，作为“源码工程”的弱信号足够稳。
fn has_vite_config(dir: &Path, depth: usize) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let mut subdirs: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            if depth > 0 {
                subdirs.push(path);
            }
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name.starts_with("vite.config") {
            return true;
        }
    }
    subdirs
        .iter()
        .any(|sub| has_vite_config(sub, depth.saturating_sub(1)))
}

/// 根目录缺少入口文件时，探测唯一的入口子目录并把内容上移到站点根。
///
/// 打包结构常与预期不符：剥离顶层目录后根下仍没有入口文件，例如
/// `repo-main/visualization/index.html`。只有在**唯一**候选目录时上移；多个候选
/// 说明包内是文件集合而不是单站点，保持报错，不做猜测。
pub fn lift_entry_dir(root: &Path, index_file: &str) -> Option<String> {
    let mut hits: Vec<PathBuf> = Vec::new();
    collect_named_files(root, index_file, ENTRY_PROBE_DEPTH, &mut hits);
    let mut dirs: Vec<PathBuf> = hits
        .iter()
        .filter_map(|path| path.parent())
        .filter_map(|dir| dir.strip_prefix(root).ok())
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .collect();
    dirs.sort();
    dirs.dedup();
    if dirs.len() != 1 {
        return None;
    }
    let dir_rel = dirs.remove(0);
    move_tree_up(root, &root.join(&dir_rel))?;
    Some(dir_rel.to_string_lossy().replace('\\', "/"))
}

/// 把 `dir` 下所有文件整体上移到 `root`。
///
/// 上移前先查冲突：根下已有同名文件就整体放弃，绝不覆盖、绝不丢弃任何一边的内容。
fn move_tree_up(root: &Path, dir: &Path) -> Option<()> {
    let mut files: Vec<PathBuf> = Vec::new();
    collect_all_files(dir, dir, &mut files);
    if files.is_empty() {
        return None;
    }
    // 根与入口目录常各带一份 `README.md` / `.gitignore`。早先的实现只要发现同名就
    // 整体放弃提升，导致 `visualization/` 这种真正的站点整包被判死；现在保留根层
    // 版本、跳过该文件继续搬迁，只有文件全被同名占住时才放弃。
    let mut moved = 0usize;
    for rel in &files {
        let target = root.join(rel);
        if target.exists() {
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).ok()?;
        }
        fs::rename(dir.join(rel), &target).ok()?;
        moved += 1;
    }
    if moved == 0 {
        return None;
    }
    // 文件已搬空，残留的空目录连同上移源一起清掉。
    let _ = fs::remove_dir_all(dir);
    Some(())
}

/// 递归收集 `root` 下所有普通文件的相对路径。
fn collect_all_files(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            collect_all_files(root, &path, out);
            continue;
        }
        if let Ok(rel) = path.strip_prefix(root) {
            out.push(rel.to_path_buf());
        }
    }
}

/// 按文件名（大小写不敏感）递归收集，深度受限并跳过依赖目录。
fn collect_named_files(dir: &Path, name: &str, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            if depth == 0 {
                continue;
            }
            let dir_name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if matches!(dir_name.as_str(), "node_modules" | ".git" | ".svn" | ".hg") {
                continue;
            }
            collect_named_files(&path, name, depth - 1, out);
            continue;
        }
        if entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(name)
        {
            out.push(path);
        }
    }
}

/// 上移入口目录后重建站点文件索引（键集 + 文件列表）。
fn rebuild_index(root: &Path, keys: &mut HashSet<String>, files: &mut Vec<PathBuf>) {
    let mut collected: Vec<PathBuf> = Vec::new();
    collect_all_files(root, root, &mut collected);
    collected.sort();
    keys.clear();
    for rel in &collected {
        keys.insert(path_key(rel));
    }
    *files = collected;
}

/// 入口文件命名兼容：Windows 打包常见 `INDEX.HTML`、只有 `index.htm` 等情况。
///
/// 在与变体相同的目录里改名为配置的入口名（大小写敏感文件系统上的纯改名），
/// 这样入口判定、子目录提升与运行时回退都能命中；返回是否发生了改名。
fn alias_entry_files(root: &Path, index_file: &str) -> bool {
    let stem = index_file
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(index_file);
    let htm_name = format!("{stem}.htm");
    let mut changed = false;
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), ENTRY_PROBE_DEPTH)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut has_exact = false;
        let mut variant: Option<PathBuf> = None;
        let mut subdirs: Vec<PathBuf> = Vec::new();
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().to_string();
            if kind.is_dir() {
                if depth > 0 {
                    let lower = name.to_ascii_lowercase();
                    if !matches!(
                        lower.as_str(),
                        "node_modules" | ".git" | ".svn" | ".hg" | "__macosx"
                    ) {
                        subdirs.push(entry.path());
                    }
                }
                continue;
            }
            if name == index_file {
                has_exact = true;
            } else if variant.is_none()
                && (name.eq_ignore_ascii_case(index_file) || name.eq_ignore_ascii_case(&htm_name))
            {
                variant = Some(entry.path());
            }
        }
        if !has_exact {
            if let Some(src) = variant {
                if fs::rename(&src, dir.join(index_file)).is_ok() {
                    changed = true;
                }
            }
        }
        for sub in subdirs {
            stack.push((sub, depth.saturating_sub(1)));
        }
    }
    changed
}

fn copy_entry<R: Read, W: Write>(
    src: &mut R,
    dst: &mut W,
    name: &str,
    max_size: Option<u64>,
) -> Result<u64, ArchiveError> {
    let cap = max_size
        .map(|limit| limit.saturating_add(1))
        .unwrap_or(u64::MAX);
    let mut limited = src.take(cap);
    let mut buf = vec![0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let read = limited.read(&mut buf)?;
        if read == 0 {
            break;
        }
        total = total.saturating_add(read as u64);
        if let Some(limit) = max_size {
            if total > limit {
                return Err(ArchiveError::EntryTooLarge {
                    name: name.to_owned(),
                    limit,
                });
            }
        }
        dst.write_all(&buf[..read])?;
    }
    Ok(total)
}

/// 相对路径转 `a/b/c` 形式的小写键（与 HTML 中的引用比较）。
fn path_key(path: &Path) -> String {
    path.components()
        .filter_map(|comp| match comp {
            Component::Normal(part) => Some(part.to_string_lossy().to_string()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn key_exists(files: &HashSet<String>, key: &str) -> bool {
    let key = key.trim_matches('/');
    if key.is_empty() {
        return files.contains("index.html");
    }
    files.contains(key) || files.contains(&format!("{key}/index.html"))
}

/// 按扩展名分发到具体改写器。
pub fn rewrite_document(
    rel: &Path,
    body: &str,
    prefix: &str,
    dir: &str,
    files: &HashSet<String>,
) -> String {
    match extension(rel).as_deref() {
        Some(ext) if MARKUP_EXTENSIONS.contains(&ext) => rewrite_markup(body, prefix, dir, files),
        Some("css") => rewrite_css(body, prefix, dir, files),
        Some("js") | Some("mjs") | Some("cjs") => rewrite_script(body, prefix, files),
        _ => body.to_owned(),
    }
}

/// 解析站点根相对路径引用。
///
/// 兼容 Windows 打包习惯：反斜杠按 `/` 处理，百分号编码按解码后的路径匹配文件；
/// 路径里允许出现空格（HTML / CSS 里很常见）。
///
/// - 根绝对路径 `/a/b.png`：无条件加前缀（与运行时托管保持一致），已带前缀 / `/api` / 协议相对跳过。
/// - 相对路径 `a/b.png`、`../img/a.png`：相对 `dir` 解析，**目标存在**才加前缀。
fn rewrite_reference(
    value: &str,
    prefix: &str,
    dir: &str,
    files: &HashSet<String>,
    policy: RefPolicy,
) -> Option<String> {
    if value.is_empty() {
        return None;
    }
    if value
        .chars()
        .any(|ch| ch.is_control() || matches!(ch, '<' | '>' | '`'))
    {
        return None;
    }
    if value.starts_with("//") || value.starts_with('#') || value.starts_with('?') {
        return None;
    }
    // 带 scheme（`http:`、`data:`、`mailto:`、`javascript:`）一律不动。
    let scheme_end = value.find([':', '/']);
    if let Some(idx) = scheme_end {
        if value.as_bytes()[idx] == b':' {
            return None;
        }
    }

    // Windows 打包里的引用常用反斜杠，浏览器一律按 `/` 解析，先归一化。
    let normalized = value.replace('\\', "/");
    let value = normalized.as_str();
    let (path_part, suffix) = split_suffix(value);
    if path_part.is_empty() {
        return None;
    }
    // 文件匹配用解码后的路径（`my%20file.png` → `my file.png`），输出保留原写法。
    let decoded = if path_part.contains('%') {
        percent_decode(path_part)
    } else {
        path_part.to_owned()
    };
    let decoded = decoded.as_str();
    if decoded.starts_with("//") {
        return None;
    }

    if decoded.starts_with('/') {
        if decoded == "/" {
            return if policy.allows_bare_root() {
                Some(format!("{prefix}/{suffix}"))
            } else {
                None
            };
        }
        let rest = decoded.trim_start_matches('/');
        if rest == "api" || rest.starts_with("api/") {
            return None;
        }
        let prefix_key = prefix.trim_start_matches('/');
        if rest.starts_with(prefix_key) || decoded.starts_with(prefix) {
            return None;
        }
        if !policy.accepts_root_path(decoded, files) {
            return None;
        }
        return Some(format!("{prefix}{path_part}{suffix}"));
    }

    if !policy.allows_relative() {
        return None;
    }
    if decoded.contains(':') || decoded.contains('\\') {
        return None;
    }
    let key = resolve_relative(dir, decoded)?;
    if !key_exists(files, &key) {
        return None;
    }
    if key.is_empty() {
        return Some(format!("{prefix}/{suffix}"));
    }
    // 目录型引用保留结尾斜杠（`about/` → `/s/{slug}/about/`），避免改变相对基准。
    let tail = if decoded.ends_with('/') { "/" } else { "" };
    Some(format!("{prefix}/{}{tail}{suffix}", encode_path(&key)))
}

/// 解码 `%XX`；非法转义原样保留，避免把普通文本改坏。
fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 把站点相对键重新编码成 URL 路径（保留 `/`，空格与中文按 UTF-8 百分号编码）。
fn encode_path(path: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(path.len());
    for &byte in path.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(byte as char);
            }
            other => {
                out.push('%');
                out.push(HEX[(other >> 4) as usize] as char);
                out.push(HEX[(other & 0x0f) as usize] as char);
            }
        }
    }
    out
}

/// 拆出 `?query` / `#hash` 后缀。
fn split_suffix(value: &str) -> (&str, &str) {
    match value.find(['?', '#']) {
        Some(idx) => (&value[..idx], &value[idx..]),
        None => (value, ""),
    }
}

/// 把 `rel` 相对 `dir` 解析成站点根相对键；越出根返回 `None`。
fn resolve_relative(dir: &str, rel: &str) -> Option<String> {
    let mut stack: Vec<&str> = dir.split('/').filter(|seg| !seg.is_empty()).collect();
    for segment in rel.split('/') {
        match segment {
            "" | "." => continue,
            ".." => {
                stack.pop()?;
            }
            seg => {
                if seg.contains(':') || seg.contains('\\') {
                    return None;
                }
                stack.push(seg);
            }
        }
    }
    Some(stack.join("/"))
}

/// `<...>` 属性名 → 是否按 URL 处理。
fn is_url_attribute(attr: &str) -> bool {
    matches!(
        attr,
        "src"
            | "href"
            | "poster"
            | "data-src"
            | "data-original"
            | "data-bg"
            | "data-background"
            | "data-image"
            | "data-url"
            | "background"
            | "action"
            | "formaction"
            | "xlink:href"
    )
}

fn is_srcset_attribute(attr: &str) -> bool {
    matches!(attr, "srcset" | "data-srcset" | "imagesrcset")
}

/// HTML / SVG 改写：`<style>`、`<script>` 区块先处理，再逐个带引号的属性值处理。
fn rewrite_markup(body: &str, prefix: &str, dir: &str, files: &HashSet<String>) -> String {
    let with_css = rewrite_tag_regions(body, "style", |inner| {
        rewrite_css(inner, prefix, dir, files)
    });
    let with_blocks = rewrite_tag_regions(&with_css, "script", |inner| {
        rewrite_script(inner, prefix, files)
    });

    rewrite_quoted(&with_blocks, |attr, value| {
        let Some(attr) = attr else {
            return rewrite_reference(value, prefix, dir, files, RefPolicy::Script)
                .unwrap_or_else(|| value.to_owned());
        };
        if attr == "style" {
            return rewrite_css(value, prefix, dir, files);
        }
        if is_srcset_attribute(attr) {
            return rewrite_srcset(value, prefix, dir, files);
        }
        // 只有真正的 URL 属性才按标记语言策略处理；`data-key="/"` 这类取值
        // 属于业务数据，按脚本字符串的严格策略对待。
        let policy = if is_url_attribute(attr) {
            RefPolicy::Markup
        } else {
            RefPolicy::Script
        };
        rewrite_reference(value, prefix, dir, files, policy).unwrap_or_else(|| value.to_owned())
    })
}

fn rewrite_srcset(value: &str, prefix: &str, dir: &str, files: &HashSet<String>) -> String {
    value
        .split(',')
        .map(|item| {
            let trimmed = item.trim();
            if trimmed.is_empty() {
                return String::new();
            }
            match trimmed.split_once(char::is_whitespace) {
                Some((url, descriptor)) => {
                    let new = rewrite_reference(url, prefix, dir, files, RefPolicy::Markup)
                        .unwrap_or_else(|| url.to_owned());
                    format!("{new} {descriptor}")
                }
                None => rewrite_reference(trimmed, prefix, dir, files, RefPolicy::Markup)
                    .unwrap_or_else(|| trimmed.to_owned()),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// 逐个带引号的字符串做改写，回调签名：`(属性名, 值) -> 新值`。
fn rewrite_quoted(body: &str, mut rewrite: impl FnMut(Option<&str>, &str) -> String) -> String {
    let bytes = body.as_bytes();
    let mut out = String::with_capacity(body.len() + 64);
    let mut last = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let byte = bytes[i];
        if byte == b'"' || byte == b'\'' {
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() && bytes[end] != byte {
                end += 1;
            }
            if end >= bytes.len() {
                break;
            }
            let value = &body[start..end];
            let attr = attr_name_before(body, i);
            let new_value = rewrite(attr.as_deref(), value);
            out.push_str(&body[last..start]);
            out.push_str(&new_value);
            last = end;
            i = end + 1;
            continue;
        }
        i += 1;
    }
    out.push_str(&body[last..]);
    out
}

/// 取引号前的 `name=` 属性名（小写）。
fn attr_name_before(body: &str, quote_pos: usize) -> Option<String> {
    let bytes = body.as_bytes();
    let mut i = quote_pos;
    while i > 0 && bytes[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    if i == 0 || bytes[i - 1] != b'=' {
        return None;
    }
    i -= 1;
    while i > 0 && bytes[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    let end = i;
    while i > 0 {
        let prev = bytes[i - 1];
        if prev.is_ascii_alphanumeric() || matches!(prev, b'-' | b'_' | b':') {
            i -= 1;
        } else {
            break;
        }
    }
    if i == end {
        return None;
    }
    Some(body[i..end].to_ascii_lowercase())
}

/// 改写 `<tag ...> 内容 </tag>` 之间的内容。
fn rewrite_tag_regions(body: &str, tag: &str, rewrite: impl Fn(&str) -> String) -> String {
    let lower = body.to_ascii_lowercase();
    let open = format!("<{tag}");
    let close = format!("</{tag}");
    let mut out = String::with_capacity(body.len());
    let mut cursor = 0usize;
    while let Some(found) = lower[cursor..].find(&open) {
        let open_at = cursor + found;
        // `<scriptx>` 之类的标签不算。
        let after_open = lower[open_at + open.len()..].chars().next();
        let is_tag = matches!(after_open, Some(ch) if ch == '>' || ch.is_ascii_whitespace());
        if !is_tag {
            out.push_str(&body[cursor..open_at + open.len()]);
            cursor = open_at + open.len();
            continue;
        }
        let Some(gt) = lower[open_at..].find('>') else {
            break;
        };
        let inner_start = open_at + gt + 1;
        let Some(close_found) = lower[inner_start..].find(&close) else {
            break;
        };
        let inner_end = inner_start + close_found;
        out.push_str(&body[cursor..inner_start]);
        out.push_str(&rewrite(&body[inner_start..inner_end]));
        cursor = inner_end;
    }
    out.push_str(&body[cursor..]);
    out
}

/// CSS 改写：`url(...)`（可带引号）与带引号的 `@import`。
fn rewrite_css(body: &str, prefix: &str, dir: &str, files: &HashSet<String>) -> String {
    let bytes = body.as_bytes();
    let mut out = String::with_capacity(body.len() + 64);
    let mut last = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        // 按字节比较，绝不能用 `lower[i..]`：i 是逐字节推进的，落在多字节字符
        // 中间时字符串切片会 panic（release 下 panic=abort 会直接让进程退出）。
        if bytes[i..].starts_with(b"url(") {
            let start = i + 4;
            let mut end = start;
            while end < bytes.len() && bytes[end] != b')' {
                end += 1;
            }
            if end >= bytes.len() {
                break;
            }
            let inner = &body[start..end];
            let trimmed = inner.trim();
            let quote = trimmed.chars().next().filter(|ch| matches!(ch, '"' | '\''));
            let raw = match quote {
                Some(ch) => trimmed[1..].trim_end_matches(ch),
                None => trimmed,
            };
            if let Some(new_value) = rewrite_reference(raw, prefix, dir, files, RefPolicy::Css) {
                out.push_str(&body[last..start]);
                match quote {
                    Some(ch) => {
                        out.push(ch);
                        out.push_str(&new_value);
                        out.push(ch);
                    }
                    None => out.push_str(&new_value),
                }
                last = end;
            }
            i = end + 1;
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() && bytes[end] != bytes[i] {
                end += 1;
            }
            if end >= bytes.len() {
                break;
            }
            let raw = &body[start..end];
            if let Some(new_value) = rewrite_reference(raw, prefix, dir, files, RefPolicy::Css) {
                out.push_str(&body[last..start]);
                out.push_str(&new_value);
                last = end;
            }
            i = end + 1;
            continue;
        }
        i += 1;
    }
    out.push_str(&body[last..]);
    out
}

/// JS 改写：只处理以 `/` 开头的字符串字面量（根绝对路径），相对字符串保持原样。
fn rewrite_script(body: &str, prefix: &str, files: &HashSet<String>) -> String {
    rewrite_quoted(body, |_, value| {
        rewrite_reference(value, prefix, "", files, RefPolicy::Script)
            .unwrap_or_else(|| value.to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use zip::write::SimpleFileOptions;

    fn keys(items: &[&str]) -> HashSet<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    fn build_zip(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buffer);
            let options =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            for (name, content) in entries {
                writer
                    .start_file(*name, options)
                    .expect("写入 zip 条目失败");
                writer
                    .write_all(content.as_bytes())
                    .expect("写入 zip 内容失败");
            }
            writer.finish().expect("收尾 zip 失败");
        }
        buffer.into_inner()
    }

    #[test]
    fn normalize_entry_rejects_unsafe_paths() {
        assert!(normalize_entry("../etc/passwd").is_err());
        assert!(normalize_entry("a/../../b").is_err());
        assert!(normalize_entry("a\\..\\b").is_err());
        assert!(normalize_entry("/etc/passwd").is_err());
        assert!(normalize_entry("C:/windows/win.ini").is_err());
        assert!(normalize_entry("C:win.ini").is_err());
        assert!(normalize_entry("bad\u{0}name").is_err());
    }

    #[test]
    fn normalize_entry_accepts_nested_and_dot_paths() {
        assert_eq!(
            normalize_entry("./a/b.html").expect("应通过"),
            Some(PathBuf::from("a/b.html"))
        );
        assert_eq!(
            normalize_entry("a\\b\\c.css").expect("应通过"),
            Some(PathBuf::from("a/b/c.css"))
        );
        assert_eq!(normalize_entry("./").expect("应通过"), None);
        assert_eq!(normalize_entry("").expect("应通过"), None);
    }

    #[test]
    fn blocked_and_ignored_entries() {
        assert!(is_blocked_executable(Path::new("run.exe")));
        assert!(is_blocked_executable(Path::new("lib/EVIL.DLL")));
        assert!(is_blocked_executable(Path::new("deploy.sh")));
        assert!(is_blocked_executable(Path::new("index.php")));
        assert!(is_blocked_executable(Path::new(".htaccess")));
        assert!(!is_blocked_executable(Path::new("app.js")));
        assert!(!is_blocked_executable(Path::new("style.css")));
        assert!(is_ignored(Path::new("__MACOSX/._index.html")));
        assert!(is_ignored(Path::new(".DS_Store")));
        assert!(is_ignored(Path::new(".git/config")));
        assert!(is_ignored(Path::new("repo/.svn/entries")));
        assert!(is_ignored(Path::new("site/node_modules/pkg/index.js")));
        assert!(is_ignored(Path::new("NODE_MODULES/pkg/index.js")));
        assert!(!is_ignored(Path::new("assets/.gitignore")));
        assert!(!is_ignored(Path::new("assets/app.js")));
    }

    #[test]
    fn single_root_detection() {
        let nested = vec![
            PathBuf::from("dist/index.html"),
            PathBuf::from("dist/a.css"),
        ];
        assert!(has_single_root(&nested));
        let mixed = vec![PathBuf::from("dist/index.html"), PathBuf::from("a.css")];
        assert!(!has_single_root(&mixed));
        let top_file = vec![PathBuf::from("dist/index.html"), PathBuf::from("readme")];
        assert!(!has_single_root(&top_file));
    }

    #[test]
    fn markup_rewrites_root_and_relative_references() {
        let files = keys(&[
            "index.html",
            "assets/app.js",
            "assets/img/logo.png",
            "about/index.html",
        ]);
        let html = r##"<link rel="stylesheet" href="/assets/app.css">
<img src="assets/img/logo.png" alt="logo">
<a href="../index.html">up</a>
<a href="/">home</a>
<a href="#top">anchor</a>
<a href="https://example.com/x">ext</a>
<script src="/assets/app.js"></script>"##;
        let out = rewrite_markup(html, "/s/demo", "", &files);
        assert!(out.contains(r#"href="/s/demo/assets/app.css""#), "{out}");
        assert!(
            out.contains(r#"src="/s/demo/assets/img/logo.png""#),
            "{out}"
        );
        assert!(out.contains(r#"href="/s/demo/""#), "{out}");
        assert!(out.contains(r##"href="#top""##), "{out}");
        assert!(out.contains("https://example.com/x"), "{out}");
        assert!(out.contains(r#"src="/s/demo/assets/app.js""#), "{out}");
        // 越出站点根目录的相对引用（根目录下的 `../`）保持原样。
        assert!(out.contains(r#"href="../index.html""#), "{out}");
    }

    #[test]
    fn markup_resolves_relative_reference_in_subdirectory() {
        let files = keys(&["index.html", "assets/img/logo.png", "about/index.html"]);
        let html = r#"<a href="../index.html">home</a><img src="../assets/img/logo.png">"#;
        let out = rewrite_markup(html, "/s/demo", "about", &files);
        assert!(out.contains(r#"href="/s/demo/index.html""#), "{out}");
        assert!(
            out.contains(r#"src="/s/demo/assets/img/logo.png""#),
            "{out}"
        );
    }

    #[test]
    fn markup_keeps_unknown_relative_reference() {
        let files = keys(&["index.html", "assets/app.js"]);
        let html = r#"<a href="docs/guide">guide</a><img src="missing.png">"#;
        let out = rewrite_markup(html, "/s/demo", "", &files);
        assert!(out.contains(r#"href="docs/guide""#), "{out}");
        assert!(out.contains(r#"src="missing.png""#), "{out}");
    }

    #[test]
    fn css_rewrites_url_and_import() {
        let files = keys(&[
            "index.html",
            "css/style.css",
            "css/img/bg.png",
            "fonts/a.woff2",
        ]);
        let css = r#"@import "css/extra.css";
body { background: url(img/bg.png) no-repeat; }
@font-face { src: url("/fonts/a.woff2") format("woff2"); }
.x { background: url(data:image/png;base64,AAA); }"#;
        let out = rewrite_css(css, "/s/demo", "css", &files);
        assert!(out.contains(r#"url(/s/demo/css/img/bg.png)"#), "{out}");
        assert!(out.contains(r#"url("/s/demo/fonts/a.woff2")"#), "{out}");
        assert!(out.contains("data:image/png;base64,AAA"), "{out}");
    }

    #[test]
    fn script_rewrites_only_absolute_strings() {
        let files = keys(&["index.html", "assets/app.js", "api/data.json"]);
        let js = r#"const a = "/assets/app.js"; const b = "api/data.json"; const c = "/api/sites"; const d = a.split("/");"#;
        let out = rewrite_script(js, "/s/demo", &files);
        assert!(out.contains(r#""/s/demo/assets/app.js""#), "{out}");
        assert!(out.contains(r#""api/data.json""#), "{out}");
        assert!(out.contains(r#""/api/sites""#), "{out}");
        assert!(out.contains(r#"split("/")"#), "{out}");
    }

    #[test]
    fn inline_style_and_style_block_are_rewritten() {
        let files = keys(&["index.html", "img/hero.jpg", "css/main.css"]);
        let html = r#"<div style="background:url('img/hero.jpg')"></div>
<style>.a{background:url(img/hero.jpg)}</style>"#;
        let out = rewrite_markup(html, "/s/demo", "", &files);
        assert!(out.contains("url('/s/demo/img/hero.jpg')"), "{out}");
        assert_eq!(out.matches("/s/demo/img/hero.jpg").count(), 2, "{out}");
    }

    #[test]
    fn extract_writes_files_and_rewrites() {
        let dir = std::env::temp_dir().join(format!("onesite-archive-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let zip_bytes = build_zip(&[
            (
                "dist/index.html",
                r#"<img src="/assets/a.png"><a href="about/">x</a>"#,
            ),
            ("dist/assets/a.png", "png"),
            ("dist/about/index.html", "<p>about</p>"),
            ("dist/evil.exe", "MZ"),
            ("__MACOSX/._index.html", "junk"),
        ]);
        let report = extract(
            Cursor::new(zip_bytes),
            &dir.join("site"),
            "/s/demo",
            "index.html",
        )
        .expect("解压应成功");

        assert_eq!(report.files, 3, "{report:?}");
        assert!(report.rewritten >= 1);
        assert!(dir.join("site/index.html").exists(), "应剥离单根目录");
        assert!(!dir.join("site/evil.exe").exists());
        assert!(!dir.join("site/__MACOSX").exists());
        let html = fs::read_to_string(dir.join("site/index.html")).expect("读取首页失败");
        assert!(html.contains("/s/demo/assets/a.png"), "{html}");
        assert!(html.contains(r#"href="/s/demo/about/""#), "{html}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_skips_unsafe_entries() {
        let dir = std::env::temp_dir().join(format!("onesite-archive-slip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let zip_bytes = build_zip(&[("index.html", "<p>x</p>"), ("../escape.txt", "boom")]);
        let report = extract(
            Cursor::new(zip_bytes),
            &dir.join("site"),
            "/s/demo",
            "index.html",
        )
        .expect("坏条目只跳过，不应连累整包");
        assert!(
            report
                .skipped
                .iter()
                .any(|item| item.contains("escape.txt")),
            "{report:?}"
        );
        assert!(dir.join("site/index.html").exists());
        assert!(!dir.join("escape.txt").exists(), "越界文件绝不能落盘");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_accepts_index_case_and_htm_variants() {
        for entries in [
            vec![("INDEX.HTML", "<p>upper</p>"), ("app.js", "console.log(1)")],
            vec![("index.htm", "<p>htm</p>"), ("app.js", "console.log(1)")],
            vec![("dist/Index.HTML", "<p>nested</p>"), ("dist/app.js", "x")],
        ] {
            let tag = entries[0].0.replace(['/', '.'], "-");
            let dir = std::env::temp_dir()
                .join(format!("onesite-archive-case-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            let report = extract(
                Cursor::new(build_zip(&entries)),
                &dir.join("site"),
                "/s/demo",
                "index.html",
            )
            .unwrap_or_else(|err| panic!("`{}` 应被接受: {err:?}", entries[0].0));
            assert!(
                dir.join("site/index.html").exists(),
                "`{}` 应归一化为 index.html：{report:?}",
                entries[0].0
            );
            assert!(!dir.join("site/index.htm").exists());
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn strings_with_backslashes_and_encoding_still_match_files() {
        let files = keys(&[
            "index.html",
            "assets/img/logo.png",
            "assets/img/my logo.png",
            "中文/图.png",
        ]);
        let html = r#"<img src="assets\img\logo.png">
<img src="assets/img/my%20logo.png">
<img src="中文/%E5%9B%BE.png">
<img src="assets/img/my logo.png">"#;
        let out = rewrite_markup(html, "/s/demo", "", &files);
        assert!(
            out.contains(r#"src="/s/demo/assets/img/logo.png""#),
            "{out}"
        );
        assert_eq!(
            out.matches("/s/demo/assets/img/my%20logo.png").count(),
            2,
            "{out}"
        );
        assert!(
            out.contains(r#"src="/s/demo/%E4%B8%AD%E6%96%87/%E5%9B%BE.png""#),
            "{out}"
        );
    }

    #[test]
    fn extract_requires_index_file() {
        let dir = std::env::temp_dir().join(format!("onesite-archive-idx-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let zip_bytes = build_zip(&[("page.html", "<p>x</p>")]);
        let err = extract(
            Cursor::new(zip_bytes),
            &dir.join("site"),
            "/s/demo",
            "index.html",
        )
        .expect_err("应要求入口文件");
        assert!(matches!(err, ArchiveError::MissingIndex(_)), "{err:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_rejects_non_zip() {
        let dir = std::env::temp_dir().join(format!("onesite-archive-bad-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let err = extract(
            Cursor::new(b"not a zip".to_vec()),
            &dir.join("site"),
            "/s/demo",
            "index.html",
        )
        .expect_err("应拒绝非 zip");
        assert_eq!(err, ArchiveError::NotZip);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lift_entry_dir_promotes_single_subdir() {
        let dir = std::env::temp_dir().join(format!("onesite-archive-lift-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let zip_bytes = build_zip(&[
            ("README.md", "# 说明"),
            ("dist/index.html", "<p>hi</p>"),
            ("dist/app.js", "console.log(1)"),
        ]);
        let report = extract(
            Cursor::new(zip_bytes),
            &dir.join("site"),
            "/s/demo",
            "index.html",
        )
        .expect("解压应成功");
        assert_eq!(report.entry_dir.as_deref(), Some("dist"), "{report:?}");
        assert!(
            dir.join("site/index.html").exists(),
            "入口目录应提升到站点根"
        );
        assert!(dir.join("site/app.js").exists(), "同目录资源应一起提升");
        assert!(dir.join("site/README.md").exists(), "根层散文件必须保留");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lift_entry_dir_tolerates_duplicate_root_files() {
        let dir =
            std::env::temp_dir().join(format!("onesite-archive-lift-dup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        // 根与入口目录各带一份 README / .gitignore：真实包里很常见，不能因此放弃提升。
        let zip_bytes = build_zip(&[
            ("README.md", "根目录说明"),
            (".gitignore", "node_modules"),
            ("visualization/index.html", "<p>hi</p>"),
            ("visualization/README.md", "子目录说明"),
            ("visualization/.gitignore", "dist"),
        ]);
        let report = extract(
            Cursor::new(zip_bytes),
            &dir.join("site"),
            "/s/demo",
            "index.html",
        )
        .expect("同名杂项文件不应阻止入口提升");
        assert_eq!(
            report.entry_dir.as_deref(),
            Some("visualization"),
            "{report:?}"
        );
        assert!(dir.join("site/index.html").exists());
        let kept = fs::read_to_string(dir.join("site/README.md")).expect("根层说明应保留");
        assert_eq!(kept, "根目录说明", "同名冲突时保留根层版本");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn source_project_raises_warning() {
        let dir = std::env::temp_dir().join(format!("onesite-archive-src-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let zip_bytes = build_zip(&[
            (
                "index.html",
                "<script type=\"module\" src=\"/src/main.tsx\"></script>",
            ),
            ("package.json", "{\"name\":\"demo\"}"),
        ]);
        let report = extract(
            Cursor::new(zip_bytes),
            &dir.join("site"),
            "/s/demo",
            "index.html",
        )
        .expect("解压应成功");
        assert!(
            report.warnings.iter().any(|text| text.contains("源码")),
            "{:?}",
            report.warnings
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn asset_path_detection_is_narrow() {
        assert!(looks_like_asset_path("assets/app.js"));
        assert!(looks_like_asset_path("图/表.png"));
        assert!(!looks_like_asset_path(""));
        assert!(!looks_like_asset_path("topics/"));
        assert!(!looks_like_asset_path("page/2"));
        assert!(!looks_like_asset_path("a.longextension"));
    }
}
