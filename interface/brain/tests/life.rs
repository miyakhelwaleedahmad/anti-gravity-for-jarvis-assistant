//! The program itself, in a JARVIS folder of its own.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

struct Place(PathBuf);

impl Place {
    fn new(name: &str, env: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("jarvis-brain-{name}-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("skills")).unwrap();
        for (file, text) in [("package.json", "{}"), (".env.example", ""), (".env", env)] {
            std::fs::write(folder.join(file), text).unwrap();
        }
        Self(folder)
    }

    fn brain(&self) -> Command {
        let mut brain = Command::new(env!("CARGO_BIN_EXE_jarvis-brain"));
        brain.current_dir(&self.0).stdout(Stdio::piped()).stderr(Stdio::piped());
        // The settings of the PC this runs on must not change the test.
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("JARVIS_") {
                brain.env_remove(name);
            }
        }
        brain.env("JARVIS_WORKSPACE_ROOT", &self.0);
        brain
    }

    fn run(&self, words: &[&str], env: &[(&str, &str)]) -> (Option<i32>, String) {
        said(&self.brain().args(words).envs(env.iter().copied()).output().unwrap())
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn said(out: &Output) -> (Option<i32>, String) {
    let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    (out.status.code(), text)
}

fn files(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut open = vec![folder.to_owned()];
    while let Some(at) = open.pop() {
        for entry in std::fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                open.push(path);
            } else {
                found.push(path.strip_prefix(folder).unwrap().to_string_lossy().replace('\\', "/"));
            }
        }
    }
    found.sort();
    found
}

#[test]
fn it_starts_does_nothing_and_ends_cleanly() {
    let place = Place::new("try", "");
    let (code, text) = place.run(&["try"], &[]);
    assert_eq!(code, Some(0), "{text}");
    assert!(
        text.contains("[Brain] Ready after") && text.contains("[Brain] Ended cleanly"),
        "{text}"
    );
    assert_eq!(
        files(&place.0),
        [".env", ".env.example", "data/runtime/brain.lock", "package.json"]
    );
}

#[test]
fn a_look_shows_names_and_no_values() {
    let place = Place::new(
        "check",
        "GEMINI_API_KEY=blue horse nine\nJARVIS_FAST_MODLE=abc123\nJARVIS_MIND=off\n",
    );
    let (code, text) = place.run(&["check"], &[]);
    assert_eq!(code, Some(0), "{text}");
    for part in [
        "GEMINI_API_KEY",
        "JARVIS_FAST_MODLE",
        "Legacy",
        "Built for AVX:       no",
    ] {
        assert!(text.contains(part), "{part} is missing in {text}");
    }
    assert!(!text.contains("blue horse") && !text.contains("abc123"), "{text}");
    assert_eq!(
        files(&place.0),
        [".env", ".env.example", "package.json"],
        "a look changes nothing"
    );
}

#[test]
fn the_old_brain_stays_the_one_that_works() {
    let place = Place::new("engine", "");
    assert_eq!(place.run(&[], &[]).0, Some(0));
    assert_eq!(
        place.run(&[], &[("JARVIS_BRAIN_ENGINE", "ruts")]).0,
        Some(0),
        "a slip of the pen"
    );
    let (code, text) = place.run(&[], &[("JARVIS_BRAIN_ENGINE", "shadow")]);
    assert_eq!(code, Some(78), "{text}");
    assert!(text.contains("is not built"), "{text}");
    // Only when it is called by its name, and never without the token of the voice programs.
    let (code, text) = place.run(&[], &[("JARVIS_BRAIN_ENGINE", "rust")]);
    assert_eq!(code, Some(78), "{text}");
    assert!(text.contains("JARVIS_BRIDGE_TOKEN is not set"), "{text}");
    assert_eq!(place.run(&["try"], &[("JARVIS_DEV_SERVER_ID", "x")]).0, Some(78));
    assert_eq!(place.run(&["fly"], &[]).0, Some(2));
}

#[test]
fn never_two_at_once() {
    let place = Place::new("two", "");
    let mut first = place.brain().arg("try").spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(700));
    let (code, text) = place.run(&["try"], &[]);
    assert_eq!(code, Some(78), "{text}");
    assert!(text.contains("another Rust brain"), "{text}");
    assert!(first.wait().unwrap().success());
    assert_eq!(place.run(&["try"], &[]).0, Some(0), "the lock is free again");
}

/// Only a program built for tests knows this setting.
#[cfg(debug_assertions)]
#[test]
fn a_part_that_breaks_ends_the_brain_with_a_word_and_code_1() {
    let place = Place::new("break", "");
    let (code, text) = place.run(&["try"], &[("JARVIS_TEST_BREAK", "1")]);
    assert_eq!(code, Some(1), "{text}");
    assert!(
        text.contains("Something broke") && text.contains("Ending (something broke)"),
        "{text}"
    );
    assert!(!text.contains("hunter22"), "{text}");
}

#[cfg(unix)]
#[test]
fn a_signal_ends_it_in_order() {
    let place = Place::new("signal", "");
    let brain = place.brain().arg("try").spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(
        Command::new("kill")
            .arg(brain.id().to_string())
            .status()
            .unwrap()
            .success()
    );
    let (code, text) = said(&brain.wait_with_output().unwrap());
    assert_eq!(code, Some(0), "{text}");
    assert!(
        text.contains("Ending (SIGTERM)") && text.contains("Ended cleanly"),
        "{text}"
    );
}

#[test]
fn a_copy_is_put_back_only_when_jarvis_does_not_run() {
    let place = Place::new("copies", "");
    assert_eq!(place.run(&["copies"], &[]), (Some(0), String::new()));
    let name = "2026-12-29_10-20-30";
    let folder = place.0.join("data/backups").join(name);
    std::fs::create_dir_all(&folder).unwrap();
    // As the old brain writes them.
    std::fs::write(folder.join("goals.json"), "the goals").unwrap();
    let list = r#"{"snapshotId":"x","files":[{"label":"Goals and lessons","src":"data/runtime/goals.json","ok":true},
        {"label":"?","src":"../../elsewhere","ok":true}]}"#;
    std::fs::write(folder.join("manifest.json"), list).unwrap();
    assert_eq!(place.run(&["copies"], &[]).1.trim(), name);

    let jarvis = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = jarvis.local_addr().unwrap().port().to_string();
    let env = [("BRIDGE_PORT", port.as_str())];
    let (code, text) = place.run(&["back", name], &env);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("Stop JARVIS first"), "{text}");
    drop(jarvis);
    let (code, text) = place.run(&["back", name], &env);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("Put back: Goals and lessons."), "{text}");
    let goals = std::fs::read_to_string(place.0.join("data/runtime/goals.json")).unwrap();
    assert_eq!(goals, "the goals");
}
