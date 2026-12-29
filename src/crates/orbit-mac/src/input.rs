pub fn glide(_x: i32, _y: i32) {}
pub fn click(_x: i32, _y: i32, _right: bool, _count: u32) {}
pub fn scroll(_n: i32) {}
pub fn type_text(_text: &str) {}
pub fn press_key(_combo: &str) -> Result<(), String> {
    Err("not built".into())
}
pub fn press_combo(_combo: &str) -> Result<(), String> {
    Err("not built".into())
}
/// The front app's name, and whether it is Orbit itself.
pub fn foreground() -> Option<(String, bool)> {
    None
}
