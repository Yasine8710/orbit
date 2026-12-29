//! API keys in the user's login Keychain: encrypted, unlocked at login, the same protection DPAPI gives on Windows. One item
//! per provider (service `orbit-rs`, account = provider id). Nothing is ever written in plain text.
//! macOS ties an item to the signature of the app that saved it: a build without a Developer ID asks the user again after an update.
use security_framework::item::{ItemClass, ItemSearchOptions};
use security_framework::passwords::{
    delete_generic_password, generic_password, set_generic_password, PasswordOptions,
};
use std::path::PathBuf;

const SERVICE: &str = "orbit-rs";

pub struct Secrets {
    /// Orbit-RS data folder (kept for the same shape as Windows; keys are not stored there on macOS).
    pub dir: PathBuf,
    /// Orbit's data folder (read only), if present. Orbit 0.0.18 never ran on macOS, so there is nothing to import.
    pub orbit_dir: Option<PathBuf>,
}

impl Secrets {
    pub fn get(&self, provider: &str) -> Option<String> {
        let key =
            generic_password(PasswordOptions::new_generic_password(SERVICE, provider)).ok()?;
        String::from_utf8(key).ok().filter(|k| !k.is_empty())
    }

    /// Looks for the item without reading the key, so macOS never has to ask the user.
    pub fn has(&self, provider: &str) -> bool {
        ItemSearchOptions::new()
            .class(ItemClass::generic_password())
            .service(SERVICE)
            .account(provider)
            .load_attributes(true)
            .search()
            .is_ok_and(|found| !found.is_empty())
    }

    pub fn set(&self, provider: &str, key: &str) -> Result<(), String> {
        set_generic_password(SERVICE, provider, key.as_bytes())
            .map_err(|_| "Secure storage is unavailable on this system.".to_string())
    }

    pub fn clear(&self, provider: &str) {
        let _ = delete_generic_password(SERVICE, provider);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keychain_round_trip_and_clear() {
        let s = Secrets {
            dir: PathBuf::new(),
            orbit_dir: None,
        };
        let id = format!("test-{}", std::process::id());
        assert!(s.get(&id).is_none() && !s.has(&id));
        s.set(&id, "key-1").unwrap();
        s.set(&id, "key-2").unwrap();
        assert!(s.has(&id));
        assert_eq!(s.get(&id).as_deref(), Some("key-2"));
        s.clear(&id);
        assert!(!s.has(&id));
    }
}
