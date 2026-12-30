//! Computer control on a real screen: reads TextEdit's and Safari's controls, clicks, types and takes a picture. Run by CI on a
//! throwaway Mac (`cargo run -p orbit-mac --example live`): it moves the pointer and types into the app in front.
#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    // As in Orbit, the work is on a thread and the main thread runs its loop: macOS only updates the app in front there.
    let work = std::thread::spawn(live::run);
    while !work.is_finished() {
        objc2_core_foundation::CFRunLoop::run_in_mode(
            // SAFETY: a constant string of CoreFoundation.
            unsafe { objc2_core_foundation::kCFRunLoopDefaultMode },
            0.1,
            false,
        );
    }
    std::process::exit(if work.join().is_ok() { 0 } else { 1 });
}

#[cfg(target_os = "macos")]
mod live {
    use orbit_mac::uia::{Control, Uia};
    use orbit_mac::{capture::Capture, input, screen, shots};
    use std::time::{Duration, Instant};

    const TEXT: &str = "Hello from Orbit: Grüße, 你好, 🌍.";
    const PAGE: &str = "<title>live</title><body style='margin:80px;font-size:30px'>\
        <input type=password value=secret autofocus style='font-size:30px'><br><br>\
        <button style='font-size:30px' onclick='document.title=\"clicked\"'>Sign in</button>";

    fn wait<T>(what: &str, probe: impl Fn() -> Option<T>) -> T {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(got) = probe() {
                return got;
            }
            assert!(Instant::now() < end, "not within 20 s: {what}");
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn open(app: &str, file: &str, content: &str) {
        let path = std::env::temp_dir().join(file);
        std::fs::write(&path, content).unwrap();
        let mut open = std::process::Command::new("open");
        assert!(open
            .args(["-a", app])
            .arg(&path)
            .status()
            .unwrap()
            .success());
        wait(&format!("{app} in front"), || {
            input::foreground().filter(|(name, blocked)| name == app && !blocked)
        });
    }

    fn controls(uia: &Uia) -> Vec<Control> {
        uia.controls(Duration::from_millis(900))
    }

    fn click(c: &Control) {
        let (l, t, r, b) = c.rect;
        input::click((l + r) / 2, (t + b) / 2, false, 1);
    }

    pub fn run() {
        let uia = Uia::new();
        open("TextEdit", "orbit-live.txt", "");
        let page = wait("TextEdit's text area", || {
            controls(&uia)
                .into_iter()
                .rfind(|c| c.kind == "text box" && c.rect.3 - c.rect.1 > 100)
        });
        let all = controls(&uia);
        assert!(
            all.iter().any(|c| c.name == "File"),
            "no File menu: {all:?}"
        );
        println!("ok    controls    {} in TextEdit", all.len());

        click(&page);
        input::type_text(TEXT);
        input::press_key("win+a").unwrap();
        wait("the typed text", || {
            Some(uia.read(Duration::from_secs(1))).filter(|t| t.trim() == TEXT)
        });
        println!("ok    typing      accents, Chinese and an emoji arrived");

        assert!(input::press_key("win+q").is_err() && input::press_key("win+w").is_err());
        input::glide(400, 300);
        std::thread::sleep(Duration::from_millis(300)); // macOS moves it a moment after the last event
        let (x, y) = screen::cursor();
        assert!(
            (x - 400.0).abs() < 2.0 && (y - 300.0).abs() < 2.0,
            "pointer at {x},{y}"
        );
        println!("ok    pointer     glides to its place; quit and close are refused");

        let all = shots::capture_all();
        let s = all.first().expect("no picture of the screen");
        assert!(
            s.rgba.chunks(4).any(|p| p != &s.rgba[..4]),
            "an empty picture"
        );
        println!("ok    picture     {}x{} at {}x", s.width, s.height, s.scale);

        open("Safari", "orbit-live.html", PAGE);
        let page = wait("the page's button", || {
            Some(controls(&uia)).filter(|all| all.iter().any(|c| c.name == "Sign in"))
        });
        println!("ok    web         Safari's page is read");
        let boxes = page.iter().filter(|c| c.kind == "text box");
        click(boxes.max_by_key(|c| c.rect.1).expect("no password box")); // the address bar is above it
        wait("the password box noticed", || {
            uia.password_focused().then_some(())
        });
        input::press_key("win+a").unwrap();
        let read = Capture::new().capture_selection();
        assert!(
            read.is_empty(),
            "a password was read ({} characters)",
            read.chars().count()
        );
        println!("ok    password    noticed, and never read");
        // A focused password box keeps other apps from coming to the front on macOS 14: close the page.
        input::press_combo("win+w").unwrap();
        wait("the page closed", || {
            (!uia.password_focused()).then_some(())
        });
        println!("mac-live: ok");
    }
}
