#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerMode {
    Off,
    AltRight,
    CtrlRight,
    Middle,
    RightHold,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RectI {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
pub enum MouseEv {
    Wheel(i32),
    Click,
    Dismiss,
    DismissBadge,
    QuickOpen(i32, i32),
    SelectionCandidate(i32, i32, bool),
    HoldRelease,
}
pub fn configure(
    _selection_button: bool,
    _trigger: TriggerMode,
    _hold_ms: u32,
    _sink: impl Fn(MouseEv) + Send + 'static,
) {
}
pub fn set_ring_active(_active: bool, _bounds: Option<RectI>) {}
pub fn arm_click() {}
pub fn disarm_click() {}
pub fn set_badge_rect(_rect: Option<RectI>) {}
pub fn stop() {}
