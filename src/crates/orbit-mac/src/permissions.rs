//! The three macOS permissions. `*_granted` never shows a prompt; `ask_*` shows the system prompt once.
use objc2_application_services::{
    kAXTrustedCheckOptionPrompt, AXIsProcessTrusted, AXIsProcessTrustedWithOptions,
};
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_core_foundation::{CFBoolean, CFDictionary};
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};

pub fn accessibility_granted() -> bool {
    // SAFETY: no arguments; reads this process's own permission.
    unsafe { AXIsProcessTrusted() }
}

/// The answer is the state now: the prompt only links to System Settings, so poll `accessibility_granted` after it.
pub fn ask_accessibility() -> bool {
    // SAFETY: the option key is a system constant, and its value is the CFBoolean the API asks for.
    unsafe {
        let options =
            CFDictionary::from_slices(&[kAXTrustedCheckOptionPrompt], &[CFBoolean::new(true)]);
        AXIsProcessTrustedWithOptions(Some(options.as_opaque()))
    }
}

pub fn screen_granted() -> bool {
    CGPreflightScreenCaptureAccess()
}

/// macOS applies a new Screen Recording permission after Orbit restarts.
pub fn ask_screen() -> bool {
    CGRequestScreenCaptureAccess()
}

/// None: not asked yet.
pub fn microphone_granted() -> Option<bool> {
    // SAFETY: audio is one of the two media types this query accepts.
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(AVMediaTypeAudio?) };
    match status {
        AVAuthorizationStatus::NotDetermined => None,
        s => Some(s == AVAuthorizationStatus::Authorized),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Accessibility,
    ScreenRecording,
    Microphone,
}

/// Opens System Settings at the permission's page.
pub fn open_settings(pane: Pane) -> bool {
    let page = match pane {
        Pane::Accessibility => "Privacy_Accessibility",
        Pane::ScreenRecording => "Privacy_ScreenCapture",
        Pane::Microphone => "Privacy_Microphone",
    };
    crate::shell::open(&format!(
        "x-apple.systempreferences:com.apple.preference.security?{page}"
    ))
}
