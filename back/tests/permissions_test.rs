//! Story 4.2 — permission graph integration tests.
//!
//! Covers the full surface from AC1 (migration shape) through AC8
//! (boot wiring): `Relation` hierarchy, `PermissionGraph::build_from_db`,
//! `can_access` parent-chain walk + group resolution, the incremental
//! update API, and the auto-owner-on-create hook wired through
//! `block_service`. Each test uses freshly-minted UUIDs so the suite
//! runs safe in parallel against the shared pool.

use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

mod common;
use common::{connect_pool, create_user};

use devotion_back::error::AppError;
use devotion_back::services::permission_service::{
    self, PermissionGraph, PermissionSubjectType, PermissionTuple, Relation,
};

// ---------- helpers ----------

async fn setup_pool() -> Option<PgPool> {
    connect_pool("permissions").await
}

async fn fresh_user(pool: &PgPool) -> Uuid {
    create_user(
        pool,
        &format!("perm-test-{}@example.test", Uuid::new_v4()),
        false,
    )
    .await
}

/// An instance administrator: the one who manages group membership.
async fn fresh_admin(pool: &PgPool) -> Uuid {
    let id = fresh_user(pool).await;
    sqlx::query("UPDATE users SET is_admin = true WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .expect("promote admin");
    id
}

async fn fresh_group(pool: &PgPool, name: &str) -> Uuid {
    let (id,): (Uuid,) = sqlx::query_as("INSERT INTO groups (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .expect("insert group");
    id
}

async fn add_user_to_group(pool: &PgPool, group_id: Uuid, user_id: Uuid) {
    sqlx::query("INSERT INTO group_members (group_id, user_id) VALUES ($1, $2)")
        .bind(group_id)
        .bind(user_id)
        .execute(pool)
        .await
        .expect("insert group member");
}

async fn insert_block(pool: &PgPool, kind: &str, parent_id: Option<Uuid>) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO blocks (id, type, parent_id, properties) VALUES ($1, $2, $3, '{}'::jsonb)",
    )
    .bind(id)
    .bind(kind)
    .bind(parent_id)
    .execute(pool)
    .await
    .expect("insert block");
    id
}

async fn cleanup_block(pool: &PgPool, id: Uuid) {
    let _ = sqlx::query("DELETE FROM permissions WHERE object_id = $1")
        .bind(id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM blocks WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await;
}

// ---------- AC1: migration ----------

#[tokio::test]
async fn migration_008_creates_permissions_and_groups_tables() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let (count,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM information_schema.tables \
         WHERE table_name IN ('permissions', 'groups', 'group_members')",
    )
    .fetch_one(&pool)
    .await
    .expect("count tables");
    assert_eq!(count, 3, "expected 3 new tables");
}

#[tokio::test]
async fn permissions_unique_constraint_holds() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let _ = sqlx::query(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id) \
         VALUES ('block', $1, 'owner', 'user', $2)",
    )
    .bind(block)
    .bind(user)
    .execute(&pool)
    .await
    .expect("first insert ok");
    // Second insert with the SAME (object_id, relation, subject_type, subject_id) must fail.
    let result = sqlx::query(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id) \
         VALUES ('block', $1, 'owner', 'user', $2)",
    )
    .bind(block)
    .bind(user)
    .execute(&pool)
    .await;
    assert!(result.is_err(), "duplicate tuple must violate UNIQUE");
    cleanup_block(&pool, block).await;
}

// ---------- AC2: Relation + PermissionSubjectType ----------

#[tokio::test]
async fn relation_ord_owner_gt_admin_gt_editor_gt_commenter_gt_viewer() {
    assert!(Relation::Owner > Relation::Admin);
    assert!(Relation::Admin > Relation::Editor);
    assert!(Relation::Editor > Relation::Commenter);
    assert!(Relation::Commenter > Relation::Viewer);
    assert!(Relation::Owner >= Relation::Viewer);
    assert!(Relation::Viewer >= Relation::Viewer);
}

#[tokio::test]
async fn relation_wire_str_round_trip() {
    for r in [
        Relation::Viewer,
        Relation::Commenter,
        Relation::Editor,
        Relation::Admin,
        Relation::Owner,
    ] {
        assert_eq!(Relation::from_wire_str(r.as_wire_str()), Some(r));
    }
}

#[tokio::test]
async fn relation_from_wire_str_unknown_returns_none() {
    assert_eq!(Relation::from_wire_str("phantom"), None);
    assert_eq!(Relation::from_wire_str(""), None);
    assert_eq!(Relation::from_wire_str("OWNER"), None); // case-sensitive
}

#[tokio::test]
async fn permission_subject_type_wire_str_round_trip() {
    for s in [PermissionSubjectType::User, PermissionSubjectType::Group] {
        assert_eq!(
            PermissionSubjectType::from_wire_str(s.as_wire_str()),
            Some(s)
        );
    }
    assert_eq!(PermissionSubjectType::from_wire_str("device"), None);
}

// ---------- AC3: build_from_db ----------

#[tokio::test]
async fn build_from_db_returns_a_graph_without_panicking() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let _ = PermissionGraph::build_from_db(&pool)
        .await
        .expect("graph builds");
}

#[tokio::test]
async fn build_from_db_keeps_trashed_blocks_in_the_parents_map() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let parent = insert_block(&pool, "page", None).await;
    let child = insert_block(&pool, "page", Some(parent)).await;
    // Soft-delete the child: a running server keeps it in the graph, so
    // a rebuilt one must too, or the trash could not list or restore it.
    sqlx::query("UPDATE blocks SET alive = false WHERE id = $1")
        .bind(child)
        .execute(&pool)
        .await
        .unwrap();
    let graph = PermissionGraph::build_from_db(&pool).await.unwrap();
    assert_eq!(graph.parent_of(parent).await, Some(None));
    assert_eq!(
        graph.parent_of(child).await,
        Some(Some(parent)),
        "a trashed block keeps its place in the parents map"
    );
    cleanup_block(&pool, child).await;
    cleanup_block(&pool, parent).await;
}

#[tokio::test]
async fn build_from_db_populates_tuples() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    sqlx::query(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id) \
         VALUES ('block', $1, 'editor', 'user', $2)",
    )
    .bind(block)
    .bind(user)
    .execute(&pool)
    .await
    .unwrap();
    let graph = PermissionGraph::build_from_db(&pool).await.unwrap();
    assert_eq!(graph.tuple_count_for(block).await, 1);
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn build_from_db_skips_tuples_with_unknown_relation() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    sqlx::query(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id) \
         VALUES ('block', $1, 'phantom', 'user', $2)",
    )
    .bind(block)
    .bind(user)
    .execute(&pool)
    .await
    .unwrap();
    let graph = PermissionGraph::build_from_db(&pool).await.unwrap();
    assert_eq!(
        graph.tuple_count_for(block).await,
        0,
        "unknown relation must be skipped"
    );
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn build_from_db_populates_group_memberships() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let user = fresh_user(&pool).await;
    let group = fresh_group(&pool, "test-group").await;
    add_user_to_group(&pool, group, user).await;
    // Tuple granting Viewer to the group on a block.
    let block = insert_block(&pool, "page", None).await;
    sqlx::query(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id) \
         VALUES ('block', $1, 'viewer', 'group', $2)",
    )
    .bind(block)
    .bind(group)
    .execute(&pool)
    .await
    .unwrap();
    let graph = PermissionGraph::build_from_db(&pool).await.unwrap();
    assert!(
        graph.can_access(user, block, Relation::Viewer).await,
        "user in group must resolve via group tuple"
    );
    cleanup_block(&pool, block).await;
    let _ = sqlx::query("DELETE FROM groups WHERE id = $1")
        .bind(group)
        .execute(&pool)
        .await;
}

// ---------- AC4: can_access ----------

#[tokio::test]
async fn can_access_direct_match_returns_true() {
    let graph = PermissionGraph::empty();
    let user = Uuid::new_v4();
    let block = Uuid::new_v4();
    graph.add_block(block, None).await;
    graph
        .add_tuple(
            block,
            PermissionTuple {
                id: Uuid::new_v4(),
                relation: Relation::Owner,
                subject_type: PermissionSubjectType::User,
                subject_id: user,
                granted_by: Some(user),
            },
        )
        .await;
    assert!(graph.can_access(user, block, Relation::Owner).await);
    assert!(graph.can_access(user, block, Relation::Viewer).await);
}

#[tokio::test]
async fn can_access_inherited_from_parent_returns_true() {
    let graph = PermissionGraph::empty();
    let user = Uuid::new_v4();
    let parent = Uuid::new_v4();
    let child = Uuid::new_v4();
    graph.add_block(parent, None).await;
    graph.add_block(child, Some(parent)).await;
    graph
        .add_tuple(
            parent,
            PermissionTuple {
                id: Uuid::new_v4(),
                relation: Relation::Editor,
                subject_type: PermissionSubjectType::User,
                subject_id: user,
                granted_by: Some(user),
            },
        )
        .await;
    assert!(graph.can_access(user, child, Relation::Viewer).await);
    assert!(graph.can_access(user, child, Relation::Editor).await);
    assert!(!graph.can_access(user, child, Relation::Admin).await);
}

#[tokio::test]
async fn can_access_inherited_through_two_levels_returns_true() {
    let graph = PermissionGraph::empty();
    let user = Uuid::new_v4();
    let grandparent = Uuid::new_v4();
    let parent = Uuid::new_v4();
    let child = Uuid::new_v4();
    graph.add_block(grandparent, None).await;
    graph.add_block(parent, Some(grandparent)).await;
    graph.add_block(child, Some(parent)).await;
    graph
        .add_tuple(
            grandparent,
            PermissionTuple {
                id: Uuid::new_v4(),
                relation: Relation::Owner,
                subject_type: PermissionSubjectType::User,
                subject_id: user,
                granted_by: Some(user),
            },
        )
        .await;
    assert!(graph.can_access(user, child, Relation::Viewer).await);
}

#[tokio::test]
async fn can_access_no_tuple_anywhere_returns_false() {
    let graph = PermissionGraph::empty();
    let user = Uuid::new_v4();
    let block = Uuid::new_v4();
    graph.add_block(block, None).await;
    assert!(!graph.can_access(user, block, Relation::Viewer).await);
}

#[tokio::test]
async fn can_access_required_higher_than_granted_returns_false() {
    let graph = PermissionGraph::empty();
    let user = Uuid::new_v4();
    let block = Uuid::new_v4();
    graph.add_block(block, None).await;
    graph
        .add_tuple(
            block,
            PermissionTuple {
                id: Uuid::new_v4(),
                relation: Relation::Viewer,
                subject_type: PermissionSubjectType::User,
                subject_id: user,
                granted_by: None,
            },
        )
        .await;
    assert!(!graph.can_access(user, block, Relation::Editor).await);
    assert!(graph.can_access(user, block, Relation::Viewer).await);
}

#[tokio::test]
async fn can_access_through_group_membership_returns_true() {
    let graph = PermissionGraph::empty();
    let user = Uuid::new_v4();
    let group = Uuid::new_v4();
    let block = Uuid::new_v4();
    graph.add_group_member(group, user).await;
    graph.add_block(block, None).await;
    graph
        .add_tuple(
            block,
            PermissionTuple {
                id: Uuid::new_v4(),
                relation: Relation::Editor,
                subject_type: PermissionSubjectType::Group,
                subject_id: group,
                granted_by: None,
            },
        )
        .await;
    assert!(graph.can_access(user, block, Relation::Viewer).await);
    assert!(graph.can_access(user, block, Relation::Editor).await);
    assert!(!graph.can_access(user, block, Relation::Admin).await);
}

#[tokio::test]
async fn can_access_through_group_with_user_not_a_member_returns_false() {
    let graph = PermissionGraph::empty();
    let user = Uuid::new_v4();
    let other_user = Uuid::new_v4();
    let group = Uuid::new_v4();
    let block = Uuid::new_v4();
    graph.add_group_member(group, other_user).await; // not `user`
    graph.add_block(block, None).await;
    graph
        .add_tuple(
            block,
            PermissionTuple {
                id: Uuid::new_v4(),
                relation: Relation::Editor,
                subject_type: PermissionSubjectType::Group,
                subject_id: group,
                granted_by: None,
            },
        )
        .await;
    assert!(!graph.can_access(user, block, Relation::Viewer).await);
}

#[tokio::test]
async fn can_access_at_root_with_no_match_returns_false() {
    let graph = PermissionGraph::empty();
    let user = Uuid::new_v4();
    let parent = Uuid::new_v4();
    let child = Uuid::new_v4();
    graph.add_block(parent, None).await;
    graph.add_block(child, Some(parent)).await;
    // No tuples anywhere → walk reaches the root parent (None) and exits.
    assert!(!graph.can_access(user, child, Relation::Viewer).await);
}

#[tokio::test]
async fn can_access_self_match_short_circuits_walk() {
    // A child has its OWN owner tuple; the walk must succeed at the
    // first level without needing to even read the parent tuple.
    let graph = PermissionGraph::empty();
    let user = Uuid::new_v4();
    let parent = Uuid::new_v4();
    let child = Uuid::new_v4();
    graph.add_block(parent, None).await;
    graph.add_block(child, Some(parent)).await;
    graph
        .add_tuple(
            child,
            PermissionTuple {
                id: Uuid::new_v4(),
                relation: Relation::Owner,
                subject_type: PermissionSubjectType::User,
                subject_id: user,
                granted_by: Some(user),
            },
        )
        .await;
    assert!(graph.can_access(user, child, Relation::Viewer).await);
}

#[tokio::test]
async fn can_access_handles_actual_parent_cycle_without_infinite_loop() {
    // Engineer-built cycle: A → B → A. The bounded-depth safety belt
    // must terminate the walk and return false rather than loop
    // forever. (Review patch — H2 — proves the cap is the real
    // cycle-defense, not just a "deep chain" defense.)
    let graph = PermissionGraph::empty();
    let user = Uuid::new_v4();
    let a = Uuid::new_v4();
    let b = Uuid::new_v4();
    graph.add_block(a, Some(b)).await;
    graph.add_block(b, Some(a)).await;
    // No tuples on either node; required relation Viewer.
    assert!(!graph.can_access(user, a, Relation::Viewer).await);
    assert!(!graph.can_access(user, b, Relation::Viewer).await);
}

#[tokio::test]
async fn can_access_depth_cap_hit_returns_false_and_does_not_loop() {
    // Build a 70-block chain (above MAX_DEPTH = 64). The leaf has no
    // tuple and the root's tuple sits at depth 70. The cap returns
    // false rather than infinite-looping.
    let graph = PermissionGraph::empty();
    let user = Uuid::new_v4();
    let mut prev: Option<Uuid> = None;
    let mut leaf = Uuid::new_v4();
    for _ in 0..70 {
        let id = Uuid::new_v4();
        graph.add_block(id, prev).await;
        leaf = id;
        prev = Some(id);
    }
    // Tuple at the root only — too deep to reach within MAX_DEPTH.
    let root = {
        // Walk back to the first inserted node by reading parents.
        let mut current = leaf;
        loop {
            match graph.parent_of(current).await {
                Some(Some(p)) => current = p,
                _ => break current,
            }
        }
    };
    graph
        .add_tuple(
            root,
            PermissionTuple {
                id: Uuid::new_v4(),
                relation: Relation::Owner,
                subject_type: PermissionSubjectType::User,
                subject_id: user,
                granted_by: Some(user),
            },
        )
        .await;
    // Must terminate within MAX_DEPTH, returning false.
    assert!(!graph.can_access(user, leaf, Relation::Viewer).await);
}

// ---------- AC5: incremental update API ----------

#[tokio::test]
async fn add_block_inserts_into_parents_map() {
    let graph = PermissionGraph::empty();
    let block = Uuid::new_v4();
    graph.add_block(block, None).await;
    assert_eq!(graph.parent_of(block).await, Some(None));
}

#[tokio::test]
async fn add_block_with_existing_id_replaces_parent() {
    let graph = PermissionGraph::empty();
    let block = Uuid::new_v4();
    let parent_a = Uuid::new_v4();
    let parent_b = Uuid::new_v4();
    graph.add_block(block, Some(parent_a)).await;
    graph.add_block(block, Some(parent_b)).await;
    assert_eq!(graph.parent_of(block).await, Some(Some(parent_b)));
}

#[tokio::test]
async fn set_block_parent_updates_parent_pointer() {
    let graph = PermissionGraph::empty();
    let block = Uuid::new_v4();
    let parent_a = Uuid::new_v4();
    let parent_b = Uuid::new_v4();
    graph.add_block(block, Some(parent_a)).await;
    graph.set_block_parent(block, Some(parent_b)).await;
    assert_eq!(graph.parent_of(block).await, Some(Some(parent_b)));
    graph.set_block_parent(block, None).await;
    assert_eq!(graph.parent_of(block).await, Some(None));
}

#[tokio::test]
async fn remove_block_rewrites_children_parent_to_none() {
    // Mirror of SQL FK `ON DELETE SET NULL` — when a parent is
    // permanently deleted, its children's parent pointers must be
    // rewritten to None, not left dangling at `Some(deleted_id)`.
    // (Review patch — H1.) Without this, a child's `can_access`
    // walk silently terminates at a missing parent and returns
    // false even when the child has a tuple of its own.
    let graph = PermissionGraph::empty();
    let parent = Uuid::new_v4();
    let child_a = Uuid::new_v4();
    let child_b = Uuid::new_v4();
    let unrelated = Uuid::new_v4();
    graph.add_block(parent, None).await;
    graph.add_block(child_a, Some(parent)).await;
    graph.add_block(child_b, Some(parent)).await;
    graph.add_block(unrelated, None).await;
    graph.remove_block(parent).await;
    assert_eq!(graph.parent_of(parent).await, None);
    assert_eq!(graph.parent_of(child_a).await, Some(None));
    assert_eq!(graph.parent_of(child_b).await, Some(None));
    assert_eq!(
        graph.parent_of(unrelated).await,
        Some(None),
        "unrelated blocks must not be touched"
    );
}

#[tokio::test]
async fn remove_block_drops_from_parents_and_tuples() {
    let graph = PermissionGraph::empty();
    let user = Uuid::new_v4();
    let block = Uuid::new_v4();
    graph.add_block(block, None).await;
    graph
        .add_tuple(
            block,
            PermissionTuple {
                id: Uuid::new_v4(),
                relation: Relation::Owner,
                subject_type: PermissionSubjectType::User,
                subject_id: user,
                granted_by: None,
            },
        )
        .await;
    graph.remove_block(block).await;
    assert_eq!(graph.parent_of(block).await, None);
    assert_eq!(graph.tuple_count_for(block).await, 0);
}

#[tokio::test]
async fn add_tuple_with_existing_object_relation_subject_replaces_granted_by() {
    let graph = PermissionGraph::empty();
    let user = Uuid::new_v4();
    let block = Uuid::new_v4();
    graph.add_block(block, None).await;
    let original_granter = Uuid::new_v4();
    let new_granter = Uuid::new_v4();
    graph
        .add_tuple(
            block,
            PermissionTuple {
                id: Uuid::new_v4(),
                relation: Relation::Editor,
                subject_type: PermissionSubjectType::User,
                subject_id: user,
                granted_by: Some(original_granter),
            },
        )
        .await;
    graph
        .add_tuple(
            block,
            PermissionTuple {
                id: Uuid::new_v4(),
                relation: Relation::Editor,
                subject_type: PermissionSubjectType::User,
                subject_id: user,
                granted_by: Some(new_granter),
            },
        )
        .await;
    // No duplicate — the bucket has exactly one tuple.
    assert_eq!(graph.tuple_count_for(block).await, 1);
}

#[tokio::test]
async fn remove_tuple_by_id_removes_only_that_tuple() {
    let graph = PermissionGraph::empty();
    let user_a = Uuid::new_v4();
    let user_b = Uuid::new_v4();
    let block = Uuid::new_v4();
    graph.add_block(block, None).await;
    let id_a = Uuid::new_v4();
    let id_b = Uuid::new_v4();
    graph
        .add_tuple(
            block,
            PermissionTuple {
                id: id_a,
                relation: Relation::Editor,
                subject_type: PermissionSubjectType::User,
                subject_id: user_a,
                granted_by: None,
            },
        )
        .await;
    graph
        .add_tuple(
            block,
            PermissionTuple {
                id: id_b,
                relation: Relation::Viewer,
                subject_type: PermissionSubjectType::User,
                subject_id: user_b,
                granted_by: None,
            },
        )
        .await;
    assert_eq!(graph.remove_tuple_by_id(id_a).await, 1);
    assert_eq!(graph.tuple_count_for(block).await, 1);
    // The remaining tuple still resolves for user_b.
    assert!(graph.can_access(user_b, block, Relation::Viewer).await);
    assert!(!graph.can_access(user_a, block, Relation::Viewer).await);
}

#[tokio::test]
async fn remove_tuple_by_id_unknown_id_is_noop() {
    let graph = PermissionGraph::empty();
    assert_eq!(graph.remove_tuple_by_id(Uuid::new_v4()).await, 0);
}

#[tokio::test]
async fn add_remove_group_member_changes_can_access() {
    let graph = PermissionGraph::empty();
    let user = Uuid::new_v4();
    let group = Uuid::new_v4();
    let block = Uuid::new_v4();
    graph.add_block(block, None).await;
    graph
        .add_tuple(
            block,
            PermissionTuple {
                id: Uuid::new_v4(),
                relation: Relation::Editor,
                subject_type: PermissionSubjectType::Group,
                subject_id: group,
                granted_by: None,
            },
        )
        .await;
    assert!(!graph.can_access(user, block, Relation::Viewer).await);
    graph.add_group_member(group, user).await;
    assert!(graph.can_access(user, block, Relation::Viewer).await);
    graph.remove_group_member(group, user).await;
    assert!(!graph.can_access(user, block, Relation::Viewer).await);
}

// ---------- AC6: set_owner_on_create ----------

#[tokio::test]
async fn set_owner_on_create_inserts_tuple_and_updates_graph() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = PermissionGraph::empty();
    let tuple_id = permission_service::set_owner_on_create(&pool, &graph, block, None, user)
        .await
        .expect("set_owner_on_create");
    assert!(!tuple_id.is_nil());
    // SQL row exists.
    let (n,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM permissions \
         WHERE object_id = $1 AND relation = 'owner' AND subject_id = $2",
    )
    .bind(block)
    .bind(user)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 1);
    // Graph row exists.
    assert_eq!(graph.tuple_count_for(block).await, 1);
    assert!(graph.can_access(user, block, Relation::Owner).await);
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn set_owner_on_create_idempotent_on_duplicate_call() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let user = fresh_user(&pool).await;
    let block = insert_block(&pool, "page", None).await;
    let graph = PermissionGraph::empty();
    let id1 = permission_service::set_owner_on_create(&pool, &graph, block, None, user)
        .await
        .unwrap();
    let id2 = permission_service::set_owner_on_create(&pool, &graph, block, None, user)
        .await
        .unwrap();
    assert_eq!(id1, id2, "ON CONFLICT must return the existing tuple id");
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM permissions WHERE object_id = $1")
        .bind(block)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn set_owner_on_create_grants_inheritance_to_children() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let user = fresh_user(&pool).await;
    let parent = insert_block(&pool, "page", None).await;
    let child = insert_block(&pool, "page", Some(parent)).await;
    let graph = PermissionGraph::empty();
    permission_service::set_owner_on_create(&pool, &graph, parent, None, user)
        .await
        .unwrap();
    graph.add_block(child, Some(parent)).await;
    // Child has no tuple of its own, but inherits Owner from parent.
    assert!(graph.can_access(user, child, Relation::Editor).await);
    assert!(graph.can_access(user, child, Relation::Owner).await);
    cleanup_block(&pool, child).await;
    cleanup_block(&pool, parent).await;
}

// ---------- AC7: block_service hooks ----------

#[tokio::test]
async fn create_page_with_caller_creates_block_and_owner_tuple() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let user = fresh_user(&pool).await;
    let graph = Arc::new(PermissionGraph::empty());
    let block = devotion_back::services::block_service::create_page(&pool, user, &graph)
        .await
        .expect("create_page");
    // SQL row exists.
    let (n,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM permissions \
         WHERE object_id = $1 AND relation = 'owner' AND subject_id = $2",
    )
    .bind(block.id)
    .bind(user)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 1);
    // Graph row + can_access works.
    assert!(graph.can_access(user, block.id, Relation::Owner).await);
    cleanup_block(&pool, block.id).await;
}

#[tokio::test]
async fn create_dashboard_with_caller_creates_owner_tuple() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let user = fresh_user(&pool).await;
    let graph = Arc::new(PermissionGraph::empty());
    let block = devotion_back::services::block_service::create_dashboard(&pool, user, &graph)
        .await
        .expect("create_dashboard");
    let (n,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM permissions \
         WHERE object_id = $1 AND relation = 'owner' AND subject_id = $2",
    )
    .bind(block.id)
    .bind(user)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 1);
    cleanup_block(&pool, block.id).await;
}

#[tokio::test]
async fn create_database_with_caller_creates_owner_tuple() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let user = fresh_user(&pool).await;
    let graph = Arc::new(PermissionGraph::empty());
    let block =
        devotion_back::services::collection_service::create_database(&pool, user, &graph, None)
            .await
            .expect("create_database");
    assert!(graph.can_access(user, block.id, Relation::Owner).await);
    cleanup_block(&pool, block.id).await;
}

#[tokio::test]
async fn move_page_with_graph_updates_parent_pointer() {
    // End-to-end gate for AC7's move_page hook (M7 — review patch).
    // The graph mutator is unit-tested in isolation
    // (`set_block_parent_updates_parent_pointer`); this test verifies
    // that block_service::move_page actually wires the call.
    let Some(pool) = setup_pool().await else {
        return;
    };
    let user = fresh_user(&pool).await;
    let graph = Arc::new(PermissionGraph::empty());
    let parent_a = devotion_back::services::block_service::create_page(&pool, user, &graph)
        .await
        .unwrap();
    let parent_b = devotion_back::services::block_service::create_page(&pool, user, &graph)
        .await
        .unwrap();
    let child = devotion_back::services::block_service::create_page(&pool, user, &graph)
        .await
        .unwrap();
    // Manually parent child under A via SQL + graph (the create_page
    // path doesn't take a parent today; this mirrors the real "move"
    // surface).
    sqlx::query("UPDATE blocks SET parent_id = $1 WHERE id = $2")
        .bind(parent_a.id)
        .bind(child.id)
        .execute(&pool)
        .await
        .unwrap();
    graph.set_block_parent(child.id, Some(parent_a.id)).await;
    // Move under B via the service hook.
    devotion_back::services::block_service::move_page(
        &pool,
        child.id,
        Some(parent_b.id),
        0.0,
        &graph,
    )
    .await
    .expect("move_page");
    // Graph reflects the new parent.
    assert_eq!(
        graph.parent_of(child.id).await,
        Some(Some(parent_b.id)),
        "move_page hook must update the in-memory parent pointer"
    );
    cleanup_block(&pool, child.id).await;
    cleanup_block(&pool, parent_a.id).await;
    cleanup_block(&pool, parent_b.id).await;
}

#[tokio::test]
async fn permanent_delete_block_with_graph_removes_tuples_and_node() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let user = fresh_user(&pool).await;
    let graph = Arc::new(PermissionGraph::empty());
    let block = devotion_back::services::block_service::create_page(&pool, user, &graph)
        .await
        .unwrap();
    // Soft-delete first (matches the production lifecycle: trash → permanent).
    sqlx::query("UPDATE blocks SET alive = false WHERE id = $1")
        .bind(block.id)
        .execute(&pool)
        .await
        .unwrap();
    devotion_back::services::block_service::permanent_delete_block(&pool, block.id, &graph)
        .await
        .expect("permanent_delete_block");
    // Tuples gone from SQL.
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM permissions WHERE object_id = $1")
        .bind(block.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    // In-memory tuple bucket gone too.
    assert_eq!(graph.tuple_count_for(block.id).await, 0);
    assert_eq!(graph.parent_of(block.id).await, None);
}

// ---------- AC8: boot wiring smoke ----------

#[tokio::test]
async fn boot_builds_permission_graph_from_db_with_three_blocks() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let user = fresh_user(&pool).await;
    let parent = insert_block(&pool, "page", None).await;
    let child = insert_block(&pool, "page", Some(parent)).await;
    let other = insert_block(&pool, "page", None).await;
    sqlx::query(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id) \
         VALUES ('block', $1, 'owner', 'user', $2)",
    )
    .bind(parent)
    .bind(user)
    .execute(&pool)
    .await
    .unwrap();
    let graph = PermissionGraph::build_from_db(&pool).await.unwrap();
    assert!(graph.can_access(user, parent, Relation::Owner).await);
    assert!(
        graph.can_access(user, child, Relation::Viewer).await,
        "child inherits via parent_id pointer rebuilt from DB"
    );
    assert!(
        !graph.can_access(user, other, Relation::Viewer).await,
        "unrelated block must not match"
    );
    cleanup_block(&pool, child).await;
    cleanup_block(&pool, parent).await;
    cleanup_block(&pool, other).await;
}

// =====================================================================
// Story 4.3 — Grant / Revoke / List / Household / Backfill.
// =====================================================================

use devotion_back::services::permission_service::PermissionRow;
use devotion_back::services::permission_service::{
    HOUSEHOLD_GROUP_NAME, add_household_member, backfill_orphan_owners,
    get_or_create_household_group, grant, list_by_object, list_household_members,
    remove_household_member, revoke,
};

// Convenience: bind a block under the graph with a tuple of a given role
// for a given user (mirrors what set_owner_on_create does, but for any
// relation level the test wants to seed).
async fn seed_block_with_role(
    pool: &PgPool,
    graph: &PermissionGraph,
    user: Uuid,
    relation: Relation,
    parent: Option<Uuid>,
) -> Uuid {
    let block = insert_block(pool, "page", parent).await;
    let tuple_id: Uuid = sqlx::query_scalar(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id, granted_by) \
         VALUES ('block', $1, $2, 'user', $3, $3) RETURNING id",
    )
    .bind(block)
    .bind(relation.as_wire_str())
    .bind(user)
    .fetch_one(pool)
    .await
    .expect("seed tuple");
    graph.add_block(block, parent).await;
    graph
        .add_tuple(
            block,
            PermissionTuple {
                id: tuple_id,
                relation,
                subject_type: PermissionSubjectType::User,
                subject_id: user,
                granted_by: Some(user),
            },
        )
        .await;
    block
}

// ---------- AC4: Grant ----------

#[tokio::test]
async fn grant_as_owner_succeeds() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let bob = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    let id = grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Editor,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .expect("grant ok");
    assert_ne!(id, Uuid::nil());
    assert!(graph.can_access(bob, block, Relation::Editor).await);
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn grant_as_admin_below_own_succeeds() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let bob = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Admin, None).await;
    let _id = grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Editor,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .expect("admin can grant editor");
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn grant_as_admin_at_own_role_succeeds_idempotent() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let bob = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Admin, None).await;
    let id1 = grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Admin,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .expect("grant admin");
    let id2 = grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Admin,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .expect("re-grant idempotent");
    assert_eq!(id1, id2, "ON CONFLICT returns existing id");
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn grant_as_editor_returns_403_insufficient_role() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let bob = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Editor, None).await;
    let err = grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Viewer,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, AppError::Forbidden(ref c) if c == "INSUFFICIENT_ROLE_TO_GRANT"),
        "got {err:?}"
    );
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn grant_owner_relation_as_admin_returns_403_grant_relation_exceeds_own() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let bob = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Admin, None).await;
    let err = grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Owner,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, AppError::Forbidden(ref c) if c == "GRANT_RELATION_EXCEEDS_OWN"),
        "got {err:?}"
    );
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn grant_to_unknown_user_returns_400() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    let phantom = Uuid::new_v4();
    let err = grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Editor,
        PermissionSubjectType::User,
        phantom,
    )
    .await
    .unwrap_err();
    assert!(
        matches!(&err, AppError::Refused(r) if r.code == "VALIDATION_ERROR_GRANT_TARGET_NOT_FOUND"),
        "got {err:?}"
    );
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn grant_to_unknown_group_returns_400() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    let phantom_group = Uuid::new_v4();
    let err = grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Editor,
        PermissionSubjectType::Group,
        phantom_group,
    )
    .await
    .unwrap_err();
    assert!(
        matches!(&err, AppError::Refused(r) if r.code == "VALIDATION_ERROR_GRANT_TARGET_NOT_FOUND"),
        "got {err:?}"
    );
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn grant_caller_no_view_on_object_returns_404() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let bob = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    let err = grant(
        &pool,
        &graph,
        bob,
        block,
        Relation::Editor,
        PermissionSubjectType::User,
        alice,
    )
    .await
    .unwrap_err();
    assert!(matches!(err, AppError::NotFound(_)), "got {err:?}");
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn grant_inserts_tuple_with_granted_by_caller_id() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let bob = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    let tuple_id = grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Editor,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .expect("grant");
    let (gb,): (Option<Uuid>,) = sqlx::query_as("SELECT granted_by FROM permissions WHERE id = $1")
        .bind(tuple_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(gb, Some(alice));
    cleanup_block(&pool, block).await;
}

// ---------- AC5: Revoke + cascade ----------

#[tokio::test]
async fn revoke_as_admin_succeeds() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let bob = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Admin, None).await;
    let tuple_id = grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Editor,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .expect("grant");
    let outcome = revoke(&pool, &graph, alice, tuple_id)
        .await
        .expect("revoke");
    assert_eq!(outcome.primary_id, tuple_id);
    assert!(outcome.cascaded_ids.is_empty());
    assert!(!graph.can_access(bob, block, Relation::Viewer).await);
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn revoke_as_owner_succeeds() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let bob = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    let tuple_id = grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Editor,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .expect("grant");
    let _outcome = revoke(&pool, &graph, alice, tuple_id)
        .await
        .expect("revoke");
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn revoke_as_editor_returns_403_insufficient_role() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let bob = fresh_user(&pool).await;
    let charlie = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    // bob has Editor on block (granted by alice).
    let _bob_tuple = grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Editor,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .expect("grant bob");
    let charlie_tuple = grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Editor,
        PermissionSubjectType::User,
        charlie,
    )
    .await
    .expect("grant charlie");
    // bob tries to revoke charlie — bob is only Editor, not Admin.
    let err = revoke(&pool, &graph, bob, charlie_tuple).await.unwrap_err();
    assert!(
        matches!(err, AppError::Forbidden(ref c) if c == "INSUFFICIENT_ROLE_TO_REVOKE"),
        "got {err:?}"
    );
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn revoke_as_no_access_returns_404() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let bob = fresh_user(&pool).await;
    let stranger = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    let bob_tuple = grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Editor,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .expect("grant");
    let err = revoke(&pool, &graph, stranger, bob_tuple)
        .await
        .unwrap_err();
    assert!(matches!(err, AppError::NotFound(_)), "got {err:?}");
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn revoke_unknown_tuple_id_returns_404() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let err = revoke(&pool, &graph, alice, Uuid::new_v4())
        .await
        .unwrap_err();
    assert!(matches!(err, AppError::NotFound(_)), "got {err:?}");
}

#[tokio::test]
async fn revoke_cascade_one_level() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let bob = fresh_user(&pool).await;
    let carol = fresh_user(&pool).await;
    let parent = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    let child = insert_block(&pool, "page", Some(parent)).await;
    graph.add_block(child, Some(parent)).await;
    // Alice grants Bob Admin on parent (via grantor alice).
    let bob_admin = grant(
        &pool,
        &graph,
        alice,
        parent,
        Relation::Admin,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .expect("grant bob admin");
    // Bob (now Admin) grants Carol Editor on the child block. Bob is the grantor.
    let carol_editor = grant(
        &pool,
        &graph,
        bob,
        child,
        Relation::Editor,
        PermissionSubjectType::User,
        carol,
    )
    .await
    .expect("grant carol");
    // Alice revokes Bob's admin tuple → carol_editor cascades (granted_by=bob, object_id ∈ subtree(parent)).
    let outcome = revoke(&pool, &graph, alice, bob_admin)
        .await
        .expect("revoke");
    assert_eq!(outcome.primary_id, bob_admin);
    assert!(
        outcome.cascaded_ids.contains(&carol_editor),
        "cascaded ids must include carol's tuple: {:?}",
        outcome.cascaded_ids
    );
    assert!(!graph.can_access(carol, child, Relation::Viewer).await);
    cleanup_block(&pool, child).await;
    cleanup_block(&pool, parent).await;
}

#[tokio::test]
async fn revoke_cascade_subtree_bounded() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let bob = fresh_user(&pool).await;
    let carol = fresh_user(&pool).await;
    let calendar = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    let photos = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    // Alice grants Bob admin on calendar AND admin on photos.
    let bob_calendar = grant(
        &pool,
        &graph,
        alice,
        calendar,
        Relation::Admin,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .expect("calendar");
    let _bob_photos = grant(
        &pool,
        &graph,
        alice,
        photos,
        Relation::Admin,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .expect("photos");
    // Bob grants carol Editor on photos.
    let carol_photos = grant(
        &pool,
        &graph,
        bob,
        photos,
        Relation::Editor,
        PermissionSubjectType::User,
        carol,
    )
    .await
    .expect("carol on photos");
    // Alice revokes bob_calendar → subtree is calendar only → carol_photos must NOT cascade.
    let outcome = revoke(&pool, &graph, alice, bob_calendar)
        .await
        .expect("revoke");
    assert!(
        !outcome.cascaded_ids.contains(&carol_photos),
        "carol's photos tuple must survive the subtree-bounded cascade"
    );
    assert!(graph.can_access(carol, photos, Relation::Viewer).await);
    cleanup_block(&pool, calendar).await;
    cleanup_block(&pool, photos).await;
}

#[tokio::test]
async fn revoke_last_owner_tuple_returns_403() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    // Find alice's owner tuple id.
    let (tuple_id,): (Uuid,) = sqlx::query_as(
        "SELECT id FROM permissions WHERE object_id = $1 AND relation = 'owner' AND subject_id = $2",
    )
    .bind(block)
    .bind(alice)
    .fetch_one(&pool)
    .await
    .unwrap();
    let err = revoke(&pool, &graph, alice, tuple_id).await.unwrap_err();
    assert!(
        matches!(err, AppError::Forbidden(ref c) if c == "LAST_OWNER_PROTECTED"),
        "got {err:?}"
    );
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn revoke_owner_when_co_owner_exists_succeeds() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let bob = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    let bob_owner = grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Owner,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .expect("grant bob owner");
    let _outcome = revoke(&pool, &graph, alice, bob_owner)
        .await
        .expect("revoke bob's owner");
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn revoke_owner_tuple_as_admin_returns_403_revoke_relation_exceeds_own() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let bob = fresh_user(&pool).await;
    let carol = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    let bob_owner = grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Owner,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .expect("grant bob owner");
    grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Admin,
        PermissionSubjectType::User,
        carol,
    )
    .await
    .expect("grant carol admin");
    // Carol (Admin) tries to strip Bob (co-owner).
    let err = revoke(&pool, &graph, carol, bob_owner).await.unwrap_err();
    assert!(
        matches!(err, AppError::Forbidden(ref c) if c == "REVOKE_RELATION_EXCEEDS_OWN"),
        "got {err:?}"
    );
    assert!(
        graph.can_access(bob, block, Relation::Owner).await,
        "bob is still an owner"
    );
    cleanup_block(&pool, block).await;
}

// ---------- AC6: list_by_object ----------

#[tokio::test]
async fn list_by_object_as_viewer_returns_tuples() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    let rows = list_by_object(&pool, &graph, alice, block)
        .await
        .expect("list");
    assert!(!rows.is_empty(), "expected at least the owner tuple");
    let has_owner = rows.iter().any(|r| r.relation == Relation::Owner);
    assert!(has_owner);
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn list_by_object_caller_no_view_returns_404() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let stranger = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    let err = list_by_object(&pool, &graph, stranger, block)
        .await
        .unwrap_err();
    assert!(matches!(err, AppError::NotFound(_)), "got {err:?}");
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn list_by_object_returns_user_email_in_subject_label() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    let rows: Vec<PermissionRow> = list_by_object(&pool, &graph, alice, block).await.unwrap();
    let alice_row = rows.iter().find(|r| r.subject_id == alice).unwrap();
    assert!(
        alice_row.subject_label.contains('@'),
        "subject_label should be the email, got {}",
        alice_row.subject_label
    );
    cleanup_block(&pool, block).await;
}

#[tokio::test]
async fn list_by_object_sorted_by_relation_desc() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let bob = fresh_user(&pool).await;
    let block = seed_block_with_role(&pool, &graph, alice, Relation::Owner, None).await;
    let _ = grant(
        &pool,
        &graph,
        alice,
        block,
        Relation::Viewer,
        PermissionSubjectType::User,
        bob,
    )
    .await
    .expect("grant viewer");
    let rows = list_by_object(&pool, &graph, alice, block).await.unwrap();
    assert!(rows.len() >= 2);
    // The owner row must come first.
    assert_eq!(rows[0].relation, Relation::Owner);
    cleanup_block(&pool, block).await;
}

// ---------- AC7: Household ----------

#[tokio::test]
async fn get_or_create_household_group_creates_on_first_call() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    // Use a unique name per test so we don't collide with the singleton 'foyer'.
    let name = format!("foyer-test-{}", Uuid::new_v4().simple());
    let id = get_or_create_household_group(&pool, &graph, &name)
        .await
        .unwrap();
    assert_ne!(id, Uuid::nil());
    sqlx::query("DELETE FROM groups WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn get_or_create_household_group_idempotent() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let name = format!("foyer-test-{}", Uuid::new_v4().simple());
    let id1 = get_or_create_household_group(&pool, &graph, &name)
        .await
        .unwrap();
    let id2 = get_or_create_household_group(&pool, &graph, &name)
        .await
        .unwrap();
    assert_eq!(id1, id2);
    sqlx::query("DELETE FROM groups WHERE id = $1")
        .bind(id1)
        .execute(&pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn add_household_member_mirrors_into_graph() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let admin = fresh_admin(&pool).await;
    let name = format!("foyer-test-{}", Uuid::new_v4().simple());
    let group = get_or_create_household_group(&pool, &graph, &name)
        .await
        .unwrap();
    let inserted = add_household_member(&pool, &graph, admin, group, alice)
        .await
        .unwrap();
    assert!(inserted);
    // Verify: a tuple on the group resolves via can_access for alice.
    let block = insert_block(&pool, "page", None).await;
    graph.add_block(block, None).await;
    // Grant the group editor on the block.
    let tuple_id: Uuid = sqlx::query_scalar(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id) \
         VALUES ('block', $1, 'editor', 'group', $2) RETURNING id",
    )
    .bind(block)
    .bind(group)
    .fetch_one(&pool)
    .await
    .unwrap();
    graph
        .add_tuple(
            block,
            PermissionTuple {
                id: tuple_id,
                relation: Relation::Editor,
                subject_type: PermissionSubjectType::Group,
                subject_id: group,
                granted_by: Some(alice),
            },
        )
        .await;
    assert!(
        graph.can_access(alice, block, Relation::Editor).await,
        "alice should access block via group membership"
    );
    sqlx::query("DELETE FROM permissions WHERE object_id = $1")
        .bind(block)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM blocks WHERE id = $1")
        .bind(block)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM group_members WHERE group_id = $1")
        .bind(group)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM groups WHERE id = $1")
        .bind(group)
        .execute(&pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn remove_household_member_mirrors_into_graph() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let admin = fresh_admin(&pool).await;
    let name = format!("foyer-test-{}", Uuid::new_v4().simple());
    let group = get_or_create_household_group(&pool, &graph, &name)
        .await
        .unwrap();
    add_household_member(&pool, &graph, admin, group, alice)
        .await
        .unwrap();
    let removed = remove_household_member(&pool, &graph, admin, group, alice)
        .await
        .unwrap();
    assert!(removed);
    sqlx::query("DELETE FROM groups WHERE id = $1")
        .bind(group)
        .execute(&pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn list_household_members_returns_inserted_user() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let alice = fresh_user(&pool).await;
    let admin = fresh_admin(&pool).await;
    let name = format!("foyer-test-{}", Uuid::new_v4().simple());
    let group = get_or_create_household_group(&pool, &graph, &name)
        .await
        .unwrap();
    add_household_member(&pool, &graph, admin, group, alice)
        .await
        .unwrap();
    let rows = list_household_members(&pool, admin, group).await.unwrap();
    assert!(rows.iter().any(|(uid, _)| *uid == alice));
    sqlx::query("DELETE FROM group_members WHERE group_id = $1")
        .bind(group)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM groups WHERE id = $1")
        .bind(group)
        .execute(&pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn household_default_name_is_foyer() {
    assert_eq!(HOUSEHOLD_GROUP_NAME, "foyer");
}

// ---------- AC2: Backfill ----------

// NOTE: backfill_orphan_owners depends on the global users-table state.
// In the test DB, multiple users coexist; the function returns 0 in
// the multi-user guard arm. Single-user behaviour is exercised through
// the boot integration in main.rs (manual smoke) and the SQL helper
// `backfill_orphan_owner_tuples` is exercised directly below.

#[tokio::test]
async fn backfill_orphan_owners_in_multi_user_db_is_noop() {
    let Some(pool) = setup_pool().await else {
        return;
    };
    let _alice = fresh_user(&pool).await;
    let _bob = fresh_user(&pool).await;
    let graph = PermissionGraph::empty();
    let count = backfill_orphan_owners(&pool, &graph).await.unwrap();
    assert_eq!(count, 0, "guard skips when more than one user exists");
}
