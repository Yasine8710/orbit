//! What Orbit says when macOS has not given it a permission. English is the translation key (`data/i18n/mac.json`).
//! The microphone keeps the message every system shares: `voice.rs` in orbit-app says it and `mac.json` words it for the Mac.

pub const ACCESSIBILITY_TITLE: &str = "Orbit needs the Accessibility permission";
pub const ACCESSIBILITY: &str = "With it Orbit reads the text you select, only when you ask, and pastes the answer when you press the replace shortcut. Turn on Orbit in System Settings, Privacy & Security, Accessibility.";
/// macOS ties a permission to the app's signature, so an update can leave a switch that looks on and does nothing.
pub const ACCESSIBILITY_AGAIN: &str = "If Orbit is already on in the list, remove it with the minus button and add it again. macOS can ask for this after an update.";
pub const SCREEN_RECORDING: &str = "Orbit needs the Screen Recording permission. Turn on Orbit in System Settings, Privacy & Security, Screen Recording, then open Orbit again.";
pub const OPEN_SETTINGS: &str = "Open System Settings";

/// Every text above, for the test that each one is translated.
#[cfg(test)]
pub(crate) const ALL: [&str; 5] = [
    ACCESSIBILITY_TITLE,
    ACCESSIBILITY,
    ACCESSIBILITY_AGAIN,
    SCREEN_RECORDING,
    OPEN_SETTINGS,
];
