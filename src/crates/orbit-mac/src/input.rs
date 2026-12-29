//! Real mouse and keyboard for computer control, in points of the global desktop. The Mac twin of `orbit-win/src/input.rs`.
//! Every command validates its input again here; the model's words never reach a shell.
use crate::keys::{self, letter_code, post, press, source, CMD, CONTROL, OPTION, SHIFT};
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSRunningApplication;
use objc2_core_foundation::CGPoint;
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventType, CGMouseButton, CGScrollEventUnit,
};
use std::time::{Duration, Instant};

/// Lines one wheel notch scrolls, as on Windows.
const NOTCH_LINES: i32 = 3;
/// CGEvent carries at most 20 UTF-16 units of text.
const TEXT_UNITS: usize = 20;

fn mouse(kind: CGEventType, at: CGPoint, button: CGMouseButton, clicks: i64) {
    if let Some(e) = CGEvent::new_mouse_event(source().as_deref(), kind, at, button) {
        CGEvent::set_integer_value_field(Some(&e), CGEventField::MouseEventClickState, clicks);
        post(&e, CGEventFlags(0));
    }
}

fn move_to(x: f64, y: f64) {
    let at = CGPoint { x, y };
    mouse(CGEventType::MouseMoved, at, CGMouseButton::Left, 0);
}

/// Moves the real pointer in an eased glide the user can watch: 150-350 ms by distance.
pub fn glide(x: i32, y: i32) {
    let (x, y) = (f64::from(x), f64::from(y));
    let Some(now) = CGEvent::new(None) else {
        return;
    };
    let p = CGEvent::location(Some(&now));
    let (dx, dy) = (x - p.x, y - p.y);
    let ms = (120.0 + dx.hypot(dy) * 0.2).clamp(150.0, 350.0); // seen, not slow (#77)
    let start = Instant::now();
    while (start.elapsed().as_millis() as f64) < ms {
        let t = start.elapsed().as_millis() as f64 / ms;
        let e = if t < 0.5 {
            4.0 * t * t * t
        } else {
            1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
        };
        move_to(p.x + dx * e, p.y + dy * e);
        std::thread::sleep(Duration::from_millis(8));
    }
    move_to(x, y);
}

pub fn click(x: i32, y: i32, right: bool, count: u32) {
    let at = CGPoint {
        x: x.into(),
        y: y.into(),
    };
    move_to(at.x, at.y);
    std::thread::sleep(Duration::from_millis(40));
    let (down, up, button) = if right {
        (
            CGEventType::RightMouseDown,
            CGEventType::RightMouseUp,
            CGMouseButton::Right,
        )
    } else {
        (
            CGEventType::LeftMouseDown,
            CGEventType::LeftMouseUp,
            CGMouseButton::Left,
        )
    };
    for i in 1..=count {
        // Apps read a double click from this number, not from the time between the clicks.
        mouse(down, at, button, i.into());
        mouse(up, at, button, i.into());
        if i < count {
            std::thread::sleep(Duration::from_millis(60));
        }
    }
}

/// Mouse wheel; positive scrolls down.
pub fn scroll(n: i32) {
    let lines = n.saturating_mul(-NOTCH_LINES);
    if let Some(e) = CGEvent::new_scroll_wheel_event2(
        source().as_deref(),
        CGScrollEventUnit::Line,
        1,
        lines,
        0,
        0,
    ) {
        post(&e, CGEventFlags(0));
    }
}

#[derive(Debug, PartialEq)]
enum Piece {
    Text(Vec<u16>),
    Key(u16),
}

/// Cuts text into what one key event can carry, never inside a character. A newline is the Return key, a tab the Tab key,
/// a carriage return is dropped.
fn pieces(text: &str) -> Vec<Piece> {
    let mut out = vec![];
    let mut run: Vec<u16> = vec![];
    for c in text.chars() {
        let key = match c {
            '\r' => continue,
            '\n' => Some(0x24),
            '\t' => Some(0x30),
            _ => None,
        };
        if !run.is_empty() && (key.is_some() || run.len() + c.len_utf16() > TEXT_UNITS) {
            out.push(Piece::Text(std::mem::take(&mut run)));
        }
        match key {
            Some(k) => out.push(Piece::Key(k)),
            None => run.extend_from_slice(c.encode_utf16(&mut [0; 2])),
        }
    }
    if !run.is_empty() {
        out.push(Piece::Text(run));
    }
    out
}

/// Types text as Unicode, whatever the keyboard layout.
pub fn type_text(text: &str) {
    for piece in pieces(text) {
        match piece {
            Piece::Key(k) => press(&[], k),
            Piece::Text(units) => {
                for down in [true, false] {
                    let Some(e) = CGEvent::new_keyboard_event(source().as_deref(), 0, down) else {
                        return;
                    };
                    // SAFETY: the pointer and length describe `units`, which the call copies.
                    unsafe {
                        CGEvent::keyboard_set_unicode_string(
                            Some(&e),
                            units.len() as _,
                            units.as_ptr(),
                        )
                    };
                    post(&e, CGEventFlags(0));
                }
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Splits a combo into modifier key codes and its key's name. "win" is Command, the name `orbit-core` gives that key.
fn parse(combo: &str) -> Option<(Vec<u16>, &str)> {
    let (mods, key) = combo.rsplit_once('+').unwrap_or(("", combo));
    let mods = mods
        .split('+')
        .filter(|m| !m.is_empty())
        .map(|m| match m {
            "ctrl" | "control" => Some(CONTROL),
            "alt" | "option" => Some(OPTION),
            "shift" => Some(SHIFT),
            "win" | "cmd" | "command" => Some(CMD),
            _ => None,
        })
        .collect::<Option<Vec<u16>>>()?;
    Some((mods, key))
}

/// The Windows virtual-key code of a named key; letters and digits are looked up in the layout instead.
fn named_vk(key: &str) -> Option<u16> {
    Some(match key {
        "enter" => 0x0d,
        "tab" => 0x09,
        "escape" => 0x1b,
        "backspace" => 0x08,
        "delete" => 0x2e,
        "space" => 0x20,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        k => {
            let n: u16 = k
                .strip_prefix('f')?
                .parse()
                .ok()
                .filter(|n| (1..=12).contains(n))?;
            0x6f + n
        }
    })
}

/// Shortcuts the agent never presses: they quit or close an app, log out, lock the screen, force quit, or move files to the Trash.
fn refused(mods: &[u16], key: &str) -> bool {
    mods.contains(&CMD) && matches!(key, "q" | "w" | "escape" | "backspace" | "delete")
}

/// Presses a combo that `orbit_core::agent::normalize_combo` accepted, e.g. "win+t" (Command+T). Returns the reason when it will not.
pub fn press_key(combo: &str) -> Result<(), String> {
    let (mods, key) = parse(combo).ok_or("Not a key combination Orbit presses.")?;
    if refused(&mods, key) || combo == "alt+f4" {
        return Err("That shortcut is not allowed: it can close an app or delete files.".into());
    }
    press_combo(combo)
}

/// Presses a shortcut the user set up for a ring action (`orbit_core::agent::user_combo` form). "win" alone opens Spotlight,
/// as the Windows key opens Start.
pub fn press_combo(combo: &str) -> Result<(), String> {
    const NO: &str = "Not a key combination Orbit presses.";
    if matches!(combo, "win" | "cmd" | "command") {
        keys::wait_released();
        press(&[CMD], 0x31);
        return Ok(());
    }
    let (mods, key) = parse(combo).ok_or(NO)?;
    let code = match key.as_bytes() {
        [b] if b.is_ascii_lowercase() || b.is_ascii_digit() => {
            letter_code(*b as char, mods.contains(&CMD))
        }
        _ => named_vk(key).and_then(keys::code).ok_or(NO)?,
    };
    keys::wait_released();
    press(&mods, code);
    Ok(())
}

/// The app in front: its bundle's name, and whether Orbit may not look into it (unknown, or another user's process, such as
/// the system's password window).
pub fn foreground() -> Option<(String, bool)> {
    let pid = keys::front_pid();
    let name = autoreleasepool(|_| {
        // The bundle's file name: `localizedName` changes with the language, and some executables are all called "Electron".
        let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?;
        let path = app.bundleURL().or_else(|| app.executableURL())?.path()?;
        let path = path.to_string();
        let stem = std::path::Path::new(&path).file_stem()?;
        Some(stem.to_string_lossy().into_owned())
    });
    match name {
        Some(n) => Some((n, !is_ours(pid))),
        None => Some((String::new(), true)),
    }
}

/// True when the process runs as this user. The system refuses to describe other users' processes, which reads as false.
fn is_ours(pid: i32) -> bool {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: the buffer is a proc_bsdinfo of `size` bytes, plain integers for which zero is valid.
    unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        ) == size
            && info.assume_init().pbi_uid == libc::geteuid()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos_are_parsed() {
        assert_eq!(parse("win+shift+t"), Some((vec![CMD, SHIFT], "t")));
        assert_eq!(parse("ctrl+alt+up"), Some((vec![CONTROL, OPTION], "up")));
        assert_eq!(parse("f5"), Some((vec![], "f5")));
        assert_eq!(parse("hyper+a"), None);
        assert_eq!(named_vk("f5"), Some(0x74));
        assert_eq!(named_vk("f13"), None);
        assert_eq!(named_vk("ab"), None);
    }

    #[test]
    fn refused_combos_never_reach_the_keyboard() {
        for c in [
            "win+q",
            "cmd+q",
            "win+shift+q",
            "ctrl+win+q",
            "win+w",
            "win+alt+w",
            "win+alt+escape",
            "win+backspace",
            "win+shift+backspace",
            "alt+f4",
            "super+a",
        ] {
            assert!(press_key(c).is_err(), "{c}");
        }
        assert!(press_combo("ctrl+tt").is_err());
        assert!(press_combo("").is_err());
        assert!(!refused(&[CMD], "c"));
        assert!(!refused(&[], "delete"));
    }

    #[test]
    fn text_is_cut_between_characters() {
        let units = |s: &str| Piece::Text(s.encode_utf16().collect());
        assert_eq!(
            pieces("a\r\nb\tc"),
            [
                units("a"),
                Piece::Key(0x24),
                units("b"),
                Piece::Key(0x30),
                units("c")
            ]
        );
        // 19 units, then a two-unit emoji: it moves whole to the next event.
        let s = "x".repeat(19) + "\u{1F600}";
        assert_eq!(pieces(&s), [units(&"x".repeat(19)), units("\u{1F600}")]);
        assert!(pieces("").is_empty());
    }
}
