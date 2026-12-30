//! The system Orbit runs on, as a value, so the wording and the rules of each one are tested on any machine.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum System {
    Windows,
    Linux,
    Mac,
}

impl System {
    pub const HERE: System = if cfg!(target_os = "macos") {
        System::Mac
    } else if cfg!(target_os = "linux") {
        System::Linux
    } else {
        System::Windows
    };

    /// A shortcut ("Control+Alt+Space") or a combo ("win+t") as this system's keyboard names its keys. Stored values keep
    /// one form everywhere; only what a person or the model reads changes, and only on the Mac.
    pub fn keys(self, combo: &str) -> String {
        if self != System::Mac {
            return combo.to_string();
        }
        combo
            .split('+')
            .map(|k| match k {
                "Ctrl" => "Control",
                "Alt" => "Option",
                "Super" | "Meta" => "Command",
                "alt" => "option",
                "win" => "cmd",
                k => k,
            })
            .collect::<Vec<_>>()
            .join("+")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_mac_renames_keys() {
        assert_eq!(
            System::Mac.keys("Control+Alt+Space"),
            "Control+Option+Space"
        );
        assert_eq!(System::Mac.keys("Super+Shift+V"), "Command+Shift+V");
        assert_eq!(System::Mac.keys("win+alt+t"), "cmd+option+t");
        assert_eq!(System::Mac.keys("F9"), "F9");
        for s in [System::Windows, System::Linux] {
            assert_eq!(s.keys("Control+Alt+Super"), "Control+Alt+Super");
        }
    }
}
