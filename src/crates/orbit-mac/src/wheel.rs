//! Mouse listener (`CGEventTap`), running only while needed:
//! 1. Wheel scrolling, click-after-wheel and outside-click dismissal while the Ring/Stack menu is open
//! 2. Opt-in quick mouse trigger (`Option+Right`, `Control+Right`, `Middle-click`, or holding the right button) to open the menu
//! 3. Opt-in drag / double-click selection detection for the floating selection badge
//! 4. Outside-click / wheel dismissal for the floating selection badge
//! 5. Outside-click dismissal for the answer card
//!
//! The tap lives on its own thread, so a busy main thread never slows the user's mouse. It needs the Accessibility permission:
//! without it nothing is listened to, and the thread looks again every second while something wants the mouse.
use crate::keys::{on_main, TAG};
use crate::permissions::accessibility_granted;
use objc2_app_kit::NSCursor;
use objc2_core_foundation::{
    kCFRunLoopDefaultMode, CFMachPort, CFRetained, CFRunLoop, CFRunLoopRunResult,
};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventTapLocation, CGEventTapOptions,
    CGEventTapPlacement, CGEventTapProxy, CGEventType,
};
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, Once, OnceLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerMode {
    Off,
    AltRight,
    CtrlRight,
    Middle,
    /// Hold the right button: a press shorter than the hold time is handed on as a normal right click.
    RightHold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RectI {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl RectI {
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseEv {
    /// Wheel delta: positive is up, 120 per notch.
    Wheel(i32),
    /// Left button released while ring clicks are captured (after a wheel step).
    Click,
    /// A button pressed outside the open Ring/Stack menu, while clicks are not captured. The click still reaches the app.
    Dismiss,
    /// Click or wheel outside the open floating badge.
    DismissBadge,
    /// A button went down at `(x, y)` while `watch_presses` is on. The click still reaches the app.
    Press(Option<(i32, i32)>),
    /// Configured quick mouse trigger fired at `(x, y)`.
    QuickOpen(i32, i32),
    /// Drag or double-click ended at `(x, y)`; the flag tells whether the pointer was a text cursor.
    SelectionCandidate(i32, i32, bool),
    /// The right button held for `RightHold` was let go after the menu opened.
    HoldRelease,
}

type Sink = Box<dyn Fn(MouseEv) + Send>;

/// How far the held right button may move before it counts as a drag, in points (#147).
const HOLD_SLOP: i32 = 16;

// ---- decisions: no system call below, up to the tap ----------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    LeftDown,
    LeftUp,
    RightDown,
    RightUp,
    MiddleDown,
    MiddleUp,
    /// Moved with a button down.
    Drag,
    Wheel(i32),
}

#[derive(Debug, Clone, Copy)]
struct Input {
    kind: Kind,
    x: i32,
    y: i32,
    ms: u64,
    /// 2 for the second click of a double click, by the user's own double-click speed.
    clicks: i64,
    ctrl: bool,
    alt: bool,
    shift: bool,
    cmd: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Verdict {
    Pass,
    Swallow,
    /// Swallow a right press but keep it, and start the hold timer.
    Hold,
    /// The app never saw the button go down: it gets a plain pointer move, and so does the menu under the pointer.
    AsMove,
    /// Give the app the press kept back, then this event.
    Replay,
}

struct Mouse {
    has_sink: bool,
    ring_active: bool,
    ring_bounds: Option<RectI>,
    badge: Option<RectI>,
    presses: bool,
    sel_btn: bool,
    trigger: TriggerMode,
    /// How long a right press is held back before `RightHold` opens the menu.
    hold_ms: u32,
    clicks: bool,
    down: bool,
    swallow_r: bool,
    swallow_m: bool,
    /// Where and when a left press that may select text went down.
    press: Option<(i32, i32, u64)>,
    /// A right press held back for `RightHold`: where it went down, and whether the menu already opened for it.
    hold: Option<(i32, i32)>,
    hold_fired: bool,
    /// Counts held presses, so an old timer cannot fire for a new press.
    hold_gen: u64,
}

impl Mouse {
    const fn new() -> Self {
        Mouse {
            has_sink: false,
            ring_active: false,
            ring_bounds: None,
            badge: None,
            presses: false,
            sel_btn: false,
            trigger: TriggerMode::Off,
            hold_ms: 350,
            clicks: false,
            down: false,
            swallow_r: false,
            swallow_m: false,
            press: None,
            hold: None,
            hold_fired: false,
            hold_gen: 0,
        }
    }

    fn needed(&self) -> bool {
        self.has_sink
            && (self.ring_active
                || self.badge.is_some()
                || self.presses
                || self.sel_btn
                || self.trigger != TriggerMode::Off)
    }

    /// Forgets every half-done gesture: the tap stopped, so a release may have been missed.
    fn reset(&mut self) {
        self.clicks = false;
        self.down = false;
        self.swallow_r = false;
        self.swallow_m = false;
        self.press = None;
        self.hold = None;
        self.hold_fired = false;
    }

    fn handle(&mut self, i: Input, out: &mut Vec<MouseEv>) -> Verdict {
        let (x, y) = (i.x, i.y);
        let in_badge = self.badge.is_some_and(|b| b.contains(x, y));
        let outside_badge = self.badge.is_some() && !in_badge;
        if matches!(i.kind, Kind::LeftDown | Kind::RightDown | Kind::MiddleDown) {
            // A press outside the open menu closes it, unless clicks are captured.
            if self.ring_active
                && !self.clicks
                && self.ring_bounds.is_some_and(|r| !r.contains(x, y))
            {
                out.push(MouseEv::Dismiss);
            }
            if self.presses {
                out.push(MouseEv::Press(Some((x, y)))); // after Dismiss: a click away from the menu and the card closes both
            }
        }
        match i.kind {
            Kind::Wheel(delta) => {
                if self.ring_active {
                    if delta != 0 {
                        out.push(MouseEv::Wheel(delta));
                    }
                    return Verdict::Swallow;
                }
                if self.badge.is_some() && delta != 0 {
                    out.push(MouseEv::DismissBadge);
                }
            }
            Kind::RightDown => {
                if in_badge {
                    return Verdict::Pass;
                }
                let triggered = !i.shift
                    && !i.cmd
                    && match self.trigger {
                        TriggerMode::AltRight => i.alt && !i.ctrl,
                        TriggerMode::CtrlRight => i.ctrl && !i.alt,
                        _ => false,
                    };
                if triggered {
                    self.swallow_r = true;
                    return Verdict::Swallow;
                }
                if outside_badge {
                    out.push(MouseEv::DismissBadge);
                }
                if self.trigger == TriggerMode::RightHold && !(i.ctrl || i.alt || i.shift || i.cmd)
                {
                    self.hold = Some((x, y));
                    self.hold_fired = false;
                    self.hold_gen += 1;
                    return Verdict::Hold;
                }
            }
            Kind::RightUp => {
                if std::mem::take(&mut self.swallow_r) {
                    out.push(MouseEv::QuickOpen(x, y));
                    return Verdict::Swallow;
                }
                if self.hold.take().is_some() {
                    if std::mem::take(&mut self.hold_fired) {
                        out.push(MouseEv::HoldRelease);
                        return Verdict::Swallow;
                    }
                    return Verdict::Replay;
                }
            }
            Kind::MiddleDown => {
                if self.trigger == TriggerMode::Middle {
                    self.swallow_m = true;
                    return Verdict::Swallow;
                }
                if outside_badge {
                    out.push(MouseEv::DismissBadge);
                }
            }
            Kind::MiddleUp => {
                if std::mem::take(&mut self.swallow_m) {
                    out.push(MouseEv::QuickOpen(x, y));
                    return Verdict::Swallow;
                }
            }
            Kind::LeftDown => {
                if self.ring_active && self.clicks {
                    self.down = true;
                    return Verdict::Swallow;
                }
                if outside_badge {
                    out.push(MouseEv::DismissBadge);
                }
                self.press =
                    (self.sel_btn && !self.ring_active && !in_badge).then_some((x, y, i.ms));
            }
            Kind::LeftUp => {
                if self.ring_active && std::mem::take(&mut self.down) {
                    out.push(MouseEv::Click);
                    return Verdict::Swallow;
                }
                if let Some((px, py, ms)) = self.press.take() {
                    let (dx, dy) = (i64::from(x - px), i64::from(y - py));
                    let far = dx * dx + dy * dy;
                    let drag = far >= 100 && i.ms.saturating_sub(ms) < 10_000;
                    let double = far < 64 && i.clicks >= 2;
                    if !self.ring_active && !in_badge && (drag || double) {
                        out.push(MouseEv::SelectionCandidate(x, y, false));
                    }
                }
            }
            Kind::Drag => {
                if let (Some((hx, hy)), false) = (self.hold, self.hold_fired) {
                    // A real drag: give the press to the app now and stop waiting.
                    if (x - hx).abs() >= HOLD_SLOP || (y - hy).abs() >= HOLD_SLOP {
                        self.hold = None;
                        return Verdict::Replay;
                    }
                }
                if self.hold.is_some() || self.swallow_r || self.swallow_m || self.down {
                    return Verdict::AsMove;
                }
            }
        }
        Verdict::Pass
    }
}

/// A wheel event in Windows units (120 a notch). A notched wheel counts one notch an event, whatever the acceleration says; a
/// trackpad or Magic Mouse counts 40 points as a notch, and its glide after the fingers lift counts nothing.
fn wheel_delta(continuous: bool, gliding: bool, lines: i64, points: i64) -> i32 {
    if gliding {
        0
    } else if continuous {
        (points.clamp(-10_000, 10_000) * 3) as i32
    } else {
        lines.signum() as i32 * 120
    }
}

// ---- the tap -------------------------------------------------------------------------------------

static MOUSE: Mutex<Mouse> = Mutex::new(Mouse::new());
static WAKE: Condvar = Condvar::new();
static SINK: Mutex<Option<Sink>> = Mutex::new(None);
static TAP_ON: AtomicBool = AtomicBool::new(false);
/// Whether the pointer was a text cursor when the left button last went down.
static DOWN_IBEAM: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The tap thread's own: the tap, to switch it on again, and the right press kept back.
    static PORT: RefCell<Option<CFRetained<CFMachPort>>> = const { RefCell::new(None) };
    static KEPT: RefCell<Option<CFRetained<CGEvent>>> = const { RefCell::new(None) };
}

fn mouse() -> MutexGuard<'static, Mouse> {
    MOUSE.lock().unwrap_or_else(|p| p.into_inner())
}

fn send(ev: MouseEv) {
    if let Some(f) = SINK.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
        f(ev);
    }
}

/// Starts or wakes the tap thread when something wants the mouse. When nothing does, the thread stops the tap by itself.
fn sync(mut m: MutexGuard<Mouse>) {
    if !m.needed() {
        m.reset();
        return;
    }
    drop(m);
    static THREAD: Once = Once::new();
    THREAD.call_once(|| {
        std::thread::spawn(tap_thread);
    });
    WAKE.notify_one();
}

fn tap_thread() {
    loop {
        let mut m = mouse();
        while !m.needed() {
            m = WAKE.wait(m).unwrap_or_else(|p| p.into_inner());
        }
        drop(m);
        if !accessibility_granted() || !listen() {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

/// Whether macOS lets Orbit filter events now. `AXIsProcessTrusted` alone stays true after the user removes Orbit from the
/// Accessibility list; only starting a tap tells. This one asks for null events, which nothing sends.
fn may_filter() -> bool {
    // SAFETY: as in `listen`.
    let probe = unsafe {
        CGEvent::tap_create(
            CGEventTapLocation::SessionEventTap,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::Default,
            1 << CGEventType::Null.0,
            Some(on_event),
            std::ptr::null_mut(),
        )
    };
    probe.is_some_and(|p| {
        close(&p);
        true
    })
}

/// Off first: a tap invalidated while on holds the user's next event until it times out.
fn close(port: &CFMachPort) {
    CGEvent::tap_enable(port, false);
    port.invalidate(); // removes its run loop source too
}

/// Runs the tap until nothing needs it. False when macOS would not start or keep it.
fn listen() -> bool {
    let mask = [
        CGEventType::LeftMouseDown,
        CGEventType::LeftMouseUp,
        CGEventType::RightMouseDown,
        CGEventType::RightMouseUp,
        CGEventType::OtherMouseDown,
        CGEventType::OtherMouseUp,
        CGEventType::LeftMouseDragged,
        CGEventType::RightMouseDragged,
        CGEventType::OtherMouseDragged,
        CGEventType::ScrollWheel,
    ]
    .iter()
    .fold(0u64, |m, t| m | 1 << t.0);
    // SAFETY: `on_event` has the callback's signature, needs no user data, and is a static function.
    let port = unsafe {
        CGEvent::tap_create(
            CGEventTapLocation::SessionEventTap,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::Default,
            mask,
            Some(on_event),
            std::ptr::null_mut(),
        )
    };
    let Some(port) = port else { return false };
    let source = CFMachPort::new_run_loop_source(None, Some(&port), 0);
    let (Some(source), Some(run_loop)) = (source, CFRunLoop::current()) else {
        close(&port);
        return false;
    };
    // SAFETY: a constant string of CoreFoundation.
    let mode = unsafe { kCFRunLoopDefaultMode };
    run_loop.add_source(Some(&source), mode);
    PORT.with(|p| *p.borrow_mut() = Some(port.clone()));
    TAP_ON.store(true, Ordering::SeqCst);
    let mut ok = true;
    // A tap that outlives its permission blocks the whole mouse, so the permission is read again every second.
    while ok && mouse().needed() {
        ok = CFRunLoop::run_in_mode(mode, 1.0, false) != CFRunLoopRunResult::Finished
            && accessibility_granted()
            && may_filter();
    }
    TAP_ON.store(false, Ordering::SeqCst);
    close(&port);
    PORT.with(|p| p.borrow_mut().take());
    KEPT.with(|k| k.borrow_mut().take());
    mouse().reset();
    ok
}

unsafe extern "C-unwind" fn on_event(
    proxy: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    _: *mut c_void,
) -> *mut CGEvent {
    let pass = event.as_ptr();
    if kind == CGEventType::TapDisabledByTimeout || kind == CGEventType::TapDisabledByUserInput {
        mouse().reset();
        PORT.with(|p| {
            if let Some(port) = p.borrow().as_ref() {
                CGEvent::tap_enable(port, true);
            }
        });
        return pass;
    }
    // SAFETY: the system keeps the event alive for the length of the callback.
    let e = unsafe { event.as_ref() };
    let field = |f| CGEvent::integer_value_field(Some(e), f);
    if field(CGEventField::EventSourceUserData) == TAG {
        return pass;
    }
    let middle = field(CGEventField::MouseEventButtonNumber) == 2;
    let kind = match kind {
        CGEventType::LeftMouseDown => Kind::LeftDown,
        CGEventType::LeftMouseUp => Kind::LeftUp,
        CGEventType::RightMouseDown => Kind::RightDown,
        CGEventType::RightMouseUp => Kind::RightUp,
        CGEventType::OtherMouseDown if middle => Kind::MiddleDown,
        CGEventType::OtherMouseUp if middle => Kind::MiddleUp,
        CGEventType::LeftMouseDragged
        | CGEventType::RightMouseDragged
        | CGEventType::OtherMouseDragged => Kind::Drag,
        CGEventType::ScrollWheel => Kind::Wheel(wheel_delta(
            field(CGEventField::ScrollWheelEventIsContinuous) != 0,
            field(CGEventField::ScrollWheelEventMomentumPhase) != 0,
            field(CGEventField::ScrollWheelEventDeltaAxis1),
            field(CGEventField::ScrollWheelEventPointDeltaAxis1),
        )),
        _ => return pass,
    };
    static START: OnceLock<Instant> = OnceLock::new();
    let at = CGEvent::location(Some(e));
    let flags = CGEvent::flags(Some(e));
    let input = Input {
        kind,
        x: at.x.floor() as i32,
        y: at.y.floor() as i32,
        ms: START.get_or_init(Instant::now).elapsed().as_millis() as u64,
        clicks: field(CGEventField::MouseEventClickState),
        ctrl: flags.contains(CGEventFlags::MaskControl),
        alt: flags.contains(CGEventFlags::MaskAlternate),
        shift: flags.contains(CGEventFlags::MaskShift),
        cmd: flags.contains(CGEventFlags::MaskCommand),
    };
    let mut out = vec![];
    let (verdict, hold, selecting) = {
        let mut m = mouse();
        let v = m.handle(input, &mut out);
        (v, (m.hold_gen, m.hold_ms), m.press.is_some())
    };
    if kind == Kind::LeftDown && selecting {
        on_main(|| DOWN_IBEAM.store(cursor_is_ibeam(), Ordering::SeqCst));
    }
    for ev in out {
        match ev {
            MouseEv::SelectionCandidate(x, y, _) => on_main(move || {
                let text = cursor_is_ibeam() || DOWN_IBEAM.load(Ordering::SeqCst);
                send(MouseEv::SelectionCandidate(x, y, text));
            }),
            ev => send(ev),
        }
    }
    match verdict {
        Verdict::Pass => pass,
        Verdict::Swallow => std::ptr::null_mut(),
        Verdict::Hold => {
            KEPT.with(|k| *k.borrow_mut() = CGEvent::new_copy(Some(e)));
            std::thread::spawn(move || hold_timer(hold.0, hold.1));
            std::ptr::null_mut()
        }
        Verdict::AsMove => {
            CGEvent::set_type(Some(e), CGEventType::MouseMoved);
            pass
        }
        Verdict::Replay => {
            if let Some(down) = KEPT.with(|k| k.borrow_mut().take()) {
                // SAFETY: `proxy` is the one this callback was given; the press goes out before the event returned below.
                unsafe { CGEvent::tap_post_event(proxy, Some(&down)) };
            }
            pass
        }
    }
}

/// The held press lasted the hold time: open the menu where it went down.
fn hold_timer(gen: u64, ms: u32) {
    std::thread::sleep(Duration::from_millis(ms.into()));
    let mut m = mouse();
    if m.hold_gen != gen || m.hold_fired {
        return;
    }
    if let Some((x, y)) = m.hold {
        m.hold_fired = true;
        // Still locked: a release at this very moment must be reported after the menu opened, or the menu would stay.
        send(MouseEv::QuickOpen(x, y));
    }
}

/// True when the pointer is the text cursor, in whatever app. Main thread only.
/// shortcut: compares size and hot spot, and macOS says `currentSystemCursor` will return nil one day; the badge then shows only
/// where the Accessibility API gives the text. Find another sign of text if that happens.
fn cursor_is_ibeam() -> bool {
    #[allow(deprecated)]
    let Some(now) = NSCursor::currentSystemCursor() else {
        return false;
    };
    let ibeam = NSCursor::IBeamCursor();
    now.hotSpot() == ibeam.hotSpot() && now.image().size() == ibeam.image().size()
}

// ---- called by the app -----------------------------------------------------------------------------

/// Configures the opt-in mouse listeners. The sink must return fast (post an event, nothing more).
pub fn configure(
    selection_button: bool,
    trigger: TriggerMode,
    hold_ms: u32,
    sink: impl Fn(MouseEv) + Send + 'static,
) {
    *SINK.lock().unwrap_or_else(|p| p.into_inner()) = Some(Box::new(sink));
    let mut m = mouse();
    m.has_sink = true;
    m.sel_btn = selection_button;
    m.trigger = trigger;
    m.hold_ms = hold_ms;
    sync(m);
}

/// Marks the Ring/Stack menu as open (with its window rectangle) or closed.
pub fn set_ring_active(active: bool, bounds: Option<RectI>) {
    let mut m = mouse();
    m.ring_active = active;
    m.ring_bounds = bounds.filter(|_| active);
    m.clicks = false;
    m.down = false;
    if active {
        m.press = None;
    }
    sync(m);
}

/// After a wheel step: the next left click anywhere is swallowed and reported as `MouseEv::Click`.
pub fn arm_click() {
    let mut m = mouse();
    m.clicks = m.ring_active && TAP_ON.load(Ordering::SeqCst);
}

/// The pointer moved onto another action: clicks reach the menu (and the apps) again.
pub fn disarm_click() {
    let mut m = mouse();
    m.clicks = false;
    m.down = false;
}

/// Sets or clears the open floating badge bounds.
pub fn set_badge_rect(rect: Option<RectI>) {
    let mut m = mouse();
    m.badge = rect;
    sync(m);
}

/// Reports every button press as `MouseEv::Press` while the answer card is open.
pub fn watch_presses(on: bool) {
    let mut m = mouse();
    m.presses = on;
    sync(m);
}

pub fn stop() {
    let mut m = mouse();
    let hold_gen = m.hold_gen;
    *m = Mouse::new();
    m.hold_gen = hold_gen; // a timer still running must not match a later press
    drop(m);
    *SINK.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(kind: Kind, x: i32, y: i32) -> Input {
        Input {
            kind,
            x,
            y,
            ms: 0,
            clicks: 1,
            ctrl: false,
            alt: false,
            shift: false,
            cmd: false,
        }
    }

    fn run(m: &mut Mouse, i: Input) -> (Verdict, Vec<MouseEv>) {
        let mut out = vec![];
        (m.handle(i, &mut out), out)
    }

    fn with(trigger: TriggerMode) -> Mouse {
        let mut m = Mouse::new();
        m.has_sink = true;
        m.trigger = trigger;
        m
    }

    const BOX: RectI = RectI {
        x: 100,
        y: 200,
        w: 50,
        h: 40,
    };

    #[test]
    fn rect_contains_half_open_bounds() {
        assert!(BOX.contains(100, 200));
        assert!(BOX.contains(149, 239));
        assert!(!BOX.contains(150, 200));
        assert!(!BOX.contains(100, 240));
        assert!(!BOX.contains(99, 200));
    }

    #[test]
    fn tap_not_needed_when_defaults_off() {
        let mut m = with(TriggerMode::Off);
        assert!(!m.needed());
        m.ring_active = true;
        assert!(m.needed());
        m.has_sink = false;
        assert!(!m.needed());
    }

    #[test]
    fn the_open_menu_takes_the_wheel_and_nothing_else_does() {
        let mut m = with(TriggerMode::Off);
        assert_eq!(
            run(&mut m, at(Kind::Wheel(120), 0, 0)),
            (Verdict::Pass, vec![])
        );
        m.badge = Some(BOX);
        assert_eq!(
            run(&mut m, at(Kind::Wheel(120), 0, 0)),
            (Verdict::Pass, vec![MouseEv::DismissBadge])
        );
        m.ring_active = true;
        assert_eq!(
            run(&mut m, at(Kind::Wheel(-120), 0, 0)),
            (Verdict::Swallow, vec![MouseEv::Wheel(-120)])
        );
        assert_eq!(
            run(&mut m, at(Kind::Wheel(0), 0, 0)),
            (Verdict::Swallow, vec![])
        );
    }

    #[test]
    fn a_click_outside_closes_the_menu_unless_captured() {
        let mut m = with(TriggerMode::Off);
        m.ring_active = true;
        m.ring_bounds = Some(BOX);
        assert_eq!(
            run(&mut m, at(Kind::LeftDown, 0, 0)),
            (Verdict::Pass, vec![MouseEv::Dismiss])
        );
        assert_eq!(
            run(&mut m, at(Kind::LeftDown, 110, 210)),
            (Verdict::Pass, vec![])
        );
        m.clicks = true;
        assert_eq!(
            run(&mut m, at(Kind::LeftDown, 0, 0)),
            (Verdict::Swallow, vec![])
        );
        assert_eq!(run(&mut m, at(Kind::Drag, 3, 0)).0, Verdict::AsMove);
        assert_eq!(
            run(&mut m, at(Kind::LeftUp, 0, 0)),
            (Verdict::Swallow, vec![MouseEv::Click])
        );
        // A release whose press the app saw stays the app's.
        assert_eq!(run(&mut m, at(Kind::LeftUp, 0, 0)), (Verdict::Pass, vec![]));
    }

    #[test]
    fn presses_are_reported_only_while_watched() {
        let mut m = with(TriggerMode::Off);
        assert_eq!(
            run(&mut m, at(Kind::LeftDown, 1, 2)),
            (Verdict::Pass, vec![])
        );
        m.presses = true;
        assert!(m.needed());
        for kind in [Kind::LeftDown, Kind::RightDown, Kind::MiddleDown] {
            assert_eq!(
                run(&mut m, at(kind, -7, 9)),
                (Verdict::Pass, vec![MouseEv::Press(Some((-7, 9)))])
            );
        }
        for kind in [Kind::LeftUp, Kind::Drag, Kind::Wheel(120)] {
            assert_eq!(run(&mut m, at(kind, -7, 9)), (Verdict::Pass, vec![]));
        }
        // A click away from the menu closes the menu first, so the card hears the same click.
        m.ring_active = true;
        m.ring_bounds = Some(BOX);
        assert_eq!(
            run(&mut m, at(Kind::LeftDown, 0, 0)).1,
            vec![MouseEv::Dismiss, MouseEv::Press(Some((0, 0)))]
        );
    }

    #[test]
    fn detects_drag_and_double_click_only() {
        let mut m = with(TriggerMode::Off);
        m.sel_btn = true;
        let mut gesture = |dx: i32, clicks: i64, ms: u64| {
            run(&mut m, at(Kind::LeftDown, 300, 300));
            let mut up = at(Kind::LeftUp, 300 + dx, 300);
            up.clicks = clicks;
            up.ms = ms;
            run(&mut m, up).1.len()
        };
        assert_eq!(gesture(2, 1, 80), 0);
        assert_eq!(gesture(20, 1, 300), 1);
        assert_eq!(gesture(20, 1, 10_000), 0);
        assert_eq!(gesture(2, 2, 60), 1);
        assert_eq!(gesture(9, 2, 60), 0);
    }

    #[test]
    fn a_click_on_the_badge_is_not_a_selection() {
        let mut m = with(TriggerMode::Off);
        m.sel_btn = true;
        m.badge = Some(BOX);
        assert_eq!(
            run(&mut m, at(Kind::LeftDown, 110, 210)),
            (Verdict::Pass, vec![])
        );
        assert!(m.press.is_none());
        assert_eq!(
            run(&mut m, at(Kind::LeftDown, 0, 0)),
            (Verdict::Pass, vec![MouseEv::DismissBadge])
        );
    }

    #[test]
    fn modifier_and_middle_triggers_open_on_release() {
        let mut m = with(TriggerMode::AltRight);
        assert_eq!(run(&mut m, at(Kind::RightDown, 5, 6)).0, Verdict::Pass);
        let mut down = at(Kind::RightDown, 5, 6);
        down.alt = true;
        assert_eq!(run(&mut m, down), (Verdict::Swallow, vec![]));
        assert_eq!(
            run(&mut m, at(Kind::RightUp, 7, 8)),
            (Verdict::Swallow, vec![MouseEv::QuickOpen(7, 8)])
        );
        down.shift = true;
        assert_eq!(run(&mut m, down).0, Verdict::Pass);

        let mut m = with(TriggerMode::Middle);
        assert_eq!(run(&mut m, at(Kind::MiddleDown, 1, 1)).0, Verdict::Swallow);
        assert_eq!(
            run(&mut m, at(Kind::MiddleUp, 1, 1)),
            (Verdict::Swallow, vec![MouseEv::QuickOpen(1, 1)])
        );
    }

    #[test]
    fn a_held_right_press_opens_and_a_short_one_or_a_drag_is_given_back() {
        let mut m = with(TriggerMode::RightHold);
        assert_eq!(run(&mut m, at(Kind::RightDown, 50, 50)).0, Verdict::Hold);
        assert_eq!(run(&mut m, at(Kind::Drag, 60, 38)).0, Verdict::AsMove); // drift
        assert_eq!(
            run(&mut m, at(Kind::RightUp, 60, 38)),
            (Verdict::Replay, vec![])
        );

        assert_eq!(run(&mut m, at(Kind::RightDown, 50, 50)).0, Verdict::Hold);
        assert_eq!(run(&mut m, at(Kind::Drag, 66, 50)).0, Verdict::Replay);
        assert_eq!(run(&mut m, at(Kind::Drag, 90, 50)).0, Verdict::Pass);
        assert_eq!(
            run(&mut m, at(Kind::RightUp, 90, 50)),
            (Verdict::Pass, vec![])
        );

        assert_eq!(run(&mut m, at(Kind::RightDown, 50, 50)).0, Verdict::Hold);
        m.hold_fired = true; // the timer
        assert_eq!(run(&mut m, at(Kind::Drag, 200, 50)).0, Verdict::AsMove);
        assert_eq!(
            run(&mut m, at(Kind::RightUp, 200, 50)),
            (Verdict::Swallow, vec![MouseEv::HoldRelease])
        );
        assert!(m.hold.is_none() && !m.hold_fired);
    }

    #[test]
    fn wheels_and_trackpads_count_notches() {
        assert_eq!(wheel_delta(false, false, 1, 10), 120);
        assert_eq!(wheel_delta(false, false, -7, -70), -120); // acceleration
        assert_eq!(wheel_delta(false, false, 0, 0), 0); // sideways
        assert_eq!(wheel_delta(true, false, 4, 40), 120);
        assert_eq!(wheel_delta(true, true, 4, 40), 0); // glide
    }
}
