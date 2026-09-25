use crate::error::AppError;
use sqlx::PgPool;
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
}

pub async fn create_file(
    pool: &PgPool,
    filename: &str,
    mime_type: &str,
    size_bytes: i64,
    storage_path: &str,
) -> Result<FileRow, AppError> {
    let row = sqlx::query_as::<_, FileRow>(
        r#"
        INSERT INTO files (filename, mime_type, size_bytes, storage_path)
        VALUES ($1, $2, $3, $4)
        RETURNING *
        "#,
    )
    .bind(filename)
    .bind(mime_type)
    .bind(size_bytes)
    .bind(storage_path)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn get_file(pool: &PgPool, id: Uuid) -> Result<FileRow, AppError> {
    sqlx::query_as::<_, FileRow>("SELECT * FROM files WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("File {id} not found")))
}

/// The subset of `ids` that exist as uploads.
pub async fn existing_ids(pool: &PgPool, ids: &[Uuid]) -> Result<Vec<Uuid>, AppError> {
    let rows: Vec<(Uuid,)> = sqlx::query_as("SELECT id FROM files WHERE id = ANY($1)")
        .bind(ids)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}
