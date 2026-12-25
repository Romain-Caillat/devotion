//! Daily upkeep: what the app stopped using leaves the database and the
//! disk. Sign-ins past their refresh expiry, and uploads nothing points
//! at any more (their page was permanently deleted, a version expired).

use std::collections::HashSet;
use std::time::Duration;

use sqlx::PgPool;
use uuid::Uuid;

use crate::db::{files, imports};
use crate::error::AppError;
use crate::services::file_service;

/// How long an upload stays after its last reference went: a device
/// offline since may still hold the page that cites it.
pub const UNUSED_FILE_DAYS: i32 = 30;

/// Tables that may name a file without keeping it. Every other table is
/// searched, so a feature that starts storing files is safe by default.
/// `mails` holds other people's text, never an upload.
const NOT_KEEPERS: [&str; 5] = [
    "files",
    "agent_uploads",
    "audit_events",
    "import_sources",
    "mails",
];

/// Delete the sign-ins that can no longer be renewed.
pub async fn purge_sessions(pool: &PgPool) -> Result<u64, AppError> {
    let done = sqlx::query("DELETE FROM sessions WHERE refresh_expires_at < now()")
        .execute(pool)
        .await?;
    Ok(done.rows_affected())
}

/// Every id written anywhere in the tables that keep files.
async fn ids_in_use(pool: &PgPool) -> Result<HashSet<Uuid>, AppError> {
    let columns: Vec<(String, String)> = sqlx::query_as(
        "SELECT format('%I', c.table_name), string_agg(format('%I::text', c.column_name), ', ')
         FROM information_schema.columns c
         JOIN information_schema.tables t USING (table_schema, table_name)
         WHERE c.table_schema = 'public' AND t.table_type = 'BASE TABLE'
           AND c.table_name <> ALL($1)
           AND c.data_type IN ('text', 'character varying', 'json', 'jsonb', 'uuid', 'ARRAY')
         GROUP BY c.table_name",
    )
    .bind(NOT_KEEPERS.map(String::from).to_vec())
    .fetch_all(pool)
    .await?;
    let mut used = HashSet::new();
    for (table, columns) in columns {
        // Names from the catalogue, quoted by `format('%I')`.
        let sql = format!(
            "SELECT DISTINCT m[1]::uuid FROM {table}, regexp_matches(concat_ws(' ', {columns}), \
             '[0-9a-fA-F]{{8}}-[0-9a-fA-F]{{4}}-[0-9a-fA-F]{{4}}-[0-9a-fA-F]{{4}}-[0-9a-fA-F]{{12}}', 'g') m"
        );
        let ids: Vec<Uuid> = sqlx::query_scalar(&sql).fetch_all(pool).await?;
        used.extend(ids);
    }
    Ok(used)
}

/// Note which uploads nothing points at, and delete those unused for
/// `UNUSED_FILE_DAYS`. A table that cannot be read stops the pass before
/// anything is noted or deleted.
pub async fn purge_unused_files(pool: &PgPool) -> Result<u64, AppError> {
    let used: Vec<Uuid> = ids_in_use(pool).await?.into_iter().collect();
    let mut deleted = 0;
    for (id, storage_path) in files::note_unused(pool, &used, UNUSED_FILE_DAYS).await? {
        // The bytes first: if that fails, the row is there to try again.
        file_service::remove_stored_bytes(&storage_path).await?;
        let mut tx = pool.begin().await?;
        imports::forget_target_in_tx(&mut tx, "file", id).await?;
        files::delete_file_in_tx(&mut tx, id).await?;
        tx.commit().await?;
        deleted += 1;
    }
    Ok(deleted)
}

/// Shortly after boot, then daily.
pub fn spawn(pool: PgPool) {
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(120)).await;
        loop {
            match purge_sessions(&pool).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(deleted = n, "purged expired sign-ins"),
                Err(e) => tracing::warn!(error = ?e, "sign-in purge failed"),
            }
            match purge_unused_files(&pool).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(deleted = n, "purged unused uploads"),
                Err(e) => tracing::warn!(error = ?e, "unused upload purge failed"),
            }
            tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
        }
    });
}
