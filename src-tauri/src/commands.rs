//! platform/work-offline — the commands the webview calls for its vault
//! (`front/src/lib/offline/tauriVault.ts`). Values cross as base64:
//! they are sealed records, opaque here. Each command is allowed by
//! name in `capabilities/default.json`, and nothing else is.

use base64::engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64URL};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::app_link::AppLinkInbox;
use crate::touch_id;
use crate::vault::VaultStore;

type Res<T> = Result<T, String>;

fn decode(value: &str) -> Res<Vec<u8>> {
    B64.decode(value.as_bytes())
        .map_err(|_| "value is not base64".to_string())
}

#[tauri::command]
pub async fn vault_open(vault: State<'_, VaultStore>, name: String) -> Res<()> {
    vault.open(&name)
}

/// The vault's cache key (base64), created in the OS keychain on first use.
#[tauri::command]
pub async fn vault_key(vault: State<'_, VaultStore>, name: String) -> Res<String> {
    vault.cache_key(&name).map(|k| B64.encode(k))
}

#[tauri::command]
pub async fn vault_get(
    vault: State<'_, VaultStore>,
    name: String,
    store: String,
    id: String,
) -> Res<Option<String>> {
    Ok(vault.get(&name, &store, &id)?.map(|v| B64.encode(v)))
}

#[tauri::command]
pub async fn vault_put(
    vault: State<'_, VaultStore>,
    name: String,
    store: String,
    id: String,
    value: String,
) -> Res<()> {
    vault.put(&name, &store, &id, &decode(&value)?)
}

#[tauri::command]
pub async fn vault_delete(
    vault: State<'_, VaultStore>,
    name: String,
    store: String,
    id: String,
) -> Res<()> {
    vault.delete(&name, &store, &id)
}

#[tauri::command]
pub async fn vault_list(
    vault: State<'_, VaultStore>,
    name: String,
    store: String,
) -> Res<Vec<(String, String)>> {
    Ok(vault
        .list(&name, &store)?
        .into_iter()
        .map(|(id, v)| (id, B64.encode(v)))
        .collect())
}

#[tauri::command]
pub async fn vault_clear(
    vault: State<'_, VaultStore>,
    name: String,
    stores: Vec<String>,
) -> Res<()> {
    vault.clear(&name, &stores)
}

#[tauri::command]
pub async fn vault_forget(vault: State<'_, VaultStore>, name: String) -> Res<()> {
    vault.forget(&name)
}

#[tauri::command]
pub async fn vault_usage(vault: State<'_, VaultStore>) -> Res<u64> {
    Ok(vault.usage())
}

#[tauri::command]
pub async fn session_token_get(vault: State<'_, VaultStore>) -> Res<Option<String>> {
    vault.refresh_token()
}

#[tauri::command]
pub async fn session_token_set(vault: State<'_, VaultStore>, token: Option<String>) -> Res<()> {
    vault.set_refresh_token(token.as_deref())
}

/// access/enforce-encryption-tiers — the page a `devotion://` link asked
/// for (already validated, see `app_link.rs`), handed out once.
#[tauri::command]
pub async fn app_link_take(inbox: State<'_, AppLinkInbox>) -> Res<Option<String>> {
    Ok(inbox.take())
}

/// The unlock commands speak base64url, like the WebAuthn JSON.
fn decode_url(value: &str) -> Res<Vec<u8>> {
    B64URL
        .decode(value.as_bytes())
        .map_err(|_| "value is not base64url".to_string())
}

/// Work that waits for a finger must not hold an async worker.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())?
}

/// A passkey that may answer (base64url), with its already hashed PRF salts.
#[derive(Deserialize)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct AskedCredential {
    id: String,
    salts: Vec<String>,
}

/// What the YubiKey answered (base64url).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityKeyAnswer {
    credential_id: String,
    authenticator_data: String,
    signature: String,
    user_handle: String,
    outputs: Vec<String>,
}

/// access/unlock-in-installed-app — a passkey answer from the YubiKey
/// plugged into this Mac.
#[tauri::command]
pub async fn security_key_assert(
    rp_id: String,
    client_data: String,
    credentials: Vec<AskedCredential>,
    pin: String,
) -> Res<SecurityKeyAnswer> {
    #[cfg(target_os = "macos")]
    {
        use crate::security_key::{assert, Credential};
        let client_data = decode_url(&client_data)?;
        let credentials = credentials
            .into_iter()
            .map(|c| {
                let salts = c
                    .salts
                    .iter()
                    .map(|s| {
                        <[u8; 32]>::try_from(decode_url(s)?)
                            .map_err(|_| "a salt is 32 bytes".to_string())
                    })
                    .collect::<Res<Vec<_>>>()?;
                Ok(Credential {
                    id: decode_url(&c.id)?,
                    salts,
                })
            })
            .collect::<Res<Vec<_>>>()?;
        let answer = blocking(move || assert(&rp_id, &client_data, &credentials, &pin)).await?;
        Ok(SecurityKeyAnswer {
            credential_id: B64URL.encode(answer.credential_id),
            authenticator_data: B64URL.encode(answer.authenticator_data),
            signature: B64URL.encode(answer.signature),
            user_handle: B64URL.encode(answer.user_handle),
            outputs: answer.outputs.iter().map(|o| B64URL.encode(o)).collect(),
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (rp_id, client_data, credentials, pin);
        Err("YUBIKEY_NOT_FOUND".into())
    }
}

fn touch_id_dir(app: &AppHandle) -> Res<std::path::PathBuf> {
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(data.join("touch-id"))
}

/// Whether this device holds a Touch ID or Face ID copy of the key `key_id`.
#[tauri::command]
pub async fn touch_id_has(app: AppHandle, key_id: String) -> Res<bool> {
    touch_id::has(&touch_id_dir(&app)?, &key_id)
}

#[tauri::command]
pub async fn touch_id_seal(app: AppHandle, key_id: String, key: String) -> Res<()> {
    let (dir, key) = (touch_id_dir(&app)?, decode_url(&key)?);
    blocking(move || touch_id::seal(&dir, &key_id, &key)).await
}

/// The key `key_id` (base64url), after a fingerprint or a face.
#[tauri::command]
pub async fn touch_id_open(app: AppHandle, key_id: String, reason: String) -> Res<String> {
    let dir = touch_id_dir(&app)?;
    blocking(move || touch_id::open(&dir, &key_id, &reason).map(|k| B64URL.encode(k))).await
}

#[tauri::command]
pub async fn touch_id_forget(app: AppHandle, key_id: String) -> Res<()> {
    touch_id::forget(&touch_id_dir(&app)?, &key_id)
}
