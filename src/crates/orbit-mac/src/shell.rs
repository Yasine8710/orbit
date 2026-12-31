//! Opening links in the default browser, and starting a program the user picked.
use std::path::Path;
use std::process::{Command, Stdio};

/// Opens an https link. Anything else is refused, so a page or a release can never make Orbit run a file.
pub fn open_url(url: &str) -> bool {
    url.starts_with("https://") && open(url)
}

/// Starts the app (or the program file) at the full path `exe`, with no arguments and no shell.
pub fn run_app(exe: &str) -> bool {
    let p = Path::new(exe);
    if !p.is_absolute() || !p.exists() {
        return false;
    }
    // An app is a folder: macOS starts it, or brings it to the front when it already runs.
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")) {
        return open(exe);
    }
    start(Command::new(p).current_dir(p.parent().unwrap_or(p)))
}

/// What a double-click does: `/usr/bin/open` with one link or path. The caller checks it.
pub(crate) fn open(target: &str) -> bool {
    start(Command::new("/usr/bin/open").arg(target))
}

/// Shows the file in Finder, selected.
pub fn reveal(file: &Path) -> bool {
    start(Command::new("/usr/bin/open").arg("-R").arg(file))
}

fn start(c: &mut Command) -> bool {
    let child = c
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return false };
    // Waited for on its own thread, so a finished program does not stay behind as a zombie.
    std::thread::spawn(move || child.wait());
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_links_open() {
        assert!(!open_url("file:///System/Applications/Calculator.app"));
        assert!(!open_url("http://example.com"));
        assert!(!open_url("/System/Applications/Calculator.app"));
    }

    #[test]
    fn only_a_full_path_that_exists_runs() {
        assert!(!run_app("Calculator.app"));
        assert!(!run_app("/no/such/Program.app"));
        assert!(!run_app("https://example.com"));
    }
}
