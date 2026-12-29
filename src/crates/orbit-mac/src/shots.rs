//! Screen capture: one picture per display, taken before any overlay shows. The system's own `screencapture` takes them:
//! Apple removed the direct calls from the macOS 15 SDK. Each goes to a private temp folder that is deleted right after reading.
use crate::screen::{displays, Area};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// `x`, `y`: the display's corner in points. `width`, `height`, `rgba`: real pixels. `scale`: pixels per point.
pub use orbit_core::shot::Shot;

/// A picture of every display. Empty if nothing could be captured.
pub fn capture_all() -> Vec<Shot> {
    capture(displays())
}

/// The main display, whole.
pub fn capture_primary() -> Option<Shot> {
    capture(displays().into_iter().take(1).collect()).pop()
}

fn capture(displays: Vec<Area>) -> Vec<Shot> {
    // Without the permission macOS gives a picture of the empty desktop, which would pass for the real screen.
    if !crate::permissions::screen_granted() {
        return vec![];
    }
    let Some(dir) = TempDir::new() else {
        return vec![];
    };
    let end = Instant::now() + Duration::from_secs(10);
    // All at once, so the pictures show the same moment.
    let running: Vec<_> = displays
        .into_iter()
        .enumerate()
        .map(|(i, a)| {
            let file = dir.0.join(format!("{i}.png"));
            // `-D` counts from 1 in the order of the active display list, the main display first.
            let child = start(i + 1, &file);
            (a, file, child)
        })
        .collect();
    running
        .into_iter()
        .filter_map(|(a, file, child)| {
            finished(child?, end)
                .then(|| std::fs::read(&file).ok())
                .flatten()
                .and_then(|png| to_shot(&png, a))
        })
        .collect()
}

fn start(display: usize, file: &Path) -> Option<Child> {
    std::fs::File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(file)
        .ok()?;
    Command::new("/usr/sbin/screencapture")
        .args(["-x", "-t", "png", &format!("-D{display}")])
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

/// Waits for the tool until `end`, then stops it.
fn finished(mut child: Child, end: Instant) -> bool {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn to_shot(png: &[u8], a: Area) -> Option<Shot> {
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    let (width, height) = img.dimensions();
    let scale = width as f64 / a.w;
    // A picture of another shape is another display's (one was just plugged in or out): clicks would land in the wrong place.
    if !scale.is_finite() || (height as f64 - a.h * scale).abs() > 2.0 {
        return None;
    }
    Some(Shot {
        x: a.x as i32,
        y: a.y as i32,
        width,
        height,
        scale,
        rgba: img.into_raw(),
    })
}

/// A new folder only this user can open; deleted with everything in it when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Option<TempDir> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let t = std::time::UNIX_EPOCH.elapsed().ok()?.as_nanos();
        let dir = std::env::temp_dir().join(format!("orbit-shot-{}-{t}-{n}", std::process::id()));
        // Fails when the name exists, so nobody can prepare the folder first.
        std::fs::DirBuilder::new().mode(0o700).create(&dir).ok()?;
        Some(TempDir(dir))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        Shot {
            x: 0,
            y: 0,
            width: w,
            height: h,
            scale: 1.0,
            rgba: vec![255; (w * h * 4) as usize],
        }
        .to_png()
        .unwrap()
    }

    #[test]
    fn a_retina_picture_gets_its_scale_and_a_wrong_shape_is_refused() {
        let a = Area {
            x: -72.0,
            y: 10.0,
            w: 72.0,
            h: 45.0,
        };
        let s = to_shot(&png(144, 90), a).unwrap();
        assert_eq!(
            (s.x, s.y, s.width, s.height, s.scale),
            (-72, 10, 144, 90, 2.0)
        );
        assert!(to_shot(&png(160, 90), a).is_none());
        assert!(to_shot(b"", a).is_none());
    }

    #[test]
    fn the_temp_folder_is_private_and_goes_away() {
        use std::os::unix::fs::PermissionsExt;
        let d = TempDir::new().unwrap();
        let path = d.0.clone();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        std::fs::write(path.join("x"), "x").unwrap();
        drop(d);
        assert!(!path.exists());
    }

    #[test]
    fn the_real_screen_can_be_captured() {
        if let Some(s) = capture_all().first() {
            assert_eq!(s.rgba.len(), (s.width * s.height * 4) as usize);
        }
    }
}
