//! 分类管理接口（全部写操作需登录 + CSRF，并落审计日志）。

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::{record_audit, require_csrf};
use crate::auth::json_ok;
use crate::auth::session::Session;
use crate::error::ApiError;
use crate::state::AppState;
use crate::store::categories::{self, CategoryUpdate};

/// 新增分类请求体。
#[derive(Debug, Deserialize)]
pub struct CreateCategoryRequest {
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub sort_order: Option<i64>,
}

/// 更新分类请求体（未提供的字段保持原值）。
#[derive(Debug, Deserialize)]
pub struct UpdateCategoryRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub sort_order: Option<i64>,
}

/// 批量排序请求体。
#[derive(Debug, Deserialize)]
pub struct ReorderRequest {
    pub ids: Vec<i64>,
}

fn parse_json<T>(payload: Result<Json<T>, JsonRejection>, what: &str) -> Result<T, ApiError> {
    payload.map(|Json(value)| value).map_err(|rej| {
        ApiError::bad_request(
            "invalid_body",
            format!("{what}请求体无效：{}", rej.body_text()),
        )
    })
}

/// `GET /api/categories`
pub async fn list(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let items = categories::list(&state.db).await?;
    Ok(json_ok(json!({
        "items": items,
        "total": items.len(),
    })))
}

/// `POST /api/categories`
pub async fn create(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    payload: Result<Json<CreateCategoryRequest>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    let request = parse_json(payload, "新增分类")?;
    let icon = request.icon.unwrap_or_default();

    let category = categories::create(&state.db, &request.name, &icon, request.sort_order).await?;
    record_audit(
        &state,
        Some(session.0.user.id),
        "category.create",
        format!("category:{}", category.id),
        format!("name={};icon={}", category.name, category.icon),
        &headers,
    )
    .await;
    Ok(json_ok(category))
}

/// `PATCH /api/categories/{id}`
pub async fn update(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Path(id): Path<i64>,
    payload: Result<Json<UpdateCategoryRequest>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    let request = parse_json(payload, "更新分类")?;

    let patch = CategoryUpdate {
        name: request.name,
        icon: request.icon,
        sort_order: request.sort_order,
    };
    let category = categories::update(&state.db, id, patch).await?;
    record_audit(
        &state,
        Some(session.0.user.id),
        "category.update",
        format!("category:{id}"),
        format!("name={};sort_order={}", category.name, category.sort_order),
        &headers,
    )
    .await;
    Ok(json_ok(category))
}

/// `POST /api/categories/reorder`
pub async fn reorder(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    payload: Result<Json<ReorderRequest>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    let request = parse_json(payload, "分类排序")?;
    let updated = categories::reorder(&state.db, &request.ids).await?;
    record_audit(
        &state,
        Some(session.0.user.id),
        "category.reorder",
        "category:*".to_owned(),
        format!("ids={:?}", request.ids),
        &headers,
    )
    .await;
    Ok(json_ok(json!({ "updated": updated })))
}

/// `DELETE /api/categories/{id}`
pub async fn delete(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    require_csrf(&headers, &state)?;
    categories::delete(&state.db, id).await?;
    record_audit(
        &state,
        Some(session.0.user.id),
        "category.delete",
        format!("category:{id}"),
        "分类已删除，其下站点转为未分类".to_owned(),
        &headers,
    )
    .await;
    Ok(json_ok(json!({ "deleted": id })))
}
