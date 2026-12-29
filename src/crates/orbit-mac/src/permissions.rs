//! The three macOS permissions. `*_granted` never shows a prompt; `ask_*` shows the system prompt once.
pub fn accessibility_granted() -> bool {
    false
}
pub fn ask_accessibility() -> bool {
    false
}
pub fn screen_granted() -> bool {
    false
}
pub fn ask_screen() -> bool {
    false
}
/// None: not asked yet.
pub fn microphone_granted() -> Option<bool> {
    None
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Accessibility,
    ScreenRecording,
    Microphone,
}
/// Opens System Settings at the permission's page.
pub fn open_settings(_pane: Pane) -> bool {
    false
}
