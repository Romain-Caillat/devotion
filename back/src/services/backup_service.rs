//! Encrypted backup and restore of a whole installation.
//!
//! One archive = one point in time: the PostgreSQL dump (`pg_dump -Fc`),
//! every uploaded file, the token HMAC key and a manifest, packed as a
//! tar stream and encrypted with an `age` passphrase. The standard `age`
//! CLI can open it (`age -d`), so a backup never depends on Devotion
//! itself being runnable.
//!
//! Archives are written as `*.partial` then renamed, so a crash or a full
//! disk never leaves a truncated file that looks like a valid backup.
//! The outcome of each run lands in `status.json` next to the archives:
//! it lives with the backups rather than in the database, so it still
//! tells the truth when the database is the thing that broke.

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use age::secrecy::SecretString;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;

/// Bumped when the archive layout changes; restore refuses newer formats.
const FORMAT_VERSION: u32 = 1;
const ARCHIVE_PREFIX: &str = "devotion-";
const ARCHIVE_SUFFIX: &str = ".tar.age";
const STATUS_FILE: &str = "status.json";
/// Headroom kept free on the destination on top of the estimated size.
const SPACE_MARGIN_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone)]
pub struct BackupConfig {
    pub database_url: String,
    pub backup_dir: PathBuf,
    pub storage_root: PathBuf,
    /// `None` = backups disabled (reported as such to the UI).
    pub passphrase: Option<String>,
    pub interval_hours: u64,
    pub keep: usize,
    /// Directory holding `pg_dump` / `pg_restore`; `None` = `$PATH`.
    pub pg_bin_dir: Option<PathBuf>,
    /// Raw `DEVOTION_TOKEN_HMAC_KEY` value, carried inside the archive
    /// so share links and sessions survive a restore on a new machine.
    pub token_hmac_key: Option<String>,
}

impl BackupConfig {
    pub fn from_env(database_url: &str, token_hmac_key: Option<String>) -> Self {
        let parse = |name: &str, default: u64| {
            std::env::var(name)
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|v| *v > 0)
                .unwrap_or(default)
        };
        Self {
            database_url: database_url.to_string(),
            backup_dir: std::env::var("DEVOTION_BACKUP_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("./backups")),
            storage_root: crate::services::file_service::storage_root(),
            passphrase: std::env::var("DEVOTION_BACKUP_PASSPHRASE")
                .ok()
                .filter(|p| !p.is_empty()),
            interval_hours: parse("DEVOTION_BACKUP_INTERVAL_HOURS", 24),
            keep: parse("DEVOTION_BACKUP_KEEP", 14) as usize,
            pg_bin_dir: std::env::var("DEVOTION_PG_BIN_DIR").ok().map(PathBuf::from),
            token_hmac_key: token_hmac_key.filter(|k| !k.is_empty()),
        }
    }

    fn pg_tool(&self, name: &str) -> PathBuf {
        match &self.pg_bin_dir {
            Some(dir) => dir.join(name),
            None => PathBuf::from(name),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    format_version: u32,
    created_at: DateTime<Utc>,
    app_version: String,
    file_count: u64,
    /// Short hash of the HMAC key, to detect a key mismatch on restore
    /// without having to read the key itself.
    hmac_key_fingerprint: Option<String>,
}

/// Outcome of the latest runs, persisted in `status.json`.
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BackupStatus {
    pub last_attempt_at: Option<DateTime<Utc>>,
    pub last_success_at: Option<DateTime<Utc>>,
    /// The last failure in English, for the operator (may name paths).
    pub last_error: Option<String>,
    /// polish-errors-lang — its kind as a stable code the screen
    /// translates (`BACKUP_*`), and the values its text needs. Absent
    /// from a status written before codes existed.
    pub last_error_code: Option<String>,
    pub last_error_params: Option<Map<String, Value>>,
    pub last_archive: Option<String>,
    pub last_size_bytes: Option<u64>,
}

#[derive(Debug)]
pub struct BackupOutcome {
    pub archive: PathBuf,
    pub size_bytes: u64,
}

fn fingerprint(key: &str) -> String {
    let digest = Sha256::digest(key.as_bytes());
    digest[..8].iter().map(|b| format!("{b:02x}")).collect()
}

pub fn read_status(backup_dir: &Path) -> BackupStatus {
    fs::read(backup_dir.join(STATUS_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write_status(backup_dir: &Path, status: &BackupStatus) -> io::Result<()> {
    let tmp = backup_dir.join(format!("{STATUS_FILE}.tmp"));
    fs::write(&tmp, serde_json::to_vec_pretty(status)?)?;
    fs::rename(tmp, backup_dir.join(STATUS_FILE))
}

fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

/// Archives in `dir`, oldest first. The timestamped names sort
/// chronologically.
pub fn list_archives(dir: &Path) -> Vec<PathBuf> {
    let mut archives: Vec<PathBuf> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                        n.starts_with(ARCHIVE_PREFIX) && n.ends_with(ARCHIVE_SUFFIX)
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    archives.sort();
    archives
}

/// Run one backup and record its outcome in `status.json`, success or
/// failure, so the UI can tell when backups stop working.
pub async fn run_backup(pool: &PgPool, cfg: &BackupConfig) -> Result<BackupOutcome, String> {
    fs::create_dir_all(&cfg.backup_dir).map_err(|e| {
        format!(
            "cannot create backup directory {}: {e}",
            cfg.backup_dir.display()
        )
    })?;
    let mut status = read_status(&cfg.backup_dir);
    status.last_attempt_at = Some(Utc::now());
    let result = backup_inner(pool, cfg).await;
    match &result {
        Ok(outcome) => {
            status.last_success_at = status.last_attempt_at;
            status.last_error = None;
            status.last_error_code = None;
            status.last_error_params = None;
            status.last_archive = outcome
                .archive
                .file_name()
                .map(|n| n.to_string_lossy().into_owned());
            status.last_size_bytes = Some(outcome.size_bytes);
            tracing::info!(archive = %outcome.archive.display(), size = outcome.size_bytes, "backup written");
        }
        Err(e) => {
            status.last_error = Some(e.message.clone());
            status.last_error_code = Some(e.code.to_string());
            status.last_error_params = Some(e.params.clone());
            tracing::error!(error = %e.message, "backup failed");
        }
    }
    if let Err(e) = write_status(&cfg.backup_dir, &status) {
        tracing::error!(error = %e, "could not write backup status file");
    }
    result.map_err(|e| e.message)
}

/// Start of the message when a finished archive cannot be read back.
const CHECK_FAILED: &str = "the backup cannot be read back";

/// Why a backup failed: a kind the screen can say, and the operator's
/// English detail.
struct Failure {
    code: &'static str,
    message: String,
    params: Map<String, Value>,
}

impl From<String> for Failure {
    /// Any step's own error: the dump, writing the archive, or reading it back.
    fn from(message: String) -> Self {
        let code = if message.starts_with(CHECK_FAILED) {
            "BACKUP_CHECK_FAILED"
        } else if message.contains("pg_dump") {
            "BACKUP_DUMP_FAILED"
        } else {
            "BACKUP_WRITE_FAILED"
        };
        Failure {
            code,
            message,
            params: Map::new(),
        }
    }
}

async fn backup_inner(pool: &PgPool, cfg: &BackupConfig) -> Result<BackupOutcome, Failure> {
    let passphrase = cfg.passphrase.clone().ok_or_else(|| Failure {
        code: "BACKUP_NOT_CONFIGURED",
        message: "backups are not configured: set DEVOTION_BACKUP_PASSPHRASE".into(),
        params: Map::new(),
    })?;

    // Refuse cleanly before writing anything: the dump is staged next to
    // the archive, so the destination needs room for both.
    let db_size: i64 = sqlx::query_scalar("SELECT pg_database_size(current_database())")
        .fetch_one(pool)
        .await
        .map_err(|e| format!("cannot read database size: {e}"))?;
    let estimate = db_size.max(0) as u64 + dir_size(&cfg.storage_root);
    let needed = estimate * 2 + SPACE_MARGIN_BYTES;
    let available = fs4::available_space(&cfg.backup_dir).map_err(|e| {
        format!(
            "cannot read free space on {}: {e}",
            cfg.backup_dir.display()
        )
    })?;
    if available < needed {
        let mut params = Map::new();
        params.insert("neededMb".into(), Value::from(needed / 1_000_000));
        params.insert("freeMb".into(), Value::from(available / 1_000_000));
        return Err(Failure {
            code: "BACKUP_DISK_FULL",
            message: format!(
                "not enough disk space on {}: {} MB needed, {} MB free",
                cfg.backup_dir.display(),
                needed / 1_000_000,
                available / 1_000_000
            ),
            params,
        });
    }

    let cfg = cfg.clone();
    Ok(
        tokio::task::spawn_blocking(move || write_archive(&cfg, passphrase))
            .await
            .map_err(|e| format!("backup task panicked: {e}"))??,
    )
}

fn write_archive(cfg: &BackupConfig, passphrase: String) -> Result<BackupOutcome, String> {
    let now = Utc::now();
    let stamp = now.format("%Y%m%d-%H%M%S");
    let staging = cfg.backup_dir.join(format!(".staging-{stamp}"));
    fs::create_dir_all(&staging).map_err(|e| format!("cannot create staging dir: {e}"))?;
    let result = (|| {
        let dump = staging.join("db.dump");
        let output = Command::new(cfg.pg_tool("pg_dump"))
            .args(["--format=custom", "--no-owner", "--no-privileges", "--file"])
            .arg(&dump)
            .arg(&cfg.database_url)
            .output()
            .map_err(|e| format!("cannot run pg_dump (set DEVOTION_PG_BIN_DIR?): {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "pg_dump failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }

        let file_count = if cfg.storage_root.is_dir() {
            fs::read_dir(&cfg.storage_root)
                .map(|d| d.flatten().count() as u64)
                .unwrap_or(0)
        } else {
            0
        };
        let manifest = Manifest {
            format_version: FORMAT_VERSION,
            created_at: now,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            file_count,
            hmac_key_fingerprint: cfg.token_hmac_key.as_deref().map(fingerprint),
        };

        let final_path = cfg
            .backup_dir
            .join(format!("{ARCHIVE_PREFIX}{stamp}{ARCHIVE_SUFFIX}"));
        let partial = final_path.with_extension("age.partial");
        let file = File::create(&partial).map_err(|e| format!("cannot create archive: {e}"))?;
        let encryptor =
            age::Encryptor::with_user_passphrase(SecretString::from(passphrase.clone()));
        let mut encrypted = encryptor
            .wrap_output(BufWriter::new(file))
            .map_err(|e| format!("cannot start encryption: {e}"))?;
        {
            let mut tar = tar::Builder::new(&mut encrypted);
            let append_bytes = |tar: &mut tar::Builder<_>, name: &str, bytes: &[u8]| {
                let mut header = tar::Header::new_gnu();
                header.set_size(bytes.len() as u64);
                header.set_mode(0o600);
                header.set_mtime(now.timestamp() as u64);
                header.set_cksum();
                tar.append_data(&mut header, name, bytes)
            };
            let manifest_json = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
            append_bytes(&mut tar, "manifest.json", &manifest_json)
                .map_err(|e| format!("cannot write manifest: {e}"))?;
            if let Some(key) = &cfg.token_hmac_key {
                append_bytes(&mut tar, "secrets/token_hmac_key", key.as_bytes())
                    .map_err(|e| format!("cannot write key: {e}"))?;
            }
            tar.append_path_with_name(&dump, "db.dump")
                .map_err(|e| format!("cannot add dump to archive: {e}"))?;
            if cfg.storage_root.is_dir() {
                tar.append_dir_all("uploads", &cfg.storage_root)
                    .map_err(|e| format!("cannot add uploads to archive: {e}"))?;
            }
            tar.finish()
                .map_err(|e| format!("cannot finish archive: {e}"))?;
        }
        let writer = encrypted
            .finish()
            .map_err(|e| format!("cannot finish encryption: {e}"))?;
        let file = writer
            .into_inner()
            .map_err(|e| format!("cannot flush archive: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("cannot sync archive: {e}"))?;
        drop(file);
        // The check unpacks the dump again: make room for it.
        fs::remove_file(&dump).map_err(|e| format!("cannot remove the staged dump: {e}"))?;
        check_archive(cfg, &partial, &staging, &passphrase)
            .map_err(|e| format!("{CHECK_FAILED}: {e}"))?;
        fs::rename(&partial, &final_path).map_err(|e| format!("cannot finalise archive: {e}"))?;
        let size_bytes = fs::metadata(&final_path).map(|m| m.len()).unwrap_or(0);
        Ok(BackupOutcome {
            archive: final_path,
            size_bytes,
        })
    })();
    let _ = fs::remove_dir_all(&staging);
    if result.is_err() {
        // Leave no half-written archive behind.
        for entry in fs::read_dir(&cfg.backup_dir)
            .into_iter()
            .flatten()
            .flatten()
        {
            if entry.path().extension().is_some_and(|e| e == "partial") {
                let _ = fs::remove_file(entry.path());
            }
        }
    } else {
        prune(&cfg.backup_dir, cfg.keep);
    }
    result
}

/// Read a finished archive back the way a restore would: decrypt it to the
/// last byte, find its manifest, and have `pg_restore` read the whole dump.
/// Everything but the database itself, so a backup that could not be
/// restored is never kept, nor counted as a success.
fn check_archive(
    cfg: &BackupConfig,
    archive: &Path,
    scratch: &Path,
    passphrase: &str,
) -> Result<(), String> {
    let dump = scratch.join("check.dump");
    let mut has_manifest = false;
    let mut tar = tar::Archive::new(decrypt(archive, passphrase)?);
    for entry in tar.entries().map_err(|e| format!("bad archive: {e}"))? {
        let mut entry = entry.map_err(|e| format!("bad archive: {e}"))?;
        let name = entry
            .path()
            .map_err(|e| format!("bad archive: {e}"))?
            .into_owned();
        let copied = if name == Path::new("manifest.json") {
            serde_json::from_reader::<_, Manifest>(&mut entry)
                .map_err(|e| format!("bad manifest: {e}"))?;
            has_manifest = true;
            Ok(0)
        } else if name == Path::new("db.dump") {
            File::create(&dump).and_then(|mut out| io::copy(&mut entry, &mut out))
        } else {
            io::copy(&mut entry, &mut io::sink())
        };
        copied.map_err(|e| format!("cannot read {}: {e}", name.display()))?;
    }
    // Past the last file: the encryption's own end mark, missing when cut.
    io::copy(&mut tar.into_inner(), &mut io::sink()).map_err(|e| format!("bad archive: {e}"))?;
    if !has_manifest || !dump.is_file() {
        return Err("the manifest or the database is missing".into());
    }
    let output = Command::new(cfg.pg_tool("pg_restore"))
        .arg("--file=/dev/null")
        .arg(&dump)
        .output()
        .map_err(|e| format!("cannot run pg_restore (set DEVOTION_PG_BIN_DIR?): {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "pg_restore refuses the database: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

/// Keep the `keep` newest archives, delete the rest.
fn prune(dir: &Path, keep: usize) {
    let archives = list_archives(dir);
    let excess = archives.len().saturating_sub(keep.max(1));
    for old in &archives[..excess] {
        if let Err(e) = fs::remove_file(old) {
            tracing::warn!(archive = %old.display(), error = %e, "could not prune old backup");
        }
    }
}

/// True when the last success is older than the configured interval.
pub fn is_due(cfg: &BackupConfig, status: &BackupStatus) -> bool {
    match status.last_success_at {
        None => true,
        Some(at) => Utc::now() - at >= chrono::Duration::hours(cfg.interval_hours as i64),
    }
}

/// Background loop: checks every ten minutes whether a backup is due.
/// A failed run is retried at the next check rather than waiting a full
/// interval, and each failure is logged and recorded in `status.json`.
pub fn spawn_scheduler(pool: PgPool, cfg: BackupConfig) {
    if cfg.passphrase.is_none() {
        tracing::warn!("DEVOTION_BACKUP_PASSPHRASE not set — automatic backups are OFF");
        return;
    }
    tracing::info!(
        dir = %cfg.backup_dir.display(),
        every_hours = cfg.interval_hours,
        keep = cfg.keep,
        "automatic backups enabled"
    );
    tokio::spawn(async move {
        // Let the server finish booting before the first dump.
        tokio::time::sleep(Duration::from_secs(60)).await;
        loop {
            if is_due(&cfg, &read_status(&cfg.backup_dir)) {
                let _ = run_backup(&pool, &cfg).await;
            }
            tokio::time::sleep(Duration::from_secs(600)).await;
        }
    });
}

#[derive(Debug)]
pub struct RestoreReport {
    pub created_at: DateTime<Utc>,
    pub file_count: u64,
    /// Set when the archive's HMAC key differs from the configured one:
    /// the value to put in `DEVOTION_TOKEN_HMAC_KEY`.
    pub hmac_key_to_install: Option<String>,
}

/// Restore an archive into the configured database and upload dir.
///
/// The server must be stopped: the permission graph and live-editing
/// state live in its memory. A database that already holds blocks, or an
/// upload dir that already holds files, is refused unless `force` is set;
/// with `force` the schema is dropped and the old uploads are moved
/// aside (never deleted).
pub async fn restore(
    cfg: &BackupConfig,
    archive: &Path,
    passphrase: &str,
    force: bool,
) -> Result<RestoreReport, String> {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&cfg.database_url)
        .await
        .map_err(|e| format!("cannot connect to the target database: {e}"))?;
    // A fresh install has run its migrations (and maybe created the
    // bootstrap user) but holds no blocks: that one is safe to replace.
    let has_table: bool = sqlx::query_scalar("SELECT to_regclass('public.blocks') IS NOT NULL")
        .fetch_one(&pool)
        .await
        .map_err(|e| format!("cannot inspect the target database: {e}"))?;
    let has_blocks = has_table
        && sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM blocks)")
            .fetch_one(&pool)
            .await
            .map_err(|e| format!("cannot inspect the target database: {e}"))?;
    let has_uploads = fs::read_dir(&cfg.storage_root).is_ok_and(|mut d| d.next().is_some());
    if (has_blocks || has_uploads) && !force {
        return Err(
            "the target installation already holds data; re-run with --force to replace it \
             (old uploads are moved aside, the database content is replaced)"
                .into(),
        );
    }

    let staging = std::env::temp_dir().join(format!("devotion-restore-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&staging).map_err(|e| format!("cannot create staging dir: {e}"))?;
    let result = async {
        let (archive, dest, pass) = (
            archive.to_path_buf(),
            staging.clone(),
            passphrase.to_string(),
        );
        let manifest = tokio::task::spawn_blocking(move || unpack(&archive, &dest, &pass))
            .await
            .map_err(|e| format!("unpack task panicked: {e}"))??;

        sqlx::query("DROP SCHEMA public CASCADE")
            .execute(&pool)
            .await
            .map_err(|e| format!("cannot reset the target schema: {e}"))?;
        sqlx::query("CREATE SCHEMA public")
            .execute(&pool)
            .await
            .map_err(|e| format!("cannot recreate the target schema: {e}"))?;
        pool.close().await;

        let output = Command::new(cfg.pg_tool("pg_restore"))
            .args([
                "--no-owner",
                "--no-privileges",
                "--exit-on-error",
                "--dbname",
            ])
            .arg(&cfg.database_url)
            .arg(staging.join("db.dump"))
            .output()
            .map_err(|e| format!("cannot run pg_restore (set DEVOTION_PG_BIN_DIR?): {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "pg_restore failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }

        if has_uploads {
            let aside = cfg.storage_root.with_file_name(format!(
                "uploads.pre-restore-{}",
                Utc::now().format("%Y%m%d-%H%M%S")
            ));
            fs::rename(&cfg.storage_root, &aside)
                .map_err(|e| format!("cannot move existing uploads aside: {e}"))?;
        }
        fs::create_dir_all(&cfg.storage_root)
            .map_err(|e| format!("cannot create upload dir: {e}"))?;
        let restored_uploads = staging.join("uploads");
        if restored_uploads.is_dir() {
            copy_dir(&restored_uploads, &cfg.storage_root)
                .map_err(|e| format!("cannot restore uploaded files: {e}"))?;
        }

        let archived_key = fs::read_to_string(staging.join("secrets/token_hmac_key")).ok();
        let hmac_key_to_install = match (&archived_key, &cfg.token_hmac_key) {
            (Some(archived), Some(current)) if archived == current => None,
            (Some(archived), _) => Some(archived.clone()),
            (None, _) => None,
        };
        Ok(RestoreReport {
            created_at: manifest.created_at,
            file_count: manifest.file_count,
            hmac_key_to_install,
        })
    }
    .await;
    let _ = fs::remove_dir_all(&staging);
    result
}

/// The archive's tar stream, decrypted as it is read.
fn decrypt(archive: &Path, passphrase: &str) -> Result<impl Read + use<>, String> {
    let file =
        File::open(archive).map_err(|e| format!("cannot open {}: {e}", archive.display()))?;
    let decryptor = age::Decryptor::new(BufReader::new(file))
        .map_err(|e| format!("not a Devotion backup: {e}"))?;
    let identity = age::scrypt::Identity::new(SecretString::from(passphrase.to_string()));
    decryptor
        .decrypt(std::iter::once(&identity as &dyn age::Identity))
        .map_err(|e| format!("cannot decrypt the backup (wrong passphrase?): {e}"))
}

fn unpack(archive: &Path, dest: &Path, passphrase: &str) -> Result<Manifest, String> {
    tar::Archive::new(decrypt(archive, passphrase)?)
        .unpack(dest)
        .map_err(|e| format!("corrupted backup archive: {e}"))?;
    let mut raw = String::new();
    File::open(dest.join("manifest.json"))
        .and_then(|mut f| f.read_to_string(&mut raw))
        .map_err(|e| format!("backup has no manifest: {e}"))?;
    let manifest: Manifest =
        serde_json::from_str(&raw).map_err(|e| format!("unreadable backup manifest: {e}"))?;
    if manifest.format_version > FORMAT_VERSION {
        return Err(format!(
            "backup format {} is newer than this server understands ({FORMAT_VERSION}); upgrade Devotion first",
            manifest.format_version
        ));
    }
    if !dest.join("db.dump").is_file() {
        return Err("backup has no database dump".into());
    }
    Ok(manifest)
}

fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            fs::create_dir_all(&target)?;
            copy_dir(&entry.path(), &target)?;
        } else {
            let mut src = File::open(entry.path())?;
            let mut dst = File::create(&target)?;
            io::copy(&mut src, &mut dst)?;
            dst.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prune_keeps_the_newest_archives() {
        let dir = std::env::temp_dir().join(format!("devotion-prune-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        for stamp in ["20260101-000000", "20260102-000000", "20260103-000000"] {
            fs::write(
                dir.join(format!("{ARCHIVE_PREFIX}{stamp}{ARCHIVE_SUFFIX}")),
                b"x",
            )
            .unwrap();
        }
        fs::write(dir.join("unrelated.txt"), b"x").unwrap();
        prune(&dir, 2);
        let left: Vec<String> = list_archives(&dir)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            left,
            vec![
                "devotion-20260102-000000.tar.age",
                "devotion-20260103-000000.tar.age"
            ]
        );
        assert!(dir.join("unrelated.txt").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn due_when_never_run_or_older_than_the_interval() {
        let cfg = BackupConfig::from_env("postgres://unused", None);
        assert!(is_due(&cfg, &BackupStatus::default()));
        let fresh = BackupStatus {
            last_success_at: Some(Utc::now()),
            ..Default::default()
        };
        assert!(!is_due(&cfg, &fresh));
        let stale = BackupStatus {
            last_success_at: Some(
                Utc::now() - chrono::Duration::hours(cfg.interval_hours as i64 + 1),
            ),
            ..Default::default()
        };
        assert!(is_due(&cfg, &stale));
    }
}
