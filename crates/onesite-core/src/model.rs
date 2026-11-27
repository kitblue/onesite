//! 领域模型：用户、角色与时间工具。
//!
//! 这一层只表达「业务上是什么」，不关心存储实现；`store` 层负责行映射。

use serde::{Deserialize, Serialize};

/// 用户角色。3.0 采用「管理员 / 普通成员」两档，后续可扩展。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// 管理员：可管理站点、分类与用户。
    Admin,
    /// 普通成员：可浏览、收藏与记录点击。
    #[default]
    User,
}

impl Role {
    /// 落库与 API 输出统一使用的小写字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::User => "user",
        }
    }

    /// 从数据库或请求参数解析角色，未知值返回 `None`。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "admin" => Some(Self::Admin),
            "user" => Some(Self::User),
            _ => None,
        }
    }

    /// 是否为管理员。
    pub const fn is_admin(self) -> bool {
        matches!(self, Self::Admin)
    }
}

/// 对外可见的用户视图（不含口令哈希）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub role: Role,
    /// 是否必须先修改口令（首次创建的 admin 为 true）。
    pub must_change_password: bool,
    /// 创建时间（Unix 秒）。
    pub created_at: i64,
    /// 最近一次成功登录时间（Unix 秒）。
    pub last_login_at: Option<i64>,
}

/// 带口令哈希的凭据，仅在登录校验链路内部流转。
#[derive(Debug, Clone)]
pub struct Credential {
    pub user: User,
    pub password_hash: String,
}

/// 分类视图。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Category {
    pub id: i64,
    pub name: String,
    /// 图标键（前端映射到具体图标），可为空。
    pub icon: String,
    pub sort_order: i64,
    pub created_at: i64,
    /// 该分类下的站点数量（列表查询时聚合得到）。
    pub site_count: i64,
}

/// 站点视图。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Site {
    pub id: i64,
    pub title: String,
    /// 点击跳转地址。
    pub url: String,
    pub description: String,
    pub icon_url: String,
    pub category_id: Option<i64>,
    /// 托管标识；非 `None` 表示可通过 `/s/{slug}/` 访问。
    pub slug: Option<String>,
    pub sort_order: i64,
    pub is_pinned: bool,
    pub is_visible: bool,
    pub click_count: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

/// 分页结果外壳。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub page: u32,
    pub per_page: u32,
    pub total_pages: i64,
}

impl<T> Page<T> {
    /// 由条目与分页参数组装响应体。
    pub fn new(items: Vec<T>, total: i64, pagination: &crate::validate::Pagination) -> Self {
        Self {
            items,
            total,
            page: pagination.page,
            per_page: pagination.per_page,
            total_pages: pagination.total_pages(total),
        }
    }
}

/// 审计日志条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AuditLog {
    pub id: i64,
    pub actor_id: Option<i64>,
    /// 操作者用户名（`LEFT JOIN users` 取得；用户已删除或系统动作为 `None`）。
    pub actor_name: Option<String>,
    /// 动作标识，如 `site.create`、`settings.update`。
    pub action: String,
    /// 目标标识，如 `site:12`。
    pub target: String,
    pub detail: String,
    pub ip: Option<String>,
    pub created_at: i64,
}

/// 当前 UTC 时间的 Unix 秒，全工程统一时间源。
pub fn now_unix() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

/// Unix 秒 → `YYYY-MM-DD`（UTC），供点击统计按天归档使用。
pub fn unix_to_day(ts: i64) -> String {
    match time::OffsetDateTime::from_unix_timestamp(ts) {
        Ok(moment) => format!(
            "{:04}-{:02}-{:02}",
            moment.year(),
            u8::from(moment.month()),
            moment.day()
        ),
        Err(_) => "1970-01-01".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_roundtrip() {
        assert_eq!(Role::Admin.as_str(), "admin");
        assert_eq!(Role::User.as_str(), "user");
        assert_eq!(Role::parse(" ADMIN "), Some(Role::Admin));
        assert_eq!(Role::parse("guest"), None);
        assert!(Role::Admin.is_admin());
        assert!(!Role::User.is_admin());
        assert_eq!(Role::default(), Role::User);
    }

    #[test]
    fn user_serializes_without_hash() {
        let user = User {
            id: 1,
            username: "admin".to_owned(),
            role: Role::Admin,
            must_change_password: true,
            created_at: 1_700_000_000,
            last_login_at: None,
        };
        let json = serde_json::to_string(&user).expect("序列化应成功");
        assert!(json.contains("\"role\":\"admin\""));
        // `must_change_password` 是允许下发的标志位；口令散列绝不可出现在响应里。
        assert!(!json.contains("password_hash"));
        assert!(!json.contains("credential"));
        assert!(json.contains("\"must_change_password\":true"));
    }

    #[test]
    fn day_formatting_is_utc_based() {
        assert_eq!(unix_to_day(0), "1970-01-01");
        assert_eq!(unix_to_day(1_700_000_000), "2023-11-14");
        assert_eq!(unix_to_day(i64::MAX), "1970-01-01");
    }

    #[test]
    fn now_unix_is_plausible() {
        // 2020-01-01 之后、2100 年之前，防止误用毫秒时间戳
        let now = now_unix();
        assert!(now > 1_577_836_800);
        assert!(now < 4_102_444_800);
    }
}
