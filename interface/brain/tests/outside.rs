//! The whole of JARVIS from outside: the program is started as the owner would
//! start it, and only its ports, its console and its end are looked at. Hearing,
//! the wake word, speaking and the model are stand-ins. Held against
//! `tests/recordings/outside.jsonl`, which is today's brain in the same scenes
//! (`tests/record/outside.ts` plays them with either of the two).

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse as _, Response};
use futures_util::{SinkExt as _, StreamExt as _};
use jarvis_base::child::environment;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::TcpListener;
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::time::{Instant, sleep};
use tokio_tungstenite::tungstenite::Message;

const TOKEN: &str = "outside-bridge";
const WINDOW: &str = "outside-window";

/// The stand-in for the model's server: answers from the script, in order.
#[derive(Default)]
struct Script {
    replies: VecDeque<Value>,
    thinks: Duration,
    asked: u64,
}

async fn model(State(script): State<Arc<Mutex<Script>>>, uri: Uri, body: String) -> Response {
    let json = |status: u16, what: Value| {
        let status = StatusCode::from_u16(status).unwrap();
        (status, [("content-type", "application/json")], what.to_string()).into_response()
    };
    if uri.path().ends_with("/models") || body.is_empty() {
        return json(
            200,
            json!({"data": [{"id": "models/gemini-stand-in"}, {"id": "models/gemini-stand-in-fast"}]}),
        );
    }
    let (reply, thinks) = {
        let mut script = script.lock().unwrap();
        script.asked += 1;
        (
            script.replies.pop_front().unwrap_or(json!({"fails": 401})),
            script.thinks,
        )
    };
    sleep(thinks).await;
    if let Some(status) = reply["fails"].as_u64() {
        return json(status as u16, json!({"error": {"message": "scripted"}}));
    }
    let message = match reply.as_str() {
        Some(text) => json!({"content": text}),
        None => {
            let calls = reply["tools"].as_array().unwrap().iter().enumerate();
            let calls = calls.map(|(i, call)| json!({"id": format!("c{i}"), "type": "function", "function": {"name": call[0], "arguments": call[1].to_string()}}));
            json!({"content": "", "tool_calls": calls.collect::<Vec<_>>()})
        }
    };
    let asked: Value = serde_json::from_str(&body).unwrap();
    if asked["stream"] != true {
        return json(200, json!({"choices": [{"finish_reason": "stop", "message": message}]}));
    }
    let letters: Vec<char> = message["content"].as_str().unwrap().chars().collect();
    let mut text = String::new();
    for piece in letters.chunks(12) {
        let piece: String = piece.iter().collect();
        text += &format!("data: {}\n\n", json!({"choices": [{"delta": {"content": piece}}]}));
    }
    text += "data: [DONE]\n\n";
    ([("content-type", "text/event-stream")], text).into_response()
}

/// What the stand-ins were told.
#[derive(Default)]
struct Told {
    all: HashMap<String, Vec<String>>,
    last: Option<Instant>,
    /// Sentences being said: each with its end.
    speaking: Vec<(String, Instant)>,
}

struct Outside {
    program: Child,
    keys: ChildStdin,
    folder: PathBuf,
    bridge: u16,
    window: u16,
    script: Arc<Mutex<Script>>,
    told: Arc<Mutex<Told>>,
    speaks: Arc<Mutex<Duration>>,
    lines: HashMap<String, UnboundedSender<Message>>,
    output: Arc<Mutex<String>>,
}

async fn free_port() -> u16 {
    let port = TcpListener::bind("127.0.0.1:0").await.unwrap();
    port.local_addr().unwrap().port()
}

impl Outside {
    /// A folder of its own that is empty.
    fn folder(name: &str) -> PathBuf {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("jarvis")).unwrap();
        folder
    }

    /// In a folder as it is.
    async fn start(folder: PathBuf, more: &[(&str, &str)]) -> Self {
        let jarvis = folder.join("jarvis").to_string_lossy().into_owned();
        let script = Arc::new(Mutex::new(Script::default()));
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let model_port = server.local_addr().unwrap().port();
        let rooms = Router::new().fallback(model).with_state(script.clone());
        tokio::spawn(async move { axum::serve(server, rooms).await });
        let (bridge, health, window) = (free_port().await, free_port().await, free_port().await);
        let mut program = Command::new(env!("CARGO_BIN_EXE_jarvis-brain"));
        program
            .current_dir(&folder)
            .env_clear()
            .envs(environment())
            .envs([
                ("JARVIS_BRAIN_ENGINE", "rust".to_owned()),
                ("LOCALAPPDATA", folder.join("local").to_string_lossy().into_owned()),
                ("JARVIS_WORKSPACE_ROOT", jarvis.clone()),
                ("JARVIS_DATA_ROOT", jarvis),
                (
                    "JARVIS_PROJECT_DIRS",
                    folder.join("projects").to_string_lossy().into_owned(),
                ),
                ("JARVIS_LLM_PROVIDER", "gemini".into()),
                ("GEMINI_API_KEY", "not-a-real-key-".repeat(3)),
                ("GEMINI_API_URL", format!("http://127.0.0.1:{model_port}/v1beta")),
                ("JARVIS_BRAIN_MODEL", "gemini-stand-in".into()),
                ("JARVIS_FAST_MODEL", "gemini-stand-in-fast".into()),
                ("BRIDGE_PORT", bridge.to_string()),
                ("HEALTH_PORT", health.to_string()),
                ("JARVIS_BRIDGE_TOKEN", TOKEN.into()),
                ("JARVIS_CONTROL_CENTER", "1".into()),
                ("JARVIS_CONTROL_CENTER_PORT", window.to_string()),
                ("JARVIS_CONTROL_CENTER_TOKEN", WINDOW.into()),
                ("JARVIS_LEVEL2_POLICY", "ask".into()),
                ("JARVIS_FOLLOWUP_SECONDS", "15".into()),
                ("JARVIS_INTERFACE", "off".into()),
                ("JARVIS_MIND", "off".into()),
            ])
            .envs(more.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut program = program.spawn().unwrap();
        let output = Arc::new(Mutex::new(String::new()));
        let (out, err) = (program.stdout.take().unwrap(), program.stderr.take().unwrap());
        let keep = output.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                keep.lock().unwrap().push_str(&(line + "\n"));
            }
        });
        let keep = output.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                keep.lock().unwrap().push_str(&(line + "\n"));
            }
        });
        Self {
            keys: program.stdin.take().unwrap(),
            program,
            folder,
            bridge,
            window,
            script,
            told: Arc::default(),
            speaks: Arc::new(Mutex::new(Duration::from_millis(40))),
            lines: HashMap::new(),
            output,
        }
    }

    async fn until(&self, what: &str, is_so: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(40);
        while !is_so(self) {
            if Instant::now() > end {
                let told = &self.told.lock().unwrap().all;
                let output = self.output.lock().unwrap();
                let from = output.len().saturating_sub(3_000);
                let from = (from..).find(|at| output.is_char_boundary(*at)).unwrap();
                panic!("waited for: {what}; told {told:?}\n{}", &output[from..]);
            }
            sleep(Duration::from_millis(10)).await;
        }
    }

    fn was_told(&self, role: &str, is_so: impl Fn(&str) -> bool) -> bool {
        let told = self.told.lock().unwrap();
        told.all.get(role).is_some_and(|all| all.iter().any(|one| is_so(one)))
    }

    /// A stand-in connects, as often as it takes.
    async fn comes(&mut self, role: &str) {
        let end = Instant::now() + Duration::from_secs(60);
        let address = format!("ws://127.0.0.1:{}", self.bridge);
        let line = loop {
            match tokio_tungstenite::connect_async(&address).await {
                Ok((line, _)) => break line,
                Err(e) if Instant::now() > end => panic!("{e}\n{}", self.output.lock().unwrap()),
                Err(_) => sleep(Duration::from_millis(50)).await,
            }
        };
        let (mut out, mut come) = line.split();
        let (send, mut orders) = unbounded_channel::<Message>();
        tokio::spawn(async move {
            while let Some(what) = orders.recv().await {
                if out.send(what).await.is_err() {
                    break;
                }
            }
            let _ = out.close().await;
        });
        let hello = json!({"type": "client_ready", "payload": {"role": role, "token": TOKEN}});
        send.send(Message::text(hello.to_string())).unwrap();
        self.lines.insert(role.to_owned(), send.clone());
        let (told, speaks, role, back) = (
            self.told.clone(),
            self.speaks.clone(),
            role.to_owned(),
            send.downgrade(),
        );
        drop(send);
        tokio::spawn(async move {
            while let Some(Ok(Message::Text(text))) = come.next().await {
                let what: Value = serde_json::from_str(&text).unwrap();
                if what["type"] == "status" {
                    continue; // the greeting of the port
                }
                let say = |kind: &str, payload: Value| {
                    if let Some(back) = back.upgrade() {
                        let _ = back.send(Message::text(json!({"type": kind, "payload": payload}).to_string()));
                    }
                };
                let mut told_now = told.lock().unwrap();
                told_now.last = Some(Instant::now());
                let action = what["payload"]["action"].as_str();
                let note = match (role.as_str(), what["type"].as_str().unwrap(), action) {
                    ("tts", "tts", _) => what["payload"]["text"].as_str().unwrap().to_owned(),
                    ("tts", _, Some("stop")) => "(stop)".into(),
                    (_, _, Some(action)) => match what["payload"]["duration"].as_u64() {
                        Some(seconds) => format!("{action} {seconds} s"),
                        None => action.to_owned(),
                    },
                    (_, kind, None) => kind.to_owned(),
                };
                told_now.all.entry(role.clone()).or_default().push(note.clone());
                if role != "tts" {
                    continue;
                }
                if note == "(stop)" {
                    let ids: Vec<String> = told_now.speaking.drain(..).map(|(id, _)| id).collect();
                    if !ids.is_empty() {
                        say("speaking_end", json!({"ids": ids, "outcome": "interrupted"}));
                    }
                    continue;
                }
                // As the speaking program: one after another, a start and an end for each.
                let id = what["payload"]["id"].as_str().unwrap().to_owned();
                let start = told_now.speaking.last().map_or_else(Instant::now, |(_, end)| *end);
                let start = start + Duration::from_millis(5);
                let end = start + *speaks.lock().unwrap();
                told_now.speaking.push((id.clone(), end));
                drop(told_now);
                let (told, back) = (told.clone(), back.clone());
                tokio::spawn(async move {
                    let say = |kind: &str, payload: Value| {
                        if let Some(back) = back.upgrade() {
                            let _ = back.send(Message::text(json!({"type": kind, "payload": payload}).to_string()));
                        }
                    };
                    let is_mine = |told: &Told| told.speaking.iter().any(|(one, _)| *one == id);
                    tokio::time::sleep_until(start).await;
                    if !is_mine(&told.lock().unwrap()) {
                        return;
                    }
                    say("speaking_start", json!({"ids": [id]}));
                    tokio::time::sleep_until(end).await;
                    let mut told = told.lock().unwrap();
                    if is_mine(&told) {
                        told.speaking.retain(|(one, _)| *one != id);
                        told.last = Some(Instant::now());
                        say(
                            "speaking_end",
                            json!({"ids": [id], "outcome": "played", "engine": "stand-in"}),
                        );
                    }
                });
            }
        });
    }

    fn send(&self, role: &str, kind: &str, payload: Value) {
        let what = json!({"type": kind, "payload": payload});
        self.lines[role].send(Message::text(what.to_string())).unwrap();
    }

    async fn types(&mut self, line: &str) {
        self.keys.write_all(format!("{line}\n").as_bytes()).await.unwrap();
        self.keys.flush().await.unwrap();
    }

    /// Nothing said, asked or told for a while.
    async fn quiet(&self) {
        self.told.lock().unwrap().last = Some(Instant::now());
        self.until("quiet", |me| {
            let told = me.told.lock().unwrap();
            told.speaking.is_empty() && told.last.unwrap().elapsed() > Duration::from_millis(700)
        })
        .await;
    }

    async fn play(&mut self, scene: &Value) -> Value {
        self.told.lock().unwrap().all.clear();
        *self.speaks.lock().unwrap() = Duration::from_millis(scene["speaks"].as_u64().unwrap_or(40));
        *self.script.lock().unwrap() = Script {
            replies: scene["model"].as_array().cloned().unwrap_or_default().into(),
            thinks: Duration::from_millis(scene["thinks"].as_u64().unwrap_or(0)),
            asked: 0,
        };
        for step in scene["steps"].as_array().unwrap() {
            let (what, a, b) = (step[0].as_str().unwrap(), &step[1], &step[2]);
            let text = a.as_str().unwrap_or_default();
            match what {
                "wake" => {
                    let mut wake = json!({"detected": true, "has_command": false});
                    for (name, value) in a.as_object().into_iter().flatten() {
                        wake[name] = value.clone();
                    }
                    self.send("wakeword", "wake_word", wake);
                }
                "heard" => {
                    let mut heard = json!({"text": text});
                    if let Some(via) = b["via"].as_str() {
                        heard["via"] = via.into();
                    }
                    self.send(b["from"].as_str().unwrap_or("wakeword"), "stt_result", heard);
                }
                "nothing heard" => {
                    let why = a.as_str().unwrap_or("no_speech");
                    self.send("stt", "stt_no_speech", json!({"reason": why}));
                }
                "speech over the voice" => self.send("wakeword", "speech_detected", json!({})),
                "type" => self.types(text).await,
                "until said" => {
                    self.until(text, |me| me.was_told("tts", |one| one.contains(text)))
                        .await
                }
                "until asked model" => {
                    let times = a.as_u64().unwrap();
                    self.until("the model asked", |me| me.script.lock().unwrap().asked >= times)
                        .await;
                }
                "until" => {
                    let start = b.as_str().unwrap();
                    self.until(start, |me| me.was_told(text, |one| one.starts_with(start)))
                        .await;
                }
                "wait" => sleep(Duration::from_millis(a.as_u64().unwrap())).await,
                "leaves" => {
                    self.lines.remove(text);
                    sleep(Duration::from_millis(100)).await;
                }
                "comes" => self.comes(text).await,
                other => panic!("an unknown step: {other}"),
            }
        }
        self.quiet().await;
        let told = self.told.lock().unwrap();
        let of = |role: &str| told.all.get(role).cloned().unwrap_or_default();
        json!({
            "said": of("tts"), "wakeword": of("wakeword"), "hearing": of("stt"),
            "modelAsked": self.script.lock().unwrap().asked,
        })
    }

    /// One call at the port of the window: its answer, and the cookie it gives.
    async fn call(
        &self,
        method: &str,
        path: &str,
        head: Vec<(String, String)>,
        body: Option<Value>,
    ) -> (Value, String) {
        let address = format!("http://127.0.0.1:{}{path}", self.window);
        let method = method.to_owned();
        let asked = tokio::task::spawn_blocking(move || {
            let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
            let mut answer = if method == "POST" {
                let mut ask = agent.post(address).header("content-type", "application/json");
                for (name, value) in head {
                    ask = ask.header(name, value);
                }
                ask.send(body.unwrap_or(json!({})).to_string()).unwrap()
            } else {
                let mut ask = agent.get(address);
                for (name, value) in head {
                    ask = ask.header(name, value);
                }
                ask.call().unwrap()
            };
            let cookie = answer
                .headers()
                .get("set-cookie")
                .map(|one| one.to_str().unwrap().to_owned());
            let text = answer.body_mut().read_to_string().unwrap();
            (
                serde_json::from_str(&text).unwrap_or(json!(text)),
                cookie.unwrap_or_default(),
            )
        });
        asked.await.unwrap()
    }
}

/// What the orders to the wake word come to: which there were, whether it listens
/// at the end, and whether it does without its name. Today's brain gives some of
/// them twice, and opens the time without its name once while it still speaks:
/// how often and when in between is no part of the measure.
fn comes_to(orders: &Value) -> Value {
    let all: Vec<&str> = orders
        .as_array()
        .unwrap()
        .iter()
        .map(|one| one.as_str().unwrap())
        .collect();
    let is_window = |one: &&str| one.starts_with("context_active");
    let kinds: BTreeSet<&str> = all
        .iter()
        .copied()
        .filter(|one| *one != "context_active 15 s")
        .collect();
    let is_paused = all.iter().rev().find(|one| ["pause", "resume"].contains(*one)) == Some(&"pause");
    let window = all.iter().rposition(is_window);
    let clear = all.iter().rposition(|one| *one == "clear");
    json!({"kinds": kinds, "paused": is_paused, "without its name": window > clear})
}

fn names(value: &Value) -> Value {
    let value = value.get("data").unwrap_or(value);
    value.as_object().map_or(Value::Null, |all| {
        let names: BTreeSet<&String> = all.keys().collect();
        json!(names)
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn as_today_from_outside() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/recordings/outside.jsonl");
    let recorded = std::fs::read_to_string(file).unwrap();
    let recorded: Vec<Value> = recorded
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let mut jarvis = Outside::start(Outside::folder("outside"), &[]).await;
    for role in ["tts", "stt", "wakeword"] {
        jarvis.comes(role).await;
    }
    jarvis
        .until("online", |me| {
            me.was_told("tts", |one| one == "JARVIS version 2 is online, sir.")
        })
        .await;
    jarvis.quiet().await;

    let mut bad = Vec::new();
    let mut scenes = 0;
    for one in recorded.iter().filter(|one| one["in"]["steps"].is_array()) {
        let mut now = jarvis.play(&one["in"]).await;
        let mut was = one["out"].clone();
        for side in [&mut now, &mut was] {
            side["wakeword"] = comes_to(&side["wakeword"]);
        }
        if now != was {
            bad.push(format!("## {}\n   was {was}\n   now {now}", one["in"]["about"]));
        }
        scenes += 1;
    }
    assert_eq!(scenes, 28);
    assert!(bad.is_empty(), "{}", bad.join("\n"));

    // The window: every screen has the fields it had.
    let (answer, cookie) = jarvis
        .call("POST", "/api/login", vec![], Some(json!({"token": WINDOW})))
        .await;
    let mine = vec![
        ("cookie".to_owned(), cookie.split(';').next().unwrap().to_owned()),
        ("x-csrf-token".to_owned(), answer["csrf"].as_str().unwrap().to_owned()),
    ];
    let mut screens = 0;
    for one in &recorded {
        let path = one["in"]["where"].as_str().unwrap_or_default();
        if one["in"]["method"] != "GET" || !one["out"]["names"].is_array() {
            continue;
        }
        let (answer, _) = jarvis.call("GET", path, mine.clone(), None).await;
        assert_eq!(names(&answer), one["out"]["names"], "{path}");
        assert!(answer.get("ok").is_none_or(|ok| ok == true), "{path}: {answer}");
        screens += 1;
    }
    assert_eq!(screens, 17);
    jarvis.told.lock().unwrap().all.clear();
    jarvis
        .call("POST", "/api/message", mine, Some(json!({"text": "thank you"})))
        .await;
    jarvis
        .until("an answer", |me| me.was_told("tts", |one| one == "Anytime, sir."))
        .await;

    // The end, and what is on the disk after it.
    jarvis.types("exit").await;
    let end = tokio::time::timeout(Duration::from_secs(20), jarvis.program.wait()).await;
    let code = end.expect("it did not end").unwrap().code();
    let output = jarvis.output.lock().unwrap().clone();
    assert_eq!(code, Some(0), "{output}");
    assert!(output.contains("Ended cleanly"), "{output}");
    let memory = std::fs::read_to_string(jarvis.folder.join("jarvis/memory/jarvis_memory.json")).unwrap();
    let memory: Value = serde_json::from_str(&memory).unwrap();
    let facts = memory["longTerm"].as_array().unwrap().iter();
    let facts: BTreeSet<&str> = facts.map(|one| one["fact"].as_str().unwrap()).collect();
    let approved = ["User LIKES milk", "User LIKES tea", "User LIKES water"];
    assert_eq!(facts, approved.into(), "only what the owner said yes to");
    assert!(!output.contains("not-a-real-key-"), "a key in the log");
    let _ = std::fs::remove_dir_all(&jarvis.folder);
}

fn files(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut open = vec![folder.to_owned()];
    while let Some(at) = open.pop() {
        for entry in std::fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                open.push(path);
            } else {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// With its voice, and it has said that it is there.
async fn online(folder: &Path, more: &[(&str, &str)]) -> Outside {
    let mut jarvis = Outside::start(folder.to_owned(), more).await;
    for role in ["tts", "stt", "wakeword"] {
        jarvis.comes(role).await;
    }
    jarvis
        .until("online", |me| me.was_told("tts", |one| one.contains("is online, sir.")))
        .await;
    jarvis.quiet().await;
    jarvis
}

async fn ends(mut jarvis: Outside) -> String {
    jarvis.types("exit").await;
    let end = tokio::time::timeout(Duration::from_secs(20), jarvis.program.wait()).await;
    let code = end.expect("it did not end").unwrap().code();
    let output = jarvis.output.lock().unwrap().clone();
    assert_eq!(code, Some(0), "{output}");
    output
}

/// The owner's PC, 2026-12-29: asked three times before the voice was there, JARVIS
/// then gave the same answer three times.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn asked_again_before_the_voice_is_there() {
    let mut jarvis = Outside::start(Outside::folder("again"), &[]).await;
    jarvis
        .until("ready", |me| me.output.lock().unwrap().contains("Ready after"))
        .await;
    for line in ["thank you", "good morning", "thank you", "thank you"] {
        jarvis.types(line).await;
        sleep(Duration::from_millis(300)).await;
    }
    jarvis.comes("tts").await;
    jarvis
        .until("the answer", |me| me.was_told("tts", |one| one == "Anytime, sir."))
        .await;
    jarvis.quiet().await;
    let said = jarvis.told.lock().unwrap().all["tts"].clone();
    assert_eq!(
        said,
        [
            "JARVIS version 2 is online, sir.",
            "Good morning, sir.",
            "Anytime, sir."
        ]
    );
    let folder = jarvis.folder.clone();
    ends(jarvis).await;
    let _ = std::fs::remove_dir_all(folder);
}

/// JARVIS is ended by force, right after it promised to remember something and
/// while a goal is worked on. Then it starts again, and there is no internet.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn killed_in_the_middle_and_then_without_internet() {
    let folder = Outside::folder("killed");
    let mut jarvis = online(&folder, &[]).await;
    let tea = json!([["save_relation", {"entity1": "User", "relation": "LIKES", "entity2": "tea"}]]);
    let goal = "set a goal to read the README every day";
    *jarvis.script.lock().unwrap() = Script {
        replies: vec![json!({"tools": tea})].into(),
        ..Script::default()
    };
    jarvis.types(goal).await;
    jarvis
        .until("the goal", |me| me.was_told("tts", |one| one.contains("Goal recorded")))
        .await;
    jarvis.quiet().await;
    jarvis.told.lock().unwrap().all.clear();
    *jarvis.script.lock().unwrap() = Script {
        replies: vec![json!({"tools": tea})].into(),
        ..Script::default()
    };
    jarvis.send("wakeword", "stt_result", json!({"text": "remember that I like tea"}));
    jarvis
        .until("the question", |me| {
            me.was_told("tts", |one| one.contains("approve or cancel"))
                && me.was_told("wakeword", |one| one.starts_with("context_active"))
        })
        .await;
    sleep(Duration::from_millis(600)).await;
    jarvis.send("wakeword", "stt_result", json!({"text": "approve", "via": "follow_up"}));
    jarvis
        .until("the promise", |me| {
            me.was_told("tts", |one| one.starts_with("I will remember"))
        })
        .await;
    jarvis.program.kill().await.unwrap();
    drop(jarvis);
    let memory = std::fs::read_to_string(folder.join("jarvis/memory/jarvis_memory.json")).unwrap();
    assert!(memory.contains("User LIKES tea"), "what it promised is kept: {memory}");

    // Nobody listens at this port.
    let nobody = format!("http://127.0.0.1:{}/v1beta", free_port().await);
    let mut jarvis = online(&folder, &[("GEMINI_API_URL", &nobody)]).await;
    jarvis.told.lock().unwrap().all.clear();
    // Windows takes seconds to say that nobody is there: each answer is waited for.
    for (line, answer) in [
        (
            "why is the sky blue",
            "difficulty reaching my primary reasoning systems",
        ),
        ("thank you", "Anytime, sir."),
        ("what are your goals", "active goals, sir."),
    ] {
        jarvis.types(line).await;
        jarvis
            .until(answer, |me| me.was_told("tts", |one| one.contains(answer)))
            .await;
    }
    ends(jarvis).await;
    let memory = std::fs::read_to_string(folder.join("jarvis/memory/jarvis_memory.json")).unwrap();
    assert!(
        memory.contains("User LIKES tea"),
        "and still there after the end: {memory}"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// Half of a file, as after a power cut.
const HALF: &str = "{\"half\": [1, 2";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn damaged_files() {
    let folder = Outside::folder("damaged");
    let mut jarvis = online(&folder, &[]).await;
    jarvis.types("set a goal to read the README every day").await;
    jarvis
        .until("the goal", |me| me.was_told("tts", |one| one.contains("Goal recorded")))
        .await;
    jarvis.quiet().await;
    ends(jarvis).await;

    // The memory and the goals are never written over: JARVIS does not start,
    // leaves them, and says how a copy comes back.
    for file in ["memory/jarvis_memory.json", "data/runtime/goals.json"] {
        let file = folder.join("jarvis").join(file);
        let good = std::fs::read(&file).unwrap();
        std::fs::write(&file, HALF).unwrap();
        let mut jarvis = Outside::start(folder.clone(), &[]).await;
        let end = tokio::time::timeout(Duration::from_secs(20), jarvis.program.wait()).await;
        assert_ne!(end.expect("it did not end").unwrap().code(), Some(0));
        jarvis
            .until("the way back", |me| {
                me.output.lock().unwrap().contains("jarvis-brain back <name>")
            })
            .await;
        assert_eq!(std::fs::read_to_string(&file).unwrap(), HALF);
        std::fs::write(&file, good).unwrap();
    }

    // Everything else: JARVIS works, and nothing damaged is thrown away.
    let damaged: Vec<PathBuf> = files(&folder.join("jarvis/data"))
        .into_iter()
        .filter(|file| !file.ends_with("brain.lock") && !file.ends_with("goals.json"))
        .collect();
    for file in &damaged {
        std::fs::write(file, HALF).unwrap();
    }
    std::fs::write(folder.join("jarvis/.env"), b"\xff\xfe===\nno name\nJARVIS_MIND\n").unwrap();
    let mut jarvis = online(&folder, &[]).await;
    jarvis.types("thank you").await;
    jarvis
        .until("an answer", |me| me.was_told("tts", |one| one == "Anytime, sir."))
        .await;
    ends(jarvis).await;
    let now = files(&folder.join("jarvis/data"));
    for file in damaged {
        let name = file.file_name().unwrap().to_str().unwrap();
        // How the first words are shown: nothing the owner would miss.
        if name == "first_words.json" {
            continue;
        }
        let is_kept = now.iter().any(|one| {
            let same = one.file_name().unwrap().to_str().unwrap();
            let is_it = *one == file || same.starts_with(&format!("{name}.corrupt-"));
            is_it && std::fs::read_to_string(one).unwrap().starts_with(HALF)
        });
        assert!(is_kept, "{} is gone", file.display());
    }
    let _ = std::fs::remove_dir_all(&folder);
}

/// A voice may be that of anybody in the room: it can take the power from the phones, and not give it back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_voice_takes_the_power_from_the_phones_and_does_not_give_it_back() {
    let folder = Outside::folder("phones");
    let port = free_port().await.to_string();
    let settings = [
        ("JARVIS_PHONE", "on"),
        ("JARVIS_PHONE_POWER", "full"),
        ("JARVIS_PHONE_PORT", &port),
    ];
    let mut jarvis = online(&folder, &settings).await;
    let off = folder.join("jarvis/data/security/phone-power-off.txt");
    assert!(!off.exists());
    for (spoken, answer) in [
        ("phone power off", "may only look and stop now"),
        ("phone power on", "Please type that in my own window"),
    ] {
        jarvis.send("wakeword", "wake_word", json!({"detected": true, "has_command": true}));
        jarvis.send("wakeword", "stt_result", json!({"text": spoken}));
        jarvis
            .until(answer, |me| me.was_told("tts", |one| one.contains(answer)))
            .await;
        jarvis.quiet().await;
        assert!(off.exists(), "{spoken}");
    }
    jarvis.types("phone power on").await;
    jarvis
        .until("the power again", |me| {
            me.output.lock().unwrap().contains("have the power of this PC again")
        })
        .await;
    assert!(!off.exists());
    ends(jarvis).await;
    let _ = std::fs::remove_dir_all(folder);
}
