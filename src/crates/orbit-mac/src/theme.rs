//! System theme and language. Read from the user's defaults, which work on any thread (AppKit's appearance does not).
use objc2::rc::autoreleasepool;
use objc2_foundation::{NSLocale, NSString, NSUserDefaults};

/// The menu bar has no theme of its own; it follows the system's.
pub fn taskbar_is_dark() -> bool {
    apps_use_dark()
}

/// True in Dark Mode. The value exists only while it is on, also when macOS switches by itself during the day.
pub fn apps_use_dark() -> bool {
    autoreleasepool(|_| {
        NSUserDefaults::standardUserDefaults()
            .stringForKey(&NSString::from_str("AppleInterfaceStyle"))
            .is_some_and(|s| s.to_string().eq_ignore_ascii_case("dark"))
    })
}

/// The user's first preferred language, such as "fr-FR" or "zh-Hans-CN". Empty if it cannot be read.
/// Not the current locale: that one is limited to the languages the app bundle declares.
pub fn user_locale() -> String {
    autoreleasepool(|_| {
        NSLocale::preferredLanguages()
            .firstObject()
            .map(|l| l.to_string())
            .unwrap_or_default()
    })
}
