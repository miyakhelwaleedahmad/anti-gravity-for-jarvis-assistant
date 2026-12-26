//! The program against a stand-in for JARVIS's Control Center on this PC.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jarvis_mind::eyes::Sight;
use jarvis_mind::talk::{End, Limits, data_folder, follow};

const KEY: &str = "the-right-key-0000000000000000";

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let f = std::env::temp_dir().join(format!("jarvis-mind-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&f);
        std::fs::create_dir_all(f.join("system")).unwrap();
        std::fs::create_dir_all(f.join("data").join("security")).unwrap();
        std::fs::write(f.join("jarvis.ts"), "").unwrap();
        std::fs::write(f.join("system").join("controlCenter.ts"), "").unwrap();
        Self(f)
    }
    fn data(&self) -> PathBuf {
        self.0.join("data")
    }
    fn set_key(&self, key: &str) {
        std::fs::write(self.data().join("security").join("mind_key"), format!("{key}\n")).unwrap();
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
struct Script {
    /// Answers to the question for facts, in order. After the last one JARVIS is gone.
    facts: VecDeque<(u16, String)>,
    pictures: Vec<serde_json::Value>,
    seen: Vec<String>,
    refuse_pictures: usize,
    advice: Vec<serde_json::Value>,
    /// JARVIS before phase 8.
    no_advice: bool,
}

fn server(script: &Arc<Mutex<Script>>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let script = Arc::clone(script);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut head, mut length) = (String::new(), 0usize);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
                head.push_str(&line);
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let mut s = script.lock().unwrap();
            s.seen.push(head.clone());
            let right = head.contains(&format!("Bearer {KEY}")) || head.contains(&format!("bearer {KEY}"));
            let answer = if !right {
                Some((401, "{}".into()))
            } else if head.starts_with("POST /api/mind/improve") {
                s.advice.push(serde_json::from_slice(&body).unwrap());
                Some((if s.no_advice { 404 } else { 200 }, "{}".into()))
            } else if head.starts_with("POST") {
                if s.refuse_pictures > 0 {
                    s.refuse_pictures -= 1;
                    Some((400, "{}".into()))
                } else {
                    s.pictures.push(serde_json::from_slice(&body).unwrap());
                    Some((200, "{}".into()))
                }
            } else {
                s.facts.pop_front()
            };
            drop(s);
            // Nothing left to say: the connection closes, as when JARVIS stopped.
            if let Some((status, body)) = answer {
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        }
    });
    port
}

fn facts(boot: &str, rev: u64, ok: u64) -> (u16, String) {
    let body = serde_json::json!({
        "v": 1, "boot": boot, "rev": rev, "now": 2_000_000_000_000u64, "since": 1,
        "parts": [{"id":"voice","state":"healthy","failuresInRow":0,"blocked":false,"backupAnswers":false,"keyMissing":false,"lastAt":5,"lastOk":true}],
        "tools": [{"name":"open_app","off":false,"ok":ok,"failed":0,"checkedOk":0,"checkedFailed":0,"failuresInRow":0,"lastOkAt":1_999_999_999_000u64,"lastFailedAt":null}],
    });
    (200, body.to_string())
}

fn quick() -> Limits {
    Limits {
        renew: Duration::from_secs(30),
        pause: Duration::from_millis(20),
        gone: Duration::from_millis(300),
        keep: Duration::ZERO,
    }
}

fn run(name: &str, script: Script) -> (End, Arc<Mutex<Script>>) {
    let folder = Folder::new(name);
    folder.set_key(KEY);
    let script = Arc::new(Mutex::new(script));
    let port = server(&script);
    (follow(&folder.data(), port, &quick(), &Sight::default()), script)
}

#[test]
fn it_answers_with_a_picture_and_ends_when_jarvis_is_gone() {
    let (end, script) = run(
        "picture",
        Script {
            facts: [facts("a", 7, 1), facts("a", 8, 1), facts("a", 9, 2)].into(),
            ..Script::default()
        },
    );
    assert_eq!(end, End::JarvisGone);
    let s = script.lock().unwrap();
    assert_eq!(
        s.pictures.len(),
        2,
        "the second facts changed nothing worth saying: {:?}",
        s.pictures
    );
    assert_eq!(
        s.pictures[0],
        serde_json::json!({
            "v": 1, "boot": "a",
            "parts": [{"id":"voice","standing":"works"}],
            "tools": [{"name":"open_app","standing":"works","ok":1,"failed":0,"failuresInRow":0,"proof":"little"}],
        })
    );
    assert_eq!(s.pictures[1]["tools"][0]["ok"], 2);
    assert!(s.seen[0].starts_with("GET /api/mind/facts?after=0&"));
    assert!(s.seen.iter().any(|h| h.starts_with("GET /api/mind/facts?after=7&")));
}

fn with_a_problem(rev: u64, times: u64) -> (u16, String) {
    let mut body: serde_json::Value = serde_json::from_str(&facts("a", rev, rev).1).unwrap();
    let day = 24 * 3_600_000u64;
    body["issues"] = serde_json::json!([{
        "id": "iss-1", "kind": "runtime", "cameBack": 0,
        "lately": (0..times).map(|i| 2_000_000_000_000 - i * day / 2).collect::<Vec<_>>(),
    }]);
    (200, body.to_string())
}

#[test]
fn it_says_what_is_worth_a_repair_when_that_changes() {
    let script = |no_advice| Script {
        facts: [with_a_problem(1, 2), with_a_problem(2, 6), with_a_problem(3, 7)].into(),
        no_advice,
        ..Script::default()
    };
    let (_, new) = run("advice", script(false));
    let s = new.lock().unwrap();
    assert_eq!(s.advice.len(), 2, "the first time and at the change: {:?}", s.advice);
    assert_eq!(
        s.advice[1],
        serde_json::json!({"v": 1, "boot": "a", "propose": [{"issue": "iss-1", "why": "often"}], "judged": []})
    );
    let (_, old) = run("no-advice", script(true));
    let s = old.lock().unwrap();
    assert_eq!(
        (s.advice.len(), s.pictures.len()),
        (1, 3),
        "an older JARVIS is asked once"
    );
}

#[test]
fn it_goes_on_counting_after_a_restart_of_jarvis() {
    let mut script = Script {
        facts: [facts("a", 7, 4)].into(),
        ..Script::default()
    };
    // The line breaks, then another run of JARVIS answers.
    script.facts.push_back((503, "{}".into()));
    script.facts.push_back(facts("b", 1, 1));
    let (_, script) = run("restart", script);
    let s = script.lock().unwrap();
    let last = s.pictures.last().unwrap();
    assert_eq!((&last["boot"], &last["tools"][0]["ok"]), (&"b".into(), &5.into()));
}

#[test]
fn a_refused_picture_is_made_again_from_new_facts() {
    let (_, script) = run(
        "refused",
        Script {
            facts: [facts("a", 7, 1), facts("b", 1, 1)].into(),
            refuse_pictures: 1,
            ..Script::default()
        },
    );
    let s = script.lock().unwrap();
    assert_eq!(s.pictures.len(), 1);
    assert_eq!(s.pictures[0]["boot"], "b");
}

#[test]
fn another_version_of_jarvis_ends_it_at_once() {
    for (name, answer) in [
        ("old", (404, "{}".to_owned())),
        ("new", (200, facts("a", 1, 1).1.replace("\"v\":1", "\"v\":2"))),
        ("odd", (200, "<html>".to_owned())),
    ] {
        let start = Instant::now();
        let (end, script) = run(
            name,
            Script {
                facts: [answer].into(),
                ..Script::default()
            },
        );
        assert_eq!(end, End::OtherVersion, "{name}");
        assert!(start.elapsed() < Duration::from_millis(250), "{name}");
        assert!(script.lock().unwrap().pictures.is_empty());
    }
}

#[test]
fn a_wrong_or_missing_key_is_read_again_and_not_tried_for_ever() {
    let folder = Folder::new("key");
    let script = Arc::new(Mutex::new(Script {
        facts: [facts("a", 7, 1)].into(),
        ..Script::default()
    }));
    let port = server(&script);
    let data = folder.data();
    let running = std::thread::spawn(move || follow(&data, port, &quick(), &Sight::default()));
    std::thread::sleep(Duration::from_millis(60));
    folder.set_key("an-old-key");
    std::thread::sleep(Duration::from_millis(60));
    folder.set_key(KEY);
    assert_eq!(running.join().unwrap(), End::JarvisGone);
    let s = script.lock().unwrap();
    assert_eq!(s.pictures.len(), 1, "it found the right key when it was there");
}

#[test]
fn what_it_counted_is_there_after_it_was_started_again() {
    let folder = Folder::new("kept");
    folder.set_key(KEY);
    let again = |answers: Vec<(u16, String)>| {
        let script = Arc::new(Mutex::new(Script {
            facts: answers.into(),
            ..Script::default()
        }));
        let port = server(&script);
        follow(&folder.data(), port, &quick(), &Sight::default());
        let s = script.lock().unwrap();
        s.pictures.last().unwrap()["tools"][0]["ok"].as_u64().unwrap()
    };
    assert_eq!(again(vec![facts("a", 1, 3)]), 3);
    assert_eq!(
        again(vec![facts("a", 5, 4)]),
        4,
        "JARVIS still runs: its counts are not added twice"
    );
    assert_eq!(again(vec![facts("b", 1, 1)]), 5, "another run of JARVIS");
}

#[test]
fn it_finds_jarviss_data() {
    let folder = Folder::new("place");
    let inside = folder.0.join("interface").join("dist").join("jarvis-mind.exe");
    assert_eq!(data_folder([inside.clone()], None), Some(folder.data()));
    assert_eq!(
        data_folder([inside], Some("elsewhere".into())),
        Some(PathBuf::from("elsewhere").join("data"))
    );
    assert_eq!(data_folder([std::env::temp_dir()], None), None);
}
