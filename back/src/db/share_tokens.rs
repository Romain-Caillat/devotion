//! Story 4.4 — `share_tokens` SQL adapter.
//!
//! Pure SQL adapter (no kind-aware logic). Takes plain `Uuid` /
//! `&str` / `&[Uuid]` / `DateTime<Utc>` args; the scope-walk,
//! role checks, and HMAC hashing live in
//! `services::share_token_service`. Keeps the layering rule from
//! `CLAUDE.md` clean — no new `db/` ↔ `services/` exception.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

/// Row shape backing a single share-token. `pub(crate)` so the
/// row→domain mapping stays inside the service layer (mirror of
/// `TupleRow` from Story 4.3).
pub(crate) struct ShareTokenRow {
    pub id: Uuid,
    pub object_id: Uuid,
    pub scoped_blocks: Vec<Uuid>,
    pub expires_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

/// Insert a freshly-minted share token. Returns the new row id.
/// `token_hash` is the HMAC-SHA256 of the raw token (computed by the
/// service); the raw token is never persisted.
pub(crate) async fn insert_share_token(
    pool: &PgPool,
    object_id: Uuid,
    scoped_blocks: &[Uuid],
    relation: &str,
    created_by: Uuid,
    token_hash: &str,
    expires_at: DateTime<Utc>,
) -> Result<Uuid, AppError> {
    let (id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO share_tokens
          (object_id, scoped_blocks, relation, created_by, token_hash, expires_at)
        VALUES ($1, $2, $3, $4, $5, $6)
        RETURNING id
        "#,
    )
    .bind(object_id)
    .bind(scoped_blocks)
    .bind(relation)
    .bind(created_by)
    .bind(token_hash)
    .bind(expires_at)
    .fetch_one(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("insert_share_token: {e}")))?;
    Ok(id)
}

/// Validation hot path — find the active (non-revoked) token by hash.
/// Expiry is enforced by the caller (service) so an expired token is
/// treated identically to a missing one (no information leak).
pub(crate) async fn find_active_by_hash(
    pool: &PgPool,
    token_hash: &str,
) -> Result<Option<ShareTokenRow>, AppError> {
    let row: Option<ShareTokenRow> = sqlx::query_as::<_, RowTuple>(
        "SELECT id, object_id, scoped_blocks, expires_at, last_used_at, created_at \
         FROM share_tokens WHERE token_hash = $1 AND revoked_at IS NULL",
    )
    .bind(token_hash)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("find_active_by_hash: {e}")))?
    .map(map_row);
    Ok(row)
}

/// Best-effort `last_used_at` touch. Failure is non-fatal (the caller
/// logs and continues). Returns true when this use starts a new visit:
/// the link was never used, or not for `idle_secs`. The previous value
/// is read under the row lock, so concurrent first requests of one
/// visit report it once.
pub(crate) async fn touch_last_used(
    pool: &PgPool,
    id: Uuid,
    idle_secs: i64,
) -> Result<bool, AppError> {
    let row: Option<(bool,)> = sqlx::query_as(
        r#"
        WITH prev AS (SELECT last_used_at FROM share_tokens WHERE id = $1 FOR UPDATE)
        UPDATE share_tokens s SET last_used_at = now()
        FROM prev
        WHERE s.id = $1
        RETURNING (prev.last_used_at IS NULL
                   OR prev.last_used_at < now() - make_interval(secs => $2))
        "#,
    )
    .bind(id)
    .bind(idle_secs as f64)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("touch_last_used: {e}")))?;
    Ok(row.is_some_and(|(new_visit,)| new_visit))
}

/// List active (non-revoked, non-expired) share tokens for an object —
/// the `<ShareDialog>` "active links" surface. The raw token is NOT
/// surfaced (it doesn't exist server-side — only its hash).
pub(crate) async fn list_by_object(
    pool: &PgPool,
    object_id: Uuid,
) -> Result<Vec<ShareTokenRow>, AppError> {
    let rows: Vec<RowTuple> = sqlx::query_as(
        "SELECT id, object_id, scoped_blocks, expires_at, last_used_at, created_at \
         FROM share_tokens \
         WHERE object_id = $1 AND revoked_at IS NULL AND expires_at > now() \
         ORDER BY created_at DESC",
    )
    .bind(object_id)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("list_by_object share_tokens: {e}")))?;
    Ok(rows.into_iter().map(map_row).collect())
}

/// Find a single share token by id (revoked or not) — used by
/// `revoke` to validate the token exists + resolve its `object_id`
/// for the caller's role check.
pub(crate) async fn find_by_id(pool: &PgPool, id: Uuid) -> Result<Option<ShareTokenRow>, AppError> {
    let row: Option<ShareTokenRow> = sqlx::query_as::<_, RowTuple>(
        "SELECT id, object_id, scoped_blocks, expires_at, last_used_at, created_at \
         FROM share_tokens WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("find_by_id share_tokens: {e}")))?
    .map(map_row);
    Ok(row)
}

/// Revoke a token by id. Returns the affected-row count (0 when the
/// token was already revoked — the idempotent-revoke discriminator).
pub(crate) async fn revoke_by_id(pool: &PgPool, id: Uuid) -> Result<u64, AppError> {
    let result = sqlx::query(
        "UPDATE share_tokens SET revoked_at = now() WHERE id = $1 AND revoked_at IS NULL",
    )
    .bind(id)
    .execute(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("revoke_by_id share_tokens: {e}")))?;
    Ok(result.rows_affected())
}

/// Drop every share token anchored at — or scoped to — a given block.
/// Called best-effort from `permanent_delete_block` so a hard-deleted
/// block leaves no dangling live link. Returns the deleted-row count.
pub(crate) async fn delete_by_object_or_scope(
    pool: &PgPool,
    object_id: Uuid,
) -> Result<u64, AppError> {
    let result =
        sqlx::query("DELETE FROM share_tokens WHERE object_id = $1 OR $1 = ANY(scoped_blocks)")
            .bind(object_id)
            .execute(pool)
            .await
            .map_err(|e| AppError::InternalError(format!("delete_by_object_or_scope: {e}")))?;
    Ok(result.rows_affected())
}

type RowTuple = (
    Uuid,
    Uuid,
    Vec<Uuid>,
    DateTime<Utc>,
    Option<DateTime<Utc>>,
    DateTime<Utc>,
);

fn map_row(
    (id, object_id, scoped_blocks, expires_at, last_used_at, created_at): RowTuple,
) -> ShareTokenRow {
    ShareTokenRow {
        id,
        object_id,
        scoped_blocks,
        expires_at,
        last_used_at,
        created_at,
    }
}
