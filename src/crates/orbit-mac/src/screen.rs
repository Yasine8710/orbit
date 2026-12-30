//! Pointer and monitor geometry in points, top-left origin at the main display's corner.
use crate::dialog::on_main;
use objc2_app_kit::NSScreen;
use objc2_core_foundation::CGRect;
use objc2_core_graphics::{
    CGDirectDisplayID, CGDisplayBounds, CGError, CGEvent, CGGetActiveDisplayList, CGMainDisplayID,
};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The monitor under a point: its work area (without the menu bar and the Dock). `scale` is always 1: macOS counts in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    pub work: Area,
    pub scale: f64,
}

pub fn cursor() -> (f64, f64) {
    // An empty event carries the pointer's position; needs no permission and works on any thread.
    CGEvent::new(None).map_or((0.0, 0.0), |e| {
        let p = CGEvent::location(Some(&e));
        (p.x, p.y)
    })
}

pub fn monitor_at(x: f64, y: f64) -> Monitor {
    // Only AppKit knows the work area, and only on the main thread. If that is busy, the whole display will do.
    let list = on_main(Some(Duration::from_millis(250)), |mtm| {
        let main = primary().0;
        NSScreen::screens(mtm)
            .iter()
            .map(|s| (flip(s.frame(), main.h), flip(s.visibleFrame(), main.h)))
            .collect::<Vec<_>>()
    })
    .filter(|l| !l.is_empty())
    .unwrap_or_else(|| displays().into_iter().map(|a| (a, a)).collect());
    Monitor {
        work: nearest(&list, x, y).unwrap_or_else(|| primary().0),
        scale: 1.0,
    }
}

/// macOS has no system-wide text size that enlarges web pages.
pub fn text_scale() -> f64 {
    1.0
}

/// The main display's full bounds (menu bar and Dock included) and scale factor.
pub fn primary() -> (Area, f64) {
    (area(CGDisplayBounds(CGMainDisplayID())), 1.0)
}

/// Full bounds of every active display, the main one first. Works on any thread.
pub(crate) fn displays() -> Vec<Area> {
    let mut ids: [CGDirectDisplayID; 32] = [0; 32];
    let mut n = 0u32;
    // SAFETY: writes at most `ids.len()` ids into the local array and their count into `n`.
    let r = unsafe { CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut n) };
    if r != CGError::Success {
        return vec![];
    }
    ids[..n as usize]
        .iter()
        .map(|id| area(CGDisplayBounds(*id)))
        .collect()
}

fn area(r: CGRect) -> Area {
    Area {
        x: r.origin.x,
        y: r.origin.y,
        w: r.size.width,
        h: r.size.height,
    }
}

/// AppKit counts up from the main display's bottom-left corner.
fn flip(r: CGRect, main_height: f64) -> Area {
    let a = area(r);
    Area {
        y: main_height - a.y - a.h,
        ..a
    }
}

/// The work area of the display holding the point, else of the closest one. `list`: (full bounds, work area).
fn nearest(list: &[(Area, Area)], x: f64, y: f64) -> Option<Area> {
    let gap = |a: &Area| {
        let dx = (a.x - x).max(x - (a.x + a.w)).max(0.0);
        let dy = (a.y - y).max(y - (a.y + a.h)).max(0.0);
        dx * dx + dy * dy
    };
    let holds = |a: &Area| x >= a.x && x < a.x + a.w && y >= a.y && y < a.y + a.h;
    list.iter()
        .find(|(full, _)| holds(full))
        .or_else(|| list.iter().min_by(|a, b| gap(&a.0).total_cmp(&gap(&b.0))))
        .map(|(_, work)| *work)
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_foundation::{CGPoint, CGSize};

    fn a(x: f64, y: f64, w: f64, h: f64) -> Area {
        Area { x, y, w, h }
    }

    #[test]
    fn appkit_rectangles_are_flipped() {
        let r = |x, y, w, h| CGRect::new(CGPoint::new(x, y), CGSize::new(w, h));
        // Main display 1440x900, Dock 70 high at the bottom, menu bar 25 at the top.
        assert_eq!(
            flip(r(0.0, 70.0, 1440.0, 805.0), 900.0),
            a(0.0, 25.0, 1440.0, 805.0)
        );
        // A taller display to the right, bottoms aligned.
        assert_eq!(
            flip(r(1440.0, 0.0, 1920.0, 1080.0), 900.0),
            a(1440.0, -180.0, 1920.0, 1080.0)
        );
    }

    #[test]
    fn the_display_under_the_point_wins_then_the_closest() {
        let (one, two) = (a(0.0, 0.0, 1440.0, 900.0), a(1440.0, 0.0, 1920.0, 1080.0));
        let list = [(one, one), (two, two)];
        assert_eq!(nearest(&list, 1439.0, 10.0), Some(one));
        assert_eq!(nearest(&list, 1440.0, 10.0), Some(two));
        assert_eq!(nearest(&list, 100.0, 1000.0), Some(one));
        assert_eq!(nearest(&list, 9000.0, 10.0), Some(two));
        assert_eq!(nearest(&[], 0.0, 0.0), None);
    }

    #[test]
    fn the_main_display_is_first_at_the_origin() {
        if let Some(d) = displays().first() {
            assert_eq!((d.x, d.y), (0.0, 0.0));
            assert_eq!(*d, primary().0);
        }
    }
}
