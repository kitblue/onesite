//! Web 项目元数据自动识别：名称、描述与图标。
//!
//! 上传 zip / 导入目录时，文件名往往只是没有信息量的产物名：`dist`、`xxx-main`、
//! `vue-project`、`site`。真正的项目名通常写在包内：
//!
//! 1. `index.html` 的 `<title>`（最贴近用户看到的名字）；
//! 2. `manifest.webmanifest` / `manifest.json` 的 `name` / `short_name`（PWA 正式名）；
//! 3. `README.md` 一级标题（开源项目的自称）；
//! 4. `package.json` 的 `name`（仓库名）。
//!
//! 描述优先取 `meta[name=description]` / `og:description`，其次 `package.json` 的
//! `description`；图标优先取 manifest `icons`、页面 `<link rel="icon">`，再回退到
//! `favicon.ico`、`apple-touch-icon.png` 等常见文件。
//!
//! 本模块按上述可信度依次探测，跳过 `Vite + React + TS`、`Document`、`React App`
//! 这类脚手架样板标题，并把结果清洗成可直接上屏的名称。站点标识（slug）保持
//! 优先沿用文件名：文件名能给出可用 ASCII 标识时不动它，避免升级后既有站点地址漂移。
//!
//! 探测只读包内少量头部内容（`PROBE_LIMIT`），不解压、不落盘。

use std::collections::HashSet;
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
/// 图标候选文件大小上限，与手动上传图标一致（512 KiB）。
const ICON_LIMIT: u64 = 512 * 1024;
/// 自动提取的描述长度上限，与站点描述的存储上限一致。
const DESCRIPTION_LIMIT: usize = 512;
/// README 摘要的最短长度：太短说明只是标签或词语，不足以当介绍。
const MIN_SUMMARY_CHARS: usize = 12;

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
    /// 包内描述（`meta[name=description]` 或 `package.json`），可能为空。
    pub description: Option<String>,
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
    description: Option<String>,
    /// README 首段摘要：页面没写 meta description 时作为站点介绍兜底。
    readme_summary: Option<String>,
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
    let index_html = index_entry
        .as_ref()
        .and_then(|(index, _)| read_zip_text(&mut zip, *index));
    let package_json = find_entry(&entries, base, &["package.json"])
        .and_then(|(index, _)| read_zip_text(&mut zip, index));
    let readme_text = find_entry(&entries, base, &["readme.md"])
        .and_then(|(index, _)| read_zip_text(&mut zip, index));
    let readme_summary = readme_text.as_deref().and_then(extract_readme_summary);
    let candidates = Candidates {
        title_tag: index_html.as_deref().and_then(extract_title),
        manifest_name: find_entry(
            &entries,
            base,
            &["manifest.webmanifest", "site.webmanifest", "manifest.json"],
        )
        .and_then(|(index, _)| read_zip_text(&mut zip, index))
        .and_then(|json| {
            json_string_field(&json, "name").or_else(|| json_string_field(&json, "short_name"))
        }),
        readme_heading: readme_text.as_deref().and_then(extract_readme_heading),
        readme_summary: readme_summary.clone(),
        package_name: package_json
            .as_deref()
            .and_then(|json| json_string_field(json, "name")),
        description: index_html
            .as_deref()
            .and_then(extract_meta_description)
            .or_else(|| {
                package_json
                    .as_deref()
                    .and_then(|json| json_string_field(json, "description"))
            })
            .and_then(|raw| sanitize_description(&raw))
            .or_else(|| readme_summary.clone()),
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
    let index_html =
        find_dir_file(&base, &["index.html", "index.htm"]).and_then(|path| read_text_file(&path));
    let package_json =
        find_dir_file(&base, &["package.json"]).and_then(|path| read_text_file(&path));
    let readme_text = find_dir_file(&base, &["readme.md"]).and_then(|path| read_text_file(&path));
    let readme_summary = readme_text.as_deref().and_then(extract_readme_summary);
    let candidates = Candidates {
        title_tag: index_html.as_deref().and_then(extract_title),
        manifest_name: find_dir_file(
            &base,
            &["manifest.webmanifest", "site.webmanifest", "manifest.json"],
        )
        .and_then(|path| read_text_file(&path))
        .and_then(|json| {
            json_string_field(&json, "name").or_else(|| json_string_field(&json, "short_name"))
        }),
        readme_heading: readme_text.as_deref().and_then(extract_readme_heading),
        readme_summary: readme_summary.clone(),
        package_name: package_json
            .as_deref()
            .and_then(|json| json_string_field(json, "name")),
        description: index_html
            .as_deref()
            .and_then(extract_meta_description)
            .or_else(|| {
                package_json
                    .as_deref()
                    .and_then(|json| json_string_field(json, "description"))
            })
            .and_then(|raw| sanitize_description(&raw))
            .or_else(|| readme_summary.clone()),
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
        description: candidates.description,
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
    let trimmed = strip_bracket_noise(trimmed);
    let trimmed = strip_descriptive_tail(&trimmed);
    let trimmed = trimmed.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(truncate_chars(trimmed, TITLE_LIMIT))
}

/// 括号内只有形态 / 版本说明时，连括号一起剥掉：`（源码版）`、`(离线版)`、`【演示】`。
fn strip_bracket_noise(value: &str) -> String {
    const NOISE: &[&str] = &[
        "源码", "离线", "在线", "演示", "预览", "示例", "测试", "免费", "开源", "精简", "汉化",
        "重制", "demo", "preview", "beta", "dev",
    ];
    let mut current = value.trim().to_owned();
    // 至多剥三层，避免病态标题把整串吃空。
    for _ in 0..3 {
        let Some((open_at, close_at, open_ch)) = trailing_bracket(&current) else {
            break;
        };
        let inner = &current[open_at + open_ch.len_utf8()..close_at];
        let inner_lower = inner.to_lowercase();
        let noisy = NOISE.iter().any(|word| inner_lower.contains(word))
            || inner.trim().ends_with('版');
        if !noisy {
            break;
        }
        let head = current[..open_at].trim_end().to_owned();
        if head.is_empty() {
            break;
        }
        current = head;
    }
    current
}

/// 找出结尾的成对括号，返回（左括号位置、右括号位置、左括号字符）。
fn trailing_bracket(text: &str) -> Option<(usize, usize, char)> {
    let trimmed = text.trim_end();
    let close = trimmed.chars().next_back()?;
    let open = match close {
        '）' => '（',
        ')' => '(',
        '】' => '【',
        ']' => '[',
        '」' => '「',
        '》' => '《',
        _ => return None,
    };
    let close_at = trimmed.len() - close.len_utf8();
    let open_at = trimmed[..close_at].rfind(open)?;
    Some((open_at, close_at, open))
}

/// 去掉标题末尾的描述性尾巴：
/// `史前动物博物馆 | 给 2–6 岁孩子的免费 3D 恐龙博物馆` → `史前动物博物馆`。
///
/// 只在「首段本身像个完整名字」且「后续段明显是描述」时才截断，像
/// `引力 · 太阳系模型` 这种两段都是名字的标题保持原样。
fn strip_descriptive_tail(value: &str) -> String {
    const SEPS: &[&str] = &[" | ", "｜", "|", " — ", " – ", " - ", "::", "·", " › ", " » "];
    const DESCRIPTIVE_WORDS: &[&str] = &[
        "免费", "离线", "在线", "源码", "开源", "下载", "官网", "支持", "可视化", "演示",
        "体验", "分享", "示例", "教程", "地图", "time", "demo", "free", "online",
        "download", "timeline", "atlas", "preview", "edition",
    ];

    let trimmed = value.trim();
    let mut earliest: Option<(usize, &str)> = None;
    for sep in SEPS {
        if let Some(at) = trimmed.find(sep) {
            if earliest.map(|(best, _)| at < best).unwrap_or(true) {
                earliest = Some((at, sep));
            }
        }
    }
    let Some((at, sep)) = earliest else {
        return trimmed.to_owned();
    };

    let head = trimmed[..at].trim();
    let tail = trimmed[at + sep.len()..].trim();
    if head.chars().count() < 2 || tail.is_empty() || is_boilerplate_title(head) {
        return trimmed.to_owned();
    }

    let tail_lower = tail.to_lowercase();
    let long_tail = tail.chars().count() > 10;
    let marketing = DESCRIPTIVE_WORDS
        .iter()
        .any(|word| tail_lower.contains(word));
    if !long_tail && !marketing {
        return trimmed.to_owned();
    }
    head.to_owned()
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

/// 提取 `<meta name="description">` / `og:description` 的 content。
fn extract_meta_description(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut cursor = 0;
    while let Some(rel) = lower[cursor..].find("<meta") {
        let start = cursor + rel;
        let Some(end_rel) = lower[start..].find('>') else {
            break;
        };
        let end = start + end_rel;
        let tag_lower = &lower[start..end];
        let wanted = tag_lower.contains("name=\"description\"")
            || tag_lower.contains("name='description'")
            || tag_lower.contains("name=description")
            || tag_lower.contains("property=\"og:description\"")
            || tag_lower.contains("property='og:description'");
        if wanted {
            if let Some(value) = attr_value(&html[start..end], "content") {
                return Some(value);
            }
        }
        cursor = end + 1;
    }
    None
}

/// 读取标签内某个属性的值（支持单/双引号）。
fn attr_value(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut cursor = 0;
    while let Some(rel) = lower[cursor..].find(name) {
        let start = cursor + rel;
        let boundary_ok = start == 0
            || tag[..start]
                .chars()
                .next_back()
                .map(char::is_whitespace)
                .unwrap_or(false);
        let after = lower[start + name.len()..].trim_start();
        if boundary_ok && after.starts_with('=') {
            let rest = after[1..].trim_start();
            if let Some(quote) = rest.chars().next().filter(|ch| *ch == '"' || *ch == '\'') {
                let tail = &rest[1..];
                if let Some(end) = tail.find(quote) {
                    let value = html_unescape(&tail[..end]).trim().to_owned();
                    if !value.is_empty() {
                        return Some(value);
                    }
                }
            }
        }
        cursor = start + name.len();
    }
    None
}

/// 清洗描述文本：解实体、折叠空白、截断到站点描述上限。
fn sanitize_description(raw: &str) -> Option<String> {
    let unescaped = html_unescape(raw);
    let collapsed = unescaped.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(truncate_chars(trimmed, DESCRIPTION_LIMIT))
    }
}

/// 从已解压站点目录收集图标候选（按可信度排序），返回 `(来源路径, 字节)`。
///
/// 顺序：web manifest 的 `icons` → 页面 `<link rel="icon">` → 根目录常见图标文件
/// → `icons/`、`assets/` 等目录里的 icon/logo 文件。结果最多 8 个，由调用方逐个
/// 校验格式并落库。
pub fn icon_candidates(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut ordered: Vec<String> = Vec::new();
    if let Some(manifest) = find_dir_file(
        root,
        &["manifest.webmanifest", "site.webmanifest", "manifest.json"],
    ) {
        if let Some(json) = read_text_file(&manifest) {
            ordered.extend(manifest_icon_hrefs(&json));
        }
    }
    if let Some(index) = find_dir_file(root, &["index.html", "index.htm"]) {
        if let Some(html) = read_text_file(&index) {
            ordered.extend(html_icon_hrefs(&html));
            // 没有 favicon 的站常用页面里的 logo 图当标识，排在图标之后当兜底。
            ordered.extend(html_logo_hrefs(&html));
        }
    }
    for name in [
        "favicon.ico",
        "favicon.png",
        "favicon.svg",
        "apple-touch-icon.png",
        "apple-touch-icon-precomposed.png",
        "icon.png",
        "icon.svg",
        "logo.png",
        "logo.svg",
    ] {
        ordered.push(name.to_owned());
    }
    for dir in ["icons", "assets", "img", "images", "static", "assets/icons"] {
        let Ok(entries) = fs::read_dir(root.join(dir)) else {
            continue;
        };
        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|entry| {
                if !entry.file_type().ok()?.is_file() {
                    return None;
                }
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                let stem_ok = name.starts_with("icon")
                    || name.starts_with("logo")
                    || name.starts_with("favicon");
                let ext_ok = ["png", "svg", "ico", "jpg", "jpeg", "webp", "gif"]
                    .iter()
                    .any(|ext| name.ends_with(&format!(".{ext}")));
                (stem_ok && ext_ok).then_some(name)
            })
            .collect();
        names.sort();
        ordered.extend(names.into_iter().map(|name| format!("{dir}/{name}")));
    }

    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    for reference in ordered {
        let Some(path) = resolve_href(root, &reference) else {
            continue;
        };
        if !seen.insert(path.clone()) {
            continue;
        }
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() == 0 || meta.len() > ICON_LIMIT {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let label = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        out.push((label, bytes));
        if out.len() >= 8 {
            break;
        }
    }
    out
}

/// 解析页面图标引用：兼容解压时被改写成 `/s/<slug>/...` 的站内路径。
fn resolve_href(root: &Path, href: &str) -> Option<PathBuf> {
    let cleaned = href.split(['?', '#']).next().unwrap_or(href).trim();
    let lower = cleaned.to_ascii_lowercase();
    if cleaned.is_empty()
        || lower.starts_with("data:")
        || lower.starts_with("blob:")
        || lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("//")
    {
        return None;
    }
    let rel = cleaned.trim_start_matches("./").trim_start_matches('/');
    if rel.is_empty() {
        return None;
    }
    let direct = root.join(rel);
    if direct.is_file() {
        return Some(direct);
    }
    // `/s/<slug>/icons/x.png`：逐段去掉前缀，用尾部路径回找。
    let parts: Vec<&str> = rel.split('/').collect();
    for take in 1..=parts.len().min(4) {
        let tail = parts[parts.len() - take..].join("/");
        let candidate = root.join(&tail);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// 读取 manifest 的 `icons[].src`（数组范围内逐个提取）。
fn manifest_icon_hrefs(json: &str) -> Vec<String> {
    let mut out = Vec::new();
    let lower = json.to_ascii_lowercase();
    let Some(icons_pos) = lower.find("\"icons\"") else {
        return out;
    };
    let Some(array_rel) = lower[icons_pos..].find('[') else {
        return out;
    };
    let array_start = icons_pos + array_rel + 1;
    let array_end = lower[array_start..]
        .find(']')
        .map(|end| array_start + end)
        .unwrap_or(lower.len());
    let mut cursor = array_start;
    while let Some(rel) = lower[cursor..array_end].find("\"src\"") {
        let pos = cursor + rel;
        let rest = &json[pos + 5..];
        if let Some(value) = json_string_after_colon(rest) {
            out.push(value);
        }
        cursor = pos + 5;
    }
    out
}

/// 页面 `<link>` 里的图标引用（apple-touch-icon 优先，其余按出现顺序）。
fn html_icon_hrefs(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut preferred: Vec<String> = Vec::new();
    let mut others: Vec<String> = Vec::new();
    let mut cursor = 0;
    while let Some(rel) = lower[cursor..].find("<link") {
        let start = cursor + rel;
        let Some(end_rel) = lower[start..].find('>') else {
            break;
        };
        let end = start + end_rel;
        let tag_lower = &lower[start..end];
        if tag_lower.contains("rel=") && tag_lower.contains("icon") {
            if let Some(href) = attr_value(&html[start..end], "href") {
                if tag_lower.contains("apple-touch-icon") {
                    preferred.push(href);
                } else {
                    others.push(href);
                }
            }
        }
        cursor = end + 1;
    }
    preferred.extend(others);
    preferred
}

/// 页面里带 logo / brand 语义的 `<img>`，作为图标的兜底候选。
fn html_logo_hrefs(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut out: Vec<String> = Vec::new();
    let mut cursor = 0;
    while let Some(rel) = lower[cursor..].find("<img") {
        let start = cursor + rel;
        let Some(end_rel) = lower[start..].find('>') else {
            break;
        };
        let end = start + end_rel;
        let tag_lower = &lower[start..end];
        let branded = tag_lower.contains("logo")
            || tag_lower.contains("brand")
            || tag_lower.contains("site-mark");
        if branded {
            if let Some(src) = attr_value(&html[start..end], "src") {
                let ext_ok = {
                    let path = src.split(['?', '#']).next().unwrap_or(&src).to_ascii_lowercase();
                    ["png", "svg", "jpg", "jpeg", "webp", "ico", "gif"]
                        .iter()
                        .any(|ext| path.ends_with(&format!(".{ext}")))
                };
                if ext_ok {
                    out.push(src);
                }
            }
        }
        cursor = end + 1;
    }
    out
}

/// 取 JSON 片段里 `: "..."` 的字符串值（片段从键之后开始）。
fn json_string_after_colon(rest: &str) -> Option<String> {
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

/// 取 README 的首个自然段作为站点介绍。
///
/// 只认“像介绍”的行：跳过标题、徽章、图片、引用、表格、代码块与纯链接行，
/// 让导入后的介绍不是仓库名重复，而是一句能看懂的话。
fn extract_readme_summary(md: &str) -> Option<String> {
    let mut paragraph: Vec<&str> = Vec::new();
    let mut in_fence = false;
    for line in md.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if trimmed.is_empty() {
            if !paragraph.is_empty() {
                break;
            }
            continue;
        }
        if is_readme_noise(trimmed) {
            continue;
        }
        paragraph.push(trimmed);
    }
    if paragraph.is_empty() {
        return None;
    }
    let cleaned = clean_markdown(&paragraph.join(" "));
    if cleaned.chars().count() < MIN_SUMMARY_CHARS {
        return None;
    }
    sanitize_description(&cleaned)
}

/// README 里不像介绍的行：标题、徽章、图片、引用、表格、分隔线、目录链接。
fn is_readme_noise(line: &str) -> bool {
    if line.starts_with('#')
        || line.starts_with('>')
        || line.starts_with('|')
        || line.starts_with('<')
        || line.starts_with("![")
        || line.starts_with("[![")
        || line.starts_with("---")
        || line.starts_with("===")
    {
        return true;
    }
    if line.contains("shields.io") || line.contains("badge.svg") {
        return true;
    }
    line.starts_with("- [") || line.starts_with("* [")
}

/// 去 Markdown 标记，只留正文。
fn clean_markdown(raw: &str) -> String {
    let no_images = strip_markdown_images(raw);
    let no_links = strip_markdown_links(&no_images);
    let no_code = no_links.replace('`', "");
    let no_emphasis = no_code.replace("**", "").replace("__", "");
    no_emphasis.trim().to_owned()
}

/// `![alt](url)` 整段丢弃。
fn strip_markdown_images(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(pos) = rest.find("![") {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos + 2..];
        if let Some(close) = tail.find(']') {
            let after = &tail[close + 1..];
            if let Some(body) = after.strip_prefix('(') {
                if let Some(end) = body.find(')') {
                    rest = &body[end + 1..];
                    continue;
                }
            }
        }
        out.push('!');
        rest = &rest[pos + 1..];
    }
    out.push_str(rest);
    out
}

/// `[text](url)` 只留 `text`。
fn strip_markdown_links(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(pos) = rest.find('[') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos + 1..];
        if let Some(close) = tail.find(']') {
            let after = &tail[close + 1..];
            if let Some(body) = after.strip_prefix('(') {
                if let Some(end) = body.find(')') {
                    out.push_str(&tail[..close]);
                    rest = &body[end + 1..];
                    continue;
                }
            }
        }
        out.push('[');
        rest = tail;
    }
    out.push_str(rest);
    out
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
    fn readme_summary_fills_missing_description() {
        let zip = build_zip(&[
            (
                "mammalia-tree-main/index.html",
                "<html><head><title>哺乳动物演化树</title></head><body></body></html>",
            ),
            (
                "mammalia-tree-main/README.md",
                "# Mammalia-tree\n\n[![Deploy](https://img.shields.io/badge/build-passing-green)](https://example.com)\n\n![预览](./preview.png)\n\n基于 **Three.js** 的哺乳动物 2 亿年演化可视化，支持 3D 与 2D 两种浏览模式。\n\n## 用法\n\n打开即用。",
            ),
        ]);
        let identity = from_zip(Cursor::new(zip), "Mammalia-tree-main");
        let desc = identity.description.unwrap_or_default();
        assert!(desc.contains("Three.js"), "{desc}");
        assert!(desc.contains("2 亿年演化"), "{desc}");
        assert!(!desc.contains("shields.io"), "{desc}");
        assert!(!desc.contains("预览"), "{desc}");
        assert!(!desc.contains('*'), "{desc}");
    }

    #[test]
    fn logo_image_is_icon_fallback() {
        let html = "<html><body><img class=\"site-logo\" src=\"./assets/logo-mark.svg\"><img src=\"./photo.jpg\"></body></html>";
        let hrefs = html_logo_hrefs(html);
        assert_eq!(hrefs, vec!["./assets/logo-mark.svg".to_owned()]);
        // 外链与 data URI 交给 resolve_href 过滤，这里只保证带 logo 语义的本地图被认出。
        let external = html_logo_hrefs("<img id=\"brand\" src=\"https://cdn.example.com/logo.png\">");
        assert_eq!(external.len(), 1);
    }

    #[test]
    fn meta_description_beats_readme_summary() {
        let zip = build_zip(&[
            (
                "site-main/index.html",
                "<html><head><title>时序</title><meta name=\"description\" content=\"页面自带的介绍\"></head></html>",
            ),
            ("site-main/README.md", "# 时序\n\nREADME 里的介绍文字，长度肯定够用。"),
        ]);
        let identity = from_zip(Cursor::new(zip), "site-main");
        assert_eq!(identity.description.as_deref(), Some("页面自带的介绍"));
    }

    #[test]
    fn readme_without_prose_has_no_description() {
        let zip = build_zip(&[
            ("site-main/index.html", "<html><head><title>时序</title></head></html>"),
            (
                "site-main/README.md",
                "# 时序\n\n![shot](./a.png)\n\n- [文档](https://example.com)\n",
            ),
        ]);
        let identity = from_zip(Cursor::new(zip), "site-main");
        assert_eq!(identity.description, None);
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
        // 后半段是描述（含「地图」这类形态词），标题只留真正的名字。
        assert_eq!(identity.title, "江山时序");
        assert_eq!(identity.source, NameSource::TitleTag);
        // 文件名可读时沿用文件名做标识，避免既有地址漂移。
        assert_eq!(identity.slug, "jiangshan-map-1-4-0");
        assert_eq!(identity.entry_dir, None);
    }

    #[test]
    fn descriptive_tail_is_trimmed() {
        let cases = [
            (
                "史前动物博物馆 | 给 2–6 岁孩子的免费 3D 恐龙博物馆",
                "史前动物博物馆",
            ),
            ("古代诗词地图 · 诗人词家编年足迹 · 离线版", "古代诗词地图"),
            ("中华历史图谱 · Chinese History Atlas", "中华历史图谱"),
        ];
        for (raw, expect) in cases {
            assert_eq!(
                sanitize_title(raw).as_deref(),
                Some(expect),
                "原始标题：{raw}"
            );
        }
    }

    #[test]
    fn compound_name_is_kept_intact() {
        // 两段都是名字、且第二段不长也不含形态词时不做截断。
        assert_eq!(
            sanitize_title("引力 · 太阳系模型").as_deref(),
            Some("引力 · 太阳系模型")
        );
        assert_eq!(
            sanitize_title("哺乳动物演化树").as_deref(),
            Some("哺乳动物演化树")
        );
    }

    #[test]
    fn bracket_noise_is_stripped() {
        assert_eq!(
            sanitize_title("时间长河（源码版）").as_deref(),
            Some("时间长河")
        );
        assert_eq!(
            sanitize_title("江山时序 [离线版]").as_deref(),
            Some("江山时序")
        );
        // 括号里是真名字的一部分时不剥离。
        assert_eq!(
            sanitize_title("华夏纪年（战国至现代）").as_deref(),
            Some("华夏纪年（战国至现代）")
        );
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
