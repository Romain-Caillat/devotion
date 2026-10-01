mod app_link;
mod commands;
pub mod vault;

use tauri::Manager;
use tauri_plugin_deep_link::DeepLinkExt;

/// The OS keychain service the app's secrets are filed under.
const KEYCHAIN_SERVICE: &str = "dev.devotion.app";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // access/enforce-encryption-tiers — `devotion://open/<kind>/<id>`
        // opens that page here (app_link.rs: navigate only, never act).
        .plugin(tauri_plugin_deep_link::init())
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            // platform/work-offline — the account vaults (SQLite) and
            // their cache keys (OS keychain).
            let dir = app.path().app_data_dir()?.join("vaults");
            app.manage(vault::VaultStore::new(
                dir,
                Box::new(vault::OsKeychain::new(KEYCHAIN_SERVICE)),
            ));
            // The link that launched the app (Windows, Linux), then the
            // ones that arrive while it runs (macOS and iOS deliver even
            // the launching link this way).
            app.manage(app_link::AppLinkInbox::default());
            if let Ok(Some(urls)) = app.deep_link().get_current() {
                app_link::receive(app.handle(), &urls);
            }
            let handle = app.handle().clone();
            app.deep_link()
                .on_open_url(move |event| app_link::receive(&handle, &event.urls()));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::vault_open,
            commands::vault_key,
            commands::vault_get,
            commands::vault_put,
            commands::vault_delete,
            commands::vault_list,
            commands::vault_clear,
            commands::vault_forget,
            commands::vault_usage,
            commands::session_token_get,
            commands::session_token_set,
            commands::app_link_take,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
