//! Only one copy of a program at a time. JARVIS opens its window and its
//! self-aware layer when it starts, and one may still be open from the last time.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How often the open window looks whether it is asked to come to the front.
const LOOK: Duration = Duration::from_millis(500);

pub enum Claim {
    /// This is the only window. Keep the guard until the program ends.
    First(Guard),
    AlreadyOpen,
}

/// Held by the open window. The system lets go of it when the program ends,
/// however it ends, so a crash never keeps the next window closed.
pub struct Guard {
    _lock: Option<File>,
    asked: PathBuf,
}

/// `folder`: where the settings are.
pub fn claim(folder: &Path) -> Claim {
    let asked = folder.join("show");
    let open = || {
        std::fs::create_dir_all(folder)?;
        OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(folder.join("window.lock"))
    };
    // Without a place for the lock, two windows are better than none.
    let Ok(file) = open() else {
        return Claim::First(Guard { _lock: None, asked });
    };
    match file.try_lock() {
        Ok(()) => {
            let _ = std::fs::remove_file(&asked); // from a window that is gone
            Claim::First(Guard {
                _lock: Some(file),
                asked,
            })
        }
        Err(TryLockError::WouldBlock) => Claim::AlreadyOpen,
        Err(TryLockError::Error(_)) => Claim::First(Guard { _lock: None, asked }),
    }
}

/// Asks the open window to come to the front.
pub fn ask_to_show(folder: &Path) {
    let _ = std::fs::write(folder.join("show"), "");
}

impl Guard {
    /// Calls `show` each time another start asks for this window.
    pub fn watch(&self, show: impl Fn() + Send + 'static) {
        let asked = self.asked.clone();
        let _ = std::thread::Builder::new().name("jarvis-show".into()).spawn(move || {
            loop {
                std::thread::sleep(LOOK);
                if asked.exists() && std::fs::remove_file(&asked).is_ok() {
                    show();
                }
            }
        });
    }
}
