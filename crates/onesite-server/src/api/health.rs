//! 健康检查接口。

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use crate::state::AppState;
use crate::store::sessions;

/// `GET /api/healthz`
///
/// 正常时返回 `200`：
/// ```json
/// {"ok":true,"version":"0.1.0","name":"onesite","schema_version":1,
///  "sessions_active":0,"uptime_secs":12}
/// ```
/// 数据库不可用返回 `503` 且 `ok=false`，便于守护进程 / 反向代理摘流量。
pub async fn healthz(State(state): State<AppState>) -> Response {
    let version = env!("CARGO_PKG_VERSION");

    let schema_version = match state.db.schema_version().await {
        Ok(version) => version,
        Err(err) => {
            tracing::error!(error = %err, "健康检查失败：数据库不可用");
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({
                    "ok": false,
                    "version": version,
                    "name": "onesite",
                    "error": "database_unavailable",
                })),
            )
                .into_response();
        }
    };

    let sessions_active = sessions::count_active(&state.db).await.unwrap_or(0);

    Json(json!({
        "ok": true,
        "version": version,
        "name": "onesite",
        "schema_version": schema_version,
        "sessions_active": sessions_active,
        "uptime_secs": state.uptime_secs(),
    }))
    .into_response()
}
