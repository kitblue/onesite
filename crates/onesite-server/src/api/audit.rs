//! 审计日志查询接口（仅管理员）。

use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::Value;

use onesite_core::validate::Pagination;

use crate::api::ensure_admin;
use crate::auth::json_ok;
use crate::auth::session::Session;
use crate::error::ApiError;
use crate::state::AppState;
use crate::store::audit;

/// 审计查询参数。
#[derive(Debug, Default, Deserialize)]
pub struct AuditQuery {
    pub page: Option<u32>,
    pub per_page: Option<u32>,
}

/// `GET /api/audit`
pub async fn list(
    State(state): State<AppState>,
    session: Session,
    Query(query): Query<AuditQuery>,
) -> Result<Json<Value>, ApiError> {
    ensure_admin(&session)?;
    let pagination = Pagination::new(query.page, query.per_page);
    let page = audit::list(&state.db, pagination).await?;
    Ok(json_ok(page))
}
