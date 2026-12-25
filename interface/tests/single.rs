use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use jarvis_interface::single::{Claim, ask_to_show, claim};

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let f = std::env::temp_dir().join(format!("jarvis-single-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&f);
        Self(f)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_second_window_does_not_open_until_the_first_is_closed() {
    let folder = Folder::new("two");
    let Claim::First(guard) = claim(&folder.0) else {
        panic!("the first must open")
    };
    assert!(matches!(claim(&folder.0), Claim::AlreadyOpen));
    assert!(matches!(claim(&folder.0), Claim::AlreadyOpen));
    drop(guard);
    assert!(
        matches!(claim(&folder.0), Claim::First(_)),
        "after closing, it opens again"
    );
}

#[test]
fn the_open_window_is_told_once_to_come_to_the_front() {
    let folder = Folder::new("show");
    std::fs::create_dir_all(&folder.0).unwrap();
    ask_to_show(&folder.0); // left over from before
    let Claim::First(guard) = claim(&folder.0) else {
        panic!("the first must open")
    };
    let shown = Arc::new(AtomicU32::new(0));
    let count = Arc::clone(&shown);
    guard.watch(move || {
        count.fetch_add(1, Ordering::SeqCst);
    });
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!(shown.load(Ordering::SeqCst), 0, "an old request does not count");
    ask_to_show(&folder.0);
    let end = Instant::now() + Duration::from_secs(5);
    while shown.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < end, "it was never told");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!(shown.load(Ordering::SeqCst), 1);
}

#[test]
fn without_a_place_for_the_lock_the_window_opens_anyway() {
    let folder = Folder::new("blocked");
    std::fs::write(&folder.0, "a file where the folder should be").unwrap();
    assert!(matches!(claim(&folder.0), Claim::First(_)));
    std::fs::remove_file(&folder.0).unwrap();
}
