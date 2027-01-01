//! Windows' voice ended the whole program (0xC0000409) when it made two sentences at
//! once. JARVIS may want that when it is interrupted and speaks again at once.
#![cfg(windows)]

use std::process::Command;
use std::sync::Barrier;

use jarvis_pc::speak::make;

const ME: &str = "two_sentences_at_once_do_not_end_jarvis";
const INSIDE: &str = "JARVIS_TEST_TWO_VOICES";

/// A program that breaks takes its test with it, so programs of their own do it.
/// Without turns about half of them broke (GitHub's Windows, 2026-12-31).
#[test]
fn two_sentences_at_once_do_not_end_jarvis() {
    if std::env::var_os(INSIDE).is_some() {
        return two_at_once();
    }
    if let Err(why) = make("Good evening, sir.") {
        println!("not tried: this Windows has no voice ({why})");
        assert!(std::env::var_os("GITHUB_ACTIONS").is_none(), "{why}");
        return;
    }
    let me = std::env::current_exe().unwrap();
    let broke: Vec<String> = (0..20)
        .map(|_| {
            Command::new(&me)
                .args([ME, "--exact"])
                .env(INSIDE, "1")
                .output()
                .unwrap()
        })
        .filter(|end| !end.status.success())
        .map(|end| format!("{} {}", end.status, String::from_utf8_lossy(&end.stdout)))
        .collect();
    assert!(broke.is_empty(), "{} of 20 broke: {broke:#?}", broke.len());
}

fn two_at_once() {
    let gate = Barrier::new(2);
    std::thread::scope(|scope| {
        for text in ["Good evening, sir.", "JARVIS is listening."] {
            let gate = &gate;
            scope.spawn(move || {
                for _ in 0..6 {
                    gate.wait();
                    let sound = make(text).unwrap();
                    assert!(sound.starts_with(b"RIFF") && sound.len() > 10_000, "{}", sound.len());
                }
            });
        }
    });
}
