pub fn is_down(_vk: u16) -> bool {
    false
}
pub fn held(_groups: &[&[u16]]) -> bool {
    false
}
pub fn send_copy() {}
pub fn send_paste() {}
/// The front app's process id (0: none). The macOS form of a foreground window handle.
pub fn grab_foreground() -> isize {
    0
}
pub fn restore_foreground(_pid: isize) {}
pub fn foreground_is_self() -> bool {
    false
}
pub fn cancel_alt_menu() {}
