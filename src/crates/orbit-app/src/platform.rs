//! The few window calls that differ between Windows (WebView2, Win32), Linux (WebKitGTK, GTK) and macOS (WKWebView, AppKit).
//! Everything else is shared.
use tao::dpi::{Position, Size};
use tao::window::Window;
use wry::{WebView, WebViewBuilder};

/// Where the hidden recorder page is served from. It must be a secure context for `getUserMedia`: WebView2 needs the https
/// form of the custom scheme; WebKitGTK serves `orbit://` and wry registers the scheme as secure; WKWebView trusts any scheme
/// the app itself serves.
#[cfg(windows)]
pub const RECORDER_ORIGIN: &str = "https://orbit.localhost/";
#[cfg(not(windows))]
pub const RECORDER_ORIGIN: &str = "orbit://localhost/";

/// Script added after the bridge in every page: Linux pages get system voices through Speech Dispatcher.
#[cfg(not(target_os = "linux"))]
pub const BRIDGE_EXTRA: &str = "";
#[cfg(target_os = "linux")]
pub const BRIDGE_EXTRA: &str = include_str!("../../../ui/bridge-linux-speech.js");

#[cfg(not(target_os = "linux"))]
pub use crate::sys::screen::cursor as drag_cursor;
/// The pointer while one of Orbit's own windows is being dragged. On Wayland the usual answer is only fresh when the ring opens.
#[cfg(target_os = "linux")]
pub use crate::sys::screen::drag_cursor;

pub trait BuildIn {
    /// Builds the web view into the window: WebView2 with Orbit's browser switches, WebKitGTK in tao's GTK box, or WKWebView.
    fn build_in(self, window: &Window) -> wry::Result<WebView>;
}

impl BuildIn for WebViewBuilder<'_> {
    #[cfg(windows)]
    fn build_in(self, window: &Window) -> wry::Result<WebView> {
        use wry::WebViewBuilderExtWindows;
        // No browser keys (F5, Ctrl+R, Alt+Left...): a reload or Back empties the page (#156). Copy and paste keys still work.
        self.with_additional_browser_args(crate::overlay::BROWSER_ARGS)
            .with_browser_accelerator_keys(false)
            .build(window)
    }

    #[cfg(target_os = "linux")]
    fn build_in(self, window: &Window) -> wry::Result<WebView> {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        // build() works on X11 only; the GTK box works on X11 and Wayland.
        let vbox = window.default_vbox().ok_or(wry::Error::MessageSender)?;
        let view = self.build_gtk(vbox)?;
        // Sound may play without a click (the read-aloud chip starts on a shortcut), like Chromium's autoplay switch.
        if let Some(s) = webkit_settings(&view) {
            use webkit2gtk::SettingsExt;
            s.set_media_playback_requires_user_gesture(false);
        }
        Ok(view)
    }

    #[cfg(target_os = "macos")]
    fn build_in(self, window: &Window) -> wry::Result<WebView> {
        // Not focused: wry would make Orbit the active app for every page it builds, hidden ones too. `activate` does it for
        // Settings and Chat only.
        self.with_focused(false)
            .with_background_throttling(wry::BackgroundThrottlingPolicy::Disabled)
            .build(window)
    }
}

/// A place and a size in the units of `sys::screen`: physical pixels, or points on the Mac, where tao would divide pixels by
/// the scale of the display the window is on now, not of the one it goes to.
#[cfg(not(target_os = "macos"))]
pub fn position(x: i32, y: i32) -> Position {
    tao::dpi::PhysicalPosition::new(x, y).into()
}
#[cfg(target_os = "macos")]
pub fn position(x: i32, y: i32) -> Position {
    tao::dpi::LogicalPosition::new(x, y).into()
}
#[cfg(not(target_os = "macos"))]
pub fn size(w: u32, h: u32) -> Size {
    tao::dpi::PhysicalSize::new(w, h).into()
}
#[cfg(target_os = "macos")]
pub fn size(w: u32, h: u32) -> Size {
    tao::dpi::LogicalSize::new(w, h).into()
}

/// The outer size of a window, in the same units.
pub fn outer_size(window: &Window) -> (f64, f64) {
    let s = window.outer_size();
    #[cfg(target_os = "macos")]
    let s = s.to_logical::<f64>(window.scale_factor());
    #[cfg(not(target_os = "macos"))]
    let s = s.cast::<f64>();
    (s.width, s.height)
}

/// The size of the display in a picture, in the same units. A Mac picture has `scale` pixels per point.
pub fn shot_size(shot: &crate::sys::shots::Shot) -> (u32, u32) {
    let k = if cfg!(target_os = "macos") {
        shot.scale
    } else {
        1.0
    };
    (
        (f64::from(shot.width) / k).round() as u32,
        (f64::from(shot.height) / k).round() as u32,
    )
}

#[cfg(target_os = "linux")]
pub fn webkit_settings(view: &WebView) -> Option<webkit2gtk::Settings> {
    use webkit2gtk::WebViewExt;
    use wry::WebViewExtUnix;
    view.webview().settings()
}

/// Makes `prefers-color-scheme` follow the theme setting in a page.
pub fn set_view_theme(view: &WebView, window: &Window, theme: wry::Theme) {
    #[cfg(windows)]
    {
        use wry::WebViewExtWindows;
        let _ = window;
        let _ = view.set_theme(theme);
    }
    #[cfg(target_os = "linux")]
    {
        // WebKitGTK follows GTK's dark preference, which tao sets per window. GTK 3 does not read the desktop's own light or
        // dark choice, so "System" is resolved here; the theme check calls this again when the desktop switches.
        let _ = view;
        let dark = match theme {
            wry::Theme::Dark => true,
            wry::Theme::Light => false,
            _ => crate::sys::theme::apps_use_dark(),
        };
        window.set_theme(Some(if dark {
            tao::window::Theme::Dark
        } else {
            tao::window::Theme::Light
        }));
    }
    #[cfg(target_os = "macos")]
    {
        // WKWebView follows the app's appearance, which tao sets for all windows at once; None follows the system.
        let _ = view;
        window.set_theme(match theme {
            wry::Theme::Dark => Some(tao::window::Theme::Dark),
            wry::Theme::Light => Some(tao::window::Theme::Light),
            _ => None,
        });
    }
}

/// The app that was in front before Settings or Chat opened.
#[cfg(target_os = "macos")]
static BEFORE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Whether the last window Orbit opened was opened from another app, not from an Orbit window.
/// shortcut: a click on another Orbit window afterwards is not seen, follow window focus if that matters.
#[cfg(target_os = "macos")]
static FROM_OTHER_APP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "macos")]
pub fn opened_from_other_app() -> bool {
    FROM_OTHER_APP.load(std::sync::atomic::Ordering::SeqCst)
}

/// After an Orbit window closed: macOS keeps Orbit active, with or without windows, and typing would not reach the user's app.
#[cfg(target_os = "macos")]
pub fn return_focus() {
    use crate::sys::keys;
    let before = BEFORE.load(std::sync::atomic::Ordering::SeqCst);
    if before != 0 && keys::foreground_is_self() {
        std::thread::spawn(move || keys::restore_foreground(before)); // it may wait for the other app
    }
}

/// Shows a window and gives it the keyboard.
pub fn activate(window: &Window) {
    #[cfg(target_os = "macos")]
    {
        use std::sync::atomic::Ordering::SeqCst;
        let other = !crate::sys::keys::foreground_is_self();
        FROM_OTHER_APP.store(other, SeqCst);
        if other {
            BEFORE.store(crate::sys::keys::grab_foreground(), SeqCst);
        }
    }
    window.set_visible(true);
    #[cfg(not(target_os = "linux"))]
    window.set_focus();
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::{Cast, GtkWindowExt, WidgetExt};
        use tao::platform::unix::WindowExtUnix;
        let w = window.gtk_window();
        w.show_all();
        // Orbit hears its shortcut on its own X connection, so GTK knows no recent user action. Asked without a time, GNOME
        // refuses the focus ("Orbit chat is ready") and the typing goes to the app underneath.
        let time = w
            .window()
            .and_then(|g| g.downcast::<gdkx11::X11Window>().ok())
            .map(|g| gdkx11::functions::x11_get_server_time(&g))
            .unwrap_or(0);
        w.present_with_time(time);
    }
}

/// The window has the keyboard. While one of Orbit's shortcuts is held, GTK reports its windows as not focused (the key is
/// grabbed), so on X11 the window manager is asked instead.
pub fn is_focused(window: &Window) -> bool {
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::{Cast, WidgetExt};
        use tao::platform::unix::WindowExtUnix;
        let x11 = window
            .gtk_window()
            .window()
            .and_then(|g| g.downcast::<gdkx11::X11Window>().ok());
        if let Some(g) = x11 {
            return crate::sys::keys::grab_foreground() as u64 == g.xid();
        }
    }
    window.is_focused()
}

/// Title bar and frame colors of a normal window (Settings, Chat). Mica exists on Windows 11 only.
/// Orbit's icon on a window. On Windows the taskbar shows the big icon (#103): tao clears it unless it is given.
pub fn with_app_icon(b: tao::window::WindowBuilder) -> tao::window::WindowBuilder {
    let icon = image::load_from_memory(include_bytes!("../../../ui/assets/icon.png"))
        .ok()
        .and_then(|i| {
            let i = i.to_rgba8();
            let (w, h) = i.dimensions();
            tao::window::Icon::from_rgba(i.into_raw(), w, h).ok()
        });
    #[cfg(windows)]
    let b = {
        use tao::platform::windows::WindowBuilderExtWindows;
        b.with_taskbar_icon(icon.clone())
    };
    b.with_window_icon(icon)
}

pub fn style_window(window: &Window, dark: bool, mica: bool) {
    #[cfg(windows)]
    {
        use tao::platform::windows::WindowExtWindows;
        crate::sys::theme::style_window(window.hwnd(), dark, mica);
    }
    #[cfg(target_os = "linux")]
    {
        let _ = mica;
        window.set_theme(Some(if dark {
            tao::window::Theme::Dark
        } else {
            tao::window::Theme::Light
        }));
    }
    #[cfg(target_os = "macos")]
    let _ = (window, dark, mica); // the title bar follows the app's appearance (`set_view_theme`)
}
