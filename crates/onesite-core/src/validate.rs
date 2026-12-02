//! 入参校验与分页规范化。
//!
//! 这一层只做「字符串 / 数值是否合法」的判断，不碰数据库与 HTTP，
//! 因此所有规则都可以在单元测试里独立验证；服务端 `store` 层在写库前调用，
//! 保证「接口校验」与「存储约束」使用同一套规则。

use crate::error::CoreError;

/// 单页条目上限（防止一次拉全表）。
pub const MAX_PAGE_SIZE: u32 = 100;
/// 默认每页条目数。
pub const DEFAULT_PAGE_SIZE: u32 = 20;
/// 站点标题最大长度。
pub const MAX_TITLE_LEN: usize = 64;
/// 站点 URL 最大长度。
pub const MAX_URL_LEN: usize = 2048;
/// 站点描述最大长度。
pub const MAX_DESCRIPTION_LEN: usize = 512;
/// 图标地址最大长度。
pub const MAX_ICON_LEN: usize = 512;
/// 站点 slug 最大长度。
pub const MAX_SLUG_LEN: usize = 64;
/// 分类名称最大长度。
pub const MAX_CATEGORY_NAME_LEN: usize = 32;
/// 分类图标键最大长度。
pub const MAX_CATEGORY_ICON_LEN: usize = 64;
/// 单条设置值最大长度。
pub const MAX_SETTINGS_VALUE_LEN: usize = 4096;
/// 搜索关键词最大长度。
pub const MAX_SEARCH_LEN: usize = 64;
/// 批量排序单次最大条目数。
pub const MAX_BATCH_IDS: usize = 500;

/// 与前端路由 / API 前缀冲突、不能作为站点 slug 的保留字。
pub const RESERVED_SLUGS: &[&str] = &[
    "api", "admin", "portal", "s", "static", "assets", "healthz", "login", "logout", "favicon",
];

/// 规范化后的分页参数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pagination {
    /// 页码，从 1 开始（传入 0 或负数一律按 1 处理）。
    pub page: u32,
    /// 每页条目数，落在 `1..=MAX_PAGE_SIZE`。
    pub per_page: u32,
    /// SQL `OFFSET`。
    pub offset: i64,
    /// SQL `LIMIT`。
    pub limit: i64,
}

impl Pagination {
    /// 归一化外部传入的分页参数：非法值收敛到合法区间，而不是报错。
    pub fn new(page: Option<u32>, per_page: Option<u32>) -> Self {
        let page = page.unwrap_or(1).max(1);
        let per_page = per_page
            .unwrap_or(DEFAULT_PAGE_SIZE)
            .clamp(1, MAX_PAGE_SIZE);
        let offset = i64::from(page - 1).saturating_mul(i64::from(per_page));
        Self {
            page,
            per_page,
            offset,
            limit: i64::from(per_page),
        }
    }

    /// 由总条数推算总页数（空集合为 0 页）。
    pub fn total_pages(&self, total: i64) -> i64 {
        if total <= 0 {
            0
        } else {
            (total + i64::from(self.per_page) - 1) / i64::from(self.per_page)
        }
    }
}

impl Default for Pagination {
    fn default() -> Self {
        Self::new(None, None)
    }
}

/// 把用户输入转成 `LIKE` 模式串，转义 `%` `_` `\`，配合 `ESCAPE '\'` 使用。
///
/// 这样用户在搜索框里输入 `100%` 时不会变成通配符。
pub fn like_pattern(raw: &str) -> String {
    let mut escaped = String::with_capacity(raw.len() + 2);
    escaped.push('%');
    for ch in raw.chars() {
        match ch {
            '%' | '_' | '\\' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            other => escaped.push(other),
        }
    }
    escaped.push('%');
    escaped
}

/// 校验分类名称：去空白后 1..=`MAX_CATEGORY_NAME_LEN`，且不含控制字符。
pub fn normalize_category_name(raw: &str) -> Result<String, CoreError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(CoreError::Validation("分类名称不能为空".to_owned()));
    }
    if name.chars().count() > MAX_CATEGORY_NAME_LEN {
        return Err(CoreError::Validation(format!(
            "分类名称不能超过 {MAX_CATEGORY_NAME_LEN} 个字符"
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(CoreError::Validation("分类名称不能包含控制字符".to_owned()));
    }
    Ok(name.to_owned())
}

/// 校验分类图标键（允许为空，前端按图标名渲染）。
pub fn normalize_category_icon(raw: &str) -> Result<String, CoreError> {
    let icon = raw.trim();
    if icon.chars().count() > MAX_CATEGORY_ICON_LEN {
        return Err(CoreError::Validation(format!(
            "图标键不能超过 {MAX_CATEGORY_ICON_LEN} 个字符"
        )));
    }
    if !icon
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
    {
        return Err(CoreError::Validation(
            "图标键只能包含字母、数字、下划线与短横线".to_owned(),
        ));
    }
    Ok(icon.to_owned())
}

/// 校验站点标题。
pub fn normalize_site_title(raw: &str) -> Result<String, CoreError> {
    let title = raw.trim();
    if title.is_empty() {
        return Err(CoreError::Validation("站点标题不能为空".to_owned()));
    }
    if title.chars().count() > MAX_TITLE_LEN {
        return Err(CoreError::Validation(format!(
            "站点标题不能超过 {MAX_TITLE_LEN} 个字符"
        )));
    }
    if title.chars().any(char::is_control) {
        return Err(CoreError::Validation("站点标题不能包含控制字符".to_owned()));
    }
    Ok(title.to_owned())
}

/// 校验站点跳转地址：
///
/// - 外链站点：仅允许 `http` / `https`；
/// - 托管站点：允许站内绝对路径（如 `/s/demo/`），换域名或走反代后依然有效。
pub fn normalize_site_url(raw: &str) -> Result<String, CoreError> {
    let url = raw.trim();
    if url.is_empty() {
        return Err(CoreError::Validation("站点地址不能为空".to_owned()));
    }
    if url.chars().count() > MAX_URL_LEN {
        return Err(CoreError::Validation(format!(
            "站点地址不能超过 {MAX_URL_LEN} 个字符"
        )));
    }
    if url.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return Err(CoreError::Validation(
            "站点地址不能包含空白或控制字符".to_owned(),
        ));
    }
    if url.starts_with('/') {
        // `//host/path` 是协议相对地址，会指向站外，不予接受。
        if url.starts_with("//") {
            return Err(CoreError::Validation(
                "站点地址不能使用协议相对地址，请填写 http(s) 或站内路径".to_owned(),
            ));
        }
        return Ok(url.to_owned());
    }
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(CoreError::Validation(
            "站点地址必须以 http:// 或 https:// 开头".to_owned(),
        ));
    }
    // 只有协议头、没有主机名的地址（如 `https://`）视为非法。
    let after_scheme = &url[url.find("//").map_or(url.len(), |idx| idx + 2)..];
    if after_scheme.is_empty() || after_scheme.starts_with('/') {
        return Err(CoreError::Validation("站点地址缺少主机名".to_owned()));
    }
    Ok(url.to_owned())
}

/// 校验可选的文本字段（描述），允许为空。
pub fn normalize_optional_text(
    raw: Option<&str>,
    max_len: usize,
    field: &str,
) -> Result<String, CoreError> {
    let text = raw.unwrap_or("").trim();
    if text.chars().count() > max_len {
        return Err(CoreError::Validation(format!(
            "{field}不能超过 {max_len} 个字符"
        )));
    }
    if text.chars().any(|ch| ch == '\0') {
        return Err(CoreError::Validation(format!("{field}不能包含空字符")));
    }
    Ok(text.to_owned())
}

/// 校验图标地址：允许空、`http(s)://`、站内绝对路径与 `data:image/` 内联图。
pub fn normalize_icon_url(raw: Option<&str>) -> Result<String, CoreError> {
    let icon = normalize_optional_text(raw, MAX_ICON_LEN, "图标地址")?;
    if icon.is_empty() {
        return Ok(icon);
    }
    let lower = icon.to_ascii_lowercase();
    let allowed = lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("data:image/")
        || icon.starts_with('/');
    if !allowed {
        return Err(CoreError::Validation(
            "图标地址必须是 http(s)、站内路径或 data:image 内联数据".to_owned(),
        ));
    }
    Ok(icon)
}

/// 校验并规范化站点 slug。
///
/// 规则：小写字母 / 数字 / 短横线，1..=64 位，不得以短横线开头或结尾，
/// 不得包含 `.`、`/`、`\`（从根上排除路径穿越与隐藏文件），且不能是保留字。
pub fn normalize_slug(raw: &str) -> Result<String, CoreError> {
    let slug = raw.trim().to_ascii_lowercase();
    if slug.is_empty() {
        return Err(CoreError::Validation("站点标识不能为空".to_owned()));
    }
    if slug.chars().count() > MAX_SLUG_LEN {
        return Err(CoreError::Validation(format!(
            "站点标识不能超过 {MAX_SLUG_LEN} 个字符"
        )));
    }
    if !slug
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
    {
        return Err(CoreError::Validation(
            "站点标识只能包含小写字母、数字与短横线".to_owned(),
        ));
    }
    if slug.starts_with('-') || slug.ends_with('-') {
        return Err(CoreError::Validation(
            "站点标识不能以短横线开头或结尾".to_owned(),
        ));
    }
    if RESERVED_SLUGS.contains(&slug.as_str()) {
        return Err(CoreError::Validation(format!(
            "站点标识 `{slug}` 为系统保留字，请更换"
        )));
    }
    Ok(slug)
}

/// 校验批量排序的 ID 列表：非空、不超过上限、均为正数且不重复。
pub fn validate_ids(ids: &[i64]) -> Result<(), CoreError> {
    if ids.is_empty() {
        return Err(CoreError::Validation("ID 列表不能为空".to_owned()));
    }
    if ids.len() > MAX_BATCH_IDS {
        return Err(CoreError::Validation(format!(
            "单次最多提交 {MAX_BATCH_IDS} 条排序"
        )));
    }
    let mut seen = std::collections::HashSet::with_capacity(ids.len());
    for id in ids {
        if *id <= 0 {
            return Err(CoreError::Validation("ID 必须为正整数".to_owned()));
        }
        if !seen.insert(*id) {
            return Err(CoreError::Validation("ID 列表存在重复项".to_owned()));
        }
    }
    Ok(())
}

/// 校验设置键：`group.name` 形式，仅小写字母、数字、点、下划线与短横线。
pub fn normalize_settings_key(raw: &str) -> Result<String, CoreError> {
    let key = raw.trim();
    if key.is_empty() {
        return Err(CoreError::Validation("设置键不能为空".to_owned()));
    }
    if key.chars().count() > 64 {
        return Err(CoreError::Validation("设置键不能超过 64 个字符".to_owned()));
    }
    if !key
        .chars()
        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '.' | '_' | '-'))
    {
        return Err(CoreError::Validation(
            "设置键只能包含小写字母、数字、点、下划线与短横线".to_owned(),
        ));
    }
    let (group, name) = key
        .split_once('.')
        .ok_or_else(|| CoreError::Validation("设置键必须为 `分组.名称` 形式".to_owned()))?;
    if group.is_empty() || name.is_empty() {
        return Err(CoreError::Validation(
            "设置键必须为 `分组.名称` 形式".to_owned(),
        ));
    }
    Ok(key.to_owned())
}

/// 校验设置值：长度上限内且不含空字符。
pub fn normalize_settings_value(raw: &str) -> Result<String, CoreError> {
    if raw.chars().count() > MAX_SETTINGS_VALUE_LEN {
        return Err(CoreError::Validation(format!(
            "设置值不能超过 {MAX_SETTINGS_VALUE_LEN} 个字符"
        )));
    }
    if raw.contains('\0') {
        return Err(CoreError::Validation("设置值不能包含空字符".to_owned()));
    }
    Ok(raw.to_owned())
}

/// 规范化搜索关键词：去空白、限长；空串返回 `None`（表示不过滤）。
pub fn normalize_search(raw: Option<&str>) -> Result<Option<String>, CoreError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let keyword = raw.trim();
    if keyword.is_empty() {
        return Ok(None);
    }
    if keyword.chars().count() > MAX_SEARCH_LEN {
        return Err(CoreError::Validation(format!(
            "搜索关键词不能超过 {MAX_SEARCH_LEN} 个字符"
        )));
    }
    Ok(Some(keyword.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pagination_clamps_into_range() {
        let page = Pagination::new(None, None);
        assert_eq!((page.page, page.per_page), (1, DEFAULT_PAGE_SIZE));
        assert_eq!((page.offset, page.limit), (0, 20));

        let page = Pagination::new(Some(0), Some(0));
        assert_eq!((page.page, page.per_page), (1, 1));

        let page = Pagination::new(Some(3), Some(1000));
        assert_eq!((page.page, page.per_page), (3, MAX_PAGE_SIZE));
        assert_eq!(page.offset, 200);

        // 超大页码不应溢出
        let page = Pagination::new(Some(u32::MAX), Some(100));
        assert!(page.offset > 0);
    }

    #[test]
    fn total_pages_rounds_up() {
        let page = Pagination::new(None, Some(10));
        assert_eq!(page.total_pages(0), 0);
        assert_eq!(page.total_pages(1), 1);
        assert_eq!(page.total_pages(10), 1);
        assert_eq!(page.total_pages(11), 2);
    }

    #[test]
    fn slug_rules_reject_traversal() {
        assert_eq!(normalize_slug(" Blog ").unwrap(), "blog");
        assert_eq!(normalize_slug("my-site-01").unwrap(), "my-site-01");
        for bad in [
            "",
            "..",
            "../../etc",
            "a/b",
            "a\\b",
            ".hidden",
            "-lead",
            "trail-",
            "有中文",
            "api",
            "admin",
            "s",
            "with space",
        ] {
            assert!(normalize_slug(bad).is_err(), "`{bad}` 应被拒绝");
        }
        assert!(normalize_slug(&"a".repeat(MAX_SLUG_LEN + 1)).is_err());
    }

    #[test]
    fn site_url_accepts_http_and_internal_paths() {
        assert_eq!(
            normalize_site_url(" https://example.com/a?b=1 ").unwrap(),
            "https://example.com/a?b=1"
        );
        assert_eq!(normalize_site_url("/s/demo/").unwrap(), "/s/demo/");
        for bad in [
            "",
            "javascript:alert(1)",
            "ftp://example.com",
            "example.com",
            "https://",
            "https:///path",
            "https://exa mple.com",
            "//evil.example.com/x",
        ] {
            assert!(normalize_site_url(bad).is_err(), "`{bad}` 应被拒绝");
        }
    }

    #[test]
    fn title_and_category_name_lengths_are_enforced() {
        assert_eq!(normalize_site_title("  工具站 ").unwrap(), "工具站");
        assert!(normalize_site_title("").is_err());
        assert!(normalize_site_title(&"标".repeat(MAX_TITLE_LEN + 1)).is_err());

        assert_eq!(normalize_category_name(" 工作 ").unwrap(), "工作");
        assert!(normalize_category_name("   ").is_err());
        assert!(normalize_category_name(&"类".repeat(MAX_CATEGORY_NAME_LEN + 1)).is_err());

        assert_eq!(normalize_category_icon(" briefcase ").unwrap(), "briefcase");
        assert!(normalize_category_icon("bad icon").is_err());
    }

    #[test]
    fn icon_url_accepts_relative_and_data_urls() {
        assert_eq!(normalize_icon_url(None).unwrap(), "");
        assert_eq!(
            normalize_icon_url(Some("/static/a.png")).unwrap(),
            "/static/a.png"
        );
        assert!(normalize_icon_url(Some("javascript:alert(1)")).is_err());
        assert!(normalize_icon_url(Some("ftp://x/y.png")).is_err());
    }

    #[test]
    fn ids_must_be_positive_unique() {
        assert!(validate_ids(&[1, 2, 3]).is_ok());
        assert!(validate_ids(&[]).is_err());
        assert!(validate_ids(&[0]).is_err());
        assert!(validate_ids(&[1, 1]).is_err());
    }

    #[test]
    fn settings_key_requires_group_prefix() {
        assert_eq!(
            normalize_settings_key(" general.site_name ").unwrap(),
            "general.site_name"
        );
        for bad in [
            "",
            "site_name",
            "General.site",
            ".name",
            "general.",
            "general.na me",
        ] {
            assert!(normalize_settings_key(bad).is_err(), "`{bad}` 应被拒绝");
        }
        assert!(normalize_settings_value("").is_ok());
    }

    #[test]
    fn like_pattern_escapes_wildcards() {
        assert_eq!(like_pattern("100%"), "%100\\%%");
        assert_eq!(like_pattern("a_b"), "%a\\_b%");
        assert_eq!(like_pattern("c\\d"), "%c\\\\d%");
        assert_eq!(like_pattern(""), "%%");
    }

    #[test]
    fn search_keyword_is_trimmed_and_limited() {
        assert_eq!(normalize_search(None).unwrap(), None);
        assert_eq!(normalize_search(Some("   ")).unwrap(), None);
        assert_eq!(
            normalize_search(Some(" rust ")).unwrap(),
            Some("rust".to_owned())
        );
        assert!(normalize_search(Some(&"k".repeat(MAX_SEARCH_LEN + 1))).is_err());
    }
}
