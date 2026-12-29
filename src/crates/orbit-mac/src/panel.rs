//! Overlay windows as non-activating panels. Call on the main thread; `ns_window` is tao's `NSWindow` pointer.
//!
//! tao creates an `NSWindow`, and only an `NSPanel` can be shown and clicked without making its app active. So the window's
//! class is changed right after tao builds it (the way of tauri-nspanel); tao keeps its delegate and its pointer.
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{define_class, ffi, msg_send, sel, AllocAnyThread, ClassType, MainThreadOnly};
use objc2_app_kit::{
    NSPanel, NSPopUpMenuWindowLevel, NSResponder, NSScreenSaverWindowLevel, NSTrackingArea,
    NSTrackingAreaOptions, NSView, NSWindow, NSWindowAnimationBehavior, NSWindowCollectionBehavior,
    NSWindowStyleMask,
};
use objc2_core_graphics::{CGDisplayBounds, CGMainDisplayID};
use objc2_foundation::{
    ns_string, MainThreadMarker, NSActivityOptions, NSDictionary, NSNumber, NSObject, NSPoint,
    NSProcessInfo, NSRect, NSSize, NSString, NSUserDefaults,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct State {
    /// The panel may take the keyboard.
    focusable: bool,
    shown: bool,
}

impl State {
    /// WebKit ignores pointer moves (no hover on the ring) in a window that is not key. A shown panel that may never have
    /// the keyboard says it is key, which only WebKit and AppKit's drawing ask; key presses still go to the source app.
    fn claims_key(self) -> bool {
        self.shown && !self.focusable
    }
}

thread_local! {
    // By window address, on the main thread only. Not an instance variable: tao allocated the object for its own class.
    static STATES: RefCell<HashMap<usize, State>> = RefCell::default();
    /// The class each panel had before, for `closed`.
    static CLASSES: RefCell<HashMap<usize, &'static AnyClass>> = RefCell::default();
}

fn state(w: &NSWindow) -> State {
    let key = w as *const NSWindow as usize;
    STATES.with_borrow(|s| s.get(&key).copied().unwrap_or_default())
}

fn update(w: &NSWindow, change: impl FnOnce(&mut State)) {
    let key = w as *const NSWindow as usize;
    STATES.with_borrow_mut(|s| change(s.entry(key).or_default()));
}

define_class!(
    // SAFETY: the subclass adds no instance variables and its overrides keep NSWindow's contracts; no Drop.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "OrbitPanel"]
    struct OrbitPanel;

    impl OrbitPanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key_window(&self) -> bool {
            state(self).focusable
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main_window(&self) -> bool {
            false
        }

        #[unsafe(method(isKeyWindow))]
        fn is_key_window(&self) -> bool {
            has_keyboard(self) || state(self).claims_key()
        }
    }
);

/// NSWindow's own answer, without the claim above.
fn has_keyboard(w: &NSWindow) -> bool {
    // SAFETY: `w` is an NSWindow, so NSWindow's implementation accepts it; no arguments, returns BOOL.
    unsafe { msg_send![super(w, NSWindow::class()), isKeyWindow] }
}

fn window<'a>(ns_window: *mut c_void) -> Option<&'a NSWindow> {
    MainThreadMarker::new()?;
    // SAFETY: the caller passes the live NSWindow of a tao window it owns, on the main thread (checked above).
    unsafe { ns_window.cast::<NSWindow>().as_ref() }
}

/// Points from the top-left corner of the main display to AppKit's bottom-left ones, and back: the same subtraction.
fn flip(y: f64, h: f64, main_height: f64) -> f64 {
    main_height - y - h
}

fn main_height() -> f64 {
    CGDisplayBounds(CGMainDisplayID()).size.height
}

/// Turns tao's window into a non-activating panel above everything, on every Space and over full-screen apps.
pub fn make_overlay(ns_window: *mut c_void) {
    let Some(w) = window(ns_window) else { return };
    let object: &AnyObject = w;
    let panel = OrbitPanel::class();
    // The object keeps the memory tao allocated: a bigger class would write past its end.
    let is_panel = panel.instance_size() <= object.class().instance_size();
    if is_panel {
        CLASSES.with_borrow_mut(|c| c.insert(ns_window as usize, object.class()));
        // SAFETY: both classes are NSWindow subclasses, the size is checked, and nothing else runs on the main thread now.
        unsafe { ffi::object_setClass(ns_window.cast::<AnyObject>(), panel as *const AnyClass) };
    } else {
        eprintln!("overlay stays a plain window: class size");
    }
    update(w, |s| *s = State::default()); // the address may have belonged to a closed window
    w.setStyleMask(w.styleMask() | NSWindowStyleMask::NonactivatingPanel);
    // AppKit tells the window server about "non-activating" only when a panel is created, so a click would still activate
    // Orbit (philz.blog/nspanel-nonactivating-style-mask-flag). This private call tells it, where it exists.
    let prevents = sel!(_setPreventsActivation:);
    // SAFETY: respondsToSelector: exists on every NSObject; takes a selector, returns BOOL.
    let known: bool = unsafe { msg_send![w, respondsToSelector: prevents] };
    if known {
        // SAFETY: the window answers to it (checked above); it takes one BOOL and returns nothing.
        let () = unsafe { msg_send![w, _setPreventsActivation: true] };
    }
    if is_panel {
        // SAFETY: setWorksWhenModal: is NSPanel's; the class is one now. Clicks keep working while an alert is open.
        let () = unsafe { msg_send![w, setWorksWhenModal: true] };
    }
    w.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    w.setLevel(NSPopUpMenuWindowLevel);
    w.setHidesOnDeactivate(false); // a panel's default is to hide while its app is inactive, and Orbit mostly is
    w.setCanHide(false); // "Hide Others" in another app hides Orbit too, and the ring would not come back
    w.setHasShadow(false); // the page draws its own
    w.setAnimationBehavior(NSWindowAnimationBehavior::None);
}

/// Pointer moves reach the page while another app is active: WebKit asks for them only while its window is key.
/// Call once the web view is in the window.
pub fn track_pointer(ns_window: *mut c_void) {
    if let Some(v) = window(ns_window).and_then(|w| w.contentView()) {
        track_view(&v);
    }
}

fn track_view(v: &NSView) {
    for area in v.trackingAreas() {
        let options = area.options();
        if !options.contains(NSTrackingAreaOptions::ActiveInKeyWindow) {
            continue;
        }
        let options = (options - NSTrackingAreaOptions::ActiveInKeyWindow)
            | NSTrackingAreaOptions::ActiveAlways;
        // SAFETY: the owner already receives these events from the area being copied, and lives as long as the view.
        let always: Retained<NSTrackingArea> = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                area.rect(),
                options,
                area.owner().as_deref(),
                None,
            )
        };
        v.addTrackingArea(&always);
    }
    for sub in v.subviews() {
        track_view(&sub);
    }
}

/// Whether the panel may take the keyboard (paste box, follow-up). Orbit's app stays inactive either way.
/// Turning it off gives the keyboard back to the active app.
pub fn set_focusable(ns_window: *mut c_void, on: bool) {
    let Some(w) = window(ns_window) else { return };
    let had = has_keyboard(w);
    update(w, |s| s.focusable = on);
    if !on && had {
        // A key window gives the keyboard up only when it leaves the screen.
        w.orderOut(None);
        w.orderFrontRegardless();
    }
}

/// Shows it in front without activating Orbit or taking the keyboard.
pub fn show(ns_window: *mut c_void) {
    let Some(w) = window(ns_window) else { return };
    update(w, |s| s.shown = true);
    w.orderFrontRegardless();
}

/// Shows it and gives it the keyboard.
pub fn show_focused(ns_window: *mut c_void) {
    let Some(w) = window(ns_window) else { return };
    update(w, |s| {
        *s = State {
            focusable: true,
            shown: true,
        }
    });
    w.orderFrontRegardless();
    w.makeKeyWindow();
}

pub fn hide(ns_window: *mut c_void) {
    let Some(w) = window(ns_window) else { return };
    update(w, |s| s.shown = false); // first, or AppKit would look for a next key window among Orbit's own
    w.orderOut(None);
}

/// Hides a window that is about to be closed and forgets it. AppKit started observing the window under its first class and
/// stops when the window is freed: under another class it finds no such observer, and that exception ends Orbit.
pub fn closed(ns_window: *mut c_void) {
    hide(ns_window);
    if let Some(v) = window(ns_window).and_then(|w| w.contentView()) {
        for sub in v.subviews() {
            sub.removeFromSuperview(); // the web view, which observes the window under the panel's class
        }
    }
    if let Some(class) = CLASSES.with_borrow_mut(|c| c.remove(&(ns_window as usize))) {
        // SAFETY: the window's own class, the one it was allocated for; the caller still owns the window.
        unsafe { ffi::object_setClass(ns_window.cast::<AnyObject>(), class) };
    }
    STATES.with_borrow_mut(|s| s.remove(&(ns_window as usize)));
}

/// Moves and resizes at once (points, top-left origin).
pub fn set_frame(ns_window: *mut c_void, x: i32, y: i32, w: u32, h: u32) {
    let Some(win) = window(ns_window) else { return };
    let (w, h) = (f64::from(w), f64::from(h));
    let origin = NSPoint::new(f64::from(x), flip(f64::from(y), h, main_height()));
    win.setFrame_display(NSRect::new(origin, NSSize::new(w, h)), true);
}

/// Top-left corner and size (points, top-left origin).
pub fn frame(ns_window: *mut c_void) -> (i32, i32, u32, u32) {
    let Some(w) = window(ns_window) else {
        return (0, 0, 0, 0);
    };
    let f = w.frame();
    let y = flip(f.origin.y, f.size.height, main_height());
    (
        f.origin.x.round() as i32,
        y.round() as i32,
        f.size.width.round() as u32,
        f.size.height.round() as u32,
    )
}

/// Covers a whole display, menu bar and Dock included: raises the level and sets the frame (points, top-left origin).
pub fn cover(ns_window: *mut c_void, x: i32, y: i32, w: u32, h: u32) {
    let Some(win) = window(ns_window) else { return };
    win.setLevel(NSScreenSaverWindowLevel);
    set_frame(ns_window, x, y, w, h);
}

pub fn is_key(ns_window: *mut c_void) -> bool {
    window(ns_window).is_some_and(has_keyboard)
}

/// No autocorrect in Orbit's pages, as on Windows. While its bubble is open, macOS runs a loop of its own that holds back
/// every shortcut of Orbit. Only for this run and only for Orbit: nothing is saved.
pub fn no_autocorrect() {
    let off = NSDictionary::from_slices(
        &[ns_string!("WebAutomaticSpellingCorrectionEnabled")],
        &[NSNumber::new_bool(false).as_ref() as &AnyObject],
    );
    // SAFETY: a dictionary from strings to property list values, as the call asks.
    unsafe { NSUserDefaults::standardUserDefaults().registerDefaults(&off) }
}

/// Keeps App Nap away for as long as Orbit runs: a napping event tap would delay the user's mouse and keyboard.
/// The Mac may still sleep.
pub fn no_app_nap() {
    let token = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &NSString::from_str("Waits for its shortcut"),
    );
    std::mem::forget(token); // releasing it ends the activity
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flipping_twice_gives_the_same_place() {
        assert_eq!(flip(0.0, 100.0, 900.0), 800.0); // the top edge
        assert_eq!(flip(-200.0, 100.0, 900.0), 1000.0); // a display above the main one
        assert_eq!(flip(flip(37.0, 100.0, 900.0), 100.0, 900.0), 37.0);
    }

    #[test]
    fn only_a_shown_panel_that_never_takes_the_keyboard_claims_it() {
        let s = |focusable, shown| State { focusable, shown };
        assert!(s(false, true).claims_key());
        assert!(!s(false, false).claims_key());
        assert!(!s(true, true).claims_key());
    }
}
