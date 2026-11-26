#![allow(dead_code)]
// Several public methods on `PermissionGraph` are wired by Story 4.2
// only as foundation primitives — `can_access`, `remove_tuple_by_id`,
// `add_group_member`, `remove_group_member`, `parent_of`,
// `tuple_count_for`, and the `empty` constructor. The first consumer
// in production lands in Story 4.3 (Sharing — Grant & Cascade
// Revocation) which calls them from the new ShareDialog endpoints.
// Until then, the integration test surface in
// `back/tests/permissions_test.rs` exercises every one.

//! Story 4.2 — Zanzibar-style permission graph & resolver.
//!
//! - `PermissionGraph` is the canonical resolver source-of-truth at
//!   runtime. Service-layer hooks (block create / move / permanent
//!   delete; tuple add / remove; group member add / remove) keep it
//!   in sync incrementally.
//! - `build_from_db` rebuilds it from PostgreSQL on demand (boot
//!   path, test fixtures, future ops "rebuild" entry point).
//! - `can_access(user_id, block_id, required)` walks the parent chain
//!   from `block_id` upward; at each step, scans tuples for a `User`
//!   match OR a `Group` match resolved through the in-memory groups
//!   map; returns true on the first `tuple.relation >= required`
//!   match. Bounded depth (`MAX_DEPTH = 64`) is the safety belt
//!   against a future bug introducing a parent cycle.
//! - The single `db/` ↔ `services/` exception in CLAUDE.md is NOT
//!   extended here. `db/permissions.rs` is a pure SQL adapter; the
//!   kind-aware mapping (Relation hierarchy, group resolution) lives
//!   in this file.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::db;
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::auth::{CallerIdentity, DeviceLevel, SubjectType};

const MAX_DEPTH: usize = 64;

/// Architecture spec § "Permission System (Zanzibar)" hierarchy.
/// Numeric backing pins the `Ord` semantics so `Owner > Admin > …`
/// evaluates as expected and `>=` is the inclusive hierarchy check
/// (`Owner` satisfies a `Viewer` requirement).
///
/// **`#[repr(u8)]` is load-bearing**: `Ord` is derived from declaration
/// order, but the explicit numeric values defend against a future
/// reviewer reordering the variants for "alphabetical readability"
/// silently inverting the hierarchy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[repr(u8)]
pub enum Relation {
    Viewer = 0,
    Commenter = 1,
    Editor = 2,
    Admin = 3,
    Owner = 4,
}

impl Relation {
    pub fn as_wire_str(&self) -> &'static str {
        match self {
            Relation::Viewer => "viewer",
            Relation::Commenter => "commenter",
            Relation::Editor => "editor",
            Relation::Admin => "admin",
            Relation::Owner => "owner",
        }
    }

    pub fn from_wire_str(s: &str) -> Option<Relation> {
        match s {
            "viewer" => Some(Relation::Viewer),
            "commenter" => Some(Relation::Commenter),
            "editor" => Some(Relation::Editor),
            "admin" => Some(Relation::Admin),
            "owner" => Some(Relation::Owner),
            _ => None,
        }
    }
}

/// Distinct from `services::auth::SubjectType` (which has User /
/// Device / Guest for `CallerIdentity`). Devices are constrained via
/// `CallerIdentity::allowed_databases` (Story 4.5/4.6); Guests are
/// scope-encoded in the share token (Story 4.4). Neither shows up in
/// the `permissions` table — only User, Group and Agent do.
///
/// `Agent` (intelligence/share-with-agents) is a person's agents on one
/// channel (`agent_subject_id`). Its tuples never grant anything on
/// their own: they are the second half of an agent caller's check,
/// intersected with the person's own relation (`agent_allows`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PermissionSubjectType {
    User,
    Group,
    Agent,
}

impl PermissionSubjectType {
    pub fn as_wire_str(&self) -> &'static str {
        match self {
            PermissionSubjectType::User => "user",
            PermissionSubjectType::Group => "group",
            PermissionSubjectType::Agent => "agent",
        }
    }

    pub fn from_wire_str(s: &str) -> Option<PermissionSubjectType> {
        match s {
            "user" => Some(PermissionSubjectType::User),
            "group" => Some(PermissionSubjectType::Group),
            "agent" => Some(PermissionSubjectType::Agent),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PermissionTuple {
    pub id: Uuid,
    pub relation: Relation,
    pub subject_type: PermissionSubjectType,
    pub subject_id: Uuid,
    pub granted_by: Option<Uuid>,
}

#[derive(Debug, Default)]
struct PermissionGraphInner {
    /// block_id → parent_id (None for root). Trashed blocks are not
    /// in this map until `restore_page` re-adds them.
    parents: HashMap<Uuid, Option<Uuid>>,
    /// block_id → tuples granting access on that block. The hot path
    /// (`can_access`) reads this map.
    tuples: HashMap<Uuid, Vec<PermissionTuple>>,
    /// group_id → set of user_ids in that group.
    groups: HashMap<Uuid, HashSet<Uuid>>,
}

/// In-memory, cheap-to-clone-`Arc` permission graph. Mounted as
/// `axum::Extension(Arc<PermissionGraph>)` from `main.rs` so handlers
/// (or the services they call) can read/mutate it.
pub struct PermissionGraph {
    inner: RwLock<PermissionGraphInner>,
}

impl PermissionGraph {
    /// Empty graph, used by tests (`build_from_db` in production).
    pub fn empty() -> Self {
        Self {
            inner: RwLock::new(PermissionGraphInner::default()),
        }
    }

    /// Canonical loader — three SQL reads, then a single write-lock
    /// fan-out into the inner maps. Idempotent: calling it twice
    /// produces two independent graphs with identical contents.
    pub async fn build_from_db(pool: &PgPool) -> Result<Self, AppError> {
        let parent_pairs = db::blocks::list_block_parent_pairs(pool).await?;
        let tuple_rows = db::permissions::list_all_tuples(pool).await?;
        let group_pairs = db::permissions::list_group_memberships(pool).await?;

        let mut parents: HashMap<Uuid, Option<Uuid>> = HashMap::with_capacity(parent_pairs.len());
        for (id, parent_id) in parent_pairs {
            parents.insert(id, parent_id);
        }

        let mut tuples: HashMap<Uuid, Vec<PermissionTuple>> = HashMap::new();
        for row in tuple_rows {
            let Some(relation) = Relation::from_wire_str(&row.relation) else {
                tracing::warn!(
                    "permission_service: skipping tuple {} with unknown relation '{}'",
                    row.id,
                    row.relation
                );
                continue;
            };
            let Some(subject_type) = PermissionSubjectType::from_wire_str(&row.subject_type) else {
                tracing::warn!(
                    "permission_service: skipping tuple {} with unknown subject_type '{}'",
                    row.id,
                    row.subject_type
                );
                continue;
            };
            tuples
                .entry(row.object_id)
                .or_default()
                .push(PermissionTuple {
                    id: row.id,
                    relation,
                    subject_type,
                    subject_id: row.subject_id,
                    granted_by: row.granted_by,
                });
        }

        let mut groups: HashMap<Uuid, HashSet<Uuid>> = HashMap::new();
        for (group_id, user_id) in group_pairs {
            groups.entry(group_id).or_default().insert(user_id);
        }

        let block_count = parents.len();
        let tuple_count: usize = tuples.values().map(Vec::len).sum();
        let group_member_count: usize = groups.values().map(HashSet::len).sum();
        tracing::info!(
            "Permission graph loaded: {} blocks, {} tuples, {} group memberships",
            block_count,
            tuple_count,
            group_member_count
        );

        Ok(Self {
            inner: RwLock::new(PermissionGraphInner {
                parents,
                tuples,
                groups,
            }),
        })
    }

    /// Walk the parent chain from `block_id` upward and return true on
    /// the first matching tuple where `tuple.relation >= required`.
    /// Stops at the root or at `MAX_DEPTH`.
    pub async fn can_access(&self, user_id: Uuid, block_id: Uuid, required: Relation) -> bool {
        let inner = self.inner.read().await;
        let mut current = Some(block_id);
        let mut depth = 0;
        while let Some(b) = current {
            if depth >= MAX_DEPTH {
                tracing::warn!(
                    "permission_service::can_access: depth cap ({MAX_DEPTH}) hit at block {b} \
                     (cycle? rebuild graph if persistent)"
                );
                return false;
            }
            if let Some(tuples) = inner.tuples.get(&b) {
                for t in tuples {
                    if t.relation < required {
                        continue;
                    }
                    let subject_match = match t.subject_type {
                        // An agent subject id never equals a user id
                        // (`agent_subject_id`): asked with one, only
                        // that agent's tuples match.
                        PermissionSubjectType::User | PermissionSubjectType::Agent => {
                            t.subject_id == user_id
                        }
                        PermissionSubjectType::Group => inner
                            .groups
                            .get(&t.subject_id)
                            .map(|members| members.contains(&user_id))
                            .unwrap_or(false),
                    };
                    if subject_match {
                        return true;
                    }
                }
            }
            current = inner.parents.get(&b).copied().flatten();
            depth += 1;
        }
        false
    }

    /// Story 4.4 — guest scope-walk. Returns true iff `target` is one
    /// of `scoped_blocks` OR a descendant of one (walk up the parents
    /// map from `target`; the first ancestor in the scope set grants
    /// access). The guest analogue of `can_access` — reads the same
    /// `parents` map, but resolves against the share token's scope list
    /// instead of the tuple buckets. Bounded by `MAX_DEPTH`.
    pub async fn can_guest_access(&self, scoped_blocks: &[Uuid], target: Uuid) -> bool {
        if scoped_blocks.is_empty() {
            return false;
        }
        let scope: HashSet<Uuid> = scoped_blocks.iter().copied().collect();
        let inner = self.inner.read().await;
        let mut current = Some(target);
        let mut depth = 0usize;
        while let Some(b) = current {
            if depth >= MAX_DEPTH {
                tracing::warn!(
                    "permission_service::can_guest_access: depth cap ({MAX_DEPTH}) hit at block {b}"
                );
                return false;
            }
            if scope.contains(&b) {
                return true;
            }
            current = inner.parents.get(&b).copied().flatten();
            depth += 1;
        }
        false
    }

    // ---------------- incremental update API ----------------

    /// Insert (or replace the parent of) a block in the graph. Used
    /// by the auto-owner-on-create hook in `block_service` AND by
    /// `set_block_parent` (a clearer alias at call sites).
    pub async fn add_block(&self, block_id: Uuid, parent_id: Option<Uuid>) {
        let mut inner = self.inner.write().await;
        inner.parents.insert(block_id, parent_id);
    }

    /// Update the parent pointer of an existing block. Idempotent on
    /// "block not yet known" (acts as `add_block`).
    pub async fn set_block_parent(&self, block_id: Uuid, new_parent_id: Option<Uuid>) {
        let mut inner = self.inner.write().await;
        inner.parents.insert(block_id, new_parent_id);
    }

    /// Drop a block from the graph (used by `permanent_delete_block`).
    /// Also drops every tuple targeting that block AND rewrites any
    /// child's parent pointer from `Some(deleted) → None` so the
    /// child becomes a root node — mirror of the SQL `ON DELETE SET
    /// NULL` cascade on `blocks.parent_id`. Without this rewrite, a
    /// child's `can_access` walk would terminate at a missing parent
    /// id and silently return false even when the child has its own
    /// tuple at the root level. (Review patch — addresses the
    /// dangling-pointer gap surfaced after Story 4.2's adversarial
    /// review.)
    pub async fn remove_block(&self, block_id: Uuid) {
        let mut inner = self.inner.write().await;
        inner.parents.remove(&block_id);
        inner.tuples.remove(&block_id);
        for parent_ref in inner.parents.values_mut() {
            if *parent_ref == Some(block_id) {
                *parent_ref = None;
            }
        }
    }

    /// Insert (or replace `granted_by` on an existing tuple). The
    /// tuple's `id` field is what the caller saw `db/permissions.rs`
    /// return from the SQL `RETURNING id`. Idempotent on duplicate
    /// `(object_id, relation, subject_type, subject_id)`.
    ///
    /// On duplicate match the existing `id` is preserved (NOT
    /// overwritten by `t.id`) — the canonical id is the SQL row's
    /// id, and a hand-rolled caller passing a fresh UUID must not be
    /// able to invalidate `remove_tuple_by_id` for any caller still
    /// holding the original id. (Review patch.) The DB `ON CONFLICT
    /// DO UPDATE … RETURNING id` already returns the existing row's
    /// id under normal flow, so this is defence-in-depth against an
    /// out-of-band caller.
    pub async fn add_tuple(&self, object_id: Uuid, t: PermissionTuple) {
        let mut inner = self.inner.write().await;
        let bucket = inner.tuples.entry(object_id).or_default();
        if let Some(existing) = bucket.iter_mut().find(|x| {
            x.relation == t.relation
                && x.subject_type == t.subject_type
                && x.subject_id == t.subject_id
        }) {
            existing.granted_by = t.granted_by;
        } else {
            bucket.push(t);
        }
    }

    /// Remove a tuple by its synthetic `id`. Linear scan over every
    /// bucket — acceptable in v1 (tuple count is small per block;
    /// removal is a low-frequency operation). Returns the count of
    /// tuples actually removed (0 or 1 in practice).
    pub async fn remove_tuple_by_id(&self, tuple_id: Uuid) -> usize {
        let mut inner = self.inner.write().await;
        let mut removed = 0usize;
        for bucket in inner.tuples.values_mut() {
            let before = bucket.len();
            bucket.retain(|t| t.id != tuple_id);
            removed += before - bucket.len();
        }
        // Drop empty buckets to keep the map tight.
        inner.tuples.retain(|_, bucket| !bucket.is_empty());
        removed
    }

    pub async fn add_group_member(&self, group_id: Uuid, user_id: Uuid) {
        let mut inner = self.inner.write().await;
        inner.groups.entry(group_id).or_default().insert(user_id);
    }

    pub async fn remove_group_member(&self, group_id: Uuid, user_id: Uuid) {
        let mut inner = self.inner.write().await;
        if let Some(members) = inner.groups.get_mut(&group_id) {
            members.remove(&user_id);
            if members.is_empty() {
                inner.groups.remove(&group_id);
            }
        }
    }

    // ---------------- Inspection helpers ----------------
    //
    // These helpers exist mostly for the integration test surface
    // (which is a separate crate and doesn't see `#[cfg(test)]`).
    // They are also useful for ops debugging and a future
    // `/api/admin/permissions/inspect` endpoint, so they are
    // unconditionally `pub`.

    /// Return the parent pointer for a block, if known.
    pub async fn parent_of(&self, block_id: Uuid) -> Option<Option<Uuid>> {
        self.inner.read().await.parents.get(&block_id).copied()
    }

    /// Number of tuples currently held against a given object id.
    pub async fn tuple_count_for(&self, object_id: Uuid) -> usize {
        self.inner
            .read()
            .await
            .tuples
            .get(&object_id)
            .map(Vec::len)
            .unwrap_or(0)
    }

    /// Story 4.3 — collect the descendants of `root` (inclusive of
    /// `root` itself). BFS bounded by `MAX_DEPTH` so a future parent
    /// cycle can't trap the cascade. Linear scan over the parents map
    /// at each level — acceptable in v1 (block counts are modest;
    /// cascade revocation is a low-frequency action).
    pub async fn descendants(&self, root: Uuid) -> HashSet<Uuid> {
        let inner = self.inner.read().await;
        let mut subtree: HashSet<Uuid> = HashSet::new();
        subtree.insert(root);
        let mut frontier: HashSet<Uuid> = HashSet::new();
        frontier.insert(root);
        let mut depth = 0usize;
        while !frontier.is_empty() {
            if depth >= MAX_DEPTH {
                tracing::warn!(
                    "permission_service::descendants: depth cap ({MAX_DEPTH}) hit at root {root} \
                     (cycle? rebuild graph if persistent)"
                );
                break;
            }
            let mut next: HashSet<Uuid> = HashSet::new();
            for (child, parent_ref) in inner.parents.iter() {
                if let Some(parent) = parent_ref
                    && frontier.contains(parent)
                    && !subtree.contains(child)
                {
                    next.insert(*child);
                }
            }
            for n in next.iter() {
                subtree.insert(*n);
            }
            frontier = next;
            depth += 1;
        }
        subtree
    }

    /// Story 4.3 — return the count of `Owner` tuples (user-typed)
    /// directly attached to `object_id`, optionally excluding a given
    /// tuple id (used by `revoke` to decide last-owner protection).
    pub async fn direct_owner_count_excluding(
        &self,
        object_id: Uuid,
        exclude_tuple_id: Option<Uuid>,
    ) -> usize {
        self.inner
            .read()
            .await
            .tuples
            .get(&object_id)
            .map(|bucket| {
                bucket
                    .iter()
                    .filter(|t| {
                        t.relation == Relation::Owner
                            && t.subject_type == PermissionSubjectType::User
                            && Some(t.id) != exclude_tuple_id
                    })
                    .count()
            })
            .unwrap_or(0)
    }

    /// Story 4.3 — caller's effective relation on `object_id` via the
    /// parent-chain walk. Returns the HIGHEST relation any matching
    /// tuple grants the user (or `None` if the user has no access at
    /// all). Used by `grant`/`revoke` to decide grantee role caps and
    /// by `list_by_object` to gate the read.
    pub async fn effective_relation(&self, user_id: Uuid, block_id: Uuid) -> Option<Relation> {
        let inner = self.inner.read().await;
        let mut current = Some(block_id);
        let mut depth = 0usize;
        let mut best: Option<Relation> = None;
        while let Some(b) = current {
            if depth >= MAX_DEPTH {
                tracing::warn!(
                    "permission_service::effective_relation: depth cap ({MAX_DEPTH}) hit at block {b}"
                );
                break;
            }
            if let Some(tuples) = inner.tuples.get(&b) {
                for t in tuples {
                    let subject_match = match t.subject_type {
                        // An agent subject id never equals a user id
                        // (`agent_subject_id`): asked with one, only
                        // that agent's tuples match.
                        PermissionSubjectType::User | PermissionSubjectType::Agent => {
                            t.subject_id == user_id
                        }
                        PermissionSubjectType::Group => inner
                            .groups
                            .get(&t.subject_id)
                            .map(|members| members.contains(&user_id))
                            .unwrap_or(false),
                    };
                    if subject_match {
                        best = Some(match best {
                            Some(prev) if prev >= t.relation => prev,
                            _ => t.relation,
                        });
                    }
                }
            }
            current = inner.parents.get(&b).copied().flatten();
            depth += 1;
        }
        best
    }
}

/// Story 4.2 auto-owner-on-create hook. Inserts the durable tuple via
/// `db::permissions::insert_tuple`, then mirrors it into the
/// in-memory graph (block edge + tuple bucket). Idempotent because of
/// the underlying `ON CONFLICT DO UPDATE` — calling twice for the
/// same `(block_id, user_id)` returns the SAME tuple id.
///
/// `granted_by = user_id` is the canonical "self-grant" for
/// owner-on-create (a user becomes their own grantor).
pub async fn set_owner_on_create(
    pool: &PgPool,
    graph: &PermissionGraph,
    block_id: Uuid,
    parent_id: Option<Uuid>,
    user_id: Uuid,
) -> Result<Uuid, AppError> {
    let tuple_id = db::permissions::insert_tuple(
        pool,
        "block",
        block_id,
        Relation::Owner.as_wire_str(),
        PermissionSubjectType::User.as_wire_str(),
        user_id,
        Some(user_id),
    )
    .await?;

    graph.add_block(block_id, parent_id).await;
    graph
        .add_tuple(
            block_id,
            PermissionTuple {
                id: tuple_id,
                relation: Relation::Owner,
                subject_type: PermissionSubjectType::User,
                subject_id: user_id,
                granted_by: Some(user_id),
            },
        )
        .await;
    Ok(tuple_id)
}

/// Type alias for the axum extension shape. Handlers get it through
/// the `Access` extractor, which refuses to run without it.
pub type PermissionGraphExt = Arc<PermissionGraph>;

// =====================================================================
// intelligence/share-with-agents — agents as Zanzibar subjects.
// =====================================================================

/// The two kinds of agent a person has, each its own subject, shared
/// separately: `Local` for agent tokens pasted into a client on the
/// person's machines (reached over NetBird), `Mobile` for connectors
/// granted through OAuth (reached from the Internet), which start with
/// a narrower share.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentChannel {
    Local,
    Mobile,
}

impl AgentChannel {
    pub const ALL: [AgentChannel; 2] = [AgentChannel::Local, AgentChannel::Mobile];

    pub fn as_wire_str(self) -> &'static str {
        match self {
            AgentChannel::Local => "local",
            AgentChannel::Mobile => "mobile",
        }
    }
}

/// The subject id of `user_id`'s agents on `channel`. Derived, never
/// stored: a UUID v5 under the user's id, so it collides with no user
/// or group id and exists before anything is shared with it.
pub fn agent_subject_id(user_id: Uuid, channel: AgentChannel) -> Uuid {
    Uuid::new_v5(
        &user_id,
        format!("agent:{}", channel.as_wire_str()).as_bytes(),
    )
}

/// Which of `user_id`'s channels `subject_id` is, if it is one of theirs.
pub fn own_agent_channel(user_id: Uuid, subject_id: Uuid) -> Option<AgentChannel> {
    AgentChannel::ALL
        .into_iter()
        .find(|c| agent_subject_id(user_id, *c) == subject_id)
}

/// Whose agent `subject_id` is: its owner's id and email, and channel.
pub async fn agent_owner(
    pool: &PgPool,
    subject_id: Uuid,
) -> Result<Option<(Uuid, String, AgentChannel)>, AppError> {
    Ok(db::permissions::list_user_emails(pool)
        .await?
        .into_iter()
        .find_map(|(id, email)| own_agent_channel(id, subject_id).map(|c| (id, email, c))))
}

/// One of a person's agents, as the interface needs it to share with it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSubject {
    pub id: Uuid,
    pub channel: AgentChannel,
}

/// One block shared directly with one of a person's agents.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentShare {
    pub block_id: Uuid,
    pub channel: AgentChannel,
    pub relation: Relation,
    /// The block's title as the person reads it (empty when untitled or
    /// protected), so Settings can list what each agent sees.
    pub title: String,
    /// `page`, `collection`… for the link to open it.
    pub block_type: String,
}

/// A person's agents and what is shared with them directly (what lies
/// below is shared by inheritance).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAccess {
    pub subjects: Vec<AgentSubject>,
    pub shared: Vec<AgentShare>,
}

/// The person's two agents and what is shared with them directly. Only
/// blocks the person can still read are listed (a share outliving their
/// own access names nothing).
pub async fn agent_access(
    pool: &PgPool,
    graph: &PermissionGraph,
    user_id: Uuid,
) -> Result<AgentAccess, AppError> {
    let subjects: Vec<AgentSubject> = AgentChannel::ALL
        .into_iter()
        .map(|channel| AgentSubject {
            id: agent_subject_id(user_id, channel),
            channel,
        })
        .collect();
    let ids: Vec<Uuid> = subjects.iter().map(|s| s.id).collect();
    let tuples = db::permissions::list_tuples_by_subjects(
        pool,
        PermissionSubjectType::Agent.as_wire_str(),
        &ids,
    )
    .await?;
    let block_ids: Vec<Uuid> = tuples.iter().map(|(b, _, _)| *b).collect();
    let blocks: std::collections::HashMap<Uuid, (String, String)> =
        db::blocks::list_block_properties_by_ids(pool, &block_ids)
            .await?
            .into_iter()
            .map(|(id, kind, props)| {
                let title = props
                    .get("title")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                (id, (kind, title))
            })
            .collect();
    let mut shared = Vec::with_capacity(tuples.len());
    for (block_id, subject_id, relation) in tuples {
        let (Some(channel), Some(relation), Some((kind, title))) = (
            own_agent_channel(user_id, subject_id),
            Relation::from_wire_str(&relation),
            blocks.get(&block_id),
        ) else {
            continue;
        };
        if !graph.can_access(user_id, block_id, Relation::Viewer).await {
            continue;
        }
        shared.push(AgentShare {
            block_id,
            channel,
            relation,
            title: title.clone(),
            block_type: kind.clone(),
        });
    }
    Ok(AgentAccess { subjects, shared })
}

/// The agent half of a check: what the person shared with the agent
/// acting for them. Always true for a caller that is not an agent.
async fn agent_allows(
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    block_id: Uuid,
    required: Relation,
) -> bool {
    match caller.agent {
        None => true,
        Some(agent) => graph.can_access(agent, block_id, required).await,
    }
}

/// What an agent creates is shared with it as Editor, so it can take
/// its own work up again, unless it already reaches it that far
/// (created inside something shared with it). Nothing for a caller that
/// is not an agent.
pub async fn share_with_agent(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    block_id: Uuid,
) -> Result<(), AppError> {
    let Some(agent) = caller.agent else {
        return Ok(());
    };
    if graph.can_access(agent, block_id, Relation::Editor).await {
        return Ok(());
    }
    let tuple_id = db::permissions::insert_tuple(
        pool,
        "block",
        block_id,
        Relation::Editor.as_wire_str(),
        PermissionSubjectType::Agent.as_wire_str(),
        agent,
        Some(caller.subject_id),
    )
    .await?;
    graph
        .add_tuple(
            block_id,
            PermissionTuple {
                id: tuple_id,
                relation: Relation::Editor,
                subject_type: PermissionSubjectType::Agent,
                subject_id: agent,
                granted_by: Some(caller.subject_id),
            },
        )
        .await;
    Ok(())
}

// =====================================================================
// Story 4.3 — Grant / Revoke / List / Household / Backfill.
// =====================================================================

/// Per-tuple wire shape returned by `list_by_object` and the GraphQL
/// `permissionsByObject` resolver. Mirrors the spec's camelCase shape.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRow {
    pub id: Uuid,
    pub relation: Relation,
    pub subject_type: PermissionSubjectType,
    pub subject_id: Uuid,
    pub subject_label: String,
    pub granted_by: Option<Uuid>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// Outcome of a revoke, returned for tests + observability.
#[derive(Debug, Clone)]
pub struct RevokeOutcome {
    pub primary_id: Uuid,
    pub cascaded_ids: Vec<Uuid>,
}

/// Safety belt for the cascade visit count. The architecture's
/// `MAX_DEPTH = 64` covers the parent chain; the cascade walks the
/// granted_by graph which has a separate worst-case shape. 256 visits
/// per request is generous (real-world cascades are ≤ 5) and short-
/// circuits any pathological case before it consumes the request
/// timeout.
const MAX_CASCADE_VISITS: usize = 256;

// ---------------- Grant ----------------

/// Story 4.3 AC4 — `POST /api/permissions` (grant). The service does
/// the role validation, the existence checks on the subject (user OR
/// group), the SQL insert, and the in-memory mirror in one
/// transaction-free sequence (SQL row insert is idempotent and atomic;
/// graph mirror runs after a successful insert).
pub async fn grant(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller_id: Uuid,
    object_id: Uuid,
    relation: Relation,
    subject_type: PermissionSubjectType,
    subject_id: Uuid,
) -> Result<Uuid, AppError> {
    let caller_role = graph.effective_relation(caller_id, object_id).await;
    let Some(caller_role) = caller_role else {
        return Err(AppError::NotFound("Block not found".into()));
    };
    // A person shares with their own agents what they can reach
    // themselves, without being Admin: the agent's access is theirs
    // intersected with this tuple, so it opens nothing new. Someone
    // else's agent is never a grant target.
    let own_agent = subject_type == PermissionSubjectType::Agent
        && own_agent_channel(caller_id, subject_id).is_some();
    if subject_type == PermissionSubjectType::Agent && !own_agent {
        return Err(AppError::refused(
            "VALIDATION_ERROR_GRANT_TARGET_NOT_FOUND",
            "Grant target agent not found",
        ));
    }
    if own_agent && relation > Relation::Editor {
        return Err(AppError::Forbidden("AGENT_RELATION_TOO_HIGH".into()));
    }
    if !own_agent && caller_role < Relation::Admin {
        return Err(AppError::Forbidden("INSUFFICIENT_ROLE_TO_GRANT".into()));
    }
    if relation > caller_role {
        return Err(AppError::Forbidden("GRANT_RELATION_EXCEEDS_OWN".into()));
    }
    match subject_type {
        PermissionSubjectType::Agent => {}
        PermissionSubjectType::User => {
            if !db::permissions::find_user_by_id(pool, subject_id).await? {
                return Err(AppError::refused(
                    "VALIDATION_ERROR_GRANT_TARGET_NOT_FOUND",
                    "Grant target user not found",
                ));
            }
        }
        PermissionSubjectType::Group => {
            if !db::permissions::find_group_by_id(pool, subject_id).await? {
                return Err(AppError::refused(
                    "VALIDATION_ERROR_GRANT_TARGET_NOT_FOUND",
                    "Grant target group not found",
                ));
            }
        }
    }
    let tuple_id = db::permissions::insert_tuple(
        pool,
        "block",
        object_id,
        relation.as_wire_str(),
        subject_type.as_wire_str(),
        subject_id,
        Some(caller_id),
    )
    .await?;
    audit_service::record(
        pool,
        AuditEvent::PermissionGranted,
        Actor::user(caller_id),
        Some(object_id),
        json!({
            "tupleId": tuple_id,
            "relation": relation.as_wire_str(),
            "subjectType": subject_type.as_wire_str(),
            "subjectId": subject_id,
            "subjectLabel": subject_label(pool, subject_type, subject_id).await,
        }),
    )
    .await;
    graph
        .add_tuple(
            object_id,
            PermissionTuple {
                id: tuple_id,
                relation,
                subject_type,
                subject_id,
                granted_by: Some(caller_id),
            },
        )
        .await;
    Ok(tuple_id)
}

// ---------------- Revoke + cascade ----------------

/// Story 4.3 AC5 — `DELETE /api/permissions/{id}` (revoke + cascade).
/// The cascade walks `granted_by` recursively, bounded by subtree(O)
/// and a per-request 256-visit safety belt. All deletes happen inside
/// one transaction; the in-memory graph is mirrored after commit.
pub async fn revoke(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller_id: Uuid,
    tuple_id: Uuid,
) -> Result<RevokeOutcome, AppError> {
    let Some(target) = db::permissions::find_tuple_by_id(pool, tuple_id).await? else {
        return Err(AppError::NotFound("Permission not found".into()));
    };
    let target_relation = Relation::from_wire_str(&target.relation);

    let caller_role = graph.effective_relation(caller_id, target.object_id).await;
    let Some(caller_role) = caller_role else {
        return Err(AppError::NotFound("Permission not found".into()));
    };
    // A person always takes back what they shared with their own agent.
    let own_agent = target.subject_type == PermissionSubjectType::Agent.as_wire_str()
        && own_agent_channel(caller_id, target.subject_id).is_some();
    if !own_agent && caller_role < Relation::Admin {
        return Err(AppError::Forbidden("INSUFFICIENT_ROLE_TO_REVOKE".into()));
    }
    // Mirror of grant's GRANT_RELATION_EXCEEDS_OWN: an Admin cannot
    // strip a co-owner's Owner tuple.
    if target_relation.is_some_and(|r| r > caller_role) {
        return Err(AppError::Forbidden("REVOKE_RELATION_EXCEEDS_OWN".into()));
    }

    // Last-owner protection (direct level — at the tuple's object_id):
    // if T is the only User-Owner tuple directly on its object, reject.
    // Inheritance from a parent doesn't help — the parent owner can
    // re-grant if needed, but the explicit safeguard against orphaning
    // a block at its own row is the simpler v1 posture (mirror of
    // architecture spec "a block must always have at least one
    // owner").
    if target_relation == Some(Relation::Owner)
        && target.subject_type == PermissionSubjectType::User.as_wire_str()
        && graph
            .direct_owner_count_excluding(target.object_id, Some(target.id))
            .await
            == 0
    {
        return Err(AppError::Forbidden("LAST_OWNER_PROTECTED".into()));
    }

    let subtree = graph.descendants(target.object_id).await;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::InternalError(format!("revoke begin tx: {e}")))?;

    let primary_deleted = db::permissions::delete_tuple_by_id_in_tx(&mut tx, target.id).await?;
    if primary_deleted == 0 {
        // Lost the race — another caller revoked between the find and
        // the delete. Surface as 404 (idempotent posture).
        return Err(AppError::NotFound("Permission not found".into()));
    }

    let mut cascaded_ids: Vec<Uuid> = Vec::new();
    let mut visited: HashSet<(Uuid, Uuid)> = HashSet::new();
    let mut to_visit: std::collections::VecDeque<Uuid> = std::collections::VecDeque::new();
    to_visit.push_back(target.subject_id);
    visited.insert((target.subject_id, target.object_id));

    let mut total_visits = 0usize;
    while let Some(grantor_id) = to_visit.pop_front() {
        let downstream = db::permissions::list_tuples_by_grantor_and_objects_in_tx(
            &mut tx, grantor_id, &subtree,
        )
        .await?;
        for row in downstream {
            let pair = (row.subject_id, row.object_id);
            if !visited.insert(pair) {
                continue;
            }
            total_visits += 1;
            if total_visits > MAX_CASCADE_VISITS {
                return Err(AppError::InternalError(
                    "cascade revoke depth exceeded".into(),
                ));
            }
            let deleted = db::permissions::delete_tuple_by_id_in_tx(&mut tx, row.id).await?;
            if deleted > 0 {
                cascaded_ids.push(row.id);
                to_visit.push_back(row.subject_id);
            }
        }
    }

    tx.commit()
        .await
        .map_err(|e| AppError::InternalError(format!("revoke commit tx: {e}")))?;

    // Mirror deletions into the in-memory graph AFTER the SQL commit
    // (single-write-source invariant — SQL is the durability anchor).
    graph.remove_tuple_by_id(target.id).await;
    for cid in cascaded_ids.iter() {
        graph.remove_tuple_by_id(*cid).await;
    }

    let subject_type = PermissionSubjectType::from_wire_str(&target.subject_type);
    audit_service::record(
        pool,
        AuditEvent::PermissionRevoked,
        Actor::user(caller_id),
        Some(target.object_id),
        json!({
            "tupleId": target.id,
            "relation": target.relation,
            "subjectType": target.subject_type,
            "subjectId": target.subject_id,
            "subjectLabel": match subject_type {
                Some(st) => subject_label(pool, st, target.subject_id).await,
                None => None,
            },
            "cascadedIds": cascaded_ids,
        }),
    )
    .await;

    Ok(RevokeOutcome {
        primary_id: target.id,
        cascaded_ids,
    })
}

/// Email or group name of a grant's subject, for the audit journal.
/// `None` when it cannot be read (never fails the grant).
async fn subject_label(
    pool: &PgPool,
    subject_type: PermissionSubjectType,
    subject_id: Uuid,
) -> Option<String> {
    let found = match subject_type {
        PermissionSubjectType::User => {
            db::permissions::find_user_email_by_id(pool, subject_id).await
        }
        PermissionSubjectType::Group => {
            db::permissions::find_group_name_by_id(pool, subject_id).await
        }
        PermissionSubjectType::Agent => agent_owner(pool, subject_id)
            .await
            .map(|o| o.map(|(_, email, channel)| agent_label(channel, &email))),
    };
    found.ok().flatten()
}

/// An agent subject as the share list names it: `<channel>:<owner's
/// email>`, which the interface turns into "Claude" / "Claude mobile"
/// (and adds the owner when it is someone else's).
fn agent_label(channel: AgentChannel, email: &str) -> String {
    format!("{}:{email}", channel.as_wire_str())
}

// ---------------- List ----------------

/// Story 4.3 AC6 — `GET /api/permissions/by-object/{id}`.
pub async fn list_by_object(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller_id: Uuid,
    object_id: Uuid,
) -> Result<Vec<PermissionRow>, AppError> {
    let caller_role = graph.effective_relation(caller_id, object_id).await;
    if caller_role.is_none() {
        return Err(AppError::NotFound("Block not found".into()));
    }
    let rows = db::permissions::list_tuples_by_object(pool, object_id).await?;
    let mut out: Vec<PermissionRow> = Vec::with_capacity(rows.len());
    for r in rows {
        let Some(relation) = Relation::from_wire_str(&r.relation) else {
            tracing::warn!(
                "list_by_object: skipping tuple {} with unknown relation '{}'",
                r.id,
                r.relation
            );
            continue;
        };
        let Some(subject_type) = PermissionSubjectType::from_wire_str(&r.subject_type) else {
            tracing::warn!(
                "list_by_object: skipping tuple {} with unknown subject_type '{}'",
                r.id,
                r.subject_type
            );
            continue;
        };
        let subject_label = match subject_type {
            PermissionSubjectType::User => {
                db::permissions::find_user_email_by_id(pool, r.subject_id)
                    .await?
                    .unwrap_or_else(|| r.subject_id.to_string())
            }
            PermissionSubjectType::Group => {
                db::permissions::find_group_name_by_id(pool, r.subject_id)
                    .await?
                    .unwrap_or_else(|| r.subject_id.to_string())
            }
            PermissionSubjectType::Agent => match agent_owner(pool, r.subject_id).await? {
                Some((_, email, channel)) => agent_label(channel, &email),
                None => r.subject_id.to_string(),
            },
        };
        out.push(PermissionRow {
            id: r.id,
            relation,
            subject_type,
            subject_id: r.subject_id,
            subject_label,
            granted_by: r.granted_by,
            created_at: r.created_at,
        });
    }
    // Sort by (relation DESC, subject_label ASC).
    out.sort_by(|a, b| {
        b.relation
            .cmp(&a.relation)
            .then_with(|| a.subject_label.cmp(&b.subject_label))
    });
    Ok(out)
}

// ---------------- Household ----------------

pub const HOUSEHOLD_GROUP_NAME: &str = "foyer";

/// Story 4.3 AC7 — lazy find-or-create for the canonical household
/// group. Idempotent across concurrent callers via migration 009's
/// `UNIQUE (name)` constraint.
pub async fn get_or_create_household_group(
    pool: &PgPool,
    _graph: &PermissionGraph,
    name: &str,
) -> Result<Uuid, AppError> {
    db::permissions::find_or_create_group_by_name(pool, name).await
}

/// access/gate-group-membership — who may see and change a group's
/// membership. Every grant made to a group follows its members, so
/// adding someone is a permission grant on everything the group holds.
///
/// Groups carry no owner of their own; the managers are the instance
/// administrators (`users.is_admin`). Order is load-bearing, and runs
/// before any validation of the request body:
/// - unknown group → 404;
/// - administrator → allowed;
/// - member without the right → 403 `INSUFFICIENT_ROLE_TO_MANAGE_GROUP`
///   (for `Manage`), allowed (for `View`);
/// - anyone else → the same 404 as an unknown group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupAccess {
    View,
    Manage,
}

pub async fn ensure_group_access(
    pool: &PgPool,
    caller_id: Uuid,
    group_id: Uuid,
    needed: GroupAccess,
) -> Result<(), AppError> {
    let not_found = || AppError::NotFound("Group not found".into());
    if !db::permissions::find_group_by_id(pool, group_id).await? {
        return Err(not_found());
    }
    if db::audit::is_admin(pool, caller_id).await? {
        return Ok(());
    }
    if !db::permissions::is_group_member(pool, group_id, caller_id).await? {
        return Err(not_found());
    }
    match needed {
        GroupAccess::View => Ok(()),
        GroupAccess::Manage => Err(AppError::Forbidden(
            "INSUFFICIENT_ROLE_TO_MANAGE_GROUP".into(),
        )),
    }
}

/// Add `(group_id, user_id)` to the membership table AND mirror into
/// the in-memory graph, if `caller_id` manages the group. Returns true
/// if the membership was new.
pub async fn add_household_member(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller_id: Uuid,
    group_id: Uuid,
    user_id: Uuid,
) -> Result<bool, AppError> {
    ensure_group_access(pool, caller_id, group_id, GroupAccess::Manage).await?;
    if !db::permissions::find_user_by_id(pool, user_id).await? {
        return Err(AppError::ValidationError("User not found".into()));
    }
    let inserted = db::permissions::insert_group_member(pool, group_id, user_id).await?;
    graph.add_group_member(group_id, user_id).await;
    Ok(inserted)
}

/// Remove `(group_id, user_id)` from the membership table AND mirror
/// into the in-memory graph, if `caller_id` manages the group. Returns
/// true if a row was removed.
pub async fn remove_household_member(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller_id: Uuid,
    group_id: Uuid,
    user_id: Uuid,
) -> Result<bool, AppError> {
    ensure_group_access(pool, caller_id, group_id, GroupAccess::Manage).await?;
    let removed = db::permissions::delete_group_member(pool, group_id, user_id).await?;
    graph.remove_group_member(group_id, user_id).await;
    Ok(removed)
}

/// List a group's members for the household roster surface, for its
/// members and the administrators. Returns `(user_id, email)` pairs.
pub async fn list_household_members(
    pool: &PgPool,
    caller_id: Uuid,
    group_id: Uuid,
) -> Result<Vec<(Uuid, String)>, AppError> {
    ensure_group_access(pool, caller_id, group_id, GroupAccess::View).await?;
    db::permissions::list_group_members(pool, group_id).await
}

// ---------------- Backfill ----------------

/// Story 4.3 AC2 — retroactive owner backfill at boot. Idempotent; the
/// SQL `ON CONFLICT DO NOTHING` makes re-runs a no-op. Returns the
/// number of newly-inserted owner tuples for the boot log line.
pub async fn backfill_orphan_owners(
    pool: &PgPool,
    graph: &PermissionGraph,
) -> Result<usize, AppError> {
    let user_count = db::permissions::count_users(pool).await?;
    if user_count == 0 {
        return Ok(0);
    }
    if user_count > 1 {
        tracing::warn!(
            "backfill_orphan_owners: {user_count} users present; skipping auto-backfill — \
             run manually if needed"
        );
        return Ok(0);
    }
    let Some(bootstrap_user_id) = db::permissions::first_user_id(pool).await? else {
        return Ok(0);
    };

    let inserted = db::permissions::backfill_orphan_owner_tuples(pool, bootstrap_user_id).await?;
    let count = inserted.len();
    for (tuple_id, object_id) in inserted {
        graph.add_block(object_id, None).await;
        graph
            .add_tuple(
                object_id,
                PermissionTuple {
                    id: tuple_id,
                    relation: Relation::Owner,
                    subject_type: PermissionSubjectType::User,
                    subject_id: bootstrap_user_id,
                    granted_by: Some(bootstrap_user_id),
                },
            )
            .await;
    }
    Ok(count)
}

// ---------------- Strict-auth gate helpers ----------------

/// Read-side authorization gate. Branches on the caller's subject type:
/// - `User` → the Zanzibar tuple walk (`can_access(.., Viewer)`); for
///   an agent acting for the user (`caller.agent`), the same walk for
///   the agent's subject too (intelligence/share-with-agents).
/// - `Guest` (Story 4.4) → the share-token scope walk
///   (`can_guest_access`) AND a defence-in-depth expiry re-check (the
///   request could straddle the token's expiry boundary even though
///   the middleware already rejected expired tokens).
/// - `Device` (access/enforce-device-scope) → a restricted device's
///   readable scope: the same parents walk over `scoped_blocks`, which
///   `device_service::identity_for_device_token` fills with the
///   device's allowlist already intersected with what its owner may
///   read. A device without a scope reads nothing.
///
/// Returns `Ok(())` on access; `AppError::NotFound("Block not found")`
/// on deny (Gap #13 — a guest navigating outside scope sees the same
/// 404 a logged-out stranger sees; no existence leak).
pub async fn ensure_can_read(
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    block_id: Uuid,
) -> Result<(), AppError> {
    let allowed = match caller.subject_type {
        SubjectType::User => {
            graph
                .can_access(caller.subject_id, block_id, Relation::Viewer)
                .await
                && agent_allows(graph, caller, block_id, Relation::Viewer).await
        }
        SubjectType::Guest => {
            let in_scope = graph
                .can_guest_access(caller.scoped_blocks.as_deref().unwrap_or(&[]), block_id)
                .await;
            let not_expired = caller
                .expires_at
                .map(|e| e > chrono::Utc::now())
                .unwrap_or(false);
            in_scope && not_expired
        }
        SubjectType::Device => device_can_read(graph, caller, block_id).await,
    };
    if allowed {
        Ok(())
    } else {
        Err(AppError::NotFound("Block not found".into()))
    }
}

async fn device_can_read(graph: &PermissionGraph, caller: &CallerIdentity, block_id: Uuid) -> bool {
    caller.device_level == DeviceLevel::Restricted
        && graph
            .can_guest_access(caller.scoped_blocks.as_deref().unwrap_or(&[]), block_id)
            .await
}

/// A restricted device writes only inside its writable databases
/// (`allowed_databases`, already intersected with the databases its
/// owner may edit) and only when it holds a write action. Which action
/// a route needs is the middleware's job (`middleware::auth`); this is
/// the object-level half.
async fn device_can_write(
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    block_id: Uuid,
) -> bool {
    caller.device_level == DeviceLevel::Restricted
        && caller
            .allowed_actions
            .as_ref()
            .is_some_and(|a| !a.is_empty())
        && graph
            .can_guest_access(caller.allowed_databases.as_deref().unwrap_or(&[]), block_id)
            .await
}

/// Role gate for any relation, with the Gap #13 discriminator: a user
/// who can at least see the block learns it exists (403
/// `INSUFFICIENT_ROLE`); anyone else gets the same 404 as a stranger.
/// Guests only ever read (`Viewer`), inside their share scope. A
/// restricted device may reach `Editor` inside its writable databases;
/// elsewhere in its scope it gets 403 `READONLY_DEVICE`, outside 404.
pub async fn ensure_role(
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    block_id: Uuid,
    required: Relation,
) -> Result<(), AppError> {
    if required == Relation::Viewer {
        return ensure_can_read(graph, caller, block_id).await;
    }
    match caller.subject_type {
        SubjectType::User => {
            if graph
                .can_access(caller.subject_id, block_id, required)
                .await
                && agent_allows(graph, caller, block_id, required).await
            {
                Ok(())
            } else if graph
                .can_access(caller.subject_id, block_id, Relation::Viewer)
                .await
                && agent_allows(graph, caller, block_id, Relation::Viewer).await
            {
                Err(AppError::Forbidden("INSUFFICIENT_ROLE".into()))
            } else {
                Err(AppError::NotFound("Block not found".into()))
            }
        }
        SubjectType::Device => {
            if required <= Relation::Editor && device_can_write(graph, caller, block_id).await {
                Ok(())
            } else if device_can_read(graph, caller, block_id).await {
                Err(AppError::Forbidden("READONLY_DEVICE".into()))
            } else {
                Err(AppError::NotFound("Block not found".into()))
            }
        }
        SubjectType::Guest => Err(AppError::NotFound("Block not found".into())),
    }
}

/// Write-side authorization gate. `User` → `can_access(.., Editor)`.
/// `Guest` → ALWAYS denied (read-only links, FR38) — returns the
/// invisible-denial 404, never a 403 that would confirm existence.
/// `Device` → only inside its writable databases. Same 404-on-deny
/// posture.
#[allow(dead_code)]
pub async fn ensure_can_write(
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    block_id: Uuid,
) -> Result<(), AppError> {
    let allowed = match caller.subject_type {
        SubjectType::User => {
            graph
                .can_access(caller.subject_id, block_id, Relation::Editor)
                .await
                && agent_allows(graph, caller, block_id, Relation::Editor).await
        }
        SubjectType::Guest => false,
        SubjectType::Device => device_can_write(graph, caller, block_id).await,
    };
    if allowed {
        Ok(())
    } else {
        Err(AppError::NotFound("Block not found".into()))
    }
}
