//! Screenshot and Screen text: the user drags an area of any display. A screenshot goes to the clipboard (and, if the setting is
//! on, to the user's folder), and a small box (`src/ui/shot-box`) says so; screen text is read by Windows' own OCR and then offered to the usual actions. Nothing here reaches
//! a provider until the user picks an action on that text, and neither the picture nor the text is ever logged.
//! Ported from `region-select.ts` and the screen-tool part of `main.ts`.
use crate::overlay::{Overlay, Win};
use crate::pipeline::{Popup, Shared};
use crate::sys::ocr::{recognize_text, OcrResult};
use crate::sys::shots::{capture_all, Shot};
use crate::sys::{clipboard, paths};
use crate::{App, EscOwner, Ev};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use orbit_core::region::{drag_rect, parse_drag, screenshot_name, to_image_rect, Rect, Size};
use orbit_core::settings::Settings;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopWindowTarget;
use tokio::sync::watch;

/// A forgotten overlay must not stay up if Esc could not be claimed.
const AUTO_CANCEL: Duration = Duration::from_secs(60);

/// The box plays its way out when asked to close; after this it is taken down anyway.
const LEAVE: Duration = Duration::from_millis(1500);
/// Longest time a box stays on its own. The user's auto-close time counts when it is shorter, and 0 means never here too.
const BOX_SECONDS: i64 = 6;
/// Longest side of the picture sent to the box: it is shown full size only while it flies.
const PREVIEW_SIDE: u32 = 1600;

/// The box after a screenshot. It lives in the region picker's window, which already covers the display.
pub struct ShotView {
    win: Overlay,
    id: u64,
    shot: Arc<Shot>,
    /// File name, from the moment the area was chosen.
    name: String,
    /// Where the page takes clicks: x, y, width, height, then the page's own size. In page pixels.
    #[cfg(not(target_os = "linux"))]
    area: Option<[f64; 6]>,
    #[cfg(not(target_os = "linux"))]
    over: bool,
    saved: Option<PathBuf>,
    close_by: Option<Instant>,
}

#[cfg(not(target_os = "linux"))]
impl ShotView {
    /// The window lets clicks through, so nothing on the screen is blocked, except while the pointer is on the box. On Linux
    /// the desktop does that (`take_clicks_in`) and says when the pointer is there (`uncover`).
    fn follow_pointer(&mut self) {
        let over = self.area.is_some_and(|a| {
            let (x, y, w, h) = self.win.bounds();
            let at = crate::sys::screen::cursor();
            on_box(at, (x.into(), y.into(), w.into(), h.into()), a)
        });
        if over != self.over {
            self.over = over;
            self.win.take_clicks(over);
            self.win.emit("shot-over", &json!(over));
        }
    }
}

pub type Cap = Option<watch::Receiver<Option<String>>>;

pub struct RegionSession {
    wins: Vec<(Overlay, Shot)>,
    tool: String,
    cap: Cap,
    started: Instant,
}

impl App {
    /// The pick of Screenshot or Screen text: capture every display first, then show one overlay per display.
    pub(crate) fn start_screen_tool(&mut self, id: String, cap: Cap) {
        if self.screen_tool {
            return;
        }
        self.screen_tool = true;
        let had_box = self.shot_drop();
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            if had_box {
                std::thread::sleep(Duration::from_millis(60)); // the last box must be off the screen first
            }
            let shots = capture_all();
            let _ = shared.proxy.send_event(Ev::ScreensGrabbed(id, cap, shots));
        });
    }

    pub(crate) fn screens_grabbed(
        &mut self,
        target: &EventLoopWindowTarget<Ev>,
        id: String,
        cap: Cap,
        shots: Vec<Shot>,
    ) {
        let action = if id == "ocr" {
            "Screen text"
        } else {
            "Screenshot"
        };
        if shots.is_empty() {
            println!("error kind={id}-capture");
            self.screen_tool = false;
            return self.show_popup(
                target,
                Popup::Error {
                    action: action.into(),
                    message: "Could not capture the screen.".into(),
                    provider: String::new(),
                    fix: false,
                },
                None,
            );
        }
        let html = region_page();
        let mut wins = vec![];
        for (i, shot) in shots.into_iter().enumerate() {
            let s = shot.scale;
            let (sw, sh) = crate::platform::shot_size(&shot);
            let mut w = Overlay::new(
                target,
                self.proxy.clone(),
                &mut self.web,
                Win::Region(i as u8),
                &html,
                (shot.width as f64 / s, shot.height as f64 / s),
            );
            crate::platform::set_view_theme(&w.view, &w.window, self.theme);
            w.cover(shot.x, shot.y, sw, sh);
            w.show();
            wins.push((w, shot));
        }
        self.region = Some(RegionSession {
            wins,
            tool: id,
            cap,
            started: Instant::now(),
        });
        self.claim_escape(EscOwner::Region);
        self.update_ticking();
    }

    pub(crate) fn region_loaded(&mut self, i: u8) {
        if let Some(s) = self.region.as_mut() {
            if let Some((w, _)) = s.wins.get_mut(i as usize) {
                w.on_loaded();
            }
        }
    }

    pub(crate) fn region_ipc(&mut self, i: u8, msg: &Value) {
        match msg["ch"].as_str().unwrap_or("") {
            "region-cancel" => self.region_end(None),
            "region-done" => {
                let Some(s) = self.region.as_ref() else {
                    return;
                };
                let Some((_, shot)) = s.wins.get(i as usize) else {
                    return;
                };
                let Some(drag) = parse_drag(&msg["a"][0]) else {
                    return;
                };
                let Some(rect) = drag_rect(drag.a, drag.b, drag.view) else {
                    return;
                }; // a stray click: the overlay stays for another try
                let img = Size {
                    width: shot.width as f64,
                    height: shot.height as f64,
                };
                let Some(px) = to_image_rect(rect, drag.view, img) else {
                    return;
                };
                let cropped =
                    shot.crop(px.x as u32, px.y as u32, px.width as u32, px.height as u32);
                match cropped {
                    Some(c) if s.tool == "screenshot" => self.shot_begin(i, rect, c),
                    c => self.region_end(c),
                }
            }
            _ => self.shot_ipc(i, msg),
        }
    }

    /// An area was chosen for Screenshot: its display's window stays and becomes the box, the others close.
    fn shot_begin(&mut self, i: u8, rect: Rect, shot: Shot) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let Some(s) = self.region.take() else { return };
        self.release_escape(EscOwner::Region);
        let Some((win, _)) = s.wins.into_iter().nth(i as usize) else {
            return;
        };
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        #[cfg(not(target_os = "linux"))]
        win.take_clicks(false);
        #[cfg(target_os = "linux")]
        {
            let shared = self.shared.clone();
            win.uncover(move |over| tell(&shared, id, "shot-over", json!(over)));
            win.take_clicks_in([0.0; 6]); // nowhere, until the page says where the box is
        }
        let t = crate::sys::time::local_now();
        let shot = Arc::new(shot);
        self.shot_view = Some(ShotView {
            win,
            id,
            shot: shot.clone(),
            name: screenshot_name(t.0, t.1, t.2, t.3, t.4, t.5),
            #[cfg(not(target_os = "linux"))]
            area: None,
            #[cfg(not(target_os = "linux"))]
            over: false,
            saved: None,
            close_by: None,
        });
        self.claim_escape(EscOwner::Shot);
        self.update_ticking();
        let name = self.shot_view.as_ref().map(|v| v.name.clone());
        let shared = self.shared.clone();
        self.rt.spawn(finish_screenshot(
            shared,
            id,
            rect,
            shot,
            name.unwrap_or_default(),
            s.cap,
        ));
    }

    fn shot_ipc(&mut self, _i: u8, msg: &Value) {
        let Some(v) = self.shot_view.as_mut() else {
            return;
        };
        match msg["ch"].as_str().unwrap_or("") {
            "shot-area" => {
                let n = |k: &str| msg["a"][0][k].as_f64().filter(|n| n.is_finite());
                if let (Some(x), Some(y), Some(w), Some(h), Some(vw), Some(vh)) =
                    (n("x"), n("y"), n("w"), n("h"), n("vw"), n("vh"))
                {
                    let area = [x, y, w, h, vw, vh];
                    #[cfg(target_os = "linux")]
                    v.win.take_clicks_in(area);
                    #[cfg(not(target_os = "linux"))]
                    {
                        v.area = Some(area);
                    }
                }
            }
            "shot-closed" => {
                self.shot_drop();
            }
            "shot-act" => self.shot_act(msg["a"][0].as_str().unwrap_or("")),
            _ => {}
        }
    }

    fn shot_act(&mut self, act: &str) {
        let Some(v) = self.shot_view.as_ref() else {
            return;
        };
        let (id, shot, name, shared) = (v.id, v.shot.clone(), v.name.clone(), self.shared.clone());
        match act {
            "save" => {
                self.rt
                    .spawn_blocking(move || save_and_tell(&shared, id, &shot, &name));
            }
            "choose" => {
                self.release_escape(EscOwner::Shot); // Esc belongs to the folder window now
                let title = orbit_core::i18n::tr(self.ui_lang, "Choose a folder", &[]);
                std::thread::spawn(move || {
                    if pick_folder(&shared, &title) {
                        save_and_tell(&shared, id, &shot, &name);
                    } else {
                        tell(&shared, id, "shot-state", json!({}));
                    }
                });
            }
            "folder" => {
                if let Some(p) = &v.saved {
                    crate::sys::shell::reveal(p);
                }
            }
            "text" => {
                self.screen_tool = true;
                self.rt.spawn(async move {
                    match shot.to_png() {
                        Some(png) => read_text(&shared, png).await,
                        None => fail(&shared, "Screen text", "Could not capture the screen."),
                    }
                    let _ = shared.proxy.send_event(Ev::ScreenToolDone);
                });
            }
            _ => {}
        }
    }

    /// A message for the box, ignored if that box is gone.
    pub(crate) fn shot_message(&mut self, id: u64, channel: &'static str, payload: Value) {
        let Some(v) = self.shot_view.as_mut().filter(|v| v.id == id) else {
            return;
        };
        if let Some(p) = payload["path"].as_str() {
            v.saved = Some(PathBuf::from(p));
        }
        v.win.emit(channel, &payload);
        if channel == "shot-state" && v.close_by.is_none() {
            self.claim_escape(EscOwner::Shot); // given away while a folder was being chosen
        }
    }

    /// Esc: the box plays its way out and then says it is done.
    pub(crate) fn shot_close(&mut self) {
        self.release_escape(EscOwner::Shot);
        if let Some(v) = self.shot_view.as_mut() {
            v.close_by = Some(Instant::now() + LEAVE);
            v.win.emit("shot-close", &Value::Null);
        }
    }

    /// Takes the box down at once. True if there was one.
    pub(crate) fn shot_drop(&mut self) -> bool {
        self.release_escape(EscOwner::Shot);
        let had = self.shot_view.take().is_some();
        self.update_ticking();
        had
    }

    pub(crate) fn shot_drop_if(&mut self, id: u64) {
        if self.shot_view.as_ref().is_some_and(|v| v.id == id) {
            self.shot_drop();
        }
    }

    fn shot_tick(&mut self, now: Instant) {
        let Some(v) = self.shot_view.as_mut() else {
            return;
        };
        if v.close_by.is_some_and(|t| now >= t) {
            self.shot_drop();
        } else {
            #[cfg(not(target_os = "linux"))]
            v.follow_pointer();
        }
    }

    /// Closes every overlay and hands the result (a picture, or None when cancelled) to the tool.
    pub(crate) fn region_end(&mut self, shot: Option<Shot>) {
        let Some(s) = self.region.take() else { return };
        self.release_escape(EscOwner::Region);
        drop(s.wins);
        self.update_ticking();
        let shared = self.shared.clone();
        self.rt.spawn(async move {
            // None: cancelled. A screenshot goes through `shot_begin`.
            if let Some(shot) = shot {
                match shot.to_png() {
                    Some(png) => read_text(&shared, png).await,
                    None => fail(&shared, "Screen text", "Could not capture the screen."),
                }
            }
            let _ = shared.proxy.send_event(Ev::ScreenToolDone);
        });
    }

    pub(crate) fn region_tick(&mut self, now: Instant) {
        self.shot_tick(now);
        if self
            .region
            .as_ref()
            .is_some_and(|s| now.duration_since(s.started) >= AUTO_CANCEL)
        {
            self.region_end(None);
        }
    }
}

fn say(shared: &Shared, action: &str, message: &str) {
    shared.send_popup(Popup::Notice {
        action: action.into(),
        message: message.into(),
    });
}

fn fail(shared: &Shared, action: &str, message: &str) {
    shared.send_popup(Popup::Error {
        action: action.into(),
        message: message.into(),
        provider: String::new(),
        fix: false,
    });
}

fn tell(shared: &Shared, id: u64, channel: &'static str, payload: Value) {
    let _ = shared.proxy.send_event(Ev::Shot(id, channel, payload));
}

/// Shows the box, copies the picture, and saves it if the setting is on. The box hears about each step as it happens.
async fn finish_screenshot(
    shared: Arc<Shared>,
    id: u64,
    rect: Rect,
    shot: Arc<Shot>,
    name: String,
    cap: Cap,
) {
    let cfg = shared.store.load_settings();
    let s2 = shot.clone();
    let made = tokio::task::spawn_blocking(move || {
        let small = s2.shrink(PREVIEW_SIDE).to_png()?;
        Some(B64.encode(small))
    });
    let Some(preview) = made.await.ok().flatten() else {
        fail(&shared, "Screenshot", "Could not capture the screen.");
        let _ = shared.proxy.send_event(Ev::ShotDrop(id));
        let _ = shared.proxy.send_event(Ev::ScreenToolDone);
        return;
    };
    tell(
        &shared,
        id,
        "shot-show",
        json!({
            "design": cfg.shot_box,
            "rect": {"x": rect.x, "y": rect.y, "w": rect.width, "h": rect.height},
            "w": shot.width,
            "h": shot.height,
            "png": preview,
            "folder": folder_label(&shot_dir(&cfg).unwrap_or_default()),
            "seconds": cfg.popup_auto_close_seconds.min(BOX_SECONDS),
        }),
    );
    // The ring may still be restoring the clipboard it borrowed to read the selection.
    if let Some(mut rx) = cap {
        while rx.borrow().is_none() && rx.changed().await.is_ok() {}
    }
    let s2 = shot.clone();
    let copied = tokio::task::spawn_blocking(move || {
        s2.to_png()
            .is_some_and(|png| clipboard::set_image(&s2.rgba, s2.width, s2.height, &png))
    })
    .await
    .unwrap_or(false);
    tell(&shared, id, "shot-state", json!({ "copied": copied }));
    let save = cfg.save_screenshots;
    println!("action=screenshot save={save} copied={copied}");
    let _ = shared.proxy.send_event(Ev::ScreenToolDone);
    if save {
        let _ = tokio::task::spawn_blocking(move || save_and_tell(&shared, id, &shot, &name)).await;
    }
}

/// Reads the text of a picture and opens the usual actions on it.
async fn read_text(shared: &Shared, png: Vec<u8>) {
    let action = "Screen text";
    say(shared, action, "Reading text from the screen...");
    let read = tokio::task::spawn_blocking(move || recognize_text(&png))
        .await
        .unwrap_or(OcrResult::Failed);
    let (ok, chars) = match &read {
        OcrResult::Text(t) => (true, t.chars().count()),
        _ => (false, 0),
    };
    println!("action=ocr ok={ok} chars={chars}"); // never the text
    match read {
        OcrResult::NoEngine => fail(shared, action, "Text recognition is not available. Add a language with text recognition in Windows Settings, Time & language."),
        OcrResult::Failed => fail(shared, action, "Could not read the text in that area."),
        OcrResult::Text(t) if t.is_empty() => say(shared, action, "No text found in that area."),
        OcrResult::Text(t) => {
            let _ = shared.proxy.send_event(Ev::ClosePopup);
            let _ = shared.proxy.send_event(Ev::ShowRingWithText(t)); // the usual actions, on this text
        }
    }
}

/// The region picker's page, with the box that follows a screenshot.
fn region_page() -> String {
    include_str!("../../../ui/region-select/region.html")
        .replace(
            "/*SHOT_CSS*/",
            include_str!("../../../ui/shot-box/shot.css"),
        )
        .replace("/*SHOT_JS*/", include_str!("../../../ui/shot-box/shot.js"))
}

/// Whether a point of the screen is on the box: `area` is in the page's pixels, `win` in the screen's.
#[cfg(any(test, not(target_os = "linux")))]
fn on_box((px, py): (f64, f64), win: (f64, f64, f64, f64), area: [f64; 6]) -> bool {
    let [x, y, w, h, vw, vh] = area;
    if vw <= 0.0 || vh <= 0.0 {
        return false;
    }
    let (kx, ky) = (win.2 / vw, win.3 / vh);
    let (left, top) = (win.0 + x * kx, win.1 + y * ky);
    px >= left && px < left + w * kx && py >= top && py < top + h * ky
}

/// Where screenshots are saved: the user's folder, or Orbit in Pictures.
pub(crate) fn shot_dir(cfg: &Settings) -> Option<PathBuf> {
    if cfg.screenshot_folder.is_empty() {
        paths::pictures().map(|p| p.join("Orbit"))
    } else {
        Some(PathBuf::from(&cfg.screenshot_folder))
    }
}

/// The end of a path, enough to know it by: `Pictures\Orbit`.
fn folder_label(dir: &Path) -> String {
    let names: Vec<_> = dir
        .components()
        .filter(|c| matches!(c, std::path::Component::Normal(_)))
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    if names.is_empty() {
        return dir.display().to_string();
    }
    names[names.len().saturating_sub(2)..].join(std::path::MAIN_SEPARATOR_STR)
}

/// Lets the user choose where screenshots go and remembers it. False if they changed their mind. Blocks: worker thread only.
pub(crate) fn pick_folder(shared: &Shared, title: &str) -> bool {
    let start = shot_dir(&shared.store.load_settings()).unwrap_or_default();
    let start = start.ancestors().find(|p| p.is_dir()).map(Path::to_owned);
    let Some(dir) = crate::sys::dialog::pick_folder(title, start.as_deref()) else {
        return false;
    };
    let mut cfg = shared.store.load_settings(); // again: the window may have been open for a while
    cfg.screenshot_folder = dir.to_string_lossy().into_owned();
    shared.store.save_settings(&cfg).is_ok()
}

fn save_and_tell(shared: &Shared, id: u64, shot: &Shot, name: &str) {
    let dir = shot_dir(&shared.store.load_settings()).unwrap_or_default();
    let path = shot.to_png().and_then(|png| save_png(&png, &dir, name));
    println!("action=screenshot-save ok={}", path.is_some());
    let state = match path {
        Some(p) => json!({"saved": true, "folder": folder_label(&dir), "path": p}),
        None => json!({"failed": true}),
    };
    tell(shared, id, "shot-state", state);
}

/// Writes the picture as a new file and never over another one: a second in the same second gets "-2".
fn save_png(png: &[u8], dir: &Path, name: &str) -> Option<PathBuf> {
    use std::io::Write;
    std::fs::create_dir_all(dir).ok()?;
    let stem = name.trim_end_matches(".png");
    for n in 1..100 {
        let path = match n {
            1 => dir.join(name),
            n => dir.join(format!("{stem}-{n}.png")),
        };
        match std::fs::File::create_new(&path) {
            Ok(mut f) => {
                if f.write_all(png).is_ok() {
                    return Some(path);
                }
                drop(f);
                let _ = std::fs::remove_file(&path); // half a picture, of a disk that is full
                return None;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picker_page_carries_the_box() {
        let page = include_str!("../../../ui/region-select/region.html");
        assert_eq!(page.matches("/*SHOT_CSS*/").count(), 1);
        assert_eq!(page.matches("/*SHOT_JS*/").count(), 1);
        let html = region_page();
        for design in ["lift", "inplace", "halo", "coin", "moons"] {
            assert!(html.contains(&format!("    {design}(shot) {{")), "{design}");
        }
    }

    #[test]
    fn the_box_takes_clicks_only_where_it_is() {
        // A 4K display at 200%, left of the main one: the page is 1920x1080.
        let win = (-3840.0, 0.0, 3840.0, 2160.0);
        let area = [100.0, 50.0, 200.0, 100.0, 1920.0, 1080.0];
        assert!(on_box((-3640.0, 100.0), win, area));
        assert!(on_box((-3241.0, 299.0), win, area));
        assert!(!on_box((-3239.0, 200.0), win, area));
        assert!(!on_box((-3640.0, 99.0), win, area));
        assert!(!on_box((0.0, 0.0), win, [0.0; 6]));
    }

    #[test]
    fn a_saved_picture_never_replaces_another() {
        let dir = std::env::temp_dir().join(format!("orbit-shot-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a = save_png(b"one", &dir, "Orbit-1.png").unwrap();
        let b = save_png(b"two", &dir, "Orbit-1.png").unwrap();
        assert_eq!(b.file_name().unwrap(), "Orbit-1-2.png");
        assert_eq!(std::fs::read(a).unwrap(), b"one");
        assert_eq!(std::fs::read(&b).unwrap(), b"two");
        assert_eq!(save_png(b"x", &b, "Orbit-1.png"), None); // a file is not a folder
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_is_named_by_its_end() {
        let p: PathBuf = ["home", "me", "Pictures", "Orbit"].iter().collect();
        let want: PathBuf = ["Pictures", "Orbit"].iter().collect();
        assert_eq!(folder_label(&p), want.to_string_lossy());
        assert_eq!(folder_label(Path::new("Shots")), "Shots");
    }
}
