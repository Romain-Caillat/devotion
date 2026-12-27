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
    "security_key_assert",
    "touch_id_has",
    "touch_id_seal",
    "touch_id_open",
    "touch_id_forget",
];

/// Compiles swift/touch-id.swift (Touch ID, and Face ID on the iPhone) into
/// a static library and links it with the system's Swift runtime. `swiftc`
/// directly: one file, no package.
fn link_touch_id(ios: bool) {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    let target = std::env::var("TARGET").expect("TARGET");
    let simulator = ios && (target.ends_with("-sim") || target.starts_with("x86_64"));
    let sdk = match (ios, simulator) {
        (false, _) => "macosx",
        (true, false) => "iphoneos",
        (true, true) => "iphonesimulator",
    };
    let xcrun = |args: &[&str]| -> String {
        let out = Command::new("xcrun")
            .args(["--sdk", sdk])
            .args(args)
            .output()
            .expect("xcrun: install the Xcode command line tools");
        assert!(
            out.status.success(),
            "xcrun {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };

    let source = "swift/touch-id.swift";
    println!("cargo:rerun-if-changed={source}");
    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR");
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        _ => "x86_64",
    };
    // Same versions as `minimumSystemVersion` in tauri.conf.json.
    let target = match (ios, simulator) {
        (false, _) => format!("{arch}-apple-macos11.0"),
        (true, false) => format!("{arch}-apple-ios15.0"),
        (true, true) => format!("{arch}-apple-ios15.0-simulator"),
    };
    let lib = Path::new(&out_dir).join("libdevotion_touch_id.a");
    xcrun(&[
        "swiftc",
        "-emit-library",
        "-static",
        "-parse-as-library",
        "-O",
        "-module-name",
        "DevotionTouchId",
        "-target",
        &target,
        source,
        "-o",
        lib.to_str().expect("OUT_DIR is not UTF-8"),
    ]);
    println!("cargo:rustc-link-search=native={out_dir}");
    println!("cargo:rustc-link-lib=static=devotion_touch_id");
    // Where the libraries the object file names by itself are found: the
    // system's, then the compiler's own compatibility ones.
    println!(
        "cargo:rustc-link-search=native={}/usr/lib/swift",
        xcrun(&["--show-sdk-path"])
    );
    let swiftc = PathBuf::from(xcrun(&["--find", "swiftc"]));
    if let Some(usr) = swiftc.parent().and_then(Path::parent) {
        println!(
            "cargo:rustc-link-search=native={}",
            usr.join("lib/swift").join(sdk).display()
        );
    }
}

fn main() {
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => link_touch_id(false),
        Ok("ios") => link_touch_id(true),
        _ => {}
    }
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri-build");
}
