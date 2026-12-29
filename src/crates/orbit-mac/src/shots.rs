/// `x`, `y`: the display's corner in points. `width`, `height`, `rgba`: real pixels. `scale`: pixels per point.
pub use orbit_core::shot::Shot;
pub fn capture_all() -> Vec<Shot> {
    vec![]
}
pub fn capture_primary() -> Option<Shot> {
    None
}
