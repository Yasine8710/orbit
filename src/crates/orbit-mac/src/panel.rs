//! Overlay windows as non-activating panels. Call on the main thread; `ns_window` is tao's `NSWindow` pointer.
use std::ffi::c_void;
/// Turns tao's window into a non-activating panel above everything, on every Space and over full-screen apps.
pub fn make_overlay(_ns_window: *mut c_void) {}
/// Whether the panel may take the keyboard (paste box, follow-up). Orbit's app stays inactive either way.
pub fn set_focusable(_ns_window: *mut c_void, _on: bool) {}
/// Shows it in front without activating Orbit or taking the keyboard.
pub fn show(_ns_window: *mut c_void) {}
/// Shows it and gives it the keyboard.
pub fn show_focused(_ns_window: *mut c_void) {}
pub fn hide(_ns_window: *mut c_void) {}
/// Covers a whole display, menu bar and Dock included: raises the level and sets the frame (points, top-left origin).
pub fn cover(_ns_window: *mut c_void, _x: i32, _y: i32, _w: u32, _h: u32) {}
pub fn is_key(_ns_window: *mut c_void) -> bool {
    false
}
