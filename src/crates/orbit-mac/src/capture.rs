use crate::uia::Uia;
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionProbe {
    Password,
    Text(String),
    Empty,
}
#[derive(Default)]
pub struct Capture {
    pub uia: Uia,
}
impl Capture {
    pub fn new() -> Capture {
        Capture::default()
    }
    pub fn warm_up(&self) {}
    pub fn probe_selection_at(&self, _x: i32, _y: i32) -> SelectionProbe {
        SelectionProbe::Empty
    }
    pub fn capture_selection(&self) -> String {
        String::new()
    }
    pub fn replace_selection(&self, _text: &str) {}
}
