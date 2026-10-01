//! platform/work-offline — the commands the webview calls for its vault
//! (`front/src/lib/offline/tauriVault.ts`). Values cross as base64:
//! they are sealed records, opaque here. Each command is allowed by
//! name in `capabilities/default.json`, and nothing else is.

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use tauri::State;

use crate::app_link::AppLinkInbox;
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
