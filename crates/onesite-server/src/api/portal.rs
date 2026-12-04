//! 门户公开接口（匿名可访问）：引导数据、搜索、点击统计。
//!
//! 门户只暴露「可见」站点，隐藏站点既不出现在列表里，也不能被点击计数
//! （否则可通过点击统计反推出隐藏站点的存在）。

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use onesite_core::validate;

use crate::api::record_audit;
use crate::auth::json_ok;
use crate::error::ApiError;
use crate::state::AppState;
use crate::store::{categories, settings, sites};

/// 搜索查询参数。
#[derive(Debug, Default, Deserialize)]
pub struct SearchQuery {
    #[serde(alias = "keyword")]
    pub q: Option<String>,
}

/// `GET /api/portal/bootstrap`
///
/// 一次返回首页渲染所需的全部数据，避免首屏多次往返。
pub async fn bootstrap(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let site_list = sites::list_visible(&state.db).await?;
    // 门户只展示 logo、名称、简介与链接，不再下发技术标签，
    // 因此无需读取 tech 缓存，也不会为了探测去扫站点目录。
    let site_values: Vec<Value> = site_list
        .iter()
        .map(|site| serde_json::to_value(site).unwrap_or(Value::Null))
        .collect();
    // 门户只下发真的有站点的分类：空分类出现在筛选栏里只会让人以为筛坏了。
    let category_list: Vec<_> = categories::list(&state.db)
        .await?
        .into_iter()
        .filter(|category| category.site_count > 0)
        .collect();
    let stats = sites::portal_stats(&state.db).await?;
    let flat = settings::load(&state.db).await?;
    let grouped = settings::group(&flat);
    // 收款码只是「有没有自有图片 + 版本号」，真正的字节走 /donation/qr。
    let qr = crate::store::donation::meta(&state.db).await?;

    // 门户只下发展示相关的设置，避免把内部配置整包暴露给匿名访问者。
    let public_settings = json!({
        "site_name": flat.get("general.site_name").cloned().unwrap_or_default(),
        "site_description": flat.get("general.site_description").cloned().unwrap_or_default(),
        "icp": flat.get("general.icp").cloned().unwrap_or_default(),
        "footer": flat.get("general.footer").cloned().unwrap_or_default(),
        "theme": grouped
            .get("appearance")
            .and_then(|group| group.get("theme"))
            .cloned()
            .unwrap_or_else(|| "auto".to_owned()),
        "accent": grouped
            .get("appearance")
            .and_then(|group| group.get("accent"))
            .cloned()
            .unwrap_or_else(|| "#3b82f6".to_owned()),
        "logo": grouped
            .get("appearance")
            .and_then(|group| group.get("logo"))
            .cloned()
            .unwrap_or_default(),
        "show_stats": grouped
            .get("portal")
            .and_then(|group| group.get("show_stats"))
            .map(|value| value == "true")
            .unwrap_or(true),
        "default_view": grouped
            .get("portal")
            .and_then(|group| group.get("default_view"))
            .cloned()
            .unwrap_or_else(|| "grid".to_owned()),
        // 打赏：只下发展示所需字段，图片走只读地址 /donation/qr。
        "donation": {
            "enabled": grouped
                .get("donation")
                .and_then(|group| group.get("enabled"))
                .map(|value| matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                ))
                .unwrap_or(true),
            "title": grouped
                .get("donation")
                .and_then(|group| group.get("title"))
                .cloned()
                .unwrap_or_else(|| "打赏支持".to_owned()),
            "description": grouped
                .get("donation")
                .and_then(|group| group.get("description"))
                .cloned()
                .unwrap_or_default(),
            // 带上版本号，后台换图后门户无需清缓存也能拿到新图。
            "image_url": crate::api::donation::qr_url(qr.updated_at),
            "image_version": qr.updated_at,
            "image_custom": qr.custom,
        },
    });

    Ok(json_ok(json!({
        "settings": public_settings,
        "categories": category_list,
        "sites": site_values,
        "stats": {
            "total_sites": stats.visible_sites,
            "total_clicks": stats.total_clicks,
            "today_clicks": stats.today_clicks,
        },
        "generated_at": onesite_core::model::now_unix(),
    })))
}

/// `GET /api/portal/search?q=`
pub async fn search(
    State(state): State<AppState>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<Value>, ApiError> {
    let keyword = validate::normalize_search(query.q.as_deref())?;
    let Some(keyword) = keyword else {
        // 空关键词不报错，返回空结果，前端可直接清空列表。
        return Ok(json_ok(json!({ "q": "", "items": [], "total": 0 })));
    };

    let filter = sites::SiteFilter {
        keyword: Some(keyword.clone()),
        category_id: None,
        visible: Some(true),
    };
    let page = sites::list(
        &state.db,
        filter,
        validate::Pagination::new(Some(1), Some(50)),
    )
    .await?;

    Ok(json_ok(json!({
        "q": keyword,
        "items": page.items,
        "total": page.total,
    })))
}

/// `POST /api/portal/click/{site_id}`
///
/// 单事务内累加「累计点击数 + 当日点击数」，并发下不会丢计数。
pub async fn click(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(site_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let outcome = sites::increment_click(&state.db, site_id).await?;
    let Some(outcome) = outcome else {
        return Err(ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "not_found",
            "站点不存在或不可访问",
        ));
    };

    // 点击是高频操作，只在明细里记录站点与来源 IP，不记录 UA 以免日志膨胀。
    record_audit(
        &state,
        None,
        "portal.click",
        format!("site:{site_id}"),
        format!("day={};hits={}", outcome.day, outcome.hits),
        &headers,
    )
    .await;

    Ok(json_ok(json!({
        "site_id": outcome.site_id,
        "click_count": outcome.click_count,
        "today": outcome.day,
        "today_hits": outcome.hits,
    })))
}
