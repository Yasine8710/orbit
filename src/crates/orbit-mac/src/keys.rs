//! Key sending and key state through CGEvent. Shortcut specs from `orbit-core` hold Windows virtual-key codes; they are mapped here to
//! Mac key codes. macOS and `global-hotkey` count keys by their place on a US keyboard, so letters are looked up in the current
//! keyboard layout: Q is where A is on a French keyboard, and Cmd+C would be another key on Dvorak.
use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace};
use objc2_application_services::AXUIElement;
use objc2_core_foundation::{
    kCFRunLoopCommonModes, CFBoolean, CFData, CFDictionary, CFNotificationCenter,
    CFNotificationName, CFNotificationSuspensionBehavior, CFRetained, CFRunLoop, CFString, CFType,
};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
};
use std::ffi::{c_ulong, c_void};
use std::ptr::NonNull;
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Marks every event Orbit sends ("ORBT"), so its own event tap lets them pass.
pub(crate) const TAG: i64 = 0x4F52_4254;
const STATE: CGEventSourceStateID = CGEventSourceStateID::CombinedSessionState;

// Left-hand modifier key codes.
pub(crate) const CMD: u16 = 0x37;
pub(crate) const SHIFT: u16 = 0x38;
pub(crate) const OPTION: u16 = 0x3a;
pub(crate) const CONTROL: u16 = 0x3b;

/// The flag of a modifier's Windows virtual-key code.
fn modifier(vk: u16) -> Option<CGEventFlags> {
    Some(match vk {
        0x10 => CGEventFlags::MaskShift,
        0x11 => CGEventFlags::MaskControl,
        0x12 => CGEventFlags::MaskAlternate,
        0x5b | 0x5c => CGEventFlags::MaskCommand,
        _ => return None,
    })
}

/// The Mac key code at a Windows virtual-key code's place on the keyboard. None for a key Macs do not have (F21 to F24).
pub(crate) fn code(vk: u16) -> Option<u16> {
    const LETTERS: [u16; 26] = [
        0x00, 0x0b, 0x08, 0x02, 0x0e, 0x03, 0x05, 0x04, 0x22, 0x26, 0x28, 0x25, 0x2e, 0x2d, 0x1f,
        0x23, 0x0c, 0x0f, 0x01, 0x11, 0x20, 0x09, 0x0d, 0x07, 0x10, 0x06,
    ];
    const DIGITS: [u16; 10] = [0x1d, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1a, 0x1c, 0x19];
    const F: [u16; 20] = [
        0x7a, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6d, 0x67, 0x6f, 0x69, 0x6b, 0x71,
        0x6a, 0x40, 0x4f, 0x50, 0x5a,
    ];
    Some(match vk {
        0x41..=0x5a => LETTERS[(vk - 0x41) as usize],
        0x30..=0x39 => DIGITS[(vk - 0x30) as usize],
        0x70..=0x83 => F[(vk - 0x70) as usize],
        0x20 => 0x31,
        0x0d => 0x24,
        0x1b => 0x35,
        0x09 => 0x30,
        0x08 => 0x33,
        0x2e => 0x75, // forward delete
        0x2d => 0x72, // Insert is Help on a Mac
        0x24 => 0x73,
        0x23 => 0x77,
        0x21 => 0x74,
        0x22 => 0x79,
        0x26 => 0x7e,
        0x28 => 0x7d,
        0x25 => 0x7b,
        0x27 => 0x7c,
        0xc0 => 0x32,
        0xbd => 0x1b,
        0xbb => 0x18,
        0xdb => 0x21,
        0xdd => 0x1e,
        0xdc => 0x2a,
        0xba => 0x29,
        0xde => 0x27,
        0xbc => 0x2b,
        0xbe => 0x2f,
        0xbf => 0x2c,
        _ => return None,
    })
}

/// The flags a real press of this key carries by itself; macOS shortcuts such as Control+Left only match with them.
fn own_flags(code: u16) -> CGEventFlags {
    match code {
        0x7b..=0x7e => CGEventFlags::MaskSecondaryFn | CGEventFlags::MaskNumericPad,
        0x40
        | 0x4f
        | 0x50
        | 0x5a
        | 0x60..=0x65
        | 0x67
        | 0x69..=0x6b
        | 0x6d
        | 0x6f
        | 0x71..=0x7a => CGEventFlags::MaskSecondaryFn,
        _ => CGEventFlags(0),
    }
}

pub(crate) fn source() -> Option<CFRetained<CGEventSource>> {
    let s = CGEventSource::new(STATE)?;
    // By default the user's own mouse and keys go dead for 0.25 s after each event Orbit sends.
    CGEventSource::set_local_events_suppression_interval(Some(&s), 0.0);
    Some(s)
}

/// Tags the event as Orbit's and sends it with these modifiers. macOS adds those the user holds: see `wait_released`.
pub(crate) fn post(e: &CGEvent, flags: CGEventFlags) {
    CGEvent::set_flags(Some(e), flags);
    CGEvent::set_integer_value_field(Some(e), CGEventField::EventSourceUserData, TAG);
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(e));
}

fn key(code: u16, down: bool, flags: CGEventFlags) {
    if let Some(e) = CGEvent::new_keyboard_event(source().as_deref(), code, down) {
        post(&e, flags | own_flags(code));
    }
}

fn flag_of(code: u16) -> CGEventFlags {
    match code {
        CMD => CGEventFlags::MaskCommand,
        SHIFT => CGEventFlags::MaskShift,
        OPTION => CGEventFlags::MaskAlternate,
        CONTROL => CGEventFlags::MaskControl,
        _ => CGEventFlags(0),
    }
}

/// Presses `code` with these modifiers (left-hand key codes) held, then lets everything go.
pub(crate) fn press(mods: &[u16], code: u16) {
    // Spotlight and the app switcher need a moment with Command held before the key counts.
    let pause = || {
        if mods.contains(&CMD) && matches!(code, 0x30 | 0x31) {
            std::thread::sleep(Duration::from_millis(40));
        }
    };
    let mut flags = CGEventFlags(0);
    for &m in mods {
        flags |= flag_of(m);
        key(m, true, flags);
    }
    pause();
    key(code, true, flags);
    key(code, false, flags);
    pause();
    for &m in mods.iter().rev() {
        flags &= !flag_of(m);
        key(m, false, flags);
    }
}

pub fn is_down(vk: u16) -> bool {
    if let Some(flag) = modifier(vk) {
        return CGEventSource::flags_state(STATE).contains(flag);
    }
    place(vk).is_some_and(|c| CGEventSource::key_state(STATE, c))
}

/// True only if every key group has at least one key down. A group is a list of alternatives
/// (for example left or right Ctrl). An empty spec reads as "not held", so a push-to-talk recording ends.
pub fn held(groups: &[&[u16]]) -> bool {
    !groups.is_empty() && groups.iter().all(|g| g.iter().any(|k| is_down(*k)))
}

/// Waits up to a second until the user lets go of the shortcut's modifiers: macOS adds physically held ones to every key sent,
/// whatever its flags say, so Cmd+C would reach the app as Cmd+Option+C. Not for the main thread.
pub(crate) fn wait_released() {
    let mods = [0x10, 0x11, 0x12, 0x5b].into_iter().filter_map(modifier);
    let mods = mods.fold(CGEventFlags(0), |all, m| all | m);
    let t = Instant::now();
    // The hardware's own state: keys Orbit sends do not count.
    while CGEventSource::flags_state(CGEventSourceStateID::HIDSystemState).intersects(mods)
        && t.elapsed() < Duration::from_secs(1)
    {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Sends Cmd+`letter`. The shortcut's own modifiers are released first, but only if still held.
fn send_cmd(letter: char) {
    wait_released();
    let held = CGEventSource::flags_state(STATE);
    for (flag, left, right) in [
        (CGEventFlags::MaskControl, CONTROL, 0x3e),
        (CGEventFlags::MaskAlternate, OPTION, 0x3d),
        (CGEventFlags::MaskShift, SHIFT, 0x3c),
    ] {
        if held.contains(flag) {
            key(left, false, CGEventFlags(0));
            key(right, false, CGEventFlags(0));
        }
    }
    press(&[CMD], letter_code(letter, true));
}

pub fn send_copy() {
    send_cmd('c');
}

pub fn send_paste() {
    send_cmd('v');
}

// ---- keyboard layout ---------------------------------------------------------------------------

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: &'static CFString;
    fn TISCopyCurrentKeyboardLayoutInputSource() -> Option<NonNull<CFType>>;
    fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> Option<NonNull<CFType>>;
    fn TISGetInputSourceProperty(source: &CFType, key: &CFString) -> *const CFData;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const u8,
        code: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead_keys: *mut u32,
        max: c_ulong,
        len: *mut c_ulong,
        out: *mut u16,
    ) -> i32;
}

/// (character, with Command held, key code)
type Layout = Vec<(char, bool, u16)>;

/// Letters and digits of the current layout; those a non-Latin layout lacks come from the user's last Latin one.
/// Main thread only: macOS 15 and later stop the app when these functions run on another thread.
fn read_layout() -> Layout {
    let mut list = Layout::new();
    for copy in [
        TISCopyCurrentKeyboardLayoutInputSource,
        TISCopyCurrentASCIICapableKeyboardLayoutInputSource,
    ] {
        // SAFETY: a Copy function without arguments; the +1 reference is owned by the CFRetained.
        let Some(src) = (unsafe { copy().map(|p| CFRetained::from_raw(p)) }) else {
            continue;
        };
        // SAFETY: a Get function: the data belongs to `src`, which outlives every use below. Null is handled.
        let data =
            unsafe { TISGetInputSourceProperty(&src, kTISPropertyUnicodeKeyLayoutData).as_ref() };
        let Some(data) = data else { continue };
        for cmd in [true, false] {
            for code in 0..=0x32u16 {
                let (mut dead, mut len, mut out) = (0u32, 0 as c_ulong, [0u16; 4]);
                // SAFETY: the layout bytes live as long as `data`; `out` holds the 4 units given as the maximum.
                let status = unsafe {
                    UCKeyTranslate(
                        data.byte_ptr(),
                        code,
                        0,              // key down
                        u32::from(cmd), // Carbon's cmdKey, shifted right by 8
                        u32::from(LMGetKbdType()),
                        1, // no dead keys
                        &mut dead,
                        out.len() as c_ulong,
                        &mut len,
                        out.as_mut_ptr(),
                    )
                };
                if status != 0 || len != 1 {
                    continue;
                }
                let Some(c) = char::from_u32(out[0].into()).filter(char::is_ascii_alphanumeric)
                else {
                    continue;
                };
                let c = c.to_ascii_lowercase();
                if !list.iter().any(|(k, m, _)| (*k, *m) == (c, cmd)) {
                    list.push((c, cmd, code));
                }
            }
        }
    }
    list
}

/// The key that types `c` (a-z, 0-9) in the current layout, alone or with Command held. Falls back to its US place.
pub(crate) fn letter_code(c: char, cmd: bool) -> u16 {
    static LAST: Mutex<Layout> = Mutex::new(Vec::new());
    // SAFETY: only compares the calling thread with the main one.
    let fresh = if unsafe { libc::pthread_main_np() } != 0 {
        Some(read_layout())
    } else {
        let (tx, rx) = mpsc::channel();
        on_main(move || {
            let _ = tx.send(read_layout());
        });
        rx.recv_timeout(Duration::from_millis(300)).ok() // a busy main thread: the layout seen last time
    };
    let mut last = LAST.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(l) = fresh.filter(|l| !l.is_empty()) {
        *last = l;
    }
    last.iter()
        .find(|(k, m, _)| (*k, *m) == (c, cmd))
        .map(|(_, _, code)| *code)
        .or_else(|| code(c.to_ascii_uppercase() as u16))
        .unwrap_or(0)
}

/// The layout the shortcuts were registered with. Apart from the one above, so that no change of layout is missed.
static SHORTCUTS: Mutex<Layout> = Mutex::new(Vec::new());

/// Reads the layout for the shortcuts. True if letters moved: register them again. Main thread only.
pub fn layout_changed() -> bool {
    let now = read_layout();
    let mut last = SHORTCUTS.lock().unwrap_or_else(|p| p.into_inner());
    let changed = !now.is_empty() && *last != now;
    if changed {
        *last = now;
    }
    changed
}

/// The Mac key code of a shortcut's key: letters by the layout, the others by their US place.
fn place(vk: u16) -> Option<u16> {
    let letter = u8::try_from(vk).ok().filter(u8::is_ascii_uppercase);
    let c = letter.map(|b| char::from(b.to_ascii_lowercase()));
    let last = SHORTCUTS.lock().unwrap_or_else(|p| p.into_inner());
    let found = last.iter().find(|(k, cmd, _)| Some(*k) == c && !cmd);
    found.map(|(_, _, place)| *place).or_else(|| code(vk))
}

const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// The keys that are not letters on a US keyboard but may be on another: name in a shortcut, name in a page, virtual-key code.
const OTHERS: [(&str, &str, u16); 11] = [
    ("`", "Backquote", 0xc0),
    ("-", "Minus", 0xbd),
    ("=", "Equal", 0xbb),
    ("[", "BracketLeft", 0xdb),
    ("]", "BracketRight", 0xdd),
    ("\\", "Backslash", 0xdc),
    (";", "Semicolon", 0xba),
    ("'", "Quote", 0xde),
    (",", "Comma", 0xbc),
    (".", "Period", 0xbe),
    ("/", "Slash", 0xbf),
];

/// The name of the US key at the place of this shortcut key: "A" for "Q" on a French keyboard.
pub fn us_key(key: &str) -> &str {
    let [letter @ b'A'..=b'Z'] = key.as_bytes() else {
        return key;
    };
    let here = place(u16::from(*letter));
    let letters = (0..26).map(|i| (&LETTERS[i..=i], 0x41 + i as u16));
    let mut all = letters.chain(OTHERS.map(|(name, _, vk)| (name, vk)));
    all.find(|(_, vk)| code(*vk) == here)
        .map_or(key, |(name, _)| name)
}

/// The letter of the key a page calls `dom` ("KeyA" is the US A, whatever is printed on it), alone or with Command held.
/// None if the key types no letter. The inverse of `place`, so a recorded shortcut is always the key that was pressed.
pub fn letter_of(dom: &str, cmd: bool) -> Option<char> {
    let vk = match dom.strip_prefix("Key").map(str::as_bytes) {
        Some([b @ b'A'..=b'Z']) => u16::from(*b),
        _ => OTHERS.iter().find(|(_, name, _)| *name == dom)?.2,
    };
    let last = SHORTCUTS.lock().unwrap_or_else(|p| p.into_inner());
    if last.is_empty() {
        return char::from_u32(vk.into()).filter(char::is_ascii_uppercase); // no layout could be read: the US one
    }
    let here = code(vk)?;
    let found = last
        .iter()
        .find(|(c, m, place)| c.is_ascii_alphabetic() && *m == cmd && *place == here);
    found.map(|(c, _, _)| c.to_ascii_uppercase())
}

static ON_LAYOUT: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Runs `f` on the main thread each time the user picks another keyboard. Call once, on the main thread.
pub fn on_layout_change(f: impl Fn() + Send + Sync + 'static) {
    unsafe extern "C-unwind" fn changed(
        _: *mut CFNotificationCenter,
        _: *mut c_void,
        _: *const CFNotificationName,
        _: *const c_void,
        _: *const CFDictionary,
    ) {
        if let Some(f) = ON_LAYOUT.get() {
            f();
        }
    }
    if ON_LAYOUT.set(Box::new(f)).is_err() {
        return;
    }
    let Some(center) = CFNotificationCenter::distributed_center() else {
        return;
    };
    let name =
        CFString::from_static_str("com.apple.Carbon.TISNotifySelectedKeyboardInputSourceChanged");
    // At once: by default an app that is not in front, as Orbit nearly always is, gets it only when it comes to the front.
    // SAFETY: `changed` has the callback's signature and uses none of its pointers; no observer or object is passed.
    unsafe {
        center.add_observer(
            std::ptr::null(),
            Some(changed),
            Some(&name),
            std::ptr::null(),
            CFNotificationSuspensionBehavior::DeliverImmediately,
        );
    }
}

/// Runs `f` on the main thread soon, without waiting for it.
pub(crate) fn on_main(f: impl Fn() + Send + 'static) {
    let Some(main) = CFRunLoop::main() else {
        return;
    };
    let block = RcBlock::new(f);
    // SAFETY: the mode is a CFString constant; the run loop copies the block and `f` is Send, so it may run on the main thread.
    unsafe { main.perform_block(kCFRunLoopCommonModes.map(|m| m.as_ref()), Some(&block)) };
    main.wake_up();
}

// ---- front app ---------------------------------------------------------------------------------

pub(crate) fn front_pid() -> i32 {
    autoreleasepool(|_| {
        NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .map_or(0, |a| a.processIdentifier())
    })
}

/// The front app's process id (0: none). The macOS form of a foreground window handle.
pub fn grab_foreground() -> isize {
    front_pid() as isize
}

/// Gives the keyboard back to that app. Off the main thread it returns once the app is in front, or after half a second.
pub fn restore_foreground(pid: isize) {
    let pid = pid as i32;
    if pid <= 0 {
        return;
    }
    let sent = autoreleasepool(|_| {
        NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
            .map(|a| a.activateWithOptions(NSApplicationActivationOptions(0)))
    });
    if sent.is_none() || front_pid() == pid {
        return; // the app has quit, or is in front already
    }
    // macOS 14 may refuse an activation asked by a background app; the Accessibility API may still do it.
    // SAFETY: AXFrontmost takes a CFBoolean; the timeout keeps a hung app from blocking Orbit.
    unsafe {
        let app = AXUIElement::new_application(pid);
        app.set_messaging_timeout(0.25);
        app.set_attribute_value(
            &CFString::from_static_str("AXFrontmost"),
            CFBoolean::new(true),
        );
    }
    // SAFETY: only compares the calling thread with the main one.
    if unsafe { libc::pthread_main_np() } != 0 {
        return; // the front app is only updated by the main run loop: waiting here would never see it change
    }
    let t = Instant::now();
    while front_pid() != pid && t.elapsed() < Duration::from_millis(500) {
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn foreground_is_self() -> bool {
    front_pid() as u32 == std::process::id()
}

/// Nothing to cancel: releasing Option opens no menu on macOS.
pub fn cancel_alt_menu() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_spec_is_not_held() {
        assert!(!held(&[]));
    }

    #[test]
    fn an_unmapped_key_is_up() {
        assert!(!held(&[&[0xFE]]));
    }

    #[test]
    fn a_shortcut_letter_is_registered_where_the_layout_has_it() {
        assert_eq!(
            (us_key("Q"), us_key(";"), us_key("Space")),
            ("Q", ";", "Space")
        );
        // A French keyboard: Q at the US A, M at the US semicolon.
        assert_eq!(letter_of("KeyQ", false), Some('Q'));
        *SHORTCUTS.lock().unwrap() =
            vec![('q', false, 0x00), ('m', false, 0x29), ('a', true, 0x00)];
        assert_eq!((us_key("Q"), us_key("M"), us_key("B")), ("A", ";", "B"));
        assert_eq!(place(0x51), Some(0x00));
        // What the recorder in Settings stores for a pressed key. The US M types a comma there, which is no letter.
        for (dom, cmd, want) in [
            ("KeyA", false, Some('Q')),
            ("Semicolon", false, Some('M')),
            ("KeyM", false, None),
            ("KeyA", true, Some('A')),
            ("Digit1", false, None),
        ] {
            assert_eq!(letter_of(dom, cmd), want, "{dom}");
        }
        SHORTCUTS.lock().unwrap().clear();
    }

    #[test]
    fn keys_map_to_mac_codes() {
        for (vk, want) in [
            (0x41, 0x00), // A
            (0x43, 0x08), // C
            (0x4d, 0x2e), // M
            (0x51, 0x0c), // Q
            (0x56, 0x09), // V
            (0x5a, 0x06), // Z
            (0x30, 0x1d), // 0
            (0x35, 0x17), // 5
            (0x36, 0x16), // 6
            (0x20, 0x31), // Space
            (0x70, 0x7a), // F1
            (0x78, 0x65), // F9
            (0x83, 0x5a), // F20
        ] {
            assert_eq!(code(vk), Some(want), "{vk:#x}");
        }
        assert_eq!(code(0x84), None); // F21
        assert_eq!(code(0x11), None); // modifiers are read from the flags
    }

    #[test]
    fn no_two_keys_share_a_code() {
        let mut seen = std::collections::HashSet::new();
        for c in (0..=0xffu16).filter_map(code) {
            assert!(seen.insert(c), "{c:#x}");
        }
    }
}
