//! intelligence/configure-models — SQL adapter for `llm_providers` and
//! `llm_model_choices`. Takes and returns primitives; what a provider
//! may hold, who may write it and how a key is sealed is decided in
//! `services::llm::providers`.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

#[derive(Clone, sqlx::FromRow)]
pub struct ProviderRow {
    pub id: Uuid,
    pub name: String,
    pub kind: String,
    pub base_url: String,
    pub api_key_sealed: Option<String>,
    pub api_key_last4: Option<String>,
    pub models: Value,
    #[allow(dead_code)] // read by tests and diagnostics
    pub created_at: DateTime<Utc>,
    #[allow(dead_code)]
    pub updated_at: DateTime<Utc>,
}

// Hand-written: the sealed key never reaches a log line.
impl std::fmt::Debug for ProviderRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderRow")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("has_api_key", &self.api_key_sealed.is_some())
            .finish_non_exhaustive()
    }
}

const COLUMNS: &str =
    "id, name, kind, base_url, api_key_sealed, api_key_last4, models, created_at, updated_at";

pub async fn list(pool: &PgPool) -> Result<Vec<ProviderRow>, AppError> {
    let rows = sqlx::query_as::<_, ProviderRow>(&format!(
        "SELECT {COLUMNS} FROM llm_providers ORDER BY created_at, id"
    ))
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn get(pool: &PgPool, id: Uuid) -> Result<Option<ProviderRow>, AppError> {
    let row = sqlx::query_as::<_, ProviderRow>(&format!(
        "SELECT {COLUMNS} FROM llm_providers WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// The columns a write sets. `id` is chosen by the caller: the sealed
/// key is bound to it (associated data), so it must be known before the
/// insert.
pub struct ProviderWrite<'a> {
    pub id: Uuid,
    pub name: &'a str,
    pub kind: &'a str,
    pub base_url: &'a str,
    pub api_key_sealed: Option<&'a str>,
    pub api_key_last4: Option<&'a str>,
    pub models: &'a Value,
}

pub async fn insert(pool: &PgPool, w: ProviderWrite<'_>) -> Result<ProviderRow, AppError> {
    let row = sqlx::query_as::<_, ProviderRow>(&format!(
        "INSERT INTO llm_providers (id, name, kind, base_url, api_key_sealed, api_key_last4, models)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING {COLUMNS}"
    ))
    .bind(w.id)
    .bind(w.name)
    .bind(w.kind)
    .bind(w.base_url)
    .bind(w.api_key_sealed)
    .bind(w.api_key_last4)
    .bind(w.models)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Replace every column of an existing row (the service merged the
/// patch onto the current row first). `None` when the row is gone.
pub async fn update(pool: &PgPool, w: ProviderWrite<'_>) -> Result<Option<ProviderRow>, AppError> {
    let row = sqlx::query_as::<_, ProviderRow>(&format!(
        "UPDATE llm_providers
         SET name = $2, kind = $3, base_url = $4, api_key_sealed = $5, api_key_last4 = $6,
             models = $7, updated_at = now()
         WHERE id = $1
         RETURNING {COLUMNS}"
    ))
    .bind(w.id)
    .bind(w.name)
    .bind(w.kind)
    .bind(w.base_url)
    .bind(w.api_key_sealed)
    .bind(w.api_key_last4)
    .bind(w.models)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// True when a row was deleted (its choices go with it: FK cascade).
pub async fn delete(pool: &PgPool, id: Uuid) -> Result<bool, AppError> {
    let res = sqlx::query("DELETE FROM llm_providers WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ChoiceRow {
    pub purpose: String,
    pub provider_id: Uuid,
    pub model_id: String,
}

pub async fn list_choices(pool: &PgPool, user_id: Uuid) -> Result<Vec<ChoiceRow>, AppError> {
    let rows = sqlx::query_as::<_, ChoiceRow>(
        "SELECT purpose, provider_id, model_id FROM llm_model_choices WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn set_choice(
    pool: &PgPool,
    user_id: Uuid,
    purpose: &str,
    provider_id: Uuid,
    model_id: &str,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO llm_model_choices (user_id, purpose, provider_id, model_id)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (user_id, purpose)
         DO UPDATE SET provider_id = EXCLUDED.provider_id, model_id = EXCLUDED.model_id,
                       updated_at = now()",
    )
    .bind(user_id)
    .bind(purpose)
    .bind(provider_id)
    .bind(model_id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn clear_choice(pool: &PgPool, user_id: Uuid, purpose: &str) -> Result<(), AppError> {
    sqlx::query("DELETE FROM llm_model_choices WHERE user_id = $1 AND purpose = $2")
        .bind(user_id)
        .bind(purpose)
        .execute(pool)
        .await?;
    Ok(())
}
