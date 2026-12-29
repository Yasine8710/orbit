#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    pub work: Area,
    pub scale: f64,
}
pub fn cursor() -> (f64, f64) {
    (0.0, 0.0)
}
pub fn monitor_at(_x: f64, _y: f64) -> Monitor {
    Monitor {
        work: primary().0,
        scale: 1.0,
    }
}
pub fn text_scale() -> f64 {
    1.0
}
pub fn primary() -> (Area, f64) {
    (
        Area {
            x: 0.0,
            y: 0.0,
            w: 1440.0,
            h: 900.0,
        },
        1.0,
    )
}
