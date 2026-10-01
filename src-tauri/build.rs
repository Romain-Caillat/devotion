// platform/work-offline — declaring the app's commands makes Tauri
// generate one `allow-<command>` permission each and refuse any command
// a capability does not list (capabilities/default.json).
const COMMANDS: &[&str] = &[
    "vault_open",
    "vault_key",
    "vault_get",
    "vault_put",
    "vault_delete",
    "vault_list",
    "vault_clear",
    "vault_forget",
    "vault_usage",
    "session_token_get",
    "session_token_set",
    "app_link_take",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri-build");
}
