use std::time::Duration;
#[derive(Debug, Clone, PartialEq)]
pub struct Control {
    pub kind: &'static str,
    pub name: String,
    pub rect: (i32, i32, i32, i32),
}
#[derive(Default)]
pub struct Uia;
impl Uia {
    pub fn new() -> Uia {
        Uia
    }
    pub fn controls(&self, _timeout: Duration) -> Vec<Control> {
        vec![]
    }
    pub fn read(&self, _timeout: Duration) -> String {
        String::new()
    }
    pub fn read_at(&self, _x: i32, _y: i32, _timeout: Duration) -> String {
        String::new()
    }
    /// True also when unknown.
    pub fn password_at(&self, _x: i32, _y: i32) -> bool {
        true
    }
    pub fn password_focused(&self) -> bool {
        true
    }
}
