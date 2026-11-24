//! Story 4.2 — `permissions` SQL adapter.
//!
//! Pure SQL adapter (no kind-aware logic). Takes plain `&str` for
//! `relation` and `subject_type`; the Rust-side `Relation` and
//! `PermissionSubjectType` enums in `services::permission_service` own
//! the wire-string ↔ enum mapping. Keeps the layering rule from
//! `CLAUDE.md` clean — no new `db/` ↔ `services/` exception introduced.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::error::AppError;

/// Row shape returned by `list_all_tuples` — mirrors the columns the
/// graph builder needs. The service decodes the strings into enums.
///
/// **Story 4.3 review patch** — visibility narrowed from `pub` to
/// `pub(crate)` so the kind-aware mapping stays inside the service
/// layer (CLAUDE.md "no new db ↔ services exception" rule).
pub(crate) struct TupleRow {
    pub id: Uuid,
    pub object_id: Uuid,
    pub relation: String,
    pub subject_type: String,
    pub subject_id: Uuid,
    pub granted_by: Option<Uuid>,
}

/// Story 4.3 — full per-tuple row including `created_at`, used by
/// `permission_service::list_by_object`. The caller already knows the
/// object_id (from the request path), so it is not re-surfaced here.
pub(crate) struct TupleRowFull {
    pub id: Uuid,
    pub relation: String,
    pub subject_type: String,
    pub subject_id: Uuid,
    pub granted_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

/// Read every tuple in the `permissions` table. Used by
/// `PermissionGraph::build_from_db` at boot. The architecture's
/// `object_type` column is not surfaced here because Story 4.2 only
/// supports `object_type='block'`; future stories that introduce
/// `object_type='view'` will widen this row.
pub(crate) async fn list_all_tuples(pool: &PgPool) -> Result<Vec<TupleRow>, AppError> {
    let rows: Vec<(Uuid, Uuid, String, String, Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, object_id, relation, subject_type, subject_id, granted_by FROM permissions",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("list_all_tuples: {e}")))?;

    Ok(rows
        .into_iter()
        .map(
            |(id, object_id, relation, subject_type, subject_id, granted_by)| TupleRow {
                id,
                object_id,
                relation,
                subject_type,
                subject_id,
                granted_by,
            },
        )
        .collect())
}

/// Read every (group_id, user_id) pair. Used by the graph builder.
pub async fn list_group_memberships(pool: &PgPool) -> Result<Vec<(Uuid, Uuid)>, AppError> {
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as("SELECT group_id, user_id FROM group_members")
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::InternalError(format!("list_group_memberships: {e}")))?;
    Ok(rows)
}

/// Insert (or update `granted_by` on conflict) a single tuple.
/// Returns the row's `id`.
///
/// `ON CONFLICT (object_id, relation, subject_type, subject_id) DO
/// UPDATE SET granted_by = EXCLUDED.granted_by` is the canonical
/// Zanzibar "re-grant" semantic: the same role to the same subject
/// is a no-op on (object,relation,subject), but the `granted_by`
/// pointer is refreshed to the latest grantor for cascade-revocation
/// accuracy. `RETURNING id` gives back the existing row's id when the
/// tuple already existed.
pub async fn insert_tuple(
    pool: &PgPool,
    object_type: &str,
    object_id: Uuid,
    relation: &str,
    subject_type: &str,
    subject_id: Uuid,
    granted_by: Option<Uuid>,
) -> Result<Uuid, AppError> {
    let (id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO permissions
          (object_type, object_id, relation, subject_type, subject_id, granted_by)
        VALUES ($1, $2, $3, $4, $5, $6)
        ON CONFLICT (object_id, relation, subject_type, subject_id)
        DO UPDATE SET granted_by = EXCLUDED.granted_by
        RETURNING id
        "#,
    )
    .bind(object_type)
    .bind(object_id)
    .bind(relation)
    .bind(subject_type)
    .bind(subject_id)
    .bind(granted_by)
    .fetch_one(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("insert_tuple: {e}")))?;
    Ok(id)
}

/// Drop every tuple targeting a given block / object. Called from
/// `permanent_delete_block` so a hard-deleted block leaves no orphan
/// rows in the `permissions` table.
pub async fn delete_tuples_by_object(pool: &PgPool, object_id: Uuid) -> Result<u64, AppError> {
    let result = sqlx::query("DELETE FROM permissions WHERE object_id = $1")
        .bind(object_id)
        .execute(pool)
        .await
        .map_err(|e| AppError::InternalError(format!("delete_tuples_by_object: {e}")))?;
    Ok(result.rows_affected())
}

// =====================================================================
// Story 4.3 — Grant / Revoke / List / Household / Users.
// =====================================================================

/// Read a single tuple by its synthetic id. Used by
/// `permission_service::revoke` to validate the tuple exists AND to
/// resolve `(subject_id, object_id)` for the cascade entry point.
pub(crate) async fn find_tuple_by_id(
    pool: &PgPool,
    tuple_id: Uuid,
) -> Result<Option<TupleRow>, AppError> {
    let row: Option<(Uuid, Uuid, String, String, Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, object_id, relation, subject_type, subject_id, granted_by \
         FROM permissions WHERE id = $1",
    )
    .bind(tuple_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("find_tuple_by_id: {e}")))?;
    Ok(row.map(
        |(id, object_id, relation, subject_type, subject_id, granted_by)| TupleRow {
            id,
            object_id,
            relation,
            subject_type,
            subject_id,
            granted_by,
        },
    ))
}

/// Delete a tuple by id inside an existing transaction. Returns the
/// number of rows actually deleted (0 if the tuple was already gone).
pub(crate) async fn delete_tuple_by_id_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    tuple_id: Uuid,
) -> Result<u64, AppError> {
    let result = sqlx::query("DELETE FROM permissions WHERE id = $1")
        .bind(tuple_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| AppError::InternalError(format!("delete_tuple_by_id_in_tx: {e}")))?;
    Ok(result.rows_affected())
}

/// Cascade-revoke step (Story 4.3 AC5). Find every tuple `T'` whose
/// `granted_by = subject_id` AND `object_id ∈ subtree`. Runs inside a
/// transaction so the entire cascade is atomic.
///
/// `subtree` is computed in-memory by `permission_service::compute_subtree`
/// and passed in as a slice (Postgres `= ANY($2::uuid[])`). Empty
/// subtree → empty result (cheap short-circuit on the caller side).
pub(crate) async fn list_tuples_by_grantor_and_objects_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    grantor_id: Uuid,
    subtree: &HashSet<Uuid>,
) -> Result<Vec<TupleRow>, AppError> {
    if subtree.is_empty() {
        return Ok(Vec::new());
    }
    let subtree_vec: Vec<Uuid> = subtree.iter().copied().collect();
    let rows: Vec<(Uuid, Uuid, String, String, Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, object_id, relation, subject_type, subject_id, granted_by \
         FROM permissions \
         WHERE granted_by = $1 AND object_id = ANY($2::uuid[])",
    )
    .bind(grantor_id)
    .bind(&subtree_vec)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        AppError::InternalError(format!("list_tuples_by_grantor_and_objects_in_tx: {e}"))
    })?;
    Ok(rows
        .into_iter()
        .map(
            |(id, object_id, relation, subject_type, subject_id, granted_by)| TupleRow {
                id,
                object_id,
                relation,
                subject_type,
                subject_id,
                granted_by,
            },
        )
        .collect())
}

/// List every tuple attached DIRECTLY to a given object (no
/// inheritance walk — the `<ShareDialog>` shows AT-LEVEL grants only).
/// Returns the full row including `created_at` for the wire response.
pub(crate) async fn list_tuples_by_object(
    pool: &PgPool,
    object_id: Uuid,
) -> Result<Vec<TupleRowFull>, AppError> {
    let rows: Vec<(Uuid, String, String, Uuid, Option<Uuid>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, relation, subject_type, subject_id, granted_by, created_at \
         FROM permissions WHERE object_id = $1",
    )
    .bind(object_id)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("list_tuples_by_object: {e}")))?;
    Ok(rows
        .into_iter()
        .map(
            |(id, relation, subject_type, subject_id, granted_by, created_at)| TupleRowFull {
                id,
                relation,
                subject_type,
                subject_id,
                granted_by,
                created_at,
            },
        )
        .collect())
}

/// Existence check for a user id. Used by `permission_service::grant`
/// to surface a structured `VALIDATION_ERROR_GRANT_USER_NOT_FOUND`
/// before attempting the SQL insert (`granted_by` has no FK on
/// `users(id)` so the data layer would otherwise accept the insert).
pub(crate) async fn find_user_by_id(pool: &PgPool, user_id: Uuid) -> Result<bool, AppError> {
    let row: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::InternalError(format!("find_user_by_id: {e}")))?;
    Ok(row.is_some())
}

/// Resolve a user's email for the `<ShareDialog>` access list label.
/// Returns `None` if the user has been deleted but the tuple lingered
/// (defensive — the service falls back to the UUID string).
pub(crate) async fn find_user_email_by_id(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Option<String>, AppError> {
    let row: Option<(String,)> = sqlx::query_as("SELECT email FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::InternalError(format!("find_user_email_by_id: {e}")))?;
    Ok(row.map(|(email,)| email))
}

/// Tuples held by any of `subject_ids` of one type: `(object_id,
/// subject_id, relation)` (intelligence/share-with-agents — what a
/// person shared with their agents).
pub(crate) async fn list_tuples_by_subjects(
    pool: &PgPool,
    subject_type: &str,
    subject_ids: &[Uuid],
) -> Result<Vec<(Uuid, Uuid, String)>, AppError> {
    sqlx::query_as(
        "SELECT object_id, subject_id, relation FROM permissions \
         WHERE subject_type = $1 AND subject_id = ANY($2) ORDER BY created_at",
    )
    .bind(subject_type)
    .bind(subject_ids)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("list_tuples_by_subjects: {e}")))
}

/// Every user id with its email: resolving whose agent a derived
/// subject id is (`permission_service::agent_owner`).
pub(crate) async fn list_user_emails(pool: &PgPool) -> Result<Vec<(Uuid, String)>, AppError> {
    sqlx::query_as("SELECT id, email FROM users")
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::InternalError(format!("list_user_emails: {e}")))
}

/// Existence check for a group id. Mirror of `find_user_by_id` for
/// `subject_type = 'group'` grants.
pub(crate) async fn find_group_by_id(pool: &PgPool, group_id: Uuid) -> Result<bool, AppError> {
    let row: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM groups WHERE id = $1")
        .bind(group_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::InternalError(format!("find_group_by_id: {e}")))?;
    Ok(row.is_some())
}

/// Resolve a group's name for the `<ShareDialog>` access list label.
pub(crate) async fn find_group_name_by_id(
    pool: &PgPool,
    group_id: Uuid,
) -> Result<Option<String>, AppError> {
    let row: Option<(String,)> = sqlx::query_as("SELECT name FROM groups WHERE id = $1")
        .bind(group_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::InternalError(format!("find_group_name_by_id: {e}")))?;
    Ok(row.map(|(name,)| name))
}

/// Idempotent find-or-create for a named group. Relies on migration
/// 009's `UNIQUE (name)` constraint to converge concurrent callers on
/// the same id without a database-level race.
pub(crate) async fn find_or_create_group_by_name(
    pool: &PgPool,
    name: &str,
) -> Result<Uuid, AppError> {
    if let Some((id,)) = sqlx::query_as::<_, (Uuid,)>("SELECT id FROM groups WHERE name = $1")
        .bind(name)
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::InternalError(format!("find_or_create_group_by_name select: {e}")))?
    {
        return Ok(id);
    }

    let row: Option<(Uuid,)> = sqlx::query_as(
        "INSERT INTO groups (name) VALUES ($1) \
         ON CONFLICT (name) DO NOTHING RETURNING id",
    )
    .bind(name)
    .fetch_optional(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("find_or_create_group_by_name insert: {e}")))?;

    if let Some((id,)) = row {
        return Ok(id);
    }

    let (id,): (Uuid,) = sqlx::query_as("SELECT id FROM groups WHERE name = $1")
        .bind(name)
        .fetch_one(pool)
        .await
        .map_err(|e| {
            AppError::InternalError(format!("find_or_create_group_by_name reselect: {e}"))
        })?;
    Ok(id)
}

/// Insert a `(group_id, user_id)` pair. Idempotent on the primary key.
/// Returns `true` if a new row was inserted, `false` if the membership
/// already existed.
pub(crate) async fn insert_group_member(
    pool: &PgPool,
    group_id: Uuid,
    user_id: Uuid,
) -> Result<bool, AppError> {
    let result = sqlx::query(
        "INSERT INTO group_members (group_id, user_id) VALUES ($1, $2) \
         ON CONFLICT (group_id, user_id) DO NOTHING",
    )
    .bind(group_id)
    .bind(user_id)
    .execute(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("insert_group_member: {e}")))?;
    Ok(result.rows_affected() > 0)
}

/// Whether `user_id` belongs to `group_id`.
pub(crate) async fn is_group_member(
    pool: &PgPool,
    group_id: Uuid,
    user_id: Uuid,
) -> Result<bool, AppError> {
    let row: Option<(i32,)> =
        sqlx::query_as("SELECT 1 FROM group_members WHERE group_id = $1 AND user_id = $2")
            .bind(group_id)
            .bind(user_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| AppError::InternalError(format!("is_group_member: {e}")))?;
    Ok(row.is_some())
}

/// Remove a group membership. Returns true if a row was deleted.
pub(crate) async fn delete_group_member(
    pool: &PgPool,
    group_id: Uuid,
    user_id: Uuid,
) -> Result<bool, AppError> {
    let result = sqlx::query("DELETE FROM group_members WHERE group_id = $1 AND user_id = $2")
        .bind(group_id)
        .bind(user_id)
        .execute(pool)
        .await
        .map_err(|e| AppError::InternalError(format!("delete_group_member: {e}")))?;
    Ok(result.rows_affected() > 0)
}

/// List a group's members (id + email pairs) for the household
/// roster surface.
pub(crate) async fn list_group_members(
    pool: &PgPool,
    group_id: Uuid,
) -> Result<Vec<(Uuid, String)>, AppError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT u.id, u.email FROM group_members gm \
         INNER JOIN users u ON u.id = gm.user_id \
         WHERE gm.group_id = $1 ORDER BY u.email ASC",
    )
    .bind(group_id)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("list_group_members: {e}")))?;
    Ok(rows)
}

/// Story 4.3 backfill — every alive block with no `parent_id` (i.e.,
/// a root block) is assigned to `bootstrap_user_id` as owner. The
/// `ON CONFLICT DO NOTHING` clause makes the call idempotent across
/// reboots; the `RETURNING (id, object_id)` yields only the rows
/// actually inserted, so the in-memory mirror is precise.
pub(crate) async fn backfill_orphan_owner_tuples(
    pool: &PgPool,
    bootstrap_user_id: Uuid,
) -> Result<Vec<(Uuid, Uuid)>, AppError> {
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id, granted_by) \
         SELECT 'block', b.id, 'owner', 'user', $1, $1 \
         FROM blocks b \
         WHERE b.alive = true AND b.parent_id IS NULL \
         ON CONFLICT (object_id, relation, subject_type, subject_id) DO NOTHING \
         RETURNING id, object_id",
    )
    .bind(bootstrap_user_id)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::InternalError(format!("backfill_orphan_owner_tuples: {e}")))?;
    Ok(rows)
}

/// Count users — used by the backfill guard (only auto-backfill when
/// exactly one user exists; multi-user setups must run the equivalent
/// SQL manually with their chosen owner_id).
pub(crate) async fn count_users(pool: &PgPool) -> Result<i64, AppError> {
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::InternalError(format!("count_users: {e}")))?;
    Ok(count)
}

/// Fetch the id of the single user when `users` has exactly one row.
/// Caller guards on `count_users` first; this is the second-step
/// resolve. Returns `None` when the table is empty (race after a 0
/// → 1 transition).
pub(crate) async fn first_user_id(pool: &PgPool) -> Result<Option<Uuid>, AppError> {
    let row: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM users LIMIT 1")
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::InternalError(format!("first_user_id: {e}")))?;
    Ok(row.map(|(id,)| id))
}

/// List `{id, email}` for every user — used by the v1 user picker in
/// `<ShareDialog>`. Capped at 200 rows (defence-in-depth; v1 only has
/// the bootstrap user). Sorted by email for stable UX.
pub(crate) async fn list_users(pool: &PgPool) -> Result<Vec<(Uuid, String)>, AppError> {
    let rows: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, email FROM users ORDER BY email ASC LIMIT 200")
            .fetch_all(pool)
            .await
            .map_err(|e| AppError::InternalError(format!("list_users: {e}")))?;
    Ok(rows)
}
