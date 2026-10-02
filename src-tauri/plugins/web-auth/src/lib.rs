//! access/sign-in-from-app — the system sign-in sheet for the iOS app.
//!
//! The app's own page is not on the server's domain, so iOS refuses the
//! passkeys bound to that domain there. `authenticate` opens the server's
//! `/app-sign-in` page in an `ASWebAuthenticationSession` (the system
//! sheet: Safari's engine, the real domain, the iCloud passkeys), and
//! answers with the address the page sends the app back to, once it
//! uses the given scheme. Ephemeral: the sheet shares no cookie with
//! Safari. Nothing else: no general browser, no link handling.
//!
//! On other platforms the plugin registers nothing; the front only calls
//! it in the iPhone and iPad app.

use tauri::plugin::{Builder, TauriPlugin};
use tauri::Runtime;

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_web_auth);

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("web-auth")
        .setup(|_app, _api| {
            #[cfg(target_os = "ios")]
            _api.register_ios_plugin(init_plugin_web_auth)?;
            Ok(())
        })
        .build()
}
