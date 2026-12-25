//! plugins/declare-capabilities — SQL adapter for `plugins`. What a
//! plugin may be and who may touch it is decided in
//! `services::plugin_service`.

use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

#[derive(Clone, sqlx::FromRow)]
pub struct PluginRow {
    pub id: Uuid,
    pub url: String,
    pub token_sealed: String,
    pub certificate: Option<String>,
    pub manifest: Option<Value>,
}

const COLUMNS: &str = "id, url, token_sealed, certificate, manifest";

pub async fn list(pool: &PgPool) -> Result<Vec<PluginRow>, AppError> {
    let sql = format!("SELECT {COLUMNS} FROM plugins ORDER BY created_at, id");
    Ok(sqlx::query_as(&sql).fetch_all(pool).await?)
}

pub async fn get(pool: &PgPool, id: Uuid) -> Result<Option<PluginRow>, AppError> {
    let sql = format!("SELECT {COLUMNS} FROM plugins WHERE id = $1");
    Ok(sqlx::query_as(&sql).bind(id).fetch_optional(pool).await?)
}

pub async fn insert(pool: &PgPool, row: &PluginRow) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO plugins (id, url, token_sealed, certificate, manifest)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(row.id)
    .bind(&row.url)
    .bind(&row.token_sealed)
    .bind(&row.certificate)
    .bind(&row.manifest)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn set_manifest(pool: &PgPool, id: Uuid, manifest: &Value) -> Result<(), AppError> {
    sqlx::query("UPDATE plugins SET manifest = $2 WHERE id = $1")
        .bind(id)
        .bind(manifest)
        .execute(pool)
        .await?;
    Ok(())
}

/// True when a row was deleted.
pub async fn delete(pool: &PgPool, id: Uuid) -> Result<bool, AppError> {
    let res = sqlx::query("DELETE FROM plugins WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}
