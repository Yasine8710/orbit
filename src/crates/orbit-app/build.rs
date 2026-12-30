//! Puts Orbit's icon inside orbit.exe. Windows takes the taskbar, Start menu and Explorer icon from the exe (#103):
//! the window icon alone left a blank button when Orbit was started from its shortcut.
fn main() {
    println!("cargo:rerun-if-changed=../../ui/assets/icon.ico");
    // The target decides, not this machine: a Mac build can be type-checked from Windows. `winresource` itself exists
    // only when building on Windows.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("../../ui/assets/icon.ico")
            .compile()
            .expect("embed the app icon");
    }
}
