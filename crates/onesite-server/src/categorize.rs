//! 站点分类自动识别：把「标题 / 简介 / 站点标识」映射到既有分类。
//!
//! 导入一个静态包时，标题与简介能从包内元数据里读到，但分类此前只能由人手动
//! 指定，结果新站点几乎全部堆在默认分类里。这里用一套轻量主题词库做推断：
//!
//! 1. 分类名本身就是最强的信号——标题里出现「历史」「文学」这样的字样，直接高分；
//! 2. 词库给每个主题补上同义说法与典型关键词（`资治通鉴` -> 历史、`诗人` -> 文学）；
//! 3. 命中不足阈值时宁可返回 `None`，也不把站点硬塞进一个不相关的分类。
//!
//! 只读推断，不写库；是否落库由调用方决定。

use onesite_core::model::Category;

/// 命中阈值：低于这个分数视为「看不出来」，交给人工选择。
const MIN_SCORE: i64 = 5;

/// 分类名命中标题的权重。
const NAME_HIT_TITLE: i64 = 10;
/// 分类名命中简介的权重。
const NAME_HIT_DESC: i64 = 6;
/// 别名命中标题的权重。
const ALIAS_HIT_TITLE: i64 = 6;
/// 别名命中简介的权重。
const ALIAS_HIT_DESC: i64 = 3;
/// 关键词命中标题的权重（单个），最多累计 [`KEYWORD_TITLE_CAP`] 个。
const KEYWORD_HIT_TITLE: i64 = 5;
/// 关键词命中简介的权重（单个），最多累计 [`KEYWORD_DESC_CAP`] 个。
const KEYWORD_HIT_DESC: i64 = 3;
const KEYWORD_TITLE_CAP: i64 = 3;
const KEYWORD_DESC_CAP: i64 = 3;
/// 站点标识（slug）命中英文关键词的权重。
const SLUG_HIT: i64 = 3;

/// 一个主题：规范名 + 同义写法 + 典型关键词。
struct Theme {
    /// 规范名（与分类名归一后比较）。
    name: &'static str,
    /// 分类可能使用的其它写法（含英文）。
    aliases: &'static [&'static str],
    /// 该主题的典型关键词。
    keywords: &'static [&'static str],
}

/// 内置主题词库。只覆盖最常见的中文站点主题，用户自定义分类名仍走字面匹配。
const THEMES: &[Theme] = &[
    Theme {
        name: "历史",
        aliases: &["历史", "人文历史", "历史地理", "史料", "history"],
        keywords: &[
            "历史", "朝代", "王朝", "疆域", "帝王", "通史", "史记", "资治通鉴", "编年",
            "年表", "考古", "文明", "帝国", "民国", "战国", "先秦", "三国", "年号", "舆图",
            "古地图", "dynasty", "chronicle", "timeline", "history",
        ],
    },
    Theme {
        name: "文学",
        aliases: &["文学", "诗词", "古籍", "书库", "阅读", "literature"],
        keywords: &[
            "诗", "词", "文学", "小说", "散文", "古籍", "文集", "诗人", "词人", "唐诗",
            "宋词", "元曲", "楚辞", "文选", "名著", "经典", "阅读", "书库", "poem",
            "poetry", "classic", "novel",
        ],
    },
    Theme {
        name: "学习",
        aliases: &["学习", "教育", "知识", "教程", "study", "learn"],
        keywords: &[
            "学习", "教程", "课程", "知识", "百科", "教育", "教材", "指南", "手册", "讲义",
            "入门", "自学", "题库", "考试", "课件", "academy", "course", "tutorial",
            "guide", "documentation",
        ],
    },
    Theme {
        name: "艺术",
        aliases: &["艺术", "设计", "美术", "art", "design"],
        keywords: &[
            "艺术", "绘画", "美术", "设计", "画廊", "摄影", "书法", "雕塑", "配色", "海报",
            "gallery", "painting", "design",
        ],
    },
    Theme {
        name: "娱乐",
        aliases: &["娱乐", "休闲", "游戏", "game", "fun"],
        keywords: &[
            "游戏", "娱乐", "休闲", "小游戏", "益智", "趣味", "互动", "动画", "玩具",
            "game", "play",
        ],
    },
    Theme {
        name: "工具",
        aliases: &["工具", "效率", "实用", "开发", "工具箱", "tool", "utility"],
        keywords: &[
            "工具", "转换", "生成器", "编辑器", "格式化", "计算器", "工具箱", "效率",
            "在线工具", "tool", "converter", "generator", "editor", "formatter",
        ],
    },
    Theme {
        name: "科学",
        aliases: &["科学", "科普", "自然", "生物", "天文", "地理", "science"],
        keywords: &[
            "科学", "科普", "生物", "演化", "进化", "天文", "星系", "太阳系", "行星", "地理",
            "地图", "物种", "恐龙", "哺乳", "植物", "物理", "化学", "数学", "宇宙", "地质",
            "生态", "science", "biology", "evolution", "astronomy", "atlas",
        ],
    },
    Theme {
        name: "影视",
        aliases: &["影视", "电影", "视频", "movie", "video"],
        keywords: &[
            "影视", "电影", "视频", "纪录片", "动漫", "番剧", "剧集", "movie", "film",
            "video", "cinema",
        ],
    },
    Theme {
        name: "音乐",
        aliases: &["音乐", "音频", "music"],
        keywords: &["音乐", "音频", "歌", "专辑", "乐器", "music", "audio", "song"],
    },
    Theme {
        name: "生活",
        aliases: &["生活", "美食", "健康", "life"],
        keywords: &["生活", "美食", "菜谱", "健康", "运动", "旅行", "food", "recipe", "travel"],
    },
];

/// 分类推断结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryMatch {
    /// 命中的分类 id。
    pub id: i64,
    /// 分类名（用于日志与前端提示）。
    pub name: String,
    /// 得分，越高越可信。
    pub score: i64,
}

/// 文本归一：小写、去空白。
fn normalize(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .flat_map(|ch| ch.to_lowercase())
        .collect()
}

/// 找出与分类名对应的内置主题：先比规范名，再比别名。
fn theme_of(category: &str) -> Option<&'static Theme> {
    let normalized = normalize(category);
    THEMES.iter().find(|theme| {
        normalize(theme.name) == normalized
            || theme.aliases.iter().any(|alias| normalize(alias) == normalized)
    })
}

/// 关键词是否足够具有区分度，避免「诗」这类单字在无关文本里误命中。
fn usable_keyword(keyword: &str) -> bool {
    let chars = keyword.chars().count();
    if keyword.is_ascii() {
        chars >= 3
    } else {
        chars >= 1
    }
}

/// 统计关键词命中数（大小写不敏感，纯子串匹配）。
fn count_hits(text: &str, keywords: &[&str], cap: i64) -> i64 {
    if text.is_empty() {
        return 0;
    }
    let mut hits = 0;
    for keyword in keywords {
        if !usable_keyword(keyword) {
            continue;
        }
        if text.contains(&normalize(keyword)) {
            hits += 1;
            if hits >= cap {
                break;
            }
        }
    }
    hits
}

/// 为单个分类打分。
fn score_for(category: &Category, title: &str, desc: &str, slug: &str) -> i64 {
    let name = normalize(&category.name);
    let mut score = 0;

    // 1. 分类名直接出现在标题 / 简介里，是最可靠的信号。
    if name.chars().count() >= 2 {
        if title.contains(&name) {
            score += NAME_HIT_TITLE;
        } else if desc.contains(&name) {
            score += NAME_HIT_DESC;
        }
    }

    let Some(theme) = theme_of(&category.name) else {
        return score;
    };

    // 2. 同义写法。
    for alias in theme.aliases {
        let alias = normalize(alias);
        if alias == name || alias.chars().count() < 2 {
            continue;
        }
        if title.contains(&alias) {
            score += ALIAS_HIT_TITLE;
            break;
        }
        if desc.contains(&alias) {
            score += ALIAS_HIT_DESC;
            break;
        }
    }

    // 3. 主题关键词。
    score += count_hits(title, theme.keywords, KEYWORD_TITLE_CAP) * KEYWORD_HIT_TITLE;
    score += count_hits(desc, theme.keywords, KEYWORD_DESC_CAP) * KEYWORD_HIT_DESC;

    // 4. 站点标识（英文）命中主题词。
    if !slug.is_empty()
        && theme
            .keywords
            .iter()
            .filter(|keyword| keyword.is_ascii())
            .any(|keyword| slug.contains(&normalize(keyword)))
    {
        score += SLUG_HIT;
    }

    score
}

/// 推断最匹配的分类；看不出来时返回 `None`。
///
/// `categories` 的顺序即同分时的优先顺序（调用方按 `sort_order` 传入）。
pub fn classify(
    title: &str,
    description: &str,
    slug: &str,
    categories: &[Category],
) -> Option<CategoryMatch> {
    let lowered_title = title.to_lowercase();
    let title = normalize(&lowered_title);
    let description = normalize(description);
    let slug = slug.to_lowercase();

    let mut best: Option<CategoryMatch> = None;
    for category in categories {
        let score = score_for(category, &title, &description, &slug);
        if score < MIN_SCORE {
            continue;
        }
        let better = best.as_ref().map(|item| score > item.score).unwrap_or(true);
        if better {
            best = Some(CategoryMatch {
                id: category.id,
                name: category.name.clone(),
                score,
            });
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn category(id: i64, name: &str) -> Category {
        Category {
            id,
            name: name.to_owned(),
            icon: String::new(),
            sort_order: id,
            created_at: 0,
            site_count: 0,
        }
    }

    fn sample() -> Vec<Category> {
        vec![
            category(1, "常用"),
            category(2, "历史"),
            category(3, "学习"),
            category(4, "文学"),
        ]
    }

    #[test]
    fn category_name_in_title_wins() {
        let hit = classify("江山时序 · 中国历史地图时间轴", "", "jiangshan", &sample()).unwrap();
        assert_eq!(hit.id, 2);
        assert!(hit.score >= NAME_HIT_TITLE);
    }

    #[test]
    fn keywords_drive_literature() {
        let hit = classify("古代诗词地图", "诗人词家编年足迹", "gudai", &sample()).unwrap();
        assert_eq!(hit.id, 4);
    }

    #[test]
    fn unknown_topic_is_not_forced() {
        assert!(classify("哺乳动物演化树", "", "mammalia-tree", &sample()).is_none());
    }

    #[test]
    fn science_theme_matches_when_category_exists() {
        let mut categories = sample();
        categories.push(category(9, "科学"));
        let hit = classify("哺乳动物演化树", "2 亿年哺乳动物演化可视化", "", &categories).unwrap();
        assert_eq!(hit.id, 9);
    }

    #[test]
    fn custom_category_name_matches_verbatim() {
        let mut categories = sample();
        categories.push(category(7, "地图集"));
        let hit = classify("世界地图集", "", "", &categories).unwrap();
        assert_eq!(hit.id, 7);
    }

    #[test]
    fn description_hit_is_enough_when_title_is_plain() {
        let hit = classify(
            "OneSite 演示",
            "一部按朝代编排的中国通史时间轴",
            "demo",
            &sample(),
        )
        .unwrap();
        assert_eq!(hit.id, 2);
    }

    #[test]
    fn empty_input_never_matches() {
        assert!(classify("", "", "", &sample()).is_none());
    }
}
