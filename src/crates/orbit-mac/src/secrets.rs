use std::path::PathBuf;
pub struct Secrets {
    pub dir: PathBuf,
    pub orbit_dir: Option<PathBuf>,
}
impl Secrets {
    pub fn get(&self, _provider: &str) -> Option<String> {
        None
    }
    pub fn has(&self, _provider: &str) -> bool {
        false
    }
    pub fn set(&self, _provider: &str, _key: &str) -> Result<(), String> {
        Err("not built".into())
    }
    pub fn clear(&self, _provider: &str) {}
}
