//! Embeds the release build of the app (and Orbit's icon) into the installer. A debug build without it still compiles (an empty
//! payload), so `cargo build --workspace` keeps working; a Windows release build without it fails.
use std::path::PathBuf;

fn main() {
    // The installer shows Orbit's icon too.
    println!("cargo:rerun-if-changed=../../ui/assets/icon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../../ui/assets/icon.ico")
        .compile()
        .expect("embed the setup icon");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("orbit.exe");
    // A shared CARGO_TARGET_DIR holds the app instead of the workspace's own target folder (#143).
    println!("cargo:rerun-if-env-changed=CARGO_TARGET_DIR");
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../target")
        });
    let app = target.join("release/orbit.exe");
    println!("cargo:rerun-if-changed={}", app.display());
    if std::fs::copy(&app, &out).is_err() {
        // A release installer without the app can't install anything, so it must not build.
        let windows_release = std::env::var("PROFILE").as_deref() == Ok("release")
            && std::env::var("CARGO_CFG_WINDOWS").is_ok();
        if windows_release {
            panic!(
                "{} not found: run `cargo build --release -p orbit-app` first (same CARGO_TARGET_DIR)",
                app.display()
            );
        }
        std::fs::write(&out, []).unwrap();
    }
}
