use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

/// Liveness probe — cheap, no I/O. A 200 here means the process is up
/// and the runtime is responsive. Kubernetes treats a failing liveness
/// probe as a reason to restart the pod, so it must not depend on any
/// external service.
pub async fn health() -> Json<Value> {
    Json(json!({ "data": { "status": "ok" } }))
}

/// Readiness probe — verifies the DB pool can round-trip a trivial
/// query. A 503 here tells the load balancer to stop routing traffic
/// to this instance without restarting the process.
pub async fn ready(State(pool): State<PgPool>) -> (StatusCode, Json<Value>) {
    match sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&pool)
        .await
    {
        Ok(_) => (
            StatusCode::OK,
            Json(json!({ "data": { "status": "ready" } })),
        ),
        Err(e) => {
            tracing::error!(error = %e, "readiness check failed: DB round-trip errored");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": { "message": "database not ready" } })),
            )
        }
    }
}
