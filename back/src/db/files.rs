use crate::error::AppError;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileRow {
    pub id: Uuid,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub storage_path: String,
    pub uploaded_by: Option<Uuid>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    /// access/enforce-encryption-tiers — the envelope of a file encrypted
    /// on the client (`{v, level, alg, kv, iv, preview?}`); the bytes on
    /// disk are its ciphertext. `None` for an ordinary file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encryption: Option<serde_json::Value>,
}

pub async fn create_file(
    pool: &PgPool,
    filename: &str,
    mime_type: &str,
    size_bytes: i64,
    storage_path: &str,
    encryption: Option<&serde_json::Value>,
    uploaded_by: Option<Uuid>,
) -> Result<FileRow, AppError> {
    let row = sqlx::query_as::<_, FileRow>(
        r#"
        INSERT INTO files (filename, mime_type, size_bytes, storage_path, encryption, uploaded_by)
        VALUES ($1, $2, $3, $4, $5, $6)
        RETURNING *
        "#,
    )
    .bind(filename)
    .bind(mime_type)
    .bind(size_bytes)
    .bind(storage_path)
    .bind(encryption)
    .bind(uploaded_by)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// The upload `id`, if it exists.
pub async fn find_file(pool: &PgPool, id: Uuid) -> Result<Option<FileRow>, AppError> {
    Ok(
        sqlx::query_as::<_, FileRow>("SELECT * FROM files WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await?,
    )
}

/// Lock the upload `id` for the rest of the transaction (`None` when
/// it does not exist).
pub async fn lock_file_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<Option<FileRow>, AppError> {
    Ok(
        sqlx::query_as::<_, FileRow>("SELECT * FROM files WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?,
    )
}

/// Delete the upload's row (its bytes on disk are the caller's to
/// remove, after the commit). Rows referencing it by foreign key go
/// with it (`document_captures`).
pub async fn delete_file_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<(), AppError> {
    sqlx::query("DELETE FROM files WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Record the moment each upload outside `used` stopped being used (and
/// forget it for the others); returns those unused for `days`.
pub async fn note_unused(
    pool: &PgPool,
    used: &[Uuid],
    days: i32,
) -> Result<Vec<(Uuid, String)>, AppError> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE files SET unused_since = CASE WHEN id = ANY($1) THEN NULL ELSE now() END
         WHERE (unused_since IS NULL) <> (id = ANY($1))",
    )
    .bind(used)
    .execute(&mut *tx)
    .await?;
    let due = sqlx::query_as(
        "SELECT id, storage_path FROM files WHERE unused_since < now() - make_interval(days => $1)",
    )
    .bind(days)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(due)
}

pub async fn get_file(pool: &PgPool, id: Uuid) -> Result<FileRow, AppError> {
    sqlx::query_as::<_, FileRow>("SELECT * FROM files WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("File {id} not found")))
}

/// The subset of `ids` that exist as uploads; without `with_encrypted`,
/// only the ordinary (not client-encrypted) ones.
pub async fn existing_ids(
    pool: &PgPool,
    ids: &[Uuid],
    with_encrypted: bool,
) -> Result<Vec<Uuid>, AppError> {
    let rows: Vec<(Uuid,)> =
        sqlx::query_as("SELECT id FROM files WHERE id = ANY($1) AND ($2 OR encryption IS NULL)")
            .bind(ids)
            .bind(with_encrypted)
            .fetch_all(pool)
            .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}
