//! intelligence/cap-model-spending — SQL adapter for
//! `llm_spending_settings`, `llm_usage` and `llm_cap_reached`. Amounts
//! are micro-euros; what counts and who may see it is decided in
//! `services::llm::spending`.

use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

/// The household's monthly cap.
pub async fn cap(pool: &PgPool) -> Result<i64, AppError> {
    let cap: i64 =
        sqlx::query_scalar("SELECT monthly_cap_micros FROM llm_spending_settings WHERE singleton")
            .fetch_one(pool)
            .await?;
    Ok(cap)
}

/// Replace the cap; returns the previous one.
pub async fn set_cap(pool: &PgPool, cap_micros: i64) -> Result<i64, AppError> {
    let mut tx = pool.begin().await?;
    let previous: i64 = sqlx::query_scalar(
        "SELECT monthly_cap_micros FROM llm_spending_settings WHERE singleton FOR UPDATE",
    )
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE llm_spending_settings SET monthly_cap_micros = $1, updated_at = now() WHERE singleton",
    )
    .bind(cap_micros)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(previous)
}

pub struct UsageWrite<'a> {
    pub user_id: Uuid,
    pub purpose: &'a str,
    pub provider_id: Uuid,
    pub model_id: &'a str,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_tokens: i64,
    pub reported: bool,
    pub cost_micros: i64,
}

pub async fn insert_usage(pool: &PgPool, w: UsageWrite<'_>) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO llm_usage
             (user_id, purpose, provider_id, model_id, input_tokens, output_tokens,
              cache_read_tokens, cache_write_tokens, reported, cost_micros)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(w.user_id)
    .bind(w.purpose)
    .bind(w.provider_id)
    .bind(w.model_id)
    .bind(w.input_tokens)
    .bind(w.output_tokens)
    .bind(w.cache_read_tokens)
    .bind(w.cache_write_tokens)
    .bind(w.reported)
    .bind(w.cost_micros)
    .execute(pool)
    .await?;
    Ok(())
}

/// This month's figures (server time zone of the database).
#[derive(Debug, Clone, Copy, Default, sqlx::FromRow)]
pub struct MonthTotals {
    pub total_micros: i64,
    pub unreported_calls: i64,
    pub input_tokens: i64,
    pub cache_read_tokens: i64,
}

/// The household's month, or one person's when `user_id` is given.
pub async fn month_totals(pool: &PgPool, user_id: Option<Uuid>) -> Result<MonthTotals, AppError> {
    let row = sqlx::query_as::<_, MonthTotals>(
        "SELECT COALESCE(SUM(cost_micros), 0)::BIGINT AS total_micros,
                COUNT(*) FILTER (WHERE NOT reported) AS unreported_calls,
                COALESCE(SUM(input_tokens), 0)::BIGINT AS input_tokens,
                COALESCE(SUM(cache_read_tokens), 0)::BIGINT AS cache_read_tokens
         FROM llm_usage
         WHERE created_at >= date_trunc('month', now())
           AND ($1::uuid IS NULL OR user_id = $1)",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Each person's share of the month with their email, largest first
/// (removed members have neither).
pub async fn month_by_person(
    pool: &PgPool,
) -> Result<Vec<(Option<Uuid>, Option<String>, i64)>, AppError> {
    let rows: Vec<(Option<Uuid>, Option<String>, i64)> = sqlx::query_as(
        "SELECT u.user_id, users.email, u.total
         FROM (SELECT user_id, COALESCE(SUM(cost_micros), 0)::BIGINT AS total
               FROM llm_usage
               WHERE created_at >= date_trunc('month', now())
               GROUP BY user_id) u
         LEFT JOIN users ON users.id = u.user_id
         ORDER BY u.total DESC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// True the first time this month's `cap_micros` is marked reached.
pub async fn mark_cap_reached(pool: &PgPool, cap_micros: i64) -> Result<bool, AppError> {
    let res = sqlx::query(
        "INSERT INTO llm_cap_reached (month, cap_micros)
         VALUES (date_trunc('month', now())::date, $1)
         ON CONFLICT DO NOTHING",
    )
    .bind(cap_micros)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() > 0)
}
