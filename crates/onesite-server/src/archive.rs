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
pub const MAX_ENTRY_SIZE: u64 = 64 * 1024 * 1024;
/// 全部条目解压后总量上限（字节）。
pub const MAX_TOTAL_SIZE: u64 = 512 * 1024 * 1024;
/// 参与引用路径改写的单文件大小上限（字节），超过则原样保留。
const MAX_REWRITE_SIZE: u64 = 4 * 1024 * 1024;

/// 一律跳过的可执行 / 脚本类扩展名（站点只需静态资源，不需要任何可执行内容）。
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
    TooManyEntries(usize),
    /// 单条目解压后超限。
    EntryTooLarge(String),
    /// 解压总量超限。
    ArchiveTooLarge(u64),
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
            Self::TooManyEntries(n) => {
                write!(f, "压缩包条目过多（{n}，上限 {MAX_ENTRIES}）")
            }
            Self::EntryTooLarge(name) => {
                write!(f, "压缩包内文件 `{name}` 解压后超过 64MB 上限")
            }
            Self::ArchiveTooLarge(n) => {
                write!(f, "压缩包解压总量超过 512MB 上限（已累计 {n} 字节）")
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
    let mut comps = path.components();
    if let Some(Component::Normal(head)) = comps.next() {
        let head = head.to_string_lossy().to_ascii_lowercase();
        if head == "__macosx" {
            return true;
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
    MARKUP_EXTENSIONS.contains(&ext) || matches!(ext, "css" | "js" | "mjs")
}

fn extension(path: &Path) -> Option<String> {
    path.extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
}

/// 解压 `reader` 到 `dest`，并把包内引用路径改写为 `prefix` 前缀形式。
///
/// `prefix` 形如 `/s/{slug}`，`index_file` 为站点入口文件（通常 `index.html`）。
/// 调用方需保证 `dest` 是刚创建的临时目录，失败时自行清理。
pub fn extract<R: Read + Seek>(
    reader: R,
    dest: &Path,
    prefix: &str,
    index_file: &str,
) -> Result<ExtractReport, ArchiveError> {
    let mut zip = zip::ZipArchive::new(reader).map_err(|_| ArchiveError::NotZip)?;
    if zip.is_empty() {
        return Err(ArchiveError::Empty);
    }
    if zip.len() > MAX_ENTRIES {
        return Err(ArchiveError::TooManyEntries(zip.len()));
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
            let Some(rel) = normalize_entry(&raw_name)? else {
                continue;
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
            if declared_total > MAX_TOTAL_SIZE {
                return Err(ArchiveError::ArchiveTooLarge(declared_total));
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
        let written = copy_entry(&mut entry, &mut out, &entry_name)?;
        out.flush()?;
        bytes = bytes.saturating_add(written);
        if bytes > MAX_TOTAL_SIZE {
            return Err(ArchiveError::ArchiveTooLarge(bytes));
        }
        keys.insert(path_key(&target_rel));
        written_files.push(target_rel);
    }

    if !key_exists(&keys, index_file) {
        return Err(ArchiveError::MissingIndex(index_file.to_owned()));
    }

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

    Ok(ExtractReport {
        files: written_files.len(),
        bytes,
        rewritten,
        skipped,
    })
}

fn copy_entry<R: Read, W: Write>(
    src: &mut R,
    dst: &mut W,
    name: &str,
) -> Result<u64, ArchiveError> {
    let mut limited = src.take(MAX_ENTRY_SIZE + 1);
    let mut buf = vec![0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let read = limited.read(&mut buf)?;
        if read == 0 {
            break;
        }
        total = total.saturating_add(read as u64);
        if total > MAX_ENTRY_SIZE {
            return Err(ArchiveError::EntryTooLarge(name.to_owned()));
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
        Some("js") | Some("mjs") => rewrite_script(body, prefix, files),
        _ => body.to_owned(),
    }
}

/// 解析站点根相对路径引用。
///
/// - 根绝对路径 `/a/b.png`：无条件加前缀（与运行时托管保持一致），已带前缀 / `/api` / 协议相对跳过。
/// - 相对路径 `a/b.png`、`../img/a.png`：相对 `dir` 解析，**目标存在**才加前缀。
fn rewrite_reference(
    value: &str,
    prefix: &str,
    dir: &str,
    files: &HashSet<String>,
    allow_relative: bool,
    allow_bare_root: bool,
) -> Option<String> {
    if value.is_empty() {
        return None;
    }
    if value
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control() || matches!(ch, '<' | '>' | '`'))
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

    let (path_part, suffix) = split_suffix(value);
    if path_part.is_empty() {
        return None;
    }

    if let Some(rest) = path_part.strip_prefix('/') {
        if path_part == "/" {
            return if allow_bare_root {
                Some(format!("{prefix}/{suffix}"))
            } else {
                None
            };
        }
        if rest.starts_with("api") || rest.starts_with(prefix.trim_start_matches('/')) {
            return None;
        }
        if path_part.starts_with(prefix) {
            return None;
        }
        return Some(format!("{prefix}{path_part}{suffix}"));
    }

    if !allow_relative {
        return None;
    }
    if path_part.contains('\\') || path_part.contains(':') {
        return None;
    }
    let key = resolve_relative(dir, path_part)?;
    if !key_exists(files, &key) {
        return None;
    }
    // 目录型引用保留结尾斜杠（`about/` → `/s/{slug}/about/`），避免改变相对基准。
    let tail = if path_part.ends_with('/') { "/" } else { "" };
    Some(format!("{prefix}/{key}{tail}{suffix}"))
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
            return rewrite_reference(value, prefix, dir, files, false, false)
                .unwrap_or_else(|| value.to_owned());
        };
        if attr == "style" {
            return rewrite_css(value, prefix, dir, files);
        }
        if is_srcset_attribute(attr) {
            return rewrite_srcset(value, prefix, dir, files);
        }
        let allow_relative = is_url_attribute(attr);
        let allow_bare_root = allow_relative;
        rewrite_reference(value, prefix, dir, files, allow_relative, allow_bare_root)
            .unwrap_or_else(|| value.to_owned())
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
                    let new = rewrite_reference(url, prefix, dir, files, true, true)
                        .unwrap_or_else(|| url.to_owned());
                    format!("{new} {descriptor}")
                }
                None => rewrite_reference(trimmed, prefix, dir, files, true, true)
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
            if let Some(new_value) = rewrite_reference(raw, prefix, dir, files, true, true) {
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
            if let Some(new_value) = rewrite_reference(raw, prefix, dir, files, true, true) {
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
        rewrite_reference(value, prefix, "", files, false, false)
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
    fn extract_rejects_zip_slip() {
        let dir = std::env::temp_dir().join(format!("onesite-archive-slip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let zip_bytes = build_zip(&[("index.html", "<p>x</p>"), ("../escape.txt", "boom")]);
        let err = extract(
            Cursor::new(zip_bytes),
            &dir.join("site"),
            "/s/demo",
            "index.html",
        )
        .expect_err("应拒绝路径穿越");
        assert!(matches!(err, ArchiveError::UnsafePath(_)), "{err:?}");
        let _ = fs::remove_dir_all(&dir);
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
}
