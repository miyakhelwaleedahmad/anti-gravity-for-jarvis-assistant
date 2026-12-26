//! The counts on disk.

use std::path::PathBuf;
use std::time::Duration;

use jarvis_mind::facts::{Facts, Tool};
use jarvis_mind::keep::Keeper;

struct Data(PathBuf);
impl Data {
    fn new(name: &str) -> Self {
        let f = std::env::temp_dir().join(format!("jarvis-keep-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&f);
        Self(f)
    }
    fn file(&self) -> PathBuf {
        self.0.join("mind").join("counts.json")
    }
    fn write(&self, text: &str) {
        std::fs::create_dir_all(self.0.join("mind")).unwrap();
        std::fs::write(self.file(), text).unwrap();
    }
}
impl Drop for Data {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn facts(boot: &str, ok: u64) -> Facts {
    Facts {
        v: 1,
        boot: boot.into(),
        rev: 1,
        now: 5000,
        parts: vec![],
        tools: vec![Tool {
            name: "open_app".into(),
            off: false,
            ok,
            failed: 0,
            failures_in_row: 0,
            last_ok_at: Some(4000),
        }],
        goals: vec![],
        issues: vec![],
        changes: vec![],
    }
}

fn counted(data: &Data, boot: &str) -> u64 {
    Keeper::open(&data.0, Duration::ZERO).picture(&facts(boot, 0)).tools[0].ok
}

#[test]
fn it_is_written_and_read_back_whole() {
    let data = Data::new("whole");
    let mut k = Keeper::open(&data.0, Duration::ZERO);
    k.picture(&facts("a", 7));
    k.save();
    assert_eq!(counted(&data, "b"), 7);
    assert!(!data.file().with_extension("new").exists(), "nothing is left behind");
    let text = std::fs::read_to_string(data.file()).unwrap();
    assert!(text.len() < 300, "{text}");
}

#[test]
fn it_is_not_written_too_often_or_without_news() {
    let data = Data::new("seldom");
    let mut k = Keeper::open(&data.0, Duration::from_secs(60));
    k.picture(&facts("a", 1));
    k.save_now_and_then();
    assert!(!data.file().exists(), "a minute has not passed");
    k.save();
    let first = std::fs::metadata(data.file()).unwrap().modified().unwrap();
    std::thread::sleep(Duration::from_millis(20));
    k.picture(&facts("a", 1));
    k.save();
    assert_eq!(
        std::fs::metadata(data.file()).unwrap().modified().unwrap(),
        first,
        "nothing changed"
    );
}

#[test]
fn a_damaged_or_strange_file_begins_again() {
    let data = Data::new("damaged");
    for text in [
        "",
        "{",
        "[]",
        r#"{"v":2,"mind":{"boot":"a","tools":{},"worked":[]}}"#,
        r#"{"v":1,"mind":{"boot":"a","tools":{"open_app":{"before":{"ok":-3}}},"worked":[]}}"#,
        &"x".repeat(2 * 1024 * 1024),
    ] {
        data.write(text);
        assert_eq!(counted(&data, "b"), 0, "{}", &text[..text.len().min(60)]);
    }
    // And the next writing repairs it.
    let mut k = Keeper::open(&data.0, Duration::ZERO);
    k.picture(&facts("c", 2));
    k.save();
    assert_eq!(counted(&data, "d"), 2);
}

#[test]
fn a_place_that_cannot_be_written_stops_nothing() {
    let data = Data::new("blocked");
    std::fs::write(&data.0, "a file where the folder should be").unwrap();
    let mut k = Keeper::open(&data.0, Duration::ZERO);
    k.picture(&facts("a", 3));
    k.save();
    assert_eq!(k.picture(&facts("b", 1)).tools[0].ok, 4);
    let _ = std::fs::remove_file(&data.0);
}
