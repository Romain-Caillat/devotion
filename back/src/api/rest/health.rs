use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::services::file_service;

/// Liveness probe — cheap, no I/O. A 200 here means the process is up
/// and the runtime is responsive. Kubernetes treats a failing liveness
/// probe as a reason to restart the pod, so it must not depend on any
/// external service.
pub async fn health() -> Json<Value> {
    Json(json!({ "data": { "status": "ok" } }))
}

/// Readiness probe — can this server do its job right now? It checks
/// the database round-trip and that uploaded files can be written.
/// Any failed check answers 503 so the container healthcheck (and a
/// load balancer) sees it.
///
/// The route is public, so the body says `ok` / `error` per check and
/// nothing more: no paths, no error text. Details go to the server log.
/// `version` lets an operator confirm which release is running after
/// an update or a rollback.
pub async fn ready(State(pool): State<PgPool>) -> (StatusCode, Json<Value>) {
    let database = check_database(&pool).await;
    let storage = check_storage().await;
    let checks = json!({
        "database": label(database),
        "storage": label(storage),
    });
    let version = env!("CARGO_PKG_VERSION");
    if database && storage {
        (
            StatusCode::OK,
            Json(json!({ "data": { "status": "ready", "version": version, "checks": checks } })),
        )
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "error": { "message": "server not ready" },
                "data": { "status": "not_ready", "version": version, "checks": checks }
            })),
        )
    }
}

fn label(ok: bool) -> &'static str {
    if ok { "ok" } else { "error" }
}

async fn check_database(pool: &PgPool) -> bool {
    match sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(pool)
        .await
    {
        Ok(_) => true,
        Err(e) => {
            tracing::error!(error = %e, "readiness check failed: DB round-trip errored");
            false
        }
    }
}

/// Write and remove a probe file where uploads land: catches a missing
/// volume, a read-only mount and wrong ownership.
async fn check_storage() -> bool {
    let root = file_service::storage_root();
    let probe = root.join(format!(".ready-probe-{}", uuid::Uuid::new_v4()));
    let result = async {
        tokio::fs::create_dir_all(&root).await?;
        tokio::fs::write(&probe, b"ok").await?;
        tokio::fs::remove_file(&probe).await
    }
    .await;
    match result {
        Ok(()) => true,
        Err(e) => {
            tracing::error!(error = %e, dir = %root.display(), "readiness check failed: upload storage not writable");
            false
        }
    }
}
