//! Message boxes. Callers are worker threads (as on Windows, where the box blocks its own thread); AppKit may only be used on
//! the main thread, so the box is shown there and this thread waits for the answer.
use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSApplicationActivationOptions,
    NSModalResponseOK, NSOpenPanel, NSRunningApplication, NSWorkspace,
};
use objc2_core_foundation::{kCFRunLoopCommonModes, kCFRunLoopDefaultMode, CFRunLoop};
use objc2_foundation::{NSString, NSURL};
use std::cell::Cell;
use std::sync::{mpsc, Mutex};
use std::time::Duration;

static BUTTONS: Mutex<Option<[String; 3]>> = Mutex::new(None);

/// The names of Yes, No and OK in Orbit's language. Windows names them itself; an alert takes what it is given.
pub fn set_buttons(names: [String; 3]) {
    *BUTTONS.lock().unwrap_or_else(|p| p.into_inner()) = Some(names);
}

/// An information box with one OK button. Blocks until it is closed, so call it from a worker thread.
/// macOS alerts have no title bar, so `_title` is not shown.
pub fn info(_title: &str, message: &str, detail: &str) {
    show(message, detail, false);
}

/// A Yes/No question with No as the default, so a stray Enter cannot answer it. Blocks; call it from a worker thread.
pub fn ask_yes_no(_title: &str, message: &str, detail: &str) -> bool {
    show(message, detail, true)
}

/// Lets the user choose a folder. None if they changed their mind. Blocks; call it from a worker thread.
pub fn pick_folder(title: &str, start: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    let title = title.to_string();
    let start = start.map(|p| p.to_string_lossy().into_owned());
    on_main(None, move |mtm| {
        let d = NSOpenPanel::openPanel(mtm);
        d.setCanChooseFiles(false);
        d.setCanChooseDirectories(true);
        d.setCanCreateDirectories(true);
        d.setMessage(Some(&NSString::from_str(&title))); // the panel has no title bar
        if let Some(s) = start {
            d.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(&s))));
        }
        let ok = in_front(mtm, || d.runModal() == NSModalResponseOK);
        let path = ok.then(|| d.URL()).flatten()?.path()?;
        Some(std::path::PathBuf::from(path.to_string()))
    })
    .flatten()
}

/// Runs a modal window with Orbit in front, and gives the front back to the user's app afterwards.
fn in_front<R>(mtm: MainThreadMarker, modal: impl FnOnce() -> R) -> R {
    let before = NSWorkspace::sharedWorkspace().frontmostApplication();
    // An app without a Dock icon is not brought to the front by its own alert; `activate` alone needs macOS 14.
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    let r = modal();
    // Windows gives the focus back by itself when a box closes; here Orbit would stay active without a window.
    if let Some(app) = before.filter(|p| **p != *NSRunningApplication::currentApplication()) {
        app.activateWithOptions(NSApplicationActivationOptions::empty());
    }
    r
}

fn show(message: &str, detail: &str, question: bool) -> bool {
    let (message, detail) = (message.to_string(), detail.to_string());
    // No main loop (it already ended): the safe answer.
    on_main(None, move |mtm| alert(mtm, &message, &detail, question)).unwrap_or(false)
}

fn alert(mtm: MainThreadMarker, message: &str, detail: &str, question: bool) -> bool {
    let a = NSAlert::new(mtm);
    a.setMessageText(&NSString::from_str(message));
    a.setInformativeText(&NSString::from_str(detail));
    let names = BUTTONS.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let [yes, no, ok] = names.unwrap_or_else(|| ["Yes", "No", "OK"].map(String::from));
    if question {
        // The first button gets Return by default: give it to No instead.
        a.addButtonWithTitle(&NSString::from_str(&yes))
            .setKeyEquivalent(&NSString::new());
        a.addButtonWithTitle(&NSString::from_str(&no))
            .setKeyEquivalent(&NSString::from_str("\r"));
    } else {
        a.addButtonWithTitle(&NSString::from_str(&ok));
    }
    let yes = in_front(mtm, || a.runModal() == NSAlertFirstButtonReturn);
    question && yes
}

/// Runs `f` on the main thread and returns its result: at once when already there, else on the main loop's next turn.
/// None when the main loop is gone or did not answer within `wait` (`f` may then still run later).
/// Not the GCD main queue: a modal alert inside one of its blocks would stop every other block until it closes.
pub(crate) fn on_main<R: Send + 'static>(
    wait: Option<Duration>,
    f: impl FnOnce(MainThreadMarker) -> R + Send + 'static,
) -> Option<R> {
    if let Some(mtm) = MainThreadMarker::new() {
        return Some(f(mtm));
    }
    let main = CFRunLoop::main()?;
    let (tx, rx) = mpsc::channel();
    let job = Cell::new(Some(f));
    let block = RcBlock::new(move || {
        if let (Some(f), Some(mtm)) = (job.take(), MainThreadMarker::new()) {
            let _ = tx.send(f(mtm));
        }
    });
    // SAFETY: the modes are constants; the loop copies the block, whose captures are Send, and runs it once.
    unsafe {
        // Without a deadline it is an alert: wait until no menu or other alert is open. A quick read runs during those too.
        let mode = if wait.is_some() {
            kCFRunLoopCommonModes
        } else {
            kCFRunLoopDefaultMode
        };
        main.perform_block(mode.map(|m| m.as_ref()), Some(&block));
    }
    main.wake_up();
    drop(block);
    match wait {
        Some(t) => rx.recv_timeout(t).ok(),
        None => rx.recv().ok(),
    }
}
