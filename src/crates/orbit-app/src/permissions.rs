//! macOS permissions: says what is missing, why, and opens its page in System Settings. The texts are in `data/i18n/mac.json`.
use crate::pipeline::Popup;
use crate::sys::permissions as sys;
use crate::{App, Ev};
use orbit_core::i18n::{tr, UiLang};
use std::sync::atomic::{AtomicBool, Ordering};
use tao::event_loop::EventLoopWindowTarget;

pub const NEEDS_ACCESSIBILITY: &str = "Orbit needs the Accessibility permission";
const WHY: &str = "With it Orbit reads the text you select, only when you ask, and pastes the answer when you press the replace shortcut. Turn on Orbit in System Settings, Privacy & Security, Accessibility.";
const STALE: &str = "If Orbit is already on in the list, remove it with the minus button and add it again. macOS can ask for this after an update.";
const NEEDS_SCREEN: &str = "Orbit needs the Screen Recording permission. Turn on Orbit in System Settings, Privacy & Security, Screen Recording, then open Orbit again.";

fn why(lang: UiLang) -> String {
    format!("{}\n\n{}", tr(lang, WHY, &[]), tr(lang, STALE, &[]))
}

/// Asks macOS (which adds Orbit to the list) and opens the list. Off the main thread: both talk to other processes.
fn open_accessibility() {
    std::thread::spawn(|| {
        sys::ask_accessibility();
        sys::open_settings(sys::Pane::Accessibility);
    });
}

/// The first start, after the privacy notice. Blocks until answered, so call it from a worker thread.
pub fn introduce(lang: UiLang) {
    if sys::accessibility_granted() {
        return;
    }
    let detail = format!(
        "{}\n\n{}?",
        why(lang),
        tr(lang, "Open System Settings", &[])
    );
    let title = tr(lang, NEEDS_ACCESSIBILITY, &[]);
    if crate::sys::dialog::ask_yes_no("Orbit", &title, &detail) {
        open_accessibility();
    }
}

impl App {
    /// True, with a card that explains it and System Settings open, when Accessibility is missing.
    pub(crate) fn lacks_accessibility(&mut self, target: &EventLoopWindowTarget<Ev>) -> bool {
        if sys::accessibility_granted() {
            return false;
        }
        open_accessibility();
        let (action, message) = (NEEDS_ACCESSIBILITY.into(), why(self.ui_lang));
        self.show_popup(target, Popup::Notice { action, message }, None);
        true
    }

    /// The same, once per run: without the permission the menu still works on text typed into the paste box.
    pub(crate) fn first_without_accessibility(
        &mut self,
        target: &EventLoopWindowTarget<Ev>,
    ) -> bool {
        static SAID: AtomicBool = AtomicBool::new(false);
        !SAID.swap(true, Ordering::SeqCst) && self.lacks_accessibility(target)
    }

    /// True, with a card that explains it and System Settings open, when Screen Recording is missing.
    pub(crate) fn lacks_screen(
        &mut self,
        target: &EventLoopWindowTarget<Ev>,
        action: &str,
    ) -> bool {
        if sys::screen_granted() {
            return false;
        }
        std::thread::spawn(|| {
            sys::ask_screen();
            sys::open_settings(sys::Pane::ScreenRecording);
        });
        let (action, message) = (action.into(), NEEDS_SCREEN.into());
        self.show_popup(target, Popup::Notice { action, message }, None);
        true
    }
}
