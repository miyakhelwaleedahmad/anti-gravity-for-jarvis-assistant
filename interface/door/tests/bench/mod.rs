//! A JARVIS that is made up, its door on a free port, and somebody who calls it
//! with every line of the request as they want it.

#![allow(dead_code, reason = "each test uses its part of it")]

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use jarvis_base::stop::Stop;
use jarvis_door::layer::{GoalFacts, Known, Layer, Tool};
use jarvis_door::live::{Asked, Live, Now};
use jarvis_door::{Done, Door, House, Locks};
use jarvis_guard::Guard;
use jarvis_guard::gate::Phoned;
use jarvis_guard::question::{Caller, Question};
use jarvis_health::Time;
use jarvis_health::first::{Answer, Kind};
use jarvis_health::heal::Later;
use jarvis_health::improve::{ChangeFacts, IssueFacts};
use jarvis_health::ledger::{Did, Part, State, Status};
use serde_json::{Map, Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;

pub const TOKEN: &str = "the-owners-token";
pub const KEY: &str = "the-layers-key";
pub const NOON: i64 = 1_798_459_200_000;

#[derive(Default)]
pub struct Jarvis {
    pub clock: AtomicI64,
    pub fails: AtomicBool,
    pub note: Mutex<String>,
    pub state: Mutex<(String, bool)>,
    pub question: Mutex<Option<Asked>>,
    pub part: Mutex<(Option<State>, Option<String>)>,
    pub said: Arc<Mutex<Vec<String>>>,
    pub offered: Mutex<Vec<Value>>,
    /// So much is added to whatever a tool says.
    pub long: AtomicUsize,
    /// So many goals are open.
    pub goals: AtomicUsize,
    /// The real one, where a test needs it.
    pub guard: Mutex<Option<Arc<Guard>>>,
    pub heard: Mutex<Vec<(String, Caller)>>,
}

pub fn asked(id: &str) -> Asked {
    Asked {
        id: id.into(),
        action: "files.delete".into(),
        target: "a.txt".into(),
        why: "you asked".into(),
        effect: "it is gone".into(),
        risk: 3,
        reversible: "yes".into(),
        source: "cli".into(),
        agent: None,
        needs_code: false,
        age_ms: 0,
    }
}

impl House for Jarvis {
    fn run<'a>(&'a self, tool: &'a str, args: Map<String, Value>) -> Later<'a, Done> {
        Box::pin(async move {
            let more = "a".repeat(self.long.load(Ordering::SeqCst));
            if self.fails.load(Ordering::SeqCst) {
                return Done {
                    error: Some(format!("{tool} is not allowed{more}")),
                    ..Done::default()
                };
            }
            Done {
                success: true,
                output: format!("{tool} {}{more}", Value::Object(args)),
                error: None,
            }
        })
    }

    fn model(&self) -> Value {
        json!({"provider": "groq", "note": *self.note.lock().unwrap()})
    }

    fn view<'a>(&'a self, name: &'a str) -> Later<'a, Option<Result<Value, String>>> {
        Box::pin(async move {
            Some(Ok(match name {
                "voice" => json!({"state": "IDLE", "key": format!("gsk_{}", "x".repeat(30))}),
                "broken" => {
                    let more = "a".repeat(self.long.load(Ordering::SeqCst));
                    return Some(Err(format!("goals are still loading{more}")));
                }
                "slow one" => json!([1, null]),
                "conversation" => {
                    let line = |n| json!({"id": format!("m{n}"), "from": "user", "text": format!("{} gsk_{} {}", "a b ".repeat(496), "x".repeat(30), "c d ".repeat(200))});
                    let inner = json!({"id": "m50", "from": "jarvis", "text": "[Planning] Using tools: files"});
                    json!({"messages": (0..50).map(line).chain([inner]).collect::<Vec<_>>()})
                }
                "overview" => json!({
                    "meters": {"cpu": 12.5, "pc": {"freeMb": 5_000, "totalMb": 12_000}, "zoneMinutes": 300,
                        "disks": [{"name": "C:", "freeGb": 80.5, "totalGb": 465.0}]},
                    "now": {"facts": [{"about": "you", "value": "a fact about the owner"}]}, "uptimeSeconds": 60,
                    "system": {"status": "online", "at": NOON, "services": [{"name": "stt", "status": "online", "detail": "C:/Users/owner"}]},
                    "model": {"status": "offline", "name": "m", "detail": format!("wrong key gsk_{}", "x".repeat(30)), "provider": "groq"},
                    "task": {"goal": format!("say gsk_{}", "x".repeat(30)), "status": "running", "startedAt": 1, "endedAt": null,
                        "steps": [{"tool": "files", "status": "done", "error": "C:/Users/owner"}, {"tool": "files", "status": "running"}]},
                    "goals": {"open": 2, "waiting": 1}, "agents": {"active": 1, "running": 1, "waiting": 0},
                    "alerts": [{"id": "a", "at": NOON, "severity": "warning", "from": "pc", "message": "b ".repeat(300)}],
                }),
                "goals" => json!({"goals": vec![json!({"id": "g", "title": "a goal", "tasks": [1]}); 30]}),
                _ => return None,
            }))
        })
    }

    fn is_asked(&self) -> bool {
        self.question.lock().unwrap().is_some()
    }

    fn hear(&self, text: String) {
        self.said.lock().unwrap().push(text);
    }

    fn hear_from(&self, text: String, caller: Caller) {
        self.heard.lock().unwrap().push((text, caller));
    }

    fn asked_of(&self, caller: &Caller) -> Option<(Question, u64)> {
        self.guard.lock().unwrap().as_ref()?.gate.asked_of(caller)
    }

    fn phoned(&self, reply: &Phoned<'_>) -> Result<(), &'static str> {
        let guard = self.guard.lock().unwrap();
        guard.as_ref().ok_or("no guard")?.gate.phoned(reply)
    }

    fn phone_power(&self, on: bool) {
        if let Some(guard) = self.guard.lock().unwrap().as_ref() {
            guard.gate.has_phone(on);
        }
    }

    fn shut_down(&self) {
        self.said.lock().unwrap().push("shut down".into());
    }
}

impl Now for Jarvis {
    fn state(&self) -> String {
        self.state.lock().unwrap().0.clone()
    }
    fn is_speaking(&self) -> bool {
        self.state.lock().unwrap().1
    }
    fn asked(&self) -> Option<Asked> {
        self.question.lock().unwrap().clone()
    }
    fn camera(&self) -> bool {
        true
    }
}

impl Known for Jarvis {
    fn part(&self, part: Part) -> Status {
        let (state, blocked_by) = self.part.lock().unwrap().clone();
        let is_new = state.is_some();
        Status {
            pipeline: part,
            state: state.unwrap_or(State::Unknown),
            detail: String::new(),
            last: is_new.then(|| Did {
                pipeline: part,
                ok: false,
                cause: String::new(),
                correlation_id: None,
                at: 8,
                backup: false,
            }),
            failures_in_row: if is_new { 2 } else { 0 },
            blocked_by,
            backup_answers: false,
        }
    }
    fn has_model_key(&self) -> bool {
        false
    }
    fn tools(&self) -> Vec<Tool> {
        let tool = |name: &str, off| Tool { name: name.into(), off };
        vec![tool("files", false), tool("dev", true)]
    }
    fn goals(&self) -> Vec<GoalFacts> {
        let goal = GoalFacts {
            id: "g1".into(),
            due_at: Some(5),
            needs_you: true,
            at: 6,
            ended: false,
        };
        vec![goal; self.goals.load(Ordering::SeqCst).max(1)]
    }
    fn repairs(&self) -> (Vec<IssueFacts>, Vec<ChangeFacts>) {
        let issue = IssueFacts {
            id: "iss-1".into(),
            kind: jarvis_base::signature::Kind::Runtime,
            came_back: 1,
            lately: vec![7],
        };
        (vec![issue], Vec::new())
    }
    fn improve<'a>(&'a self, propose: &'a Value, _: &'a Value) -> Later<'a, Result<(), String>> {
        Box::pin(async move {
            if propose.is_array() {
                Ok(())
            } else {
                Err("not a list".into())
            }
        })
    }
    fn suggest<'a>(&'a self, kind: Kind, about: &'a str, since: Option<i64>) -> Later<'a, Answer> {
        Box::pin(async move {
            self.offered.lock().unwrap().push(json!([kind, about, since]));
            Answer::Later("quiet hours")
        })
    }
}

pub struct Bench {
    pub jarvis: Arc<Jarvis>,
    pub live: Arc<Live>,
    pub layer: Arc<Layer>,
    pub door: Arc<Door>,
    pub stop: Stop,
    pub serving: tokio::task::JoinHandle<()>,
    pub cookie: String,
    pub csrf: String,
}

/// What came back.
#[derive(Clone, Debug)]
pub struct Got {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Got {
    pub fn header(&self, name: &str) -> Option<&str> {
        let one = self.headers.iter().find(|(known, _)| known == name);
        one.map(|(_, value)| value.as_str())
    }

    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|_| panic!("{self:?}"))
    }
}

/// One call, line by line. The line stays open until the answer is there.
pub async fn call(port: u16, method: &str, path: &str, headers: &[(&str, String)], body: Option<&str>) -> Got {
    let mut line = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut text = format!("{method} {path} HTTP/1.1\r\nconnection: close\r\n");
    for (name, value) in headers {
        text.push_str(&format!("{name}: {value}\r\n"));
    }
    if let Some(body) = body {
        text.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    text.push_str("\r\n");
    text.push_str(body.unwrap_or_default());
    // Who is refused at once may be cut off while they still send.
    let _ = line.write_all(text.as_bytes()).await;
    let mut back = Vec::new();
    let _ = line.read_to_end(&mut back).await;
    let back = String::from_utf8(back).unwrap();
    let (head, body) = back.split_once("\r\n\r\n").unwrap_or((&back, ""));
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
    let headers = lines.filter_map(|line| line.split_once(": "));
    Got {
        status,
        headers: headers
            .map(|(name, value)| (name.to_lowercase(), value.to_owned()))
            .collect(),
        body: body.to_owned(),
    }
}

impl Bench {
    pub async fn new() -> Self {
        let jarvis = Arc::new(Jarvis::default());
        jarvis.clock.store(NOON, Ordering::SeqCst);
        *jarvis.state.lock().unwrap() = ("IDLE".into(), false);
        let at = jarvis.clone();
        let now: Time = Arc::new(move || at.clock.load(Ordering::SeqCst));
        let live = Arc::new(Live::new(jarvis.clone(), now.clone()));
        let layer = Arc::new(Layer::new(jarvis.clone(), now.clone()));
        let locks = Locks {
            owner: TOKEN.into(),
            layer: KEY.into(),
        };
        let stop = Stop::new();
        let door = Door::open(0, jarvis.clone(), live.clone(), layer.clone(), locks, now, &stop);
        let (door, serving) = door.await.unwrap();
        let mut bench = Self {
            jarvis,
            live,
            layer,
            door,
            stop,
            serving,
            cookie: String::new(),
            csrf: String::new(),
        };
        let got = bench.log_in(TOKEN).await;
        bench.cookie = got.header("set-cookie").unwrap().split(';').next().unwrap().to_owned();
        bench.csrf = got.json()["csrf"].as_str().unwrap().to_owned();
        bench
    }

    pub fn port(&self) -> u16 {
        self.door.port()
    }

    pub fn host(&self) -> (&'static str, String) {
        ("host", format!("127.0.0.1:{}", self.port()))
    }

    pub async fn log_in(&self, token: &str) -> Got {
        let body = json!({ "token": token }).to_string();
        let kind = ("content-type", "application/json".to_owned());
        call(self.port(), "POST", "/api/login", &[self.host(), kind], Some(&body)).await
    }

    /// The owner, who has logged in.
    pub async fn owner(&self, method: &str, path: &str, body: Option<&Value>) -> Got {
        let headers = [
            self.host(),
            ("cookie", self.cookie.clone()),
            ("x-csrf-token", self.csrf.clone()),
            ("content-type", "application/json".to_owned()),
        ];
        call(
            self.port(),
            method,
            path,
            &headers,
            body.map(Value::to_string).as_deref(),
        )
        .await
    }

    /// The self-aware layer.
    pub async fn layer(&self, method: &str, path: &str, body: Option<&Value>) -> Got {
        let headers = [
            self.host(),
            ("authorization", format!("Bearer {KEY}")),
            ("content-type", "application/json".to_owned()),
        ];
        call(
            self.port(),
            method,
            path,
            &headers,
            body.map(Value::to_string).as_deref(),
        )
        .await
    }
}
