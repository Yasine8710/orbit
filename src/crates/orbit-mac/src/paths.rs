//! Known folders.
use std::path::PathBuf;

/// The user's home. Never a relative path: without one, the user's private temp folder.
fn home() -> PathBuf {
    std::env::home_dir()
        .filter(|h| h.is_absolute())
        .unwrap_or_else(std::env::temp_dir)
}

/// The user's Pictures folder. macOS translates only the name Finder shows, never the folder itself.
pub fn pictures() -> Option<PathBuf> {
    Some(home().join("Pictures"))
}

/// The portable zip is a Windows package; on macOS the app runs from any folder.
pub fn portable_data() -> Option<PathBuf> {
    None
}

/// Windows Store packages only.
pub fn packaged() -> bool {
    false
}

/// Base folder for settings (Windows: `%APPDATA%`): `~/Library/Application Support`.
pub fn roaming() -> PathBuf {
    home().join("Library/Application Support")
}

/// Base folder for the web view's own data (Windows: `%LOCALAPPDATA%`): the same folder, macOS has only one.
pub fn local() -> PathBuf {
    roaming()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_folders_are_absolute() {
        assert!(roaming().is_absolute() && local().is_absolute());
        assert!(pictures().is_some_and(|p| p.is_absolute()));
    }
}
