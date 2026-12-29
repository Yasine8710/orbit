//! Start at login: the app itself as a login item (`SMAppService`, macOS 13), listed in System Settings > General > Login Items.
//! Nothing is registered without the user turning it on.
use objc2_service_management::{SMAppService, SMAppServiceStatus as Status};
use std::path::Path;

/// Registers or removes the login item. Returns false if macOS refused, also when the user switched it off in System
/// Settings: only they can switch it on again there.
pub fn set(enabled: bool) -> bool {
    objc2::rc::autoreleasepool(|_| {
        // SAFETY: SMAppService's own calls on the main-app object it returned; no pointer is passed in.
        unsafe {
            let item = SMAppService::mainAppService();
            // Registering twice, or removing what is not there, is an error for macOS but fine here.
            match (enabled, item.status()) {
                (true, Status::Enabled) => true,
                (true, _) => item.registerAndReturnError().is_ok(),
                (false, Status::NotRegistered | Status::NotFound) => true,
                (false, _) => item.unregisterAndReturnError().is_ok(),
            }
        }
    })
}

/// A development build must never register itself, and neither must a copy started from the disk image or from the random
/// read-only folder macOS runs a quarantined download in: both paths are gone at the next login.
pub fn is_installed_build() -> bool {
    std::env::current_exe().is_ok_and(|p| installed_path(&p))
}

fn installed_path(exe: &Path) -> bool {
    let has = |name: &str| exe.components().any(|c| c.as_os_str() == name);
    let in_bundle = exe.parent().is_some_and(|d| d.ends_with("Contents/MacOS"));
    in_bundle && !has("target") && !has("AppTranslocation") && !exe.starts_with("/Volumes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_bundle_in_a_lasting_place_is_installed() {
        let ok = |p: &str| installed_path(Path::new(p));
        assert!(ok("/Applications/Orbit.app/Contents/MacOS/orbit"));
        assert!(ok("/Users/u/Applications/Orbit.app/Contents/MacOS/orbit"));
        assert!(!ok("/Users/u/orbit/src/target/release/orbit"));
        assert!(!ok("/Users/u/src/target/Orbit.app/Contents/MacOS/orbit"));
        assert!(!ok("/Volumes/Orbit/Orbit.app/Contents/MacOS/orbit"));
        assert!(!ok(
            "/private/var/folders/a/b/X/AppTranslocation/1-2/d/Orbit.app/Contents/MacOS/orbit"
        ));
        assert!(!ok("/usr/local/bin/orbit"));
    }
}
