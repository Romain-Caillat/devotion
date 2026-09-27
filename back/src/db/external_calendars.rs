//! calendar-server/ingest-external-calendars — `external_calendars` and
//! `external_events` SQL adapter.
//!
//! Pure SQL: address checks, fetching and ownership rules live in
//! `services::external_calendar_service`. Every read by id also takes
//! the owner, so another user's id and an unknown id look the same.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

fn db_err(context: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |e| AppError::InternalError(format!("{context}: {e}"))
}

/// A subscription as the owner sees it. The address is not in here.
#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct CalendarRow {
    pub id: Uuid,
    pub name: String,
    /// Host part of the address, extracted in SQL: the address itself
    /// never leaves the database through this row.
    pub host: String,
    pub created_at: DateTime<Utc>,
    pub last_attempt_at: Option<DateTime<Utc>>,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub last_error_code: Option<String>,
    pub last_error_params: Option<serde_json::Value>,
    pub event_count: i32,
}

const CALENDAR_COLUMNS: &str = "id, name,
    COALESCE(substring(url from '^[A-Za-z]+://([^/:?#]+)'), '') AS host,
    created_at, last_attempt_at, last_synced_at, last_error, last_error_code, last_error_params, event_count";

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct EventRow {
    pub calendar_id: Uuid,
    pub uid: String,
    pub title: String,
    pub location: Option<String>,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub all_day: bool,
}

pub(crate) struct NewEvent<'a> {
    pub uid: &'a str,
    pub title: &'a str,
    pub location: Option<&'a str>,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub all_day: bool,
}

pub(crate) async fn count_for_user(pool: &PgPool, user_id: Uuid) -> Result<i64, AppError> {
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM external_calendars WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(pool)
        .await
        .map_err(db_err("count external calendars"))?;
    Ok(n)
}

pub(crate) async fn insert(
    pool: &PgPool,
    user_id: Uuid,
    name: &str,
    url: &str,
) -> Result<CalendarRow, AppError> {
    sqlx::query_as::<_, CalendarRow>(&format!(
        "INSERT INTO external_calendars (user_id, name, url) VALUES ($1, $2, $3)
         RETURNING {CALENDAR_COLUMNS}"
    ))
    .bind(user_id)
    .bind(name)
    .bind(url)
    .fetch_one(pool)
    .await
    .map_err(db_err("insert external calendar"))
}

pub(crate) async fn list_for_user(pool: &PgPool, user_id: Uuid) -> Result<Vec<CalendarRow>, AppError> {
    sqlx::query_as::<_, CalendarRow>(&format!(
        "SELECT {CALENDAR_COLUMNS} FROM external_calendars WHERE user_id = $1
         ORDER BY created_at, id"
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(db_err("list external calendars"))
}

pub(crate) async fn get_for_user(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<CalendarRow>, AppError> {
    sqlx::query_as::<_, CalendarRow>(&format!(
        "SELECT {CALENDAR_COLUMNS} FROM external_calendars WHERE id = $1 AND user_id = $2"
    ))
    .bind(id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(db_err("get external calendar"))
}

/// The address to fetch, for the server only.
pub(crate) async fn url_of(pool: &PgPool, id: Uuid) -> Result<Option<String>, AppError> {
    let row: Option<(String,)> = sqlx::query_as("SELECT url FROM external_calendars WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(db_err("read external calendar address"))?;
    Ok(row.map(|(u,)| u))
}

pub(crate) async fn delete_for_user(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<bool, AppError> {
    let result = sqlx::query("DELETE FROM external_calendars WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user_id)
        .execute(pool)
        .await
        .map_err(db_err("delete external calendar"))?;
    Ok(result.rows_affected() > 0)
}

/// Subscriptions whose last attempt is older than `before` (or never
/// made), oldest first.
pub(crate) async fn list_due(
    pool: &PgPool,
    before: DateTime<Utc>,
    limit: i64,
) -> Result<Vec<Uuid>, AppError> {
    let rows: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM external_calendars
         WHERE last_attempt_at IS NULL OR last_attempt_at < $1
         ORDER BY last_attempt_at NULLS FIRST, id
         LIMIT $2",
    )
    .bind(before)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(db_err("list due external calendars"))?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

/// Replace every stored occurrence of a calendar and mark it synced, in
/// one transaction under the calendar's row lock (a manual refresh and
/// the schedule never interleave). A calendar deleted meanwhile is left
/// alone; returns whether it still existed.
pub(crate) async fn replace_events(
    pool: &PgPool,
    id: Uuid,
    events: &[NewEvent<'_>],
) -> Result<bool, AppError> {
    let mut tx = pool.begin().await.map_err(db_err("begin external sync"))?;
    let locked: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM external_calendars WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err("lock external calendar"))?;
    if locked.is_none() {
        return Ok(false);
    }
    sqlx::query("DELETE FROM external_events WHERE calendar_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err("clear external events"))?;
    for chunk in events.chunks(1000) {
        sqlx::query(
            "INSERT INTO external_events (calendar_id, uid, title, location, starts_at, ends_at, all_day)
             SELECT $1, * FROM UNNEST($2::text[], $3::text[], $4::text[], $5::timestamptz[], $6::timestamptz[], $7::bool[])",
        )
        .bind(id)
        .bind(chunk.iter().map(|e| e.uid).collect::<Vec<_>>())
        .bind(chunk.iter().map(|e| e.title).collect::<Vec<_>>())
        .bind(chunk.iter().map(|e| e.location).collect::<Vec<_>>())
        .bind(chunk.iter().map(|e| e.starts_at).collect::<Vec<_>>())
        .bind(chunk.iter().map(|e| e.ends_at).collect::<Vec<_>>())
        .bind(chunk.iter().map(|e| e.all_day).collect::<Vec<_>>())
        .execute(&mut *tx)
        .await
        .map_err(db_err("insert external events"))?;
    }
    sqlx::query(
        "UPDATE external_calendars
         SET last_attempt_at = now(), last_synced_at = now(), last_error = NULL,
             last_error_code = NULL, last_error_params = NULL, event_count = $2
         WHERE id = $1",
    )
    .bind(id)
    .bind(events.len() as i32)
    .execute(&mut *tx)
    .await
    .map_err(db_err("mark external calendar synced"))?;
    tx.commit().await.map_err(db_err("commit external sync"))?;
    Ok(true)
}

/// A failed attempt: the previous events stay.
pub(crate) async fn mark_failed(
    pool: &PgPool,
    id: Uuid,
    error: &str,
    code: &str,
    params: &serde_json::Value,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE external_calendars
         SET last_attempt_at = now(), last_error = $2, last_error_code = $3, last_error_params = $4
         WHERE id = $1",
    )
        .bind(id)
        .bind(error)
        .bind(code)
        .bind(params)
        .execute(pool)
        .await
        .map_err(db_err("mark external calendar failed"))?;
    Ok(())
}

/// The owner's occurrences overlapping `[from, to)`, by start, at most
/// `limit`.
pub(crate) async fn list_events_for_user(
    pool: &PgPool,
    user_id: Uuid,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    limit: i64,
) -> Result<Vec<EventRow>, AppError> {
    sqlx::query_as::<_, EventRow>(
        "SELECT e.calendar_id, e.uid, e.title, e.location, e.starts_at, e.ends_at, e.all_day
         FROM external_events e
         JOIN external_calendars c ON c.id = e.calendar_id
         WHERE c.user_id = $1 AND e.starts_at < $3 AND (e.ends_at > $2 OR e.starts_at >= $2)
         ORDER BY e.starts_at, e.calendar_id, e.uid
         LIMIT $4",
    )
    .bind(user_id)
    .bind(from)
    .bind(to)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(db_err("list external events"))
}
