//! intelligence/show-agent-activity — SQL adapter for what an agent did:
//! its reads (`agent_reads`), its tasks and their changes, the addresses
//! it called from (`audit_events`). Pure SQL; the panel's shape lives in
//! `services::agent_activity_service`.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

/// Reads are kept this long.
pub const READS_KEPT_DAYS: i32 = 90;

pub(crate) async fn record_reads(
    pool: &PgPool,
    token_id: Uuid,
    user_id: Uuid,
    tool: &str,
    block_ids: &[Uuid],
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO agent_reads (token_id, user_id, tool, block_ids) VALUES ($1, $2, $3, $4)",
    )
    .bind(token_id)
    .bind(user_id)
    .bind(tool)
    .bind(block_ids)
    .execute(pool)
    .await?;
    Ok(())
}

pub(crate) async fn prune_reads(pool: &PgPool) -> Result<(), AppError> {
    sqlx::query("DELETE FROM agent_reads WHERE created_at < now() - make_interval(days => $1)")
        .bind(READS_KEPT_DAYS)
        .execute(pool)
        .await?;
    Ok(())
}

/// The token of `user_id` with this id, live or not:
/// `(name, connector, created_at, expires_at, last_used_at, revoked_at)`.
pub(crate) type TokenFacts = (
    String,
    bool,
    DateTime<Utc>,
    DateTime<Utc>,
    Option<DateTime<Utc>>,
    Option<DateTime<Utc>>,
);

pub(crate) async fn token(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<TokenFacts>, AppError> {
    Ok(sqlx::query_as(
        "SELECT name, oauth_client_id IS NOT NULL, created_at,
                COALESCE(refresh_expires_at, expires_at), last_used_at, revoked_at
         FROM agent_tokens WHERE id = $1 AND user_id = $2",
    )
    .bind(id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?)
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct TaskLine {
    pub id: Uuid,
    pub request: String,
    pub status: String,
    pub pending: Option<Value>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// The tasks this agent token drove, newest first.
pub(crate) async fn tasks(
    pool: &PgPool,
    user_id: Uuid,
    token_id: Uuid,
    limit: i64,
) -> Result<Vec<TaskLine>, AppError> {
    Ok(sqlx::query_as(
        "SELECT id, request, status, pending, created_at, updated_at FROM assistant_tasks
         WHERE user_id = $1 AND driver = 'agent' AND model->>'modelId' = $2
         ORDER BY created_at DESC LIMIT $3",
    )
    .bind(user_id)
    .bind(format!("agent:{token_id}"))
    .bind(limit)
    .fetch_all(pool)
    .await?)
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct ChangeLine {
    pub task_id: Uuid,
    pub op_key: String,
    pub kind: String,
    pub block_id: Uuid,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub created_at: DateTime<Utc>,
    pub undone_at: Option<DateTime<Utc>>,
    /// The block as it is now (`None` once erased for good).
    pub block_type: Option<String>,
    pub title: Option<Value>,
    pub alive: Option<bool>,
}

/// The changes of these tasks, in the order they were made.
pub(crate) async fn changes(pool: &PgPool, task_ids: &[Uuid]) -> Result<Vec<ChangeLine>, AppError> {
    Ok(sqlx::query_as(
        "SELECT c.task_id, c.op_key, c.kind, c.block_id, c.before, c.after, c.created_at,
                c.undone_at, b.type AS block_type, b.properties->'title' AS title, b.alive
         FROM assistant_task_changes c LEFT JOIN blocks b ON b.id = c.block_id
         WHERE c.task_id = ANY($1) ORDER BY c.seq",
    )
    .bind(task_ids)
    .fetch_all(pool)
    .await?)
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct ReadLine {
    pub block_id: Uuid,
    pub at: DateTime<Utc>,
    pub block_type: Option<String>,
    pub title: Option<Value>,
    pub alive: Option<bool>,
}

/// The blocks this token read since `since`, most recent first.
pub(crate) async fn reads(
    pool: &PgPool,
    token_id: Uuid,
    since: DateTime<Utc>,
    limit: i64,
) -> Result<Vec<ReadLine>, AppError> {
    Ok(sqlx::query_as(
        "SELECT r.block_id, r.at, b.type AS block_type, b.properties->'title' AS title, b.alive
         FROM (SELECT u.block_id, max(a.created_at) AS at
               FROM agent_reads a, unnest(a.block_ids) AS u(block_id)
               WHERE a.token_id = $1 AND a.created_at >= $2
               GROUP BY u.block_id) r
         LEFT JOIN blocks b ON b.id = r.block_id
         ORDER BY r.at DESC LIMIT $3",
    )
    .bind(token_id)
    .bind(since)
    .bind(limit)
    .fetch_all(pool)
    .await?)
}

/// How many distinct blocks this token read since `since`.
pub(crate) async fn read_count(
    pool: &PgPool,
    token_id: Uuid,
    since: DateTime<Utc>,
) -> Result<i64, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT count(DISTINCT u.block_id)
         FROM agent_reads a, unnest(a.block_ids) AS u(block_id)
         WHERE a.token_id = $1 AND a.created_at >= $2",
    )
    .bind(token_id)
    .bind(since)
    .fetch_one(pool)
    .await?)
}

/// Each address this token called from since `since`, with when it was
/// first seen (`audit_events`, `agent_called`).
pub(crate) async fn addresses(
    pool: &PgPool,
    token_id: Uuid,
    since: DateTime<Utc>,
) -> Result<Vec<(String, DateTime<Utc>)>, AppError> {
    Ok(sqlx::query_as(
        "SELECT details->>'from', min(occurred_at) FROM audit_events
         WHERE event = 'agent_called' AND object_id = $1 AND occurred_at >= $2
           AND details->>'from' IS NOT NULL
         GROUP BY details->>'from' ORDER BY 2",
    )
    .bind(token_id)
    .bind(since)
    .fetch_all(pool)
    .await?)
}

/// The last change an agent of `user_id` made to `block_id`, still in
/// place: `(model id "agent:<token>", task_id, kind, at)`.
pub(crate) async fn last_touch(
    pool: &PgPool,
    user_id: Uuid,
    block_id: Uuid,
) -> Result<Option<(String, Uuid, String, DateTime<Utc>)>, AppError> {
    Ok(sqlx::query_as(
        "SELECT t.model->>'modelId', c.task_id, c.kind, c.created_at
         FROM assistant_task_changes c JOIN assistant_tasks t ON t.id = c.task_id
         WHERE c.block_id = $1 AND t.user_id = $2 AND t.driver = 'agent'
           AND c.undone_at IS NULL AND t.status <> 'undone'
         ORDER BY c.seq DESC LIMIT 1",
    )
    .bind(block_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?)
}
