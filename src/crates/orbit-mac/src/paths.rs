use std::path::PathBuf;
pub fn pictures() -> Option<PathBuf> {
    None
}
pub fn portable_data() -> Option<PathBuf> {
    None
}
pub fn packaged() -> bool {
    false
}
pub fn roaming() -> PathBuf {
    PathBuf::new()
}
pub fn local() -> PathBuf {
    PathBuf::new()
}
