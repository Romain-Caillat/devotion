//! The daily upkeep deletes for good: these tests are about what it
//! must never delete.

use devotion_back::db;
use devotion_back::services::permission_service::PermissionGraph;
use devotion_back::services::upkeep_service::{purge_sessions, purge_unused_files};
use devotion_back::services::{block_service, file_service};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

mod common;
use common::{connect_pool, create_user, session};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

async fn upload(pool: &PgPool) -> (Uuid, std::path::PathBuf) {
    let file = file_service::store_file(pool, "photo.png", "image/png", PNG)
        .await
        .unwrap();
    let path = file_service::storage_root().join(&file.storage_path);
    (file.id, path)
}

async fn age(pool: &PgPool, id: Uuid, days: i32) {
    sqlx::query("UPDATE files SET unused_since = now() - make_interval(days => $2) WHERE id = $1")
        .bind(id)
        .bind(days)
        .execute(pool)
        .await
        .unwrap();
}

async fn exists(pool: &PgPool, id: Uuid) -> bool {
    db::files::find_file(pool, id).await.unwrap().is_some()
}

#[tokio::test]
async fn an_upload_goes_a_month_after_its_last_reference_and_never_before() {
    let Some(pool) = connect_pool("upkeep").await else {
        return;
    };
    let graph = PermissionGraph::empty();
    let user = create_user(&pool, &format!("upkeep-{}@x.test", Uuid::new_v4()), false).await;
    let page = block_service::create_page(&pool, user, &graph)
        .await
        .unwrap()
        .id;
    let (on_page, page_path) = upload(&pool).await;
    let (in_version, _) = upload(&pool).await;
    let (loose, loose_path) = upload(&pool).await;
    for file in [in_version, on_page] {
        block_service::update_block_properties(
            &pool,
            page,
            json!({ "content": [{ "type": "img", "url": format!("/api/files/{file}"), "children": [{ "text": "" }] }] }),
            user,
        )
        .await
        .unwrap();
        // Edits minutes apart share one version: close its window.
        sqlx::query("UPDATE block_revisions SET created_at = created_at - interval '1 hour' WHERE block_id = $1")
            .bind(page)
            .execute(&pool)
            .await
            .unwrap();
    }
    // Even when a mark was left on it earlier, a file in use stays: on a
    // page, or only in one of its past versions.
    age(&pool, on_page, 60).await;
    age(&pool, in_version, 60).await;
    purge_unused_files(&pool).await.unwrap();
    assert!(exists(&pool, on_page).await && page_path.exists());
    assert!(exists(&pool, in_version).await);
    // Just noticed, or unused for 29 days: too early.
    assert!(exists(&pool, loose).await);
    age(&pool, loose, 29).await;
    purge_unused_files(&pool).await.unwrap();
    assert!(exists(&pool, loose).await && loose_path.exists());
    age(&pool, loose, 31).await;
    purge_unused_files(&pool).await.unwrap();
    assert!(!exists(&pool, loose).await && !loose_path.exists());

    // In the trash the page still holds its file; deleted for good, no more.
    block_service::delete_block(&pool, page).await.unwrap();
    age(&pool, on_page, 31).await;
    purge_unused_files(&pool).await.unwrap();
    assert!(exists(&pool, on_page).await);
    block_service::permanent_delete_block(&pool, page, &graph)
        .await
        .unwrap();
    purge_unused_files(&pool).await.unwrap();
    assert!(exists(&pool, on_page).await, "the month starts now");
    age(&pool, on_page, 31).await;
    purge_unused_files(&pool).await.unwrap();
    assert!(!exists(&pool, on_page).await && !page_path.exists());
}

#[tokio::test]
async fn only_expired_sign_ins_are_purged() {
    let Some(pool) = connect_pool("upkeep").await else {
        return;
    };
    let user = create_user(&pool, &format!("upkeep-{}@x.test", Uuid::new_v4()), false).await;
    session(&pool, &[7u8; 32], user).await;
    session(&pool, &[7u8; 32], user).await;
    sqlx::query(
        "UPDATE sessions SET refresh_expires_at = now() - interval '1 minute'
         WHERE id = (SELECT id FROM sessions WHERE user_id = $1 LIMIT 1)",
    )
    .bind(user)
    .execute(&pool)
    .await
    .unwrap();
    purge_sessions(&pool).await.unwrap();
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions WHERE user_id = $1")
        .bind(user)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 1);
}
