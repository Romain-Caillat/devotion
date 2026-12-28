//! platform/back-up-and-restore — a backup restored onto a blank
//! installation brings back pages, uploaded files and permissions.
//!
//! Uses two throwaway databases next to `TEST_DATABASE_URL` so the
//! shared test database is never dropped. Skipped when
//! `TEST_DATABASE_URL` is unset or `pg_dump` is not reachable.

mod common;

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use devotion_back::services::backup_service::{self, BackupConfig};
use sqlx::PgPool;
use uuid::Uuid;

fn sibling_url(base: &str, db: &str) -> String {
    let mut url = url::Url::parse(base).expect("TEST_DATABASE_URL is a URL");
    url.set_path(&format!("/{db}"));
    url.to_string()
}

async fn fresh_database(url: &str) -> PgPool {
    use sqlx::migrate::MigrateDatabase;
    let _ = sqlx::Postgres::drop_database(url).await;
    sqlx::Postgres::create_database(url)
        .await
        .expect("create scratch db");
    let pool = PgPool::connect(url).await.expect("connect scratch db");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrate scratch db");
    pool
}

fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("devotion-backup-test-{name}-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn backup_restores_pages_files_and_permissions_on_a_blank_install() {
    let Ok(base) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("⚠ TEST_DATABASE_URL not set — SKIPPING backup tests");
        return;
    };
    let pg_bin_dir = std::env::var("DEVOTION_PG_BIN_DIR").ok().map(PathBuf::from);
    let pg_dump = pg_bin_dir
        .as_ref()
        .map_or(PathBuf::from("pg_dump"), |d| d.join("pg_dump"));
    if Command::new(&pg_dump).arg("--version").output().is_err() {
        eprintln!("⚠ pg_dump not found — SKIPPING backup tests");
        return;
    }

    // --- Source installation with a page, a file and a permission ---
    let src_url = sibling_url(&base, "devotion_test_backup_src");
    let src = fresh_database(&src_url).await;
    let user_id = Uuid::new_v4();
    let page_id = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, 'owner@test.local')")
        .bind(user_id)
        .execute(&src)
        .await
        .unwrap();
    sqlx::query("INSERT INTO blocks (id, type, properties) VALUES ($1, 'page', '{\"title\":\"Tax papers\"}')")
        .bind(page_id)
        .execute(&src)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO permissions (object_type, object_id, relation, subject_type, subject_id)
         VALUES ('block', $1, 'owner', 'user', $2)",
    )
    .bind(page_id)
    .bind(user_id)
    .execute(&src)
    .await
    .unwrap();
    let src_uploads = scratch_dir("src-uploads");
    std::fs::write(src_uploads.join("scan.pdf"), b"%PDF-1.7 receipt").unwrap();

    let backups = scratch_dir("archives");
    let src_cfg = BackupConfig {
        database_url: src_url.clone(),
        backup_dir: backups.clone(),
        storage_root: src_uploads.clone(),
        passphrase: Some("correct horse battery staple".into()),
        interval_hours: 24,
        keep: 2,
        pg_bin_dir: pg_bin_dir.clone(),
        token_hmac_key: Some("c291cmNlLWtleQ==".into()),
    };
    let outcome = backup_service::run_backup(&src, &src_cfg)
        .await
        .expect("backup succeeds");
    assert!(outcome.archive.exists());
    let status = backup_service::read_status(&backups);
    assert!(status.last_success_at.is_some() && status.last_error.is_none());

    // The archive is encrypted: the page title is not readable in clear.
    let raw = std::fs::read(&outcome.archive).unwrap();
    assert!(!raw.windows(10).any(|w| w == b"Tax papers"));

    // --- Blank target installation: migrated, bootstrap user, no blocks ---
    let dst_url = sibling_url(&base, "devotion_test_backup_dst");
    let dst = fresh_database(&dst_url).await;
    sqlx::query("INSERT INTO users (email) VALUES ('bootstrap@test.local')")
        .execute(&dst)
        .await
        .unwrap();
    dst.close().await;
    let dst_uploads = scratch_dir("dst-uploads");
    let dst_cfg = BackupConfig {
        database_url: dst_url.clone(),
        storage_root: dst_uploads.clone(),
        token_hmac_key: Some("ZGlmZmVyZW50LWtleQ==".into()),
        ..src_cfg.clone()
    };

    let wrong =
        backup_service::restore(&dst_cfg, &outcome.archive, "wrong passphrase", false).await;
    assert!(
        wrong.is_err(),
        "a wrong passphrase must not restore anything"
    );

    let report = backup_service::restore(
        &dst_cfg,
        &outcome.archive,
        "correct horse battery staple",
        false,
    )
    .await
    .expect("restore onto a blank install succeeds");
    assert_eq!(report.file_count, 1);
    assert_eq!(
        report.hmac_key_to_install.as_deref(),
        Some("c291cmNlLWtleQ==")
    );

    let dst = PgPool::connect(&dst_url).await.unwrap();
    let title: String = sqlx::query_scalar("SELECT properties->>'title' FROM blocks WHERE id = $1")
        .bind(page_id)
        .fetch_one(&dst)
        .await
        .unwrap();
    assert_eq!(title, "Tax papers");
    let owner: Uuid = sqlx::query_scalar("SELECT subject_id FROM permissions WHERE object_id = $1")
        .bind(page_id)
        .fetch_one(&dst)
        .await
        .unwrap();
    assert_eq!(owner, user_id);
    let emails: Vec<String> = sqlx::query_scalar("SELECT email FROM users ORDER BY email")
        .fetch_all(&dst)
        .await
        .unwrap();
    assert_eq!(
        emails,
        vec!["owner@test.local"],
        "the backup replaces the bootstrap user"
    );
    assert_eq!(
        std::fs::read(dst_uploads.join("scan.pdf")).unwrap(),
        b"%PDF-1.7 receipt"
    );

    // A second restore onto the now-populated install needs --force.
    dst.close().await;
    let refused = backup_service::restore(
        &dst_cfg,
        &outcome.archive,
        "correct horse battery staple",
        false,
    )
    .await;
    assert!(refused.unwrap_err().contains("--force"));

    for dir in [src_uploads, backups, dst_uploads] {
        let _ = std::fs::remove_dir_all(dir);
    }
    src.close().await;
}

/// A scratch database migrated up to `last` only, like an install that
/// has not met the newer migrations yet.
async fn database_at(url: &str, last: i64) -> PgPool {
    use sqlx::migrate::MigrateDatabase;
    let _ = sqlx::Postgres::drop_database(url).await;
    sqlx::Postgres::create_database(url)
        .await
        .expect("create scratch db");
    let pool = PgPool::connect(url).await.expect("connect scratch db");
    let mut migrator = sqlx::migrate!("./migrations");
    migrator.migrations = std::borrow::Cow::Owned(
        migrator
            .migrations
            .iter()
            .filter(|m| m.version <= last)
            .cloned()
            .collect(),
    );
    migrator.run(&pool).await.expect("migrate scratch db");
    pool
}

/// access/enforce-encryption-tiers — a backup taken before migrations 044
/// (passkey connection) and 045 (per-block tier dropped) restores onto a
/// new install, and the next server start migrates it: the page is
/// intact, the tier column is gone, and the old passkey keeps an unknown
/// connection, with its "may sync" flag recovered from the stored
/// credential.
#[tokio::test]
async fn a_backup_from_before_the_tier_was_dropped_restores_and_migrates() {
    let Ok(base) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("⚠ TEST_DATABASE_URL not set — SKIPPING backup tests");
        return;
    };
    let pg_bin_dir = std::env::var("DEVOTION_PG_BIN_DIR").ok().map(PathBuf::from);
    let pg_dump = pg_bin_dir
        .as_ref()
        .map_or(PathBuf::from("pg_dump"), |d| d.join("pg_dump"));
    if Command::new(&pg_dump).arg("--version").output().is_err() {
        eprintln!("⚠ pg_dump not found — SKIPPING backup tests");
        return;
    }
    // Named after the test database, so two checkouts testing against
    // the same server do not share these scratch databases.
    let base_name = url::Url::parse(&base)
        .expect("TEST_DATABASE_URL is a URL")
        .path()
        .trim_start_matches('/')
        .to_string();

    // --- Source: an install at migration 043, a page and a passkey ---
    let src_url = sibling_url(&base, &format!("{base_name}_bk043_src"));
    let src = database_at(&src_url, 43).await;
    let user_id = Uuid::new_v4();
    let page_id = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, 'owner@test.local')")
        .bind(user_id)
        .execute(&src)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO blocks (id, type, properties, encryption_tier)
         VALUES ($1, 'page', '{\"title\":\"Passport scan\"}', 4)",
    )
    .bind(page_id)
    .execute(&src)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO passkeys (user_id, credential_id, passkey, name)
         VALUES ($1, 'old-credential', '{\"cred\": {\"backup_eligible\": true}}', 'iPhone')",
    )
    .bind(user_id)
    .execute(&src)
    .await
    .unwrap();
    let src_uploads = scratch_dir("old-src-uploads");
    let backups = scratch_dir("old-archives");
    let src_cfg = BackupConfig {
        database_url: src_url.clone(),
        backup_dir: backups.clone(),
        storage_root: src_uploads.clone(),
        passphrase: Some("correct horse battery staple".into()),
        interval_hours: 24,
        keep: 2,
        pg_bin_dir: pg_bin_dir.clone(),
        token_hmac_key: Some("c291cmNlLWtleQ==".into()),
    };
    let outcome = backup_service::run_backup(&src, &src_cfg)
        .await
        .expect("backup succeeds");
    src.close().await;

    // --- Target: a blank install of this version (fully migrated) ---
    let dst_url = sibling_url(&base, &format!("{base_name}_bk043_dst"));
    let dst = fresh_database(&dst_url).await;
    dst.close().await;
    let dst_uploads = scratch_dir("old-dst-uploads");
    let dst_cfg = BackupConfig {
        database_url: dst_url.clone(),
        storage_root: dst_uploads.clone(),
        ..src_cfg.clone()
    };
    backup_service::restore(
        &dst_cfg,
        &outcome.archive,
        "correct horse battery staple",
        false,
    )
    .await
    .expect("an older backup restores onto a new install");

    // The dump brought its own schema back: the tier column is there
    // until the server starts.
    let dst = PgPool::connect(&dst_url).await.unwrap();
    let has_tier = |pool: PgPool| async move {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM information_schema.columns
                             WHERE table_name = 'blocks' AND column_name = 'encryption_tier')",
        )
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    assert!(has_tier(dst.clone()).await);

    // --- The next start runs the migrations over it ---
    sqlx::migrate!("./migrations")
        .run(&dst)
        .await
        .expect("the server's boot migrations apply to the restored backup");
    assert!(!has_tier(dst.clone()).await, "migration 045 dropped it");
    let title: String = sqlx::query_scalar("SELECT properties->>'title' FROM blocks WHERE id = $1")
        .bind(page_id)
        .fetch_one(&dst)
        .await
        .unwrap();
    assert_eq!(title, "Passport scan");
    let (attachment, transports, synced): (Option<String>, Option<Vec<String>>, Option<bool>) =
        sqlx::query_as(
            "SELECT attachment, transports, backup_eligible FROM passkeys WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_one(&dst)
        .await
        .unwrap();
    assert_eq!((attachment, transports), (None, None), "never reported");
    assert_eq!(synced, Some(true), "recovered from the stored credential");

    dst.close().await;
    for dir in [src_uploads, backups, dst_uploads] {
        let _ = std::fs::remove_dir_all(dir);
    }
    use sqlx::migrate::MigrateDatabase;
    let _ = sqlx::Postgres::drop_database(&src_url).await;
    let _ = sqlx::Postgres::drop_database(&dst_url).await;
}

#[tokio::test]
async fn a_failed_backup_records_a_code_the_screen_can_translate() {
    // No passphrase: the run stops before touching the database, so a
    // pool that never connects is enough.
    let pool = PgPool::connect_lazy("postgres://nobody@127.0.0.1:1/none").unwrap();
    let dir = scratch_dir("unconfigured");
    let cfg = BackupConfig {
        database_url: String::new(),
        backup_dir: dir.clone(),
        storage_root: dir.join("uploads"),
        passphrase: None,
        interval_hours: 24,
        keep: 2,
        pg_bin_dir: None,
        token_hmac_key: None,
    };
    assert!(backup_service::run_backup(&pool, &cfg).await.is_err());
    let status = backup_service::read_status(&dir);
    assert_eq!(
        status.last_error_code.as_deref(),
        Some("BACKUP_NOT_CONFIGURED")
    );
    assert!(status.last_error.is_some(), "the operator's detail stays");
}

/// A `pg_dump` that says all went well and writes rubbish: the backup must
/// fail, leave nothing that looks like an archive, and keep the good ones.
#[tokio::test]
async fn a_backup_that_cannot_be_read_back_is_not_kept() {
    use std::os::unix::fs::PermissionsExt;
    let Ok(base) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("⚠ TEST_DATABASE_URL not set — SKIPPING backup tests");
        return;
    };
    let real_restore = std::env::var("DEVOTION_PG_BIN_DIR")
        .map_or(PathBuf::from("pg_restore"), |d| {
            PathBuf::from(d).join("pg_restore")
        });
    if Command::new(&real_restore)
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("⚠ pg_restore not found — SKIPPING backup tests");
        return;
    }
    let url = sibling_url(&base, "devotion_test_backup_unreadable");
    let pool = fresh_database(&url).await;
    let dir = scratch_dir("unreadable");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    for (name, script) in [
        (
            "pg_dump",
            "while [ \"$1\" != --file ]; do shift; done\necho rubbish > \"$2\"".to_string(),
        ),
        (
            "pg_restore",
            format!("exec '{}' \"$@\"", real_restore.display()),
        ),
    ] {
        let path = bin.join(name);
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let good = dir.join("devotion-20260101-000000.tar.age");
    fs::write(&good, b"an older backup").unwrap();
    let cfg = BackupConfig {
        database_url: url.clone(),
        backup_dir: dir.clone(),
        storage_root: dir.join("uploads"),
        passphrase: Some("correct horse".into()),
        interval_hours: 24,
        keep: 1,
        pg_bin_dir: Some(bin),
        token_hmac_key: None,
    };

    assert!(backup_service::run_backup(&pool, &cfg).await.is_err());

    let status = backup_service::read_status(&dir);
    assert_eq!(
        status.last_error_code.as_deref(),
        Some("BACKUP_CHECK_FAILED")
    );
    assert!(status.last_success_at.is_none());
    assert_eq!(backup_service::list_archives(&dir), vec![good]);

    pool.close().await;
    use sqlx::migrate::MigrateDatabase;
    let _ = sqlx::Postgres::drop_database(&url).await;
}
