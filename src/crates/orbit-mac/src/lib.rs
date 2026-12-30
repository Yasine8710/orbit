//! macOS layer: the same modules, functions and types as `orbit-win`, so `orbit-app` picks one with `cfg` and nothing else
//! changes. A function that fails returns the "nothing there" value (no selection, no key, no picture); it never panics.
//! Empty on other systems.
//!
//! Coordinates: every x, y, w and h here is a point of the global desktop, top-left origin at the main display's corner (what
//! CGEvent, the Accessibility API and tao's logical positions use), and `Monitor::scale` is always 1. Pixels appear only
//! inside a `Shot` picture.
#![cfg(target_os = "macos")]
pub mod autostart;
pub mod capture;
pub mod clipboard;
pub mod dialog;
pub mod input;
pub mod instance;
pub mod keys;
pub mod ocr;
pub mod panel;
pub mod paths;
pub mod permissions;
pub mod screen;
pub mod secrets;
pub mod shell;
pub mod shots;
pub mod theme;
pub mod time;
pub mod uia;
pub mod wheel;
