//! Web 项目名称自动识别。
//!
//! 上传 zip / 导入目录时，文件名往往只是没有信息量的产物名：`dist`、`xxx-main`、
//! `vue-project`、`site`。真正的项目名通常写在包内：
//!
//! 1. `index.html` 的 `<title>`（最贴近用户看到的名字）；
//! 2. `manifest.webmanifest` / `manifest.json` 的 `name` / `short_name`（PWA 正式名）；
//! 3. `README.md` 一级标题（开源项目的自称）；
//! 4. `package.json` 的 `name`（仓库名）。
//!
//! 本模块按上述可信度依次探测，跳过 `Vite + React + TS`、`Document`、`React App`
//! 这类脚手架样板标题，并把结果清洗成可直接上屏的名称。站点标识（slug）保持
//! 优先沿用文件名：文件名能给出可用 ASCII 标识时不动它，避免升级后既有站点地址漂移。
//!
//! 探测只读包内少量头部内容（`PROBE_LIMIT`），不解压、不落盘。

use std::fs;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

use crate::archive::has_single_root;

/// 单个候选文件的读取上限（字节）：标题与 app 名都在文件头部。
const PROBE_LIMIT: u64 = 256 * 1024;
/// 展示名长度上限（字符）。
const TITLE_LIMIT: usize = 60;
/// 站点标识长度上限（字符）。
const SLUG_LIMIT: usize = 64;
/// 目录探测的最大子目录层级。
const DIR_PROBE_DEPTH: usize = 1;

/// 名称来源，用于审计与前端提示。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameSource {
    /// 页面 `<title>`
    TitleTag,
    /// Web App Manifest 的 `name` / `short_name`
    Manifest,
    /// `README.md` 一级标题
    Readme,
    /// `package.json` 的 `name`
    Package,
    /// 上传文件名
    FileName,
}

impl NameSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TitleTag => "title",
            Self::Manifest => "manifest",
            Self::Readme => "readme",
            Self::Package => "package",
            Self::FileName => "filename",
        }
    }
}

/// 识别结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebIdentity {
    /// 展示名称（已清洗，非空）。
    pub title: String,
    /// 站点标识建议（ASCII 小写，非空）。
    pub slug: String,
    /// 展示名称的来源。
    pub source: NameSource,
    /// 探测到入口文件的子目录（相对站点根，`Some` 表示入口不在根）。
    pub entry_dir: Option<String>,
}

/// 包内候选名称原料。
#[derive(Debug, Default, Clone)]
struct Candidates {
    title_tag: Option<String>,
    manifest_name: Option<String>,
    readme_heading: Option<String>,
    package_name: Option<String>,
    entry_dir: Option<String>,
}

/// 从 zip 包识别项目名称。
pub fn from_zip<R: Read + Seek>(reader: R, stem: &str) -> WebIdentity {
    let Ok(mut zip) = zip::ZipArchive::new(reader) else {
        return resolve(stem, Candidates::default());
    };

    let mut entries: Vec<(usize, String)> = Vec::new();
    for index in 0..zip.len() {
        match zip.by_index(index) {
            Ok(file) => {
                if file.is_dir() {
                    continue;
                }
                entries.push((index, file.name().to_owned()));
            }
            Err(_) => continue,
        }
    }
    if entries.is_empty() {
        return resolve(stem, Candidates::default());
    }

    let paths: Vec<PathBuf> = entries
        .iter()
        .map(|(_, name)| PathBuf::from(name))
        .collect();
    // 打包时常见的单一顶层目录（`proj-main/...`）：探测时跳过这一层。
    let root = if has_single_root(&paths) {
        paths[0]
            .components()
            .next()
            .map(|comp| comp.as_os_str().to_string_lossy().to_string())
    } else {
        None
    };
    let base = root.as_deref().unwrap_or("");

    let index_entry = find_entry(&entries, base, &["index.html", "index.htm"]);
    let candidates = Candidates {
        title_tag: index_entry
            .as_ref()
            .and_then(|(index, _)| read_zip_text(&mut zip, *index))
            .and_then(|html| extract_title(&html)),
        manifest_name: find_entry(
            &entries,
            base,
            &["manifest.webmanifest", "site.webmanifest", "manifest.json"],
        )
        .and_then(|(index, _)| read_zip_text(&mut zip, index))
        .and_then(|json| {
            json_string_field(&json, "name").or_else(|| json_string_field(&json, "short_name"))
        }),
        readme_heading: find_entry(&entries, base, &["readme.md"])
            .and_then(|(index, _)| read_zip_text(&mut zip, index))
            .and_then(|md| extract_readme_heading(&md)),
        package_name: find_entry(&entries, base, &["package.json"])
            .and_then(|(index, _)| read_zip_text(&mut zip, index))
            .and_then(|json| json_string_field(&json, "name")),
        entry_dir: index_entry.and_then(|(_, name)| entry_dir_of(&name, base)),
    };
    resolve(stem, candidates)
}

/// 从 zip 文件识别项目名称；文件打不开时回退到文件名。
pub fn from_zip_file(path: &Path, stem: &str) -> WebIdentity {
    match fs::File::open(path) {
        Ok(handle) => from_zip(handle, stem),
        Err(_) => from_stem(stem),
    }
}

/// 只凭文件名构造识别结果（探测失败或路径不可读时的兜底）。
pub fn from_stem(stem: &str) -> WebIdentity {
    resolve(stem, Candidates::default())
}

/// 从已解压目录识别项目名称。
pub fn from_dir(root: &Path, stem: &str) -> WebIdentity {
    // 目录导入时站点根一般就是该目录；但用户常指向仓库根，真正的站点在唯一的子目录里。
    let base = dir_entry_root(root);
    let candidates = Candidates {
        title_tag: find_dir_file(&base, &["index.html", "index.htm"])
            .and_then(|path| read_text_file(&path))
            .and_then(|html| extract_title(&html)),
        manifest_name: find_dir_file(
            &base,
            &["manifest.webmanifest", "site.webmanifest", "manifest.json"],
        )
        .and_then(|path| read_text_file(&path))
        .and_then(|json| {
            json_string_field(&json, "name").or_else(|| json_string_field(&json, "short_name"))
        }),
        readme_heading: find_dir_file(&base, &["readme.md"])
            .and_then(|path| read_text_file(&path))
            .and_then(|md| extract_readme_heading(&md)),
        package_name: find_dir_file(&base, &["package.json"])
            .and_then(|path| read_text_file(&path))
            .and_then(|json| json_string_field(&json, "name")),
        entry_dir: (base != root).then(|| {
            base.strip_prefix(root)
                .ok()
                .map(|rel| rel.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default()
        }),
    };
    resolve(stem, candidates)
}

/// 按来源优先级解析候选原料。
fn resolve(stem: &str, candidates: Candidates) -> WebIdentity {
    let ordered = [
        (candidates.title_tag.clone(), NameSource::TitleTag),
        (candidates.manifest_name.clone(), NameSource::Manifest),
        (candidates.readme_heading.clone(), NameSource::Readme),
        (candidates.package_name.clone(), NameSource::Package),
    ];

    let mut title = None;
    let mut source = NameSource::FileName;
    for (raw, kind) in ordered {
        let Some(raw) = raw else { continue };
        let Some(clean) = sanitize_title(&raw) else {
            continue;
        };
        if is_boilerplate_title(&clean) {
            continue;
        }
        title = Some(clean);
        source = kind;
        break;
    }

    let title = title.unwrap_or_else(|| prettify_stem(stem));
    // 只有真的读到了项目自身的名字，才敢把文件名里的 `-main` / `-dist` 去掉；
    // 完全靠文件名兜底时保持原样，避免用户看到的地址无故变短。
    let trim_suffix = source != NameSource::FileName;
    let slug = slug_for(
        stem,
        &title,
        candidates.package_name.as_deref(),
        candidates.manifest_name.as_deref(),
        trim_suffix,
    );
    WebIdentity {
        title,
        slug,
        source,
        entry_dir: candidates.entry_dir,
    }
}

/// 站点标识：英文优先 → 中文拼音 → 拼音首字母 → 稳定哈希兜底。
///
/// 去重（同名加 `-2`、`-3` 后缀）由导入流程的 `unique_slug` 负责，这里只保证
/// 同一份包每次算出来的标识一致。
fn slug_for(
    stem: &str,
    title: &str,
    package_name: Option<&str>,
    manifest_name: Option<&str>,
    trim_suffix: bool,
) -> String {
    let stem_base = if trim_suffix {
        strip_repo_suffix(stem)
    } else {
        stem
    };
    let sources = [
        stem_base,
        package_name.unwrap_or(""),
        manifest_name.unwrap_or(""),
        title,
    ];

    // 1. 能识别到英文/ASCII 名称就直接用英文，网址最直观。
    for raw in sources {
        if let Some(slug) = ascii_candidate(raw) {
            return slug;
        }
    }
    // 2. 纯中文名转拼音全拼（`华夏纪年` → `huaxiajinian`）。
    for raw in sources {
        let slug = pinyin_slug(raw, false);
        if !slug.is_empty() {
            return slug;
        }
    }
    // 3. 全拼为空时退回拼音首字母（`华夏纪年` → `hxjn`）。
    for raw in sources {
        let slug = pinyin_slug(raw, true);
        if !slug.is_empty() {
            return slug;
        }
    }
    // 4. 既没有英文也没有可转写的汉字（纯符号 / 纯数字包名）：用文件名哈希兜底，
    //    保证地址可复现又不与别的站点撞车。
    format!("site-{:06x}", short_hash(stem))
}

/// 只接受「含 ASCII 字母」的名称：中英混排（`jiangshan-map-1.4.0-江山时叙`）
/// 取英文部分即可，纯数字（如 `2024`）不算可用的英文名，交给拼音分支处理。
fn ascii_candidate(raw: &str) -> Option<String> {
    let slug = ascii_slug(raw);
    if slug == "site" || !slug.chars().any(|ch| ch.is_ascii_alphabetic()) {
        return None;
    }
    Some(slug)
}

/// 把名称转成拼音标识：汉字转拼音（`initials` 为真时只取首字母），
/// 英文/数字原样保留，其他符号折叠成 `-`。
pub fn pinyin_slug(raw: &str, initials: bool) -> String {
    let mut out = String::with_capacity(raw.len() * 3);
    let mut last_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
            continue;
        }
        if is_han(ch) {
            if let Some(syllable) = han_syllable(ch) {
                match (initials, syllable.chars().next()) {
                    (true, Some(first)) => out.push(first),
                    (true, None) => {}
                    (false, _) => out.push_str(&syllable),
                }
                last_dash = false;
                continue;
            }
        }
        if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        return String::new();
    }
    // 拼音串可能很长（一个字五六个字母），按与 ASCII 标识相同的上限截断。
    let truncated = truncate_chars(trimmed, SLUG_LIMIT);
    truncated.trim_matches('-').to_owned()
}

/// 是否汉字（含扩展 A 区）。
fn is_han(ch: char) -> bool {
    matches!(ch as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
}

/// 单个汉字的无声调拼音。
fn han_syllable(ch: char) -> Option<String> {
    use pinyin::ToPinyin;
    let mut buffer = [0u8; 4];
    let text: &str = ch.encode_utf8(&mut buffer);
    let pinyin = text.to_pinyin().next().flatten()?;
    let plain = pinyin.plain();
    if plain.is_empty() {
        None
    } else {
        Some(plain.to_owned())
    }
}

/// FNV-1a 32 位：给纯中文项目名生成稳定短标识。
fn short_hash(raw: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in raw.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// 去掉 GitHub 下载包与构建目录的常见尾巴：`repo-main`、`site-gh-pages`、`app-dist`。
fn strip_repo_suffix(stem: &str) -> &str {
    const SUFFIXES: [&str; 6] = [
        "-main",
        "-master",
        "-gh-pages",
        "-dist",
        "-build",
        "-source",
    ];
    let lower = stem.to_ascii_lowercase();
    for suffix in SUFFIXES {
        if lower.ends_with(suffix) && lower.len() > suffix.len() {
            return &stem[..stem.len() - suffix.len()];
        }
    }
    stem
}

/// 转成 ASCII 小写标识：非 ASCII 与其他符号折叠成单个 `-`。
pub fn ascii_slug(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut last_dash = false;
    for ch in raw.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() {
            out.push(lower);
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_owned();
    let truncated = truncate_chars(&trimmed, SLUG_LIMIT);
    let truncated = truncated.trim_matches('-').to_owned();
    if truncated.is_empty() {
        "site".to_owned()
    } else {
        truncated
    }
}

/// 清洗标题：解实体、折叠空白、去站点名冗余后缀、截断。
fn sanitize_title(raw: &str) -> Option<String> {
    let unescaped = html_unescape(raw);
    let collapsed = unescaped.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = strip_noise_suffix(collapsed.trim());
    if trimmed.is_empty() {
        return None;
    }
    Some(truncate_chars(trimmed, TITLE_LIMIT))
}

/// 去掉 ` · GitHub`、` - 首页` 这类与项目名无关的后缀。
fn strip_noise_suffix(value: &str) -> &str {
    const SUFFIXES: &[&str] = &[
        " · GitHub",
        " - GitHub",
        " | GitHub",
        " — GitHub",
        " · Gitee",
        " - Gitee",
        " | Gitee",
        " - 首页",
        " | 首页",
        " — 首页",
        " - Home",
        " | Home",
    ];
    for suffix in SUFFIXES {
        if let Some(rest) = value.strip_suffix(suffix) {
            return rest.trim_end();
        }
    }
    value.trim_end()
}

/// 判断是否为脚手架样板标题，这类标题提供不了项目信息。
fn is_boilerplate_title(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let lower = lower.trim();
    if lower.is_empty() {
        return true;
    }
    const EXACT: &[&str] = &[
        "document",
        "index",
        "untitled",
        "no title",
        "new page",
        "vite app",
        "vite + ts",
        "react app",
        "vue app",
        "svelte app",
        "angular app",
        "webpack app",
    ];
    if EXACT.contains(&lower) {
        return true;
    }
    // `Vite + React + TS`、`Vite + Vue + TS` 之类的脚手架组合。
    if lower.starts_with("vite +") || (lower.contains("vite") && lower.contains('+')) {
        return true;
    }
    if lower.starts_with("react app")
        || lower.starts_with("vue app")
        || lower.starts_with("svelte app")
        || lower.starts_with("angular app")
    {
        return true;
    }
    false
}

/// 由文件名推导展示名：去掉 `-main` / `-master` 尾缀并展开分隔符。
fn prettify_stem(stem: &str) -> String {
    let spaced = stem.replace(['-', '_'], " ");
    let mut words: Vec<&str> = spaced.split_whitespace().collect();
    if let Some(last) = words.last() {
        if matches!(*last, "main" | "master") {
            words.pop();
        }
    }
    let collapsed = words.join(" ");
    if collapsed.is_empty() {
        "未命名站点".to_owned()
    } else {
        truncate_chars(&collapsed, TITLE_LIMIT)
    }
}

/// 提取 `<title>` 文本。
fn extract_title(html: &str) -> Option<String> {
    // 用 ASCII 小写副本定位，非 ASCII 字节不受影响，索引可直接复用。
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let open_end = lower[start..].find('>')? + start + 1;
    let close_rel = lower[open_end..].find("</title>")?;
    let raw = html[open_end..open_end + close_rel].trim();
    if raw.is_empty() {
        // 多行标题只取第一段有内容的行。
        return html[open_end..open_end + close_rel]
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(str::to_owned);
    }
    Some(raw.to_owned())
}

/// 取 JSON 对象里某个字符串字段（只做浅层键值匹配，够读 `name` / `short_name`）。
fn json_string_field(json: &str, field: &str) -> Option<String> {
    let needle = format!("\"{field}\"");
    let idx = json.find(&needle)?;
    let rest = &json[idx + needle.len()..];
    let colon = rest.find(':')?;
    let rest = rest[colon + 1..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    let value = rest[..end].trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_owned())
    }
}

/// 取 Markdown 一级标题。
fn extract_readme_heading(md: &str) -> Option<String> {
    for line in md.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("# ") {
            let value = rest.trim();
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}

/// 处理常见 HTML 实体，避免标题里出现 `&amp;`。
fn html_unescape(raw: &str) -> String {
    const TABLE: &[(&str, &str)] = &[
        ("&amp;", "&"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&apos;", "'"),
        ("&nbsp;", " "),
        ("&middot;", "·"),
        ("&mdash;", "—"),
        ("&#x27;", "'"),
    ];
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    'outer: while !rest.is_empty() {
        if rest.starts_with('&') {
            for (pattern, replacement) in TABLE {
                if let Some(tail) = rest.strip_prefix(pattern) {
                    out.push_str(replacement);
                    rest = tail;
                    continue 'outer;
                }
            }
        }
        let ch = rest.chars().next().unwrap_or(' ');
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    out
}

fn truncate_chars(raw: &str, limit: usize) -> String {
    if raw.chars().count() <= limit {
        return raw.to_owned();
    }
    raw.chars().take(limit).collect()
}

/// 在 zip 条目里按「同一层级内优先根层」找目标文件名。
fn find_entry(
    entries: &[(usize, String)],
    base: &str,
    targets: &[&str],
) -> Option<(usize, String)> {
    let mut best: Option<(usize, String, usize)> = None;
    for (index, name) in entries {
        let Some(depth) = relative_depth(name, base) else {
            continue;
        };
        if depth > DIR_PROBE_DEPTH {
            continue;
        }
        let file_name = name.rsplit('/').next().unwrap_or(name).to_ascii_lowercase();
        if !targets.iter().any(|target| file_name == *target) {
            continue;
        }
        let better = match &best {
            None => true,
            Some((_, _, existing)) => depth < *existing,
        };
        if better {
            best = Some((*index, name.clone(), depth));
        }
    }
    best.map(|(index, name, _)| (index, name))
}

/// `name` 相对 `base` 的层级数；不在 `base` 之下返回 `None`。
fn relative_depth(name: &str, base: &str) -> Option<usize> {
    let rel = if base.is_empty() {
        name
    } else {
        name.strip_prefix(base)?.strip_prefix('/')?
    };
    Some(rel.matches('/').count())
}

/// 入口文件所在的子目录（相对 `base`）。
fn entry_dir_of(name: &str, base: &str) -> Option<String> {
    let rel = if base.is_empty() {
        name
    } else {
        name.strip_prefix(base)?.strip_prefix('/')?
    };
    let (dir, _) = rel.rsplit_once('/')?;
    if dir.is_empty() {
        None
    } else {
        Some(dir.to_owned())
    }
}

fn read_zip_text<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, index: usize) -> Option<String> {
    let mut file = zip.by_index(index).ok()?;
    if file.size() > PROBE_LIMIT {
        return None;
    }
    let mut buffer = Vec::new();
    file.by_ref()
        .take(PROBE_LIMIT)
        .read_to_end(&mut buffer)
        .ok()?;
    Some(String::from_utf8_lossy(&buffer).into_owned())
}

/// 目录导入：站点根目录；若根下只有唯一子目录且其中有入口文件，则用该子目录。
fn dir_entry_root(root: &Path) -> PathBuf {
    // 只看根层：`find_dir_file` 会顺带翻一级子目录，用它判断会把 `dist/` 误当成根。
    if root.join("index.html").is_file() || root.join("index.htm").is_file() {
        return root.to_path_buf();
    }
    let mut subdirs: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            if entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                subdirs.push(entry.path());
            }
        }
    }
    if subdirs.len() == 1 && find_dir_file(&subdirs[0], &["index.html", "index.htm"]).is_some() {
        return subdirs.remove(0);
    }
    root.to_path_buf()
}

/// 在目录内（含一级子目录）查找目标文件名，优先根层。
fn find_dir_file(root: &Path, targets: &[&str]) -> Option<PathBuf> {
    let mut best: Option<(PathBuf, usize)> = None;
    let mut queue: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = queue.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if depth < DIR_PROBE_DEPTH {
                    queue.push((path, depth + 1));
                }
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !targets.iter().any(|target| name == *target) {
                continue;
            }
            let better = match &best {
                None => true,
                Some((_, existing)) => depth < *existing,
            };
            if better {
                best = Some((path, depth));
            }
        }
    }
    best.map(|(path, _)| path)
}

fn read_text_file(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > PROBE_LIMIT {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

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
    fn title_beats_filename() {
        let zip = build_zip(&[
            (
                "jiangshan-map-main/index.html",
                "<html><head><title>江山时序 · 中国历史交互地图</title></head></html>",
            ),
            ("jiangshan-map-main/app.js", "console.log(1)"),
        ]);
        let identity = from_zip(Cursor::new(zip), "jiangshan-map-1.4.0.江山时序");
        assert_eq!(identity.title, "江山时序 · 中国历史交互地图");
        assert_eq!(identity.source, NameSource::TitleTag);
        // 文件名可读时沿用文件名做标识，避免既有地址漂移。
        assert_eq!(identity.slug, "jiangshan-map-1-4-0");
        assert_eq!(identity.entry_dir, None);
    }

    #[test]
    fn boilerplate_title_falls_back_to_manifest() {
        let zip = build_zip(&[
            (
                "dist/index.html",
                "<html><head><title>Vite + React + TS</title></head></html>",
            ),
            (
                "dist/manifest.webmanifest",
                "{\"name\":\"史前 3D 博物馆\",\"short_name\":\"史前博物馆\"}",
            ),
        ]);
        let identity = from_zip(Cursor::new(zip), "prehistoric-animal-museum-main");
        assert_eq!(identity.title, "史前 3D 博物馆");
        assert_eq!(identity.source, NameSource::Manifest);
    }

    #[test]
    fn readme_heading_used_when_no_title() {
        let zip = build_zip(&[
            ("repo-main/README.md", "# 华夏纪年\n\n说明"),
            ("repo-main/main.html", "<html></html>"),
        ]);
        let identity = from_zip(Cursor::new(zip), "repo-main");
        assert_eq!(identity.title, "华夏纪年");
        assert_eq!(identity.source, NameSource::Readme);
        assert_eq!(identity.slug, "repo");
    }

    #[test]
    fn entry_dir_detected_for_nested_index() {
        let zip = build_zip(&[
            (
                "repo-main/visualization/index.html",
                "<title>资治通鉴可视化</title>",
            ),
            ("repo-main/visualization/app.js", ""),
        ]);
        let identity = from_zip(Cursor::new(zip), "资治通鉴可视化");
        assert_eq!(identity.title, "资治通鉴可视化");
        assert_eq!(identity.entry_dir.as_deref(), Some("visualization"));
        // 全中文文件名给不出 ASCII 标识，按拼音全拼生成
        assert_eq!(identity.slug, "zizhitongjiankeshihua");
    }

    #[test]
    fn chinese_name_becomes_pinyin_slug() {
        assert_eq!(pinyin_slug("华夏纪年", false), "huaxiajinian");
        assert_eq!(pinyin_slug("华夏纪年", true), "hxjn");
        assert_eq!(from_stem("华夏纪年").slug, "huaxiajinian");
        // 中英混排有英文可用时优先英文
        assert_eq!(from_stem("中国 History").slug, "history");
    }

    #[test]
    fn english_name_beats_pinyin() {
        let zip = build_zip(&[("x/index.html", "<title>World History</title>")]);
        let identity = from_zip(Cursor::new(zip), "世界历史");
        assert_eq!(identity.title, "World History");
        assert_eq!(identity.slug, "world-history");
    }

    #[test]
    fn chinese_filename_with_ascii_prefix_keeps_ascii_slug() {
        let zip = build_zip(&[("x/index.html", "<title>世界历史长河</title>")]);
        let identity = from_zip(Cursor::new(zip), "history-timeline-main");
        assert_eq!(identity.slug, "history-timeline");
        assert_eq!(identity.title, "世界历史长河");
    }

    #[test]
    fn noise_suffix_and_entities_cleaned() {
        assert_eq!(
            sanitize_title("  My &amp; Site · GitHub ").as_deref(),
            Some("My & Site")
        );
        assert_eq!(sanitize_title("   ").as_deref(), None);
        assert_eq!(sanitize_title("首页 - Home").as_deref(), Some("首页"));
    }

    #[test]
    fn boilerplate_detection_is_narrow() {
        assert!(is_boilerplate_title("Vite + Vue + TS"));
        assert!(is_boilerplate_title("React App"));
        assert!(is_boilerplate_title("Document"));
        assert!(!is_boilerplate_title("江山时序"));
        assert!(!is_boilerplate_title("Gravity · 太阳系模拟器"));
    }

    #[test]
    fn ascii_slug_matches_legacy_behaviour() {
        assert_eq!(ascii_slug("My Site_v2"), "my-site-v2");
        assert_eq!(ascii_slug("我的网站"), "site");
        assert_eq!(
            ascii_slug("a".repeat(80).as_str()).chars().count(),
            SLUG_LIMIT
        );
    }

    #[test]
    fn garbage_zip_falls_back_to_filename() {
        let identity = from_zip(Cursor::new(b"not a zip".to_vec()), "my-site-main");
        assert_eq!(identity.title, "my site");
        assert_eq!(identity.slug, "my-site-main");
        assert_eq!(identity.source, NameSource::FileName);
    }

    #[test]
    fn dir_source_reads_title() {
        let dir = tempfile::tempdir().expect("临时目录");
        let site = dir.path().join("dist");
        fs::create_dir_all(&site).expect("建目录");
        fs::write(
            site.join("index.html"),
            "<html><title>太阳系模拟器</title></html>",
        )
        .expect("写文件");
        let identity = from_dir(dir.path(), "Gravity-main");
        assert_eq!(identity.title, "太阳系模拟器");
        assert_eq!(identity.source, NameSource::TitleTag);
        assert_eq!(identity.entry_dir.as_deref(), Some("dist"));
    }
}
