//! One running Orbit per user. A second launch asks the first to open Settings, then exits.
//! A locked file is the claim: the kernel frees it when Orbit exits, even after a crash. A Unix socket next to it carries the
//! request: connecting is the whole message. Both sit in the user's own Library, which other users cannot open.
use std::fs::{File, TryLockError};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

/// The lock lives as long as the process. The listener is missing when the socket could not be made.
static OWNED: OnceLock<(File, Option<UnixListener>)> = OnceLock::new();

/// True when this process is the only Orbit. When another is running it is asked to open Settings and false is returned.
pub fn claim() -> bool {
    match claim_in(&crate::paths::roaming().join("orbit-rs")) {
        Claim::Owner(lock, socket) => {
            let _ = OWNED.set((lock, socket));
            true
        }
        Claim::Other => false,
        // The lock itself failed (read-only home, no space): run rather than refuse to start.
        Claim::Unavailable => true,
    }
}

enum Claim {
    Owner(File, Option<UnixListener>),
    Other,
    Unavailable,
}

fn claim_in(dir: &Path) -> Claim {
    let socket = dir.join("instance.sock");
    let _ = std::fs::create_dir_all(dir);
    let Ok(lock) = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("instance.lock"))
    else {
        return Claim::Unavailable;
    };
    match lock.try_lock() {
        Ok(()) => {
            // Left by an earlier run; this process holds the lock, so nobody is listening on it.
            let _ = std::fs::remove_file(&socket);
            Claim::Owner(lock, UnixListener::bind(&socket).ok())
        }
        Err(TryLockError::WouldBlock) => {
            // The first Orbit may have the lock but not yet the socket: try for a second.
            for _ in 0..10 {
                if UnixStream::connect(&socket).is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Claim::Other
        }
        Err(TryLockError::Error(_)) => Claim::Unavailable,
    }
}

/// Calls `on_ask` each time a second launch asks this instance to open Settings. Runs on its own thread.
pub fn serve(on_ask: impl Fn() + Send + 'static) {
    if let Some((_, Some(l))) = OWNED.get() {
        serve_on(l, on_ask);
    }
}

fn serve_on(l: &'static UnixListener, on_ask: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        for conn in l.incoming() {
            match conn {
                Ok(_) => on_ask(),
                // Such as no free file handle: the error repeats at once, so do not spin.
                Err(_) => std::thread::sleep(Duration::from_millis(200)),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn the_second_launch_asks_the_first_to_open_settings() {
        let dir = std::env::temp_dir().join(format!("orbit-inst-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("instance.sock"), "stale").unwrap();
        let Claim::Owner(_lock, Some(l)) = claim_in(&dir) else {
            panic!("the first claim must own the lock and the socket");
        };
        let l: &'static UnixListener = Box::leak(Box::new(l));
        let (tx, rx) = mpsc::channel();
        serve_on(l, move || tx.send(()).unwrap());
        assert!(matches!(claim_in(&dir), Claim::Other));
        rx.recv_timeout(Duration::from_secs(2))
            .expect("Settings asked for");
        let _ = std::fs::remove_dir_all(dir);
    }
}
