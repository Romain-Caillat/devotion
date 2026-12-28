mod app_link;
mod commands;
#[cfg(target_os = "macos")]
mod security_key;
mod touch_id;
pub mod vault;

use tauri::Manager;
use tauri_plugin_deep_link::DeepLinkExt;

/// The OS keychain service the app's secrets are filed under.
const KEYCHAIN_SERVICE: &str = "dev.devotion.app";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // First plugin, as it requires: on Windows and Linux every devotion://
    // link starts a new process. That process hands its arguments to the
    // running app (the `deep-link` feature delivers the link to
    // `on_open_url` below) and exits, so one app only ever runs on the
    // local vault and its session. A second launch without a link just
    // brings the window forward.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
    }));
    builder
        // access/enforce-encryption-tiers — `devotion://open/<kind>/<id>`
        // opens that page here (app_link.rs: navigate only, never act).
        .plugin(tauri_plugin_deep_link::init())
        // access/sign-in-from-app — the iPhone app signs in with a
        // passkey through the system sheet (plugins/web-auth).
        .plugin(tauri_plugin_web_auth::init())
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
            // ones that arrive while it runs: macOS, iOS and Android
            // deliver them (even the launching one) here; on Windows and
            // Linux the single-instance plugin forwards a second launch's
            // link here.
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
            commands::security_key_assert,
            commands::touch_id_has,
            commands::touch_id_seal,
            commands::touch_id_open,
            commands::touch_id_forget,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
