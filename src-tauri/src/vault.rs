//! platform/work-offline — the installed app's local vault.
//!
//! The web app keeps each account's vault in IndexedDB; here it is one
//! SQLite file per vault under the app's data directory, with the same
//! logical stores. Values arrive already sealed (AES-256-GCM, done in
//! the webview by the same code as the web build): this layer stores
//! opaque bytes by `(store, id)` and never sees a clear value.
//!
//! The cache key (`K_cache`) of each vault lives in the OS credential
//! store, never on disk next to the records: macOS / iOS Keychain,
//! Windows Credential Manager, Linux Secret Service. Android has no
//! backend in the `keyring` crate: there, opening a vault fails and the
//! app keeps its vault in memory only (TODO: Android Keystore).
//!
//! The refresh token of the installed app lives in the same credential
//! store: its cookie cannot reach the server from the app's pages.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};

/// The logical stores of a vault (front `STORE_NAMES`), plus
/// `accounts` for the unencrypted last-account record.
pub const STORES: &[&str] = &[
    "blocks",
    "queries",
    "live_docs",
    "outbox",
    "kept",
    "meta",
    "accounts",
];

/// A secret kept outside the vault files (the OS credential store).
pub trait SecretStore: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<String>, String>;
    fn set(&self, name: &str, value: &str) -> Result<(), String>;
    fn delete(&self, name: &str) -> Result<(), String>;
}

const CACHE_KEY_LEN: usize = 32;
const REFRESH_TOKEN_SECRET: &str = "refresh-token";

fn cache_key_secret(vault: &str) -> String {
    format!("cache-key/{vault}")
}

/// Vault names come from the webview: an account id, `device-<id>`, or
/// `__meta`. Nothing that could leave the vault directory.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn check(name: &str, store: Option<&str>) -> Result<(), String> {
    if !valid_name(name) {
        return Err("invalid vault name".into());
    }
    if let Some(s) = store {
        if !STORES.contains(&s) {
            return Err("unknown store".into());
        }
    }
    Ok(())
}

fn db_err(e: rusqlite::Error) -> String {
    format!("vault storage: {e}")
}

pub struct VaultStore {
    dir: PathBuf,
    secrets: Box<dyn SecretStore>,
    conns: Mutex<HashMap<String, Connection>>,
    /// Held across a cache key's get-or-create: two openings racing on
    /// a first start must end with the same key (the second would
    /// otherwise replace it, and what the first sealed would be lost).
    key_lock: Mutex<()>,
}

impl VaultStore {
    pub fn new(dir: PathBuf, secrets: Box<dyn SecretStore>) -> Self {
        Self {
            dir,
            secrets,
            conns: Mutex::new(HashMap::new()),
            key_lock: Mutex::new(()),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.sqlite"))
    }

    /// Only `open` creates a vault file (`create`). Any other command on
    /// a vault that is not there fails: a write still queued when the
    /// vault was forgotten must not bring the file back.
    fn with_conn<R>(
        &self,
        name: &str,
        create: bool,
        f: impl FnOnce(&Connection) -> rusqlite::Result<R>,
    ) -> Result<R, String> {
        let mut conns = self.conns.lock().map_err(|_| "vault lock poisoned")?;
        if !conns.contains_key(name) {
            if !create && !self.path(name).exists() {
                return Err("vault not open".into());
            }
            std::fs::create_dir_all(&self.dir).map_err(|e| format!("vault directory: {e}"))?;
            let conn = Connection::open(self.path(name)).map_err(db_err)?;
            conn.execute_batch(
                "PRAGMA journal_mode = WAL;
                 PRAGMA synchronous = NORMAL;
                 CREATE TABLE IF NOT EXISTS records (
                     store TEXT NOT NULL,
                     id    TEXT NOT NULL,
                     value BLOB NOT NULL,
                     PRIMARY KEY (store, id)
                 ) WITHOUT ROWID;",
            )
            .map_err(db_err)?;
            conns.insert(name.to_string(), conn);
        }
        f(conns.get(name).expect("inserted above")).map_err(db_err)
    }

    /// Open (or create) the vault's file.
    pub fn open(&self, name: &str) -> Result<(), String> {
        check(name, None)?;
        self.with_conn(name, true, |_| Ok(()))
    }

    pub fn get(&self, name: &str, store: &str, id: &str) -> Result<Option<Vec<u8>>, String> {
        check(name, Some(store))?;
        self.with_conn(name, false, |c| {
            c.query_row(
                "SELECT value FROM records WHERE store = ?1 AND id = ?2",
                params![store, id],
                |row| row.get(0),
            )
            .optional()
        })
    }

    pub fn put(&self, name: &str, store: &str, id: &str, value: &[u8]) -> Result<(), String> {
        check(name, Some(store))?;
        self.with_conn(name, false, |c| {
            c.execute(
                "INSERT INTO records (store, id, value) VALUES (?1, ?2, ?3)
                 ON CONFLICT (store, id) DO UPDATE SET value = excluded.value",
                params![store, id, value],
            )
            .map(|_| ())
        })
    }

    pub fn delete(&self, name: &str, store: &str, id: &str) -> Result<(), String> {
        check(name, Some(store))?;
        self.with_conn(name, false, |c| {
            c.execute(
                "DELETE FROM records WHERE store = ?1 AND id = ?2",
                params![store, id],
            )
            .map(|_| ())
        })
    }

    pub fn list(&self, name: &str, store: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
        check(name, Some(store))?;
        self.with_conn(name, false, |c| {
            let mut stmt =
                c.prepare("SELECT id, value FROM records WHERE store = ?1 ORDER BY id")?;
            let rows = stmt.query_map(params![store], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect()
        })
    }

    /// Empty these stores, in one transaction.
    pub fn clear(&self, name: &str, stores: &[String]) -> Result<(), String> {
        check(name, None)?;
        for s in stores {
            check(name, Some(s))?;
        }
        self.with_conn(name, false, |c| {
            let tx = c.unchecked_transaction()?;
            for s in stores {
                tx.execute("DELETE FROM records WHERE store = ?1", params![s])?;
            }
            tx.commit()
        })
    }

    /// The vault's cache key: the one in the credential store, or a new
    /// random one stored there first.
    pub fn cache_key(&self, name: &str) -> Result<Vec<u8>, String> {
        use base64::Engine as _;
        check(name, None)?;
        let b64 = base64::engine::general_purpose::STANDARD;
        let secret = cache_key_secret(name);
        let _guard = self.key_lock.lock().map_err(|_| "vault lock poisoned")?;
        if let Some(stored) = self.secrets.get(&secret)? {
            if let Ok(bytes) = b64.decode(stored.as_bytes()) {
                if bytes.len() == CACHE_KEY_LEN {
                    return Ok(bytes);
                }
            }
            // Unreadable: a new key. Records sealed under the old one read
            // as absent, like on the web.
        }
        let mut key = vec![0u8; CACHE_KEY_LEN];
        getrandom::getrandom(&mut key).map_err(|e| format!("random: {e}"))?;
        self.secrets.set(&secret, &b64.encode(&key))?;
        Ok(key)
    }

    /// Drop the vault for good: its file and its cache key.
    pub fn forget(&self, name: &str) -> Result<(), String> {
        check(name, None)?;
        let _guard = self.key_lock.lock().map_err(|_| "vault lock poisoned")?;
        // Held while the file goes, so no command reopens it meanwhile.
        let mut conns = self.conns.lock().map_err(|_| "vault lock poisoned")?;
        conns.remove(name);
        let path = self.path(name);
        for suffix in ["", "-wal", "-shm"] {
            let p = PathBuf::from(format!("{}{suffix}", path.display()));
            match std::fs::remove_file(&p) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("vault file: {e}")),
            }
        }
        self.secrets.delete(&cache_key_secret(name))
    }

    /// Bytes the vault files take on disk.
    pub fn usage(&self) -> u64 {
        dir_size(&self.dir)
    }

    pub fn refresh_token(&self) -> Result<Option<String>, String> {
        self.secrets.get(REFRESH_TOKEN_SECRET)
    }

    pub fn set_refresh_token(&self, token: Option<&str>) -> Result<(), String> {
        match token {
            Some(t) if !t.is_empty() => self.secrets.set(REFRESH_TOKEN_SECRET, t),
            _ => self.secrets.delete(REFRESH_TOKEN_SECRET),
        }
    }
}

fn dir_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter_map(|e| e.metadata().ok())
                .filter(|m| m.is_file())
                .map(|m| m.len())
                .sum()
        })
        .unwrap_or(0)
}

// ----- the OS credential store -----

#[cfg(not(target_os = "android"))]
pub struct OsKeychain {
    service: String,
}

#[cfg(not(target_os = "android"))]
impl OsKeychain {
    pub fn new(service: &str) -> Self {
        Self {
            service: service.to_string(),
        }
    }

    fn entry(&self, name: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(&self.service, name).map_err(|e| format!("keychain: {e}"))
    }
}

#[cfg(not(target_os = "android"))]
impl SecretStore for OsKeychain {
    fn get(&self, name: &str) -> Result<Option<String>, String> {
        match self.entry(name)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(format!("keychain: {e}")),
        }
    }

    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        self.entry(name)?
            .set_password(value)
            .map_err(|e| format!("keychain: {e}"))
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(format!("keychain: {e}")),
        }
    }
}

/// TODO(platform/work-offline): Android Keystore. The `keyring` crate
/// has no Android backend (it would fall back to a store that forgets
/// everything on exit), so every secret operation fails here and the
/// webview keeps the vault in memory only.
#[cfg(target_os = "android")]
pub struct OsKeychain;

#[cfg(target_os = "android")]
impl OsKeychain {
    pub fn new(_service: &str) -> Self {
        Self
    }
}

#[cfg(target_os = "android")]
impl SecretStore for OsKeychain {
    fn get(&self, _name: &str) -> Result<Option<String>, String> {
        Err("no keychain on Android yet".into())
    }
    fn set(&self, _name: &str, _value: &str) -> Result<(), String> {
        Err("no keychain on Android yet".into())
    }
    fn delete(&self, _name: &str) -> Result<(), String> {
        Err("no keychain on Android yet".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct MemorySecrets(Mutex<HashMap<String, String>>);

    impl SecretStore for std::sync::Arc<MemorySecrets> {
        fn get(&self, name: &str) -> Result<Option<String>, String> {
            Ok(self.0.lock().unwrap().get(name).cloned())
        }
        fn set(&self, name: &str, value: &str) -> Result<(), String> {
            self.0.lock().unwrap().insert(name.into(), value.into());
            Ok(())
        }
        fn delete(&self, name: &str) -> Result<(), String> {
            self.0.lock().unwrap().remove(name);
            Ok(())
        }
    }

    fn store() -> (tempfile::TempDir, VaultStore, std::sync::Arc<MemorySecrets>) {
        let dir = tempfile::tempdir().unwrap();
        let secrets = std::sync::Arc::new(MemorySecrets::default());
        let vault = VaultStore::new(dir.path().join("vaults"), Box::new(secrets.clone()));
        vault.open(USER).unwrap();
        (dir, vault, secrets)
    }

    const USER: &str = "3f2b8c1e-0000-4000-8000-000000000001";

    #[test]
    fn put_get_list_delete_round_trip() {
        let (_d, v, _) = store();
        v.put(USER, "blocks", "b1", b"sealed-1").unwrap();
        v.put(USER, "blocks", "b2", b"sealed-2").unwrap();
        v.put(USER, "blocks", "b1", b"sealed-1-bis").unwrap();
        v.put(USER, "outbox", "1", b"op").unwrap();
        assert_eq!(
            v.get(USER, "blocks", "b1").unwrap().as_deref(),
            Some(&b"sealed-1-bis"[..])
        );
        assert_eq!(v.get(USER, "blocks", "nope").unwrap(), None);
        let listed = v.list(USER, "blocks").unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[1], ("b2".to_string(), b"sealed-2".to_vec()));
        v.delete(USER, "blocks", "b1").unwrap();
        assert_eq!(v.list(USER, "blocks").unwrap().len(), 1);
        assert_eq!(v.list(USER, "outbox").unwrap().len(), 1);
    }

    #[test]
    fn clear_empties_only_the_named_stores() {
        let (_d, v, _) = store();
        for s in ["blocks", "queries", "meta", "outbox", "kept", "live_docs"] {
            v.put(USER, s, "x", b"v").unwrap();
        }
        v.clear(USER, &["blocks".into(), "queries".into(), "meta".into()])
            .unwrap();
        for s in ["blocks", "queries", "meta"] {
            assert!(v.list(USER, s).unwrap().is_empty(), "{s} cleared");
        }
        for s in ["outbox", "kept", "live_docs"] {
            assert_eq!(v.list(USER, s).unwrap().len(), 1, "{s} kept");
        }
    }

    #[test]
    fn records_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = std::sync::Arc::new(MemorySecrets::default());
        let path = dir.path().join("vaults");
        let key = {
            let v = VaultStore::new(path.clone(), Box::new(secrets.clone()));
            v.open(USER).unwrap();
            v.put(USER, "outbox", "1", b"op").unwrap();
            v.cache_key(USER).unwrap()
        };
        let v = VaultStore::new(path, Box::new(secrets));
        assert_eq!(
            v.get(USER, "outbox", "1").unwrap().as_deref(),
            Some(&b"op"[..])
        );
        assert_eq!(v.cache_key(USER).unwrap(), key);
    }

    #[test]
    fn two_accounts_never_share_records_or_keys() {
        let (_d, v, _) = store();
        let other = "3f2b8c1e-0000-4000-8000-000000000002";
        v.put(USER, "blocks", "b", b"mine").unwrap();
        v.open(other).unwrap();
        assert_eq!(v.get(other, "blocks", "b").unwrap(), None);
        assert_ne!(v.cache_key(USER).unwrap(), v.cache_key(other).unwrap());
    }

    #[test]
    fn cache_key_is_32_random_bytes_kept_in_the_secret_store_only() {
        let (dir, v, secrets) = store();
        let key = v.cache_key(USER).unwrap();
        assert_eq!(key.len(), 32);
        assert_eq!(v.cache_key(USER).unwrap(), key, "stable");
        assert!(secrets
            .0
            .lock()
            .unwrap()
            .contains_key(&format!("cache-key/{USER}")));
        v.put(USER, "blocks", "b", b"x").unwrap();
        // The key never lands in the vault directory.
        let needle = {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD.encode(&key)
        };
        for entry in std::fs::read_dir(dir.path().join("vaults")).unwrap() {
            let bytes = std::fs::read(entry.unwrap().path()).unwrap();
            assert!(!bytes.windows(key.len()).any(|w| w == key.as_slice()));
            assert!(!bytes.windows(needle.len()).any(|w| w == needle.as_bytes()));
        }
    }

    #[test]
    fn forget_drops_the_file_and_the_key() {
        let (dir, v, secrets) = store();
        v.put(USER, "outbox", "1", b"op").unwrap();
        let key = v.cache_key(USER).unwrap();
        v.forget(USER).unwrap();
        assert!(!dir
            .path()
            .join("vaults")
            .join(format!("{USER}.sqlite"))
            .exists());
        assert!(secrets.0.lock().unwrap().is_empty());
        // A write still queued when it was forgotten does not bring it back.
        assert!(v.put(USER, "outbox", "2", b"late").is_err());
        assert!(v.get(USER, "outbox", "1").is_err());
        assert!(!dir
            .path()
            .join("vaults")
            .join(format!("{USER}.sqlite"))
            .exists());
        // Opened again, it starts empty under a new key.
        v.open(USER).unwrap();
        assert_eq!(v.get(USER, "outbox", "1").unwrap(), None);
        assert_ne!(v.cache_key(USER).unwrap(), key);
        // Forgetting what is not there is fine.
        v.forget("device-x").unwrap();
    }

    #[test]
    fn only_open_creates_a_vault() {
        let (dir, v, _) = store();
        assert!(v.put("device-new", "blocks", "a", b"x").is_err());
        assert!(!dir.path().join("vaults").join("device-new.sqlite").exists());
    }

    #[test]
    fn racing_first_openings_end_with_one_key() {
        let (_d, v, _) = store();
        let v = std::sync::Arc::new(v);
        let keys: Vec<Vec<u8>> = (0..8)
            .map(|_| {
                let v = v.clone();
                std::thread::spawn(move || v.cache_key("3f2b8c1e-race").unwrap())
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect();
        assert!(keys.windows(2).all(|w| w[0] == w[1]));
        assert_eq!(v.cache_key("3f2b8c1e-race").unwrap(), keys[0]);
    }

    #[test]
    fn names_and_stores_are_checked() {
        let (_d, v, _) = store();
        assert!(v.put("../escape", "blocks", "a", b"x").is_err());
        assert!(v.put("a/b", "blocks", "a", b"x").is_err());
        assert!(v.put("", "blocks", "a", b"x").is_err());
        assert!(v.put(USER, "users", "a", b"x").is_err());
        assert!(v.clear(USER, &["sqlite_master".into()]).is_err());
        assert!(v.open("__meta").is_ok());
        assert!(v.open("device-3f2b8c1e").is_ok());
    }

    #[test]
    fn refresh_token_is_set_and_cleared() {
        let (_d, v, _) = store();
        assert_eq!(v.refresh_token().unwrap(), None);
        v.set_refresh_token(Some("tok")).unwrap();
        assert_eq!(v.refresh_token().unwrap().as_deref(), Some("tok"));
        v.set_refresh_token(None).unwrap();
        assert_eq!(v.refresh_token().unwrap(), None);
    }

    #[test]
    fn usage_counts_the_vault_files() {
        let (_d, v, _) = store();
        let empty = v.usage();
        v.put(USER, "blocks", "b", &[7u8; 4096]).unwrap();
        assert!(v.usage() >= empty + 4096);
    }
}
