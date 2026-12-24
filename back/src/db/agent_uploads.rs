//! intelligence/attach-files-from-agents — one-time upload addresses.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::files::FileRow;
use crate::error::AppError;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AgentUploadRow {
    pub id: Uuid,
    pub filename: String,
    pub expires_at: DateTime<Utc>,
}

pub async fn insert(
    pool: &PgPool,
    token_hash: &str,
    user_id: Uuid,
    agent_token_id: Uuid,
    filename: &str,
    minutes: i32,
) -> Result<AgentUploadRow, AppError> {
    Ok(sqlx::query_as::<_, AgentUploadRow>(
        "INSERT INTO agent_uploads (token_hash, user_id, agent_token_id, filename, expires_at)
         VALUES ($1, $2, $3, $4, now() + make_interval(mins => $5))
         RETURNING id, filename, expires_at",
    )
    .bind(token_hash)
    .bind(user_id)
    .bind(agent_token_id)
    .bind(filename)
    .bind(minutes)
    .fetch_one(pool)
    .await?)
}

/// Forget the addresses nobody used in time.
pub async fn delete_expired(pool: &PgPool) -> Result<(), AppError> {
    sqlx::query(
        "DELETE FROM agent_uploads
         WHERE file_id IS NULL AND expires_at < now() - interval '1 hour'",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// The address behind `token_hash` while it may still be used: not
/// expired, not used, its agent not revoked.
pub async fn open(pool: &PgPool, token_hash: &str) -> Result<Option<AgentUploadRow>, AppError> {
    Ok(sqlx::query_as::<_, AgentUploadRow>(
        "SELECT u.id, u.filename, u.expires_at
         FROM agent_uploads u JOIN agent_tokens t ON t.id = u.agent_token_id
         WHERE u.token_hash = $1 AND u.used_at IS NULL AND u.expires_at > now()
           AND t.revoked_at IS NULL",
    )
    .bind(token_hash)
    .fetch_optional(pool)
    .await?)
}

/// Take the address for one upload; false when another request did.
pub async fn claim(pool: &PgPool, id: Uuid) -> Result<bool, AppError> {
    let done = sqlx::query(
        "UPDATE agent_uploads u SET used_at = now() FROM agent_tokens t
         WHERE u.id = $1 AND u.used_at IS NULL AND t.id = u.agent_token_id
           AND t.revoked_at IS NULL",
    )
    .bind(id)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Give a claimed address back: the file was refused, another may come.
pub async fn release(pool: &PgPool, id: Uuid) -> Result<(), AppError> {
    sqlx::query("UPDATE agent_uploads SET used_at = NULL WHERE id = $1 AND file_id IS NULL")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn set_file(pool: &PgPool, id: Uuid, file_id: Uuid) -> Result<(), AppError> {
    sqlx::query("UPDATE agent_uploads SET file_id = $2 WHERE id = $1")
        .bind(id)
        .bind(file_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// The file an agent of `user_id` sent under upload `id`.
pub async fn file_of(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<Option<FileRow>, AppError> {
    Ok(sqlx::query_as::<_, FileRow>(
        "SELECT f.* FROM agent_uploads u JOIN files f ON f.id = u.file_id
         WHERE u.id = $1 AND u.user_id = $2",
    )
    .bind(id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?)
}
