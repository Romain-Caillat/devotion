// The commands the iOS side answers (ios/Sources/WebAuthPlugin.swift).
const COMMANDS: &[&str] = &["authenticate"];

fn main() {
    tauri_plugin::Builder::new(COMMANDS).ios_path("ios").build();
}
