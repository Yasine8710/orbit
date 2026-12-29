//! Selection, control names and password fields through the Accessibility API, no clipboard. One dedicated thread makes every
//! call, so a slow app never holds up the caller. Needs the Accessibility permission; without it every answer is "unknown".
//!
//! Orbit's own windows are never asked: macOS answers for the calling process by running AppKit code on the calling thread,
//! and AppKit crashes off the main thread. They count as unknown.
use crate::keys;
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSRunningApplication;
use objc2_application_services::{
    AXCopyMultipleAttributeOptions, AXError, AXUIElement, AXValue, AXValueType,
};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect,
    CGSize, ConcreteType,
};
use objc2_core_graphics::{
    kCGWindowBounds, kCGWindowLayer, kCGWindowOwnerPID, CGRectMakeWithDictionaryRepresentation,
    CGWindowListCopyWindowInfo, CGWindowListOption,
};
use std::collections::{HashMap, VecDeque};
use std::ptr::NonNull;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

const SEARCH_NODES: usize = 600;
const SEARCH_BUDGET: Duration = Duration::from_millis(300);
const CONTROL_NODES: usize = 1500;
const CONTROL_BUDGET: Duration = Duration::from_millis(700);
const MAX_CHARS: usize = 100_000;
/// Longest wait for one answer from another app, in seconds. The system default is 6.
const CALL_TIMEOUT: f32 = 0.5;
/// A browser starts describing its page when first asked; until then the page looks like one plain area.
const WAKE: Duration = Duration::from_millis(600);
/// Apps go back to their normal mode this long after the agent last looked at them.
const FLAG_IDLE: Duration = Duration::from_secs(60);
/// Electron's own switch, and the one Chrome and Firefox know. They turn on the full screen reader mode, which some apps
/// (VS Code) show to the user, so only the agent uses them, never a plain selection read.
const FLAGS: [&str; 2] = ["AXManualAccessibility", "AXEnhancedUserInterface"];
/// `AXEnhancedUserInterface` also changes how windows move in other apps, so it goes to browsers only.
const BROWSERS: [&str; 8] = [
    "com.google.Chrome",
    "org.chromium.",
    "com.microsoft.edgemac",
    "com.brave.Browser",
    "com.vivaldi.",
    "com.operasoftware.",
    "company.thebrowser.",
    "org.mozilla.",
];

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

type El = CFRetained<AXUIElement>;
/// Left, top, right, bottom.
type Area = (f64, f64, f64, f64);
type Job = Box<dyn FnOnce(&mut Ax) + Send>;

/// One control of the front window: what it is, its name, its rectangle in points. Never its value.
#[derive(Debug, Clone, PartialEq)]
pub struct Control {
    pub kind: &'static str,
    pub name: String,
    pub rect: (i32, i32, i32, i32),
}

pub struct Uia {
    tx: Sender<Job>,
}

impl Default for Uia {
    fn default() -> Self {
        Self::new()
    }
}

impl Uia {
    pub fn new() -> Uia {
        let (tx, rx) = channel::<Job>();
        std::thread::Builder::new()
            .name("orbit-uia".into())
            .spawn(move || {
                // SAFETY: a plain call; on the system-wide element the timeout applies to every element of this process.
                unsafe { system_wide().set_messaging_timeout(CALL_TIMEOUT) };
                let mut ax = Ax::default();
                loop {
                    let job = if ax.flagged.is_empty() {
                        rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                    } else {
                        rx.recv_timeout(FLAG_IDLE)
                    };
                    match job {
                        Ok(job) => autoreleasepool(|_| job(&mut ax)),
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    ax.release_idle();
                }
            })
            .expect("uia thread");
        Uia { tx }
    }

    /// Runs `f` on the Accessibility thread, or None when slower than `timeout`.
    fn ask<T: Send + 'static>(
        &self,
        timeout: Duration,
        f: impl FnOnce(&mut Ax) -> T + Send + 'static,
    ) -> Option<T> {
        let (rtx, rrx) = channel();
        self.tx
            .send(Box::new(move |ax| {
                let _ = rtx.send(f(ax));
            }))
            .ok()?;
        rrx.recv_timeout(timeout).ok()
    }

    /// The controls of the front window that a person could click or type in, and the menu bar; empty when slower than `timeout`.
    pub fn controls(&self, timeout: Duration) -> Vec<Control> {
        self.ask(timeout, Ax::controls).unwrap_or_default()
    }

    /// The selected text of the focused control, or "" when unsupported, empty, a password box, or slower than `timeout`.
    pub fn read(&self, timeout: Duration) -> String {
        self.ask(timeout, |ax| ax.selection(None))
            .unwrap_or_default()
    }

    /// Reads the selection near `(x, y)`: the focused element, then the elements under the point, then the front window.
    /// Retries once quickly if the first probe wakes up a browser's accessibility tree.
    pub fn read_at(&self, x: i32, y: i32, timeout: Duration) -> String {
        let started = Instant::now();
        let once = |wait| {
            self.ask(wait, move |ax| ax.selection(Some((x, y))))
                .unwrap_or_default()
        };
        let first = once(timeout);
        if !first.is_empty() || started.elapsed() + Duration::from_millis(80) >= timeout {
            return first;
        }
        std::thread::sleep(Duration::from_millis(70));
        once(timeout.saturating_sub(started.elapsed()))
    }

    /// Whether the element under the point is a password box (true also when unknown).
    pub fn password_at(&self, x: i32, y: i32) -> bool {
        self.ask(Duration::from_secs(8), move |ax| {
            ax.used = Some(Instant::now());
            settled(|| {
                let el = element_at(x, y)?;
                ax.is_password(&el)
            })
        })
        .unwrap_or(true)
    }

    /// Whether the element with keyboard focus is a password box (true also when unknown).
    pub fn password_focused(&self) -> bool {
        // SAFETY: takes nothing and only reads a flag. macOS sets it while a password box has the keyboard, in browsers too.
        if unsafe { IsSecureEventInputEnabled() } != 0 {
            return true;
        }
        self.ask(Duration::from_secs(8), |ax| {
            ax.used = Some(Instant::now());
            settled(|| {
                let app = ax.front_app()?;
                let el = element(&app, "AXFocusedUIElement")?;
                ax.is_password(&el)
            })
        })
        .unwrap_or(true)
    }
}

/// A password box, or anything we cannot read, counts as a password box: the caller then refuses to touch it.
/// The first answers of an app can be empty: ask again a few times before giving up.
fn settled(mut get: impl FnMut() -> Option<bool>) -> bool {
    for _ in 0..5 {
        if let Some(v) = get() {
            return v;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    true
}

/// What the Accessibility thread remembers about the apps it asked.
#[derive(Default)]
struct Ax {
    /// When each app (by process id) was first asked.
    woken: HashMap<i32, Instant>,
    /// Apps put in full accessibility mode, with the attribute that did it.
    flagged: Vec<(i32, &'static str)>,
    /// The agent's last look.
    used: Option<Instant>,
}

impl Ax {
    /// The app in front, unless it is Orbit.
    fn front_app(&mut self) -> Option<El> {
        let pid = keys::grab_foreground() as i32;
        if pid <= 0 || pid == own_pid() {
            return None;
        }
        let app = app_of(pid);
        self.wake(pid, &app);
        Some(app)
    }

    /// Chrome builds its accessibility tree once somebody asks for the app's role.
    fn wake(&mut self, pid: i32, app: &AXUIElement) {
        self.woken.entry(pid).or_insert_with(|| {
            let _ = attr(app, "AXRole");
            Instant::now()
        });
    }

    /// Asks browsers and Electron apps to describe their fields in full, for the agent.
    fn flag(&mut self, app: &AXUIElement) {
        let Some(pid) = pid_of(app) else { return };
        if self.flagged.iter().any(|(p, _)| *p == pid) {
            return;
        }
        let bundle = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
            .and_then(|a| a.bundleIdentifier())
            .map(|b| b.to_string())
            .unwrap_or_default();
        let name = FLAGS[is_browser(&bundle) as usize];
        set_flag(app, name, true);
        self.flagged.push((pid, name));
    }

    fn release_idle(&mut self) {
        if self.used.is_some_and(|t| t.elapsed() < FLAG_IDLE) {
            return;
        }
        for (pid, name) in self.flagged.drain(..) {
            set_flag(&app_of(pid), name, false);
        }
    }

    /// None: could not be read, or the app may still be waking up.
    fn is_password(&mut self, el: &AXUIElement) -> Option<bool> {
        let pid = pid_of(el)?;
        self.wake(pid, &app_of(pid));
        let secure = secure(el)?;
        let role = string(el, "AXRole")?;
        let vague = matches!(
            role.as_str(),
            "AXWebArea" | "AXGroup" | "AXScrollArea" | "AXWindow" | "AXApplication" | "AXUnknown"
        );
        if !secure && vague && self.woken.get(&pid).is_some_and(|t| t.elapsed() < WAKE) {
            return None;
        }
        Some(secure)
    }

    fn selection(&mut self, point: Option<(i32, i32)>) -> String {
        let app = self.front_app();
        let focused = app
            .as_ref()
            .and_then(|a| element(a, "AXFocusedUIElement"))
            .map(|e| selection_of(&e));
        match (focused, point) {
            // The shortcut (no point) reads the focused control only: empty there goes to the copy fallback, never to an
            // old selection in another pane.
            (Some(text), None) => return text,
            (Some(text), Some(_)) if !text.is_empty() => return text,
            _ => {}
        }
        if let Some((x, y)) = point {
            // In browsers the selection belongs to the page, above the clicked text.
            let mut cur = element_at(x, y);
            for _ in 0..14 {
                let Some(el) = cur else { break };
                let text = selection_of(&el);
                if !text.is_empty() {
                    return text;
                }
                cur = element(&el, "AXParent");
            }
        }
        app.and_then(|a| front_window(&a))
            .map(selection_below)
            .unwrap_or_default()
    }

    /// Breadth first through the front window, nearest controls first, within a node and time budget.
    fn controls(&mut self) -> Vec<Control> {
        self.used = Some(Instant::now());
        let Some(app) = self.front_app() else {
            return vec![];
        };
        self.flag(&app);
        const EVERYWHERE: Area = (f64::MIN, f64::MIN, f64::MAX, f64::MAX);
        let started = Instant::now();
        let names = CFArray::from_retained_objects(&NODE.map(CFString::from_static_str));
        let mut q = VecDeque::new();
        q.extend(front_window(&app).map(|w| (w, EVERYWHERE)));
        q.extend(element(&app, "AXMenuBar").map(|m| (m, EVERYWHERE)));
        let mut out = vec![];
        let mut seen = 0;
        while let Some((el, clip)) = q.pop_front() {
            if seen >= CONTROL_NODES || started.elapsed() >= CONTROL_BUDGET {
                break;
            }
            seen += 1;
            let Some(node) = Node::read(&el, &names) else {
                continue;
            };
            let area = node.area.filter(|a| a.2 > a.0 && a.3 > a.1);
            if area.is_some_and(|a| overlap(a, clip).is_none()) {
                continue; // scrolled out of view, with everything in it
            }
            if let (Some(kind), Some(a)) = (kind_of(&node.role, &node.subrole), area) {
                let (cx, cy) = ((a.0 + a.2) / 2.0, (a.1 + a.3) / 2.0);
                if cx >= clip.0 && cx < clip.2 && cy >= clip.1 && cy < clip.3 {
                    let mut name = node.name;
                    if name.is_empty() && matches!(kind, "link" | "list item" | "tree item") {
                        name = label_in(&el, 3).unwrap_or_default();
                    }
                    out.push(Control {
                        kind,
                        name,
                        rect: (
                            a.0.round() as i32,
                            a.1.round() as i32,
                            a.2.round() as i32,
                            a.3.round() as i32,
                        ),
                    });
                }
            }
            // A closed menu still lists its items, at places that mean nothing.
            if matches!(node.role.as_str(), "AXMenuBarItem" | "AXMenuItem") && !node.selected {
                continue;
            }
            let clip = match (node.role.as_str(), area) {
                ("AXWindow" | "AXScrollArea", Some(a)) => overlap(a, clip).unwrap_or(clip),
                // These can reach past the window they belong to.
                ("AXSheet" | "AXPopover" | "AXMenu", Some(a)) => a,
                _ => clip,
            };
            q.extend(node.children.into_iter().map(|c| (c, clip)));
        }
        out
    }
}

fn own_pid() -> i32 {
    std::process::id() as i32
}

fn app_of(pid: i32) -> El {
    // SAFETY: only makes a local reference; a process that is gone makes later calls fail.
    unsafe { AXUIElement::new_application(pid) }
}

fn system_wide() -> El {
    // SAFETY: only makes a local reference.
    unsafe { AXUIElement::new_system_wide() }
}

fn is_browser(bundle: &str) -> bool {
    BROWSERS.iter().any(|b| bundle.starts_with(b))
}

fn set_flag(app: &AXUIElement, name: &'static str, on: bool) {
    // SAFETY: both arguments live through the call. Apps that do not know the attribute refuse it.
    let _ =
        unsafe { app.set_attribute_value(&CFString::from_static_str(name), CFBoolean::new(on)) };
}

fn pid_of(el: &AXUIElement) -> Option<i32> {
    let mut pid = 0;
    // SAFETY: writes the process id to a local variable.
    let err = unsafe { el.pid(NonNull::from(&mut pid)) };
    (err == AXError::Success && pid > 0).then_some(pid)
}

/// Ok(None): the element answered that it has no such value. Err: no answer.
fn try_attr(el: &AXUIElement, name: &'static str) -> Result<Option<CFRetained<CFType>>, AXError> {
    let mut out: *const CFType = std::ptr::null();
    // SAFETY: `out` is a valid place for one pointer.
    let err = unsafe {
        el.copy_attribute_value(&CFString::from_static_str(name), NonNull::from(&mut out))
    };
    match err {
        // SAFETY: a "Copy" call gives us one reference, which CFRetained releases.
        AXError::Success => {
            Ok(NonNull::new(out.cast_mut()).map(|p| unsafe { CFRetained::from_raw(p) }))
        }
        AXError::NoValue | AXError::AttributeUnsupported => Ok(None),
        e => Err(e),
    }
}

fn attr(el: &AXUIElement, name: &'static str) -> Option<CFRetained<CFType>> {
    try_attr(el, name).ok().flatten()
}

fn typed<T: ConcreteType>(el: &AXUIElement, name: &'static str) -> Option<CFRetained<T>> {
    attr(el, name)?.downcast().ok()
}

fn element(el: &AXUIElement, name: &'static str) -> Option<El> {
    typed(el, name)
}

fn string(el: &AXUIElement, name: &'static str) -> Option<String> {
    typed::<CFString>(el, name).map(|s| s.to_string())
}

fn elements(list: &CFType) -> Vec<El> {
    let Some(list) = list.downcast_ref::<CFArray>() else {
        return vec![];
    };
    // SAFETY: every member of a CFArray an Accessibility call returns is a CF object; the type is checked below.
    let list = unsafe { &*(list as *const CFArray).cast::<CFArray<CFType>>() };
    list.iter().filter_map(|c| c.downcast().ok()).collect()
}

fn children(el: &AXUIElement) -> Vec<El> {
    attr(el, "AXChildren")
        .map(|c| elements(&c))
        .unwrap_or_default()
}

fn front_window(app: &AXUIElement) -> Option<El> {
    element(app, "AXFocusedWindow").or_else(|| element(app, "AXMainWindow"))
}

/// Whether this is a password box; None when the app did not answer.
fn secure(el: &AXUIElement) -> Option<bool> {
    for name in ["AXSubrole", "AXRole"] {
        let v = try_attr(el, name).ok()?;
        if v.and_then(|v| v.downcast::<CFString>().ok())
            .is_some_and(|s| s.to_string() == "AXSecureTextField")
        {
            return Some(true);
        }
    }
    Some(false)
}

/// Where to ask what is under a point.
#[derive(Debug, PartialEq)]
enum Hit {
    System,
    App(i32),
    Orbit,
}

/// `windows`: (process id, layer) of the windows under the point, front to back. The system-wide question must not reach
/// Orbit's own windows; its overlays float above the app the point is meant for, Settings and Chat are normal windows (layer 0).
fn hit(windows: &[(i32, i64)], me: i32) -> Hit {
    if windows.iter().all(|w| w.0 != me) {
        return Hit::System;
    }
    match windows.iter().find(|w| w.1 == 0) {
        Some(w) if w.0 == me => Hit::Orbit,
        _ => windows
            .iter()
            .find(|w| w.0 != me)
            .map_or(Hit::Orbit, |w| Hit::App(w.0)),
    }
}

fn windows_at(x: f64, y: f64) -> Vec<(i32, i64)> {
    // Owner, layer and bounds need no Screen Recording permission.
    let Some(list) = CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenOnly, 0) else {
        return vec![];
    };
    // SAFETY: documented as an array of dictionaries with CFString keys and CF object values.
    let list =
        unsafe { CFRetained::cast_unchecked::<CFArray<CFDictionary<CFString, CFType>>>(list) };
    list.iter()
        .filter_map(|w| {
            // SAFETY: reads three constant strings.
            let (pid, layer, bounds) =
                unsafe { (kCGWindowOwnerPID, kCGWindowLayer, kCGWindowBounds) };
            let number = |key: &CFString| w.get(key)?.downcast_ref::<CFNumber>()?.as_i64();
            let bounds = w.get(bounds)?;
            let mut r = CGRect::default();
            // SAFETY: the type is checked, and `r` is a valid place for one rectangle.
            let ok = unsafe {
                CGRectMakeWithDictionaryRepresentation(
                    bounds.downcast_ref::<CFDictionary>(),
                    &mut r,
                )
            };
            let inside = x >= r.origin.x
                && y >= r.origin.y
                && x < r.origin.x + r.size.width
                && y < r.origin.y + r.size.height;
            (ok && inside).then_some((number(pid)? as i32, number(layer)?))
        })
        .collect()
}

/// The deepest element under the point, or None over Orbit's own windows.
fn element_at(x: i32, y: i32) -> Option<El> {
    let root = match hit(&windows_at(x as f64, y as f64), own_pid()) {
        Hit::System => system_wide(),
        Hit::App(pid) => app_of(pid),
        Hit::Orbit => return None,
    };
    let mut out: *const AXUIElement = std::ptr::null();
    // SAFETY: `out` is a valid place for one pointer.
    let err = unsafe { root.copy_element_at_position(x as f32, y as f32, NonNull::from(&mut out)) };
    if err != AXError::Success {
        return None;
    }
    // SAFETY: a "Copy" call gives us one reference, which CFRetained releases.
    let el = unsafe { CFRetained::from_raw(NonNull::new(out.cast_mut())?) };
    (pid_of(&el)? != own_pid()).then_some(el)
}

fn selection_of(el: &AXUIElement) -> String {
    if secure(el) != Some(false) {
        return String::new();
    }
    let blank = |t: &String| t.trim().is_empty();
    string(el, "AXSelectedText")
        .filter(|t| !blank(t))
        .or_else(|| page_selection(el).filter(|t| !blank(t)))
        .map(|t| t.chars().take(MAX_CHARS).collect())
        .unwrap_or_default()
}

/// Web pages (Safari, Chrome) give their selection as a range of text markers, which the page then turns into text.
fn page_selection(el: &AXUIElement) -> Option<String> {
    let range = attr(el, "AXSelectedTextMarkerRange")?;
    let mut out: *const CFType = std::ptr::null();
    // SAFETY: the parameter is the marker range this element just gave; `out` is a valid place for one pointer.
    let err = unsafe {
        el.copy_parameterized_attribute_value(
            &CFString::from_static_str("AXStringForTextMarkerRange"),
            &range,
            NonNull::from(&mut out),
        )
    };
    if err != AXError::Success {
        return None;
    }
    // SAFETY: a "Copy" call gives us one reference, which CFRetained releases.
    let text = unsafe { CFRetained::from_raw(NonNull::new(out.cast_mut())?) };
    text.downcast::<CFString>().ok().map(|s| s.to_string())
}

fn selection_below(root: El) -> String {
    let started = Instant::now();
    let mut q = VecDeque::from([root]);
    let mut seen = 0;
    while let Some(el) = q.pop_front() {
        if seen >= SEARCH_NODES || started.elapsed() >= SEARCH_BUDGET {
            break;
        }
        seen += 1;
        let text = selection_of(&el);
        if !text.is_empty() {
            return text;
        }
        q.extend(children(&el));
    }
    String::new()
}

/// What `Node::read` asks for, in this order. One call for all: each call is a round trip to the other app.
const NODE: [&str; 10] = [
    "AXRole",
    "AXSubrole",
    "AXTitle",
    "AXDescription",
    "AXPlaceholderValue",
    "AXPosition",
    "AXSize",
    "AXSelected",
    "AXVisibleRows",
    "AXChildren",
];

struct Node {
    role: String,
    subrole: String,
    name: String,
    area: Option<Area>,
    selected: bool,
    children: Vec<El>,
}

impl Node {
    fn read(el: &AXUIElement, names: &CFArray<CFString>) -> Option<Node> {
        let mut out: *const CFArray = std::ptr::null();
        // SAFETY: `names` holds CFStrings and `out` is a valid place for one pointer.
        let err = unsafe {
            el.copy_multiple_attribute_values(
                names.as_ref(),
                AXCopyMultipleAttributeOptions::empty(),
                NonNull::from(&mut out),
            )
        };
        if err != AXError::Success {
            return None;
        }
        // SAFETY: a "Copy" call gives us one reference to an array of CF objects; a missing value is an AXValue with an error.
        let values = unsafe {
            CFRetained::cast_unchecked::<CFArray<CFType>>(CFRetained::from_raw(NonNull::new(
                out.cast_mut(),
            )?))
        };
        let text = |i: usize| {
            values
                .get(i)
                .and_then(|v| v.downcast::<CFString>().ok())
                .map(|s| s.to_string())
                .unwrap_or_default()
        };
        let mut at = CGPoint::default();
        let mut size = CGSize::default();
        let placed = values
            .get(5)
            .is_some_and(|v| unpack(&v, AXValueType::CGPoint, &mut at))
            && values
                .get(6)
                .is_some_and(|v| unpack(&v, AXValueType::CGSize, &mut size));
        // A long list has thousands of rows; only the ones on screen matter.
        let mut children = values.get(8).map(|v| elements(&v)).unwrap_or_default();
        if children.is_empty() {
            children = values.get(9).map(|v| elements(&v)).unwrap_or_default();
        }
        Some(Node {
            role: text(0),
            subrole: text(1),
            name: [2, 3, 4]
                .into_iter()
                .map(text)
                .find(|t| !t.trim().is_empty())
                .unwrap_or_default(),
            area: placed.then_some((at.x, at.y, at.x + size.width, at.y + size.height)),
            selected: values
                .get(7)
                .and_then(|v| v.downcast::<CFBoolean>().ok())
                .is_some_and(|b| b.as_bool()),
            children,
        })
    }
}

/// `T` must be the C type `kind` stands for.
fn unpack<T>(v: &CFType, kind: AXValueType, out: &mut T) -> bool {
    // SAFETY: AXValueGetValue checks the kind itself and writes one value of that type, which is what both callers pass.
    v.downcast_ref::<AXValue>()
        .is_some_and(|v| unsafe { v.value(kind, NonNull::from(out).cast()) })
}

/// The first label inside a row or link that has no name of its own. Labels only, never what a field holds.
fn label_in(el: &AXUIElement, depth: u32) -> Option<String> {
    children(el).iter().take(4).find_map(|c| {
        if string(c, "AXRole")? == "AXStaticText" {
            string(c, "AXValue").filter(|t| !t.trim().is_empty())
        } else if depth > 1 {
            label_in(c, depth - 1)
        } else {
            None
        }
    })
}

fn overlap(a: Area, b: Area) -> Option<Area> {
    let r = (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3));
    (r.2 > r.0 && r.3 > r.1).then_some(r)
}

fn kind_of(role: &str, subrole: &str) -> Option<&'static str> {
    Some(match (role, subrole) {
        ("AXRadioButton", "AXTabButton") => "tab",
        ("AXRow", "AXOutlineRow") => "tree item",
        ("AXButton" | "AXMenuButton" | "AXDisclosureTriangle", _) => "button",
        ("AXCheckBox" | "AXSwitch", _) => "checkbox",
        ("AXRadioButton", _) => "radio button",
        ("AXComboBox" | "AXPopUpButton", _) => "dropdown",
        ("AXTextField" | "AXTextArea" | "AXSearchField" | "AXSecureTextField", _) => "text box",
        ("AXWebArea", _) => "document",
        ("AXLink", _) => "link",
        ("AXRow", _) => "list item",
        ("AXMenuItem" | "AXMenuBarItem", _) => "menu item",
        ("AXSlider", _) => "slider",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orbits_own_windows_are_never_asked() {
        let me = 7;
        assert_eq!(hit(&[(1, 0), (2, 0)], me), Hit::System);
        assert_eq!(hit(&[], me), Hit::System);
        assert_eq!(hit(&[(me, 25), (1, 0), (2, 0)], me), Hit::App(1)); // overlay above an app
        assert_eq!(hit(&[(me, 0), (1, 0)], me), Hit::Orbit); // Settings in front
        assert_eq!(hit(&[(9, 25), (me, 0), (1, 0)], me), Hit::Orbit);
        assert_eq!(hit(&[(1, 0), (me, 0)], me), Hit::App(1)); // Settings behind the app
        assert_eq!(hit(&[(me, 25)], me), Hit::Orbit);
    }

    #[test]
    fn unknown_counts_as_a_password() {
        assert!(settled(|| None));
        assert!(!settled(|| Some(false)));
        let mut n = 0;
        assert!(!settled(|| {
            n += 1;
            (n == 3).then_some(false)
        }));
    }

    #[test]
    fn roles_map_to_the_windows_kinds() {
        assert_eq!(kind_of("AXRadioButton", "AXTabButton"), Some("tab"));
        assert_eq!(kind_of("AXRadioButton", ""), Some("radio button"));
        assert_eq!(kind_of("AXRow", "AXOutlineRow"), Some("tree item"));
        assert_eq!(kind_of("AXRow", "AXTableRow"), Some("list item"));
        assert_eq!(
            kind_of("AXTextField", "AXSecureTextField"),
            Some("text box")
        );
        assert_eq!(kind_of("AXStaticText", ""), None);
    }

    #[test]
    fn scrolled_out_parts_do_not_overlap() {
        let window = (0.0, 0.0, 100.0, 100.0);
        assert_eq!(overlap((0.0, 120.0, 50.0, 140.0), window), None);
        assert_eq!(
            overlap((50.0, 50.0, 150.0, 150.0), window),
            Some((50.0, 50.0, 100.0, 100.0))
        );
    }

    #[test]
    fn browsers_are_known_by_bundle_id() {
        assert!(is_browser("com.google.Chrome.beta") && is_browser("org.mozilla.firefox"));
        assert!(!is_browser("com.apple.Safari") && !is_browser(""));
    }
}
