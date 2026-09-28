mod commands;
pub mod vault;

use tauri::Manager;

/// The OS keychain service the app's secrets are filed under.
const KEYCHAIN_SERVICE: &str = "dev.devotion.app";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
