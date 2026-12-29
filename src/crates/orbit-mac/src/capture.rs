//! Selection capture and replace. The Accessibility API first (clipboard untouched), else Cmd+C with the clipboard restored.
use crate::{clipboard, keys, uia::Uia};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(25);
const TIMEOUT: Duration = Duration::from_millis(600);
/// Apps that answer slower than this are read through the clipboard instead.
const UIA_TIMEOUT: Duration = Duration::from_millis(400);
/// Let the target app read the clipboard before it is restored. macOS does not say when it did, and browsers and Electron
/// apps take several times longer than native ones; too early would paste the old clipboard over the selection.
const PASTE_SETTLE: Duration = Duration::from_millis(600);

/// One borrower of the clipboard at a time: a second one would save the first one's text as the user's own and put that back.
static BORROW: Mutex<()> = Mutex::new(());

/// Outcome of checking the pointer location for selected text via the Accessibility API only (never sends keys).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionProbe {
    Password,
    Text(String),
    Empty,
}

#[derive(Default)]
pub struct Capture {
    pub uia: Uia,
}

impl Capture {
    pub fn new() -> Capture {
        Capture::default()
    }

    /// Makes the first Accessibility call now so the first capture does not pay for it.
    pub fn warm_up(&self) {
        let _ = self.uia.read(Duration::from_secs(2));
    }

    /// Probes the selection near `(x, y)` without the clipboard or key presses.
    /// Treats unknown password state as protected via `Uia::password_at`.
    pub fn probe_selection_at(&self, x: i32, y: i32) -> SelectionProbe {
        if self.uia.password_at(x, y) {
            return SelectionProbe::Password;
        }
        let read = self.uia.read_at(x, y, Duration::from_millis(260));
        if read.trim().is_empty() {
            SelectionProbe::Empty
        } else {
            SelectionProbe::Text(read)
        }
    }

    /// Returns the selected text, or "" if nothing could be captured.
    pub fn capture_selection(&self) -> String {
        let read = self.uia.read(UIA_TIMEOUT);
        if !read.trim().is_empty() {
            return read;
        }
        let _one = BORROW.lock().unwrap_or_else(|e| e.into_inner());
        // A clipboard that cannot be saved cannot be put back: leave it alone.
        let Some(saved) = clipboard::save() else {
            return String::new();
        };
        let before = clipboard::change_count();
        keys::send_copy();
        let deadline = Instant::now() + TIMEOUT;
        let mut out = String::new();
        while Instant::now() < deadline {
            // Unchanged means the app copied nothing, so what is there is the user's own older copy.
            if clipboard::change_count() != before {
                if let Some(t) = clipboard::read_text() {
                    out = t;
                    break;
                }
            }
            std::thread::sleep(POLL);
        }
        if clipboard::change_count() != before {
            clipboard::restore(&saved);
        }
        out
    }

    /// Pastes `text` over the still-selected text in the focused app, then restores the clipboard.
    pub fn replace_selection(&self, text: &str) {
        let _one = BORROW.lock().unwrap_or_else(|e| e.into_inner());
        let saved = clipboard::save();
        // Pasting after a failed write would put the old clipboard over the selection.
        let Some(count) = clipboard::set_temporary_text(text) else {
            if let Some(s) = saved {
                clipboard::restore(&s);
            }
            return;
        };
        keys::send_paste();
        std::thread::sleep(PASTE_SETTLE);
        if let Some(s) = saved {
            clipboard::restore_after(count, s);
        }
    }
}
