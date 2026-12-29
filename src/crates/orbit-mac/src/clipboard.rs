/// Every pasteboard item as its (type, bytes) pairs.
pub type Snapshot = Vec<Vec<(String, Vec<u8>)>>;
pub fn snapshot() -> Snapshot {
    vec![]
}
pub fn clear() {}
pub fn restore(_snap: &Snapshot) {}
pub fn set_text(_text: &str) -> bool {
    false
}
pub fn read_text() -> Option<String> {
    None
}
pub fn set_image(_rgba: &[u8], _width: u32, _height: u32, _png: &[u8]) -> bool {
    false
}
