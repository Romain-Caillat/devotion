//! platform/import-existing-data — the `import_sources` table: which
//! block or file an import created for each source item.

use std::collections::HashMap;

use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

/// `source_key → (target_kind, target_id)` for the keys this user has
/// already imported.
pub async fn find(
    pool: &PgPool,
    user_id: Uuid,
    keys: &[String],
) -> Result<HashMap<String, (String, Uuid)>, AppError> {
    let rows: Vec<(String, String, Uuid)> = sqlx::query_as(
        "SELECT source_key, target_kind, target_id FROM import_sources \
         WHERE user_id = $1 AND source_key = ANY($2)",
    )
    .bind(user_id)
    .bind(keys)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(k, kind, id)| (k, (kind, id)))
        .collect())
}

pub async fn upsert(
    pool: &PgPool,
    user_id: Uuid,
    key: &str,
    target_kind: &str,
    target_id: Uuid,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO import_sources (user_id, source_key, target_kind, target_id) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (user_id, source_key) \
         DO UPDATE SET target_kind = EXCLUDED.target_kind, target_id = EXCLUDED.target_id, created_at = now()",
    )
    .bind(user_id)
    .bind(key)
    .bind(target_kind)
    .bind(target_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// `id → alive` for the blocks that still exist (trashed ones included).
pub async fn block_states(pool: &PgPool, ids: &[Uuid]) -> Result<HashMap<Uuid, bool>, AppError> {
    let rows: Vec<(Uuid, bool)> = sqlx::query_as("SELECT id, alive FROM blocks WHERE id = ANY($1)")
        .bind(ids)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().collect())
}

/// access/enforce-encryption-tiers — forget every import that points at
/// this target (an upload erased on purpose: a later import brings the
/// file back as a new one).
pub async fn forget_target_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    target_kind: &str,
    target_id: Uuid,
) -> Result<(), AppError> {
    sqlx::query("DELETE FROM import_sources WHERE target_kind = $1 AND target_id = $2")
        .bind(target_kind)
        .bind(target_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
