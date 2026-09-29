//! Story 4.4 — guest sharing-link service.
//!
//! Mint / validate / list / revoke time-limited, scope-restricted,
//! cryptographically-signed guest links. The token IS the grant: a
//! guest has no `users(id)` row and no `permissions` tuple — their
//! read authorization is the `scoped_blocks` scope-walk
//! (`PermissionGraph::can_guest_access`), not the Zanzibar tuple
//! resolver.
//!
//! Token posture mirrors Story 4.1 sessions: the raw token is CSPRNG
//! (`auth::random_token`), HMAC-SHA256-hashed with the shared
//! `DEVOTION_TOKEN_HMAC_KEY` (`auth::hmac_token`), and only the hash is
//! persisted. The raw token is returned exactly once at mint time and
//! rebuilt into a URL by the handler.
//!
//! Layering rule (CLAUDE.md) preserved: all role/scope/TTL logic lives
//! here; `db::share_tokens` is a pure SQL adapter. No new `db/` ↔
//! `services/` exception.

use chrono::{DateTime, Duration, Utc};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::db;
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::auth::{hmac_token, random_token};
use crate::services::permission_service::{PermissionGraph, Relation};

/// Minimum link TTL — 5 minutes. Below this a link is barely usable
/// and smells like an enumeration probe.
pub const MIN_SHARE_TTL_SECONDS: i64 = 300;
/// Maximum link TTL — 90 days (mirror of the refresh-token horizon).
pub const MAX_SHARE_TTL_SECONDS: i64 = 7_776_000;

/// A guest request after this long without one opens a new visit in
/// the audit journal.
const VISIT_IDLE_SECONDS: i64 = 3600;

/// Returned once at mint time. `raw_token` is never persisted; the
/// handler builds `{frontend_origin}/share/{raw_token}`.
#[derive(Debug, Clone)]
pub struct MintOutput {
    pub id: Uuid,
    pub raw_token: String,
    pub expires_at: DateTime<Utc>,
}

/// The validated guest context behind a live share token. Becomes the
/// `Guest` arm of `CallerIdentity`. v1 links are always read-only
/// (`viewer`); the relation is enforced by the gate (Guest → Viewer
/// ceiling), so it is not carried here.
#[derive(Debug, Clone)]
pub struct GuestContext {
    pub share_token_id: Uuid,
    pub scoped_blocks: Vec<Uuid>,
    pub expires_at: DateTime<Utc>,
}

/// Wire shape for the `<ShareDialog>` active-links list. The raw token
/// is deliberately absent — it exists only as a hash server-side.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareLinkRow {
    pub id: Uuid,
    pub scoped_blocks: Vec<Uuid>,
    pub expires_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

/// Mint a new guest link. Caller must have `>= Admin` on `object_id`;
/// every scoped block must be the anchor or a descendant of it; TTL
/// must be in `[MIN, MAX]`. Empty scope defaults to `[object_id]`.
pub async fn mint(
    pool: &PgPool,
    hmac_key: &[u8],
    graph: &PermissionGraph,
    caller_id: Uuid,
    object_id: Uuid,
    scoped_blocks: Vec<Uuid>,
    expires_in_seconds: i64,
) -> Result<MintOutput, AppError> {
    // 1. Caller authorization.
    let caller_role = graph.effective_relation(caller_id, object_id).await;
    let Some(caller_role) = caller_role else {
        return Err(AppError::NotFound("Block not found".into()));
    };
    if caller_role < Relation::Admin {
        return Err(AppError::Forbidden("INSUFFICIENT_ROLE_TO_SHARE".into()));
    }

    // 2. Scope validation — every scoped block must be the anchor or a
    // descendant of it. Empty → default to the anchor itself.
    let scoped_blocks = if scoped_blocks.is_empty() {
        vec![object_id]
    } else {
        let subtree = graph.descendants(object_id).await;
        for b in scoped_blocks.iter() {
            if *b != object_id && !subtree.contains(b) {
                return Err(AppError::ValidationError(format!(
                    "Share scope escapes anchor: block {b} is not under {object_id}"
                )));
            }
        }
        scoped_blocks
    };

    // 3. Expiry validation.
    if !(MIN_SHARE_TTL_SECONDS..=MAX_SHARE_TTL_SECONDS).contains(&expires_in_seconds) {
        return Err(AppError::ValidationError(format!(
            "Share TTL out of range: {expires_in_seconds}s (allowed {MIN_SHARE_TTL_SECONDS}..={MAX_SHARE_TTL_SECONDS})"
        )));
    }
    let expires_at = Utc::now() + Duration::seconds(expires_in_seconds);

    // 4. Mint — CSPRNG raw token, store only its HMAC hash.
    let raw = random_token();
    let hash = hmac_token(hmac_key, &raw);
    let id = db::share_tokens::insert_share_token(
        pool,
        object_id,
        &scoped_blocks,
        Relation::Viewer.as_wire_str(),
        caller_id,
        &hash,
        expires_at,
    )
    .await?;

    audit_service::record(
        pool,
        AuditEvent::ShareLinkCreated,
        Actor::user(caller_id),
        Some(object_id),
        json!({
            "tokenId": id,
            "scopedBlocks": scoped_blocks,
            "expiresAt": expires_at,
        }),
    )
    .await;
    tracing::info!(
        target: "share_token.minted",
        token_id = %id,
        object_id = %object_id,
        caller_id = %caller_id,
        scoped = scoped_blocks.len(),
        "guest share link minted"
    );

    Ok(MintOutput {
        id,
        raw_token: raw,
        expires_at,
    })
}

/// Validate a raw share token. `Ok(None)` when the token is missing,
/// expired, or revoked (all three are indistinguishable to the caller
/// — no information leak). On success, best-effort touches
/// `last_used_at` (failure logged, never fatal).
pub async fn validate(
    pool: &PgPool,
    hmac_key: &[u8],
    raw_token: &str,
) -> Result<Option<GuestContext>, AppError> {
    let hash = hmac_token(hmac_key, raw_token);
    let Some(row) = db::share_tokens::find_active_by_hash(pool, &hash).await? else {
        tracing::info!(target: "share_token.rejected", reason = "not_found", "guest share token rejected");
        return Ok(None);
    };
    if row.expires_at <= Utc::now() {
        tracing::info!(target: "share_token.rejected", token_id = %row.id, reason = "expired", "guest share token rejected");
        return Ok(None);
    }
    // Best-effort touch — a failure must NOT fail the request. Every
    // guest request comes through here, so the journal gets one
    // "opened" event per visit, not one per request.
    match db::share_tokens::touch_last_used(pool, row.id, VISIT_IDLE_SECONDS).await {
        Ok(true) => {
            audit_service::record(
                pool,
                AuditEvent::ShareLinkOpened,
                Actor::guest(row.id),
                Some(row.object_id),
                json!({ "tokenId": row.id }),
            )
            .await;
        }
        Ok(false) => {}
        Err(e) => {
            tracing::warn!(
                "share_token_service: touch_last_used failed for {}: {e:?}",
                row.id
            );
        }
    }
    tracing::info!(
        target: "share_token.access",
        token_id = %row.id,
        object_id = %row.object_id,
        "guest share token accessed"
    );
    Ok(Some(GuestContext {
        share_token_id: row.id,
        scoped_blocks: row.scoped_blocks,
        expires_at: row.expires_at,
    }))
}

/// List active links for an object. Caller must have `>= Admin`.
pub async fn list_by_object(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller_id: Uuid,
    object_id: Uuid,
) -> Result<Vec<ShareLinkRow>, AppError> {
    let caller_role = graph.effective_relation(caller_id, object_id).await;
    let Some(caller_role) = caller_role else {
        return Err(AppError::NotFound("Block not found".into()));
    };
    if caller_role < Relation::Admin {
        return Err(AppError::Forbidden("INSUFFICIENT_ROLE_TO_SHARE".into()));
    }
    let rows = db::share_tokens::list_by_object(pool, object_id).await?;
    Ok(rows
        .into_iter()
        .map(|r| ShareLinkRow {
            id: r.id,
            scoped_blocks: r.scoped_blocks,
            expires_at: r.expires_at,
            created_at: r.created_at,
            last_used_at: r.last_used_at,
        })
        .collect())
}

/// Revoke a link by id. Caller must have `>= Admin` on the token's
/// `object_id`. Idempotent — revoking an already-revoked link is Ok.
pub async fn revoke(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller_id: Uuid,
    token_id: Uuid,
) -> Result<(), AppError> {
    let Some(row) = db::share_tokens::find_by_id(pool, token_id).await? else {
        return Err(AppError::NotFound("Share link not found".into()));
    };
    let caller_role = graph.effective_relation(caller_id, row.object_id).await;
    let Some(caller_role) = caller_role else {
        return Err(AppError::NotFound("Share link not found".into()));
    };
    if caller_role < Relation::Admin {
        return Err(AppError::Forbidden(
            "INSUFFICIENT_ROLE_TO_REVOKE_SHARE".into(),
        ));
    }
    let affected = db::share_tokens::revoke_by_id(pool, token_id).await?;
    if affected > 0 {
        audit_service::record(
            pool,
            AuditEvent::ShareLinkRevoked,
            Actor::user(caller_id),
            Some(row.object_id),
            json!({ "tokenId": token_id }),
        )
        .await;
    }
    tracing::info!(
        target: "share_token.revoked",
        token_id = %token_id,
        object_id = %row.object_id,
        caller_id = %caller_id,
        already_revoked = affected == 0,
        "guest share link revoked"
    );
    Ok(())
}
