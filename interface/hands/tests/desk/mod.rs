//! JARVIS with its real tools in a folder of its own: a server that is a script,
//! an owner who answers, and the real guard before every call.
#![allow(dead_code, reason = "each test uses a part of it")]

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use futures_util::stream::{self, StreamExt as _};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_core::request::around::World;
use jarvis_core::words::delegation::Clock;
use jarvis_guard::files::{Folders, ThisDisk};
use jarvis_guard::gate::Front;
use jarvis_guard::projects::Scripts;
use jarvis_guard::question::Undo;
use jarvis_guard::risk::{Args, PageElement, Seen, WindowElement};
use jarvis_guard::{Call, Guard, Who};
use jarvis_hands::web::Web;
use jarvis_memory::diary::Diary;
use jarvis_memory::index::Index;
use jarvis_memory::keeper::Keeper;
use jarvis_memory::likings::Likings;
use jarvis_memory::notes::Notes;
use jarvis_memory::store::{Store, Time};
use jarvis_models::talk::Later;
use jarvis_models::wire::{Answer, Ask, Wire, WireFault};
use jarvis_tools::{Tool, Work};
use serde_json::{Value, json};

/// 2026-12-28, 12:00 UTC.
pub const NOON: i64 = 1_798_459_200_000;

pub fn recorded(name: &str) -> Vec<Value> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/recordings")
        .join(name);
    let text = std::fs::read_to_string(file).unwrap();
    text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

pub fn args(value: &Value) -> Args {
    value.as_object().cloned().unwrap_or_default()
}

struct Nothing;

impl Seen for Nothing {
    fn page_element(&self, _: &str) -> Option<PageElement> {
        None
    }
    fn window_element(&self, _: &str) -> Option<WindowElement> {
        None
    }
    fn served(&self, _: u16) -> bool {
        false
    }
    fn is_own_server(&self, _: u64) -> bool {
        false
    }
    fn push_target(&self, _: &str) -> String {
        "origin/main".into()
    }
    fn scripts(&self, _: &str) -> Scripts {
        Scripts::new()
    }
    fn script_ran(&self, _: &str, _: &str) -> bool {
        false
    }
}

/// The owner at the console, who types yes or no. What was asked is kept.
pub struct Owner {
    pub yes: Mutex<bool>,
    pub asked: Mutex<Vec<String>>,
    pub thinks: Mutex<Duration>,
    guard: Mutex<Weak<Guard>>,
}

impl Front for Owner {
    fn show(&self, text: &str) {
        self.asked.lock().unwrap().push(text.to_owned());
        let code = text.split("Type APPROVE ").nth(1).map(|rest| rest[..4].to_owned());
        let answer = match (*self.yes.lock().unwrap(), code) {
            (false, _) => "no".to_owned(),
            (true, Some(code)) if !code.contains(' ') => format!("approve {code}"),
            (true, _) => "approve".to_owned(),
        };
        let guard = self.guard.lock().unwrap().upgrade().unwrap();
        let thinks = *self.thinks.lock().unwrap();
        tokio::spawn(async move {
            tokio::time::sleep(thinks).await;
            guard.gate.typed(&answer);
        });
    }
    fn say(&self, text: &str) {
        self.asked.lock().unwrap().push(format!("aloud: {text}"));
    }
}

/// A server that answers as the script says: a status and a body.
#[derive(Default)]
pub struct Server {
    pub pages: Mutex<VecDeque<Value>>,
    pub asked: Mutex<Vec<Ask>>,
}

impl Wire for Server {
    fn send(&self, ask: Ask) -> Later<'_, Result<Answer, WireFault>> {
        self.asked.lock().unwrap().push(ask);
        let page = self.pages.lock().unwrap().pop_front();
        Box::pin(async move {
            let Some(page) = page else {
                return Err(WireFault("nobody is there".into()));
            };
            if page == "silence" {
                std::future::pending::<()>().await;
            }
            let status = page[0].as_u64().unwrap() as u16;
            let left = if status == 403 { "0" } else { "9" };
            let mut head = vec![("x-ratelimit-remaining".to_owned(), left.to_owned())];
            if status == 403 {
                head.push(("x-ratelimit-reset".into(), "1800000000".into()));
            }
            let body = page[1].as_str().map_or_else(|| page[1].to_string(), str::to_owned);
            Ok(Answer {
                status,
                wait: None,
                try_again: None,
                head,
                body: stream::iter([Ok(body.into_bytes())]).boxed(),
            })
        })
    }
}

/// An index that knows nothing and does as it is told.
pub struct Good;

impl Index for Good {
    fn search<'a>(&'a self, _: &'a str, _: usize) -> Later<'a, Result<Vec<jarvis_memory::index::Near>, String>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn add<'a>(&'a self, _: &'a str, _: &'a str) -> Later<'a, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
    fn remove<'a>(&'a self, _: &'a str) -> Later<'a, String> {
        Box::pin(async { "deleted".into() })
    }
}

struct Pc(Arc<AtomicI64>);

impl World for Pc {
    fn clock(&self) -> Clock {
        Clock {
            now_ms: self.0.load(Ordering::SeqCst),
            zone: "UTC".into(),
        }
    }
}

pub struct Desk {
    pub work: PathBuf,
    pub guard: Arc<Guard>,
    pub owner: Arc<Owner>,
    pub server: Arc<Server>,
    pub clock: Arc<AtomicI64>,
    pub settings: Settings,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.work);
    }
}

impl Desk {
    pub fn new(name: &str) -> Self {
        Self::with(name, Settings::of([("JARVIS_LEVEL2_POLICY", "ask")]))
    }

    pub fn with(name: &str, settings: Settings) -> Self {
        // Not the temp folder: on Windows it lies in AppData.
        let work = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("hands-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(work.join("data")).unwrap();
        let work = std::fs::canonicalize(work).unwrap();
        let work = PathBuf::from(work.to_str().unwrap().trim_start_matches(r"\\?\"));
        let text = work.to_str().unwrap().to_owned();
        let home = work.join("home").to_str().unwrap().to_owned();
        let folders = Folders {
            style: jarvis_base::paths::HERE,
            temp: work.join("temp").to_str().unwrap().to_owned(),
            jarvis: text,
            home,
        };
        let owner = Arc::new(Owner {
            yes: Mutex::new(true),
            asked: Mutex::default(),
            thinks: Mutex::new(Duration::from_millis(1)),
            guard: Mutex::default(),
        });
        let guard = Arc::new(Guard::new(
            folders,
            Arc::new(ThisDisk),
            owner.clone(),
            &work.join("data"),
            &settings,
        ));
        guard.gate.has_console(true);
        *owner.guard.lock().unwrap() = Arc::downgrade(&guard);
        Self {
            work,
            guard,
            owner,
            server: Arc::default(),
            clock: Arc::new(AtomicI64::new(NOON)),
            settings,
        }
    }

    /// The same place with other settings, and a guard that knows them.
    #[must_use]
    pub fn set(mut self, settings: Settings) -> Self {
        let folders = self.guard.folders.clone();
        let guard = Guard::new(folders, Arc::new(ThisDisk), self.owner.clone(), &self.data(), &settings);
        self.guard = Arc::new(guard);
        self.guard.gate.has_console(true);
        *self.owner.guard.lock().unwrap() = Arc::downgrade(&self.guard);
        self.settings = settings;
        self
    }

    pub fn data(&self) -> PathBuf {
        self.work.join("data")
    }

    pub fn web(&self, settings: Settings) -> Web {
        Web {
            wire: self.server.clone(),
            settings,
        }
    }

    pub fn put(&self, path: &str, text: &str) {
        let file = path.split('/').fold(self.work.clone(), |at, part| at.join(part));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn time(&self) -> Time {
        let clock = self.clock.clone();
        Arc::new(move || clock.load(Ordering::SeqCst))
    }

    pub fn world(&self) -> Arc<dyn World> {
        Arc::new(Pc(self.clock.clone()))
    }

    pub fn diary(&self) -> Arc<Diary> {
        Arc::new(Diary::new(&self.data(), self.time()))
    }

    pub fn keeper(&self) -> Arc<Keeper> {
        let store = Store::open(&self.work, Arc::new(Good), self.time(), &self.settings).unwrap();
        let notes = Arc::new(Notes::new(&self.settings, &self.data(), self.time()));
        let likings = Arc::new(Likings::new(notes.clone(), self.time()));
        Arc::new(Keeper::new(Arc::new(store), self.diary(), notes, likings, self.world()))
    }

    /// The work for one call, through the guard.
    pub async fn let_through(&self, tool: &str, args: &Args, who: &Who, stop: &Stop) -> Result<Work, String> {
        let call = Call {
            tool,
            args,
            risk: 0,
            floor: 0,
            effect: "",
            undo: Undo::Unknown,
        };
        let permit = self.guard.permit(call, who, &Nothing, stop).await;
        let running = permit.map_err(|no| no.what().to_owned())?.open(tool, args).unwrap();
        Ok(Work::of(running, who.clone(), stop.clone(), self.guard.clone()))
    }

    pub async fn run(&self, name: &str, tool: &Arc<dyn Tool>, given: &Value) -> Value {
        self.run_for(name, tool, given, &Who::default()).await
    }

    pub async fn run_for(&self, name: &str, tool: &Arc<dyn Tool>, given: &Value, who: &Who) -> Value {
        match self.let_through(name, &args(given), who, &Stop::new()).await {
            Err(why) => json!({ "refused": why }),
            Ok(work) => match tool.clone().run(work).await {
                Ok(text) => json!(text),
                Err(why) => json!({ "threw": why }),
            },
        }
    }

    /// The places a recording names, put in for a call.
    pub fn here(&self, given: &Value) -> Value {
        let work = self.work.to_str().unwrap().replace('\\', "/");
        serde_json::from_str(&given.to_string().replace("<work>", &work)).unwrap()
    }

    /// As the recording writes an answer: data as data, this folder, times and numbers by name.
    pub fn tidy(&self, value: &Value) -> Value {
        let value = match value.as_str().map(serde_json::from_str::<Value>) {
            Some(Ok(data)) => data,
            _ => value.clone(),
        };
        self.named(&value)
    }

    fn named(&self, value: &Value) -> Value {
        match value {
            Value::String(text) => {
                let slash = |text: &str| text.replace('\\', "/");
                let work = slash(self.work.to_str().unwrap());
                let text = slash(text).replace(&work, "<work>");
                json!(unnumbered(&text))
            }
            Value::Array(list) => list.iter().map(|v| self.named(v)).collect(),
            // In the order of the names, as in the recording after both are read.
            Value::Object(fields) => fields.iter().map(|(k, v)| (k.clone(), self.named(v))).collect(),
            #[allow(clippy::cast_possible_truncation)]
            Value::Number(n) if n.as_f64().is_some_and(|x| x.fract() == 0.0 && x.abs() < 9e15) => {
                json!(n.as_f64().unwrap() as i64)
            }
            other => other.clone(),
        }
    }
}

/// Numbers and times that differ from run to run, by name.
fn unnumbered(text: &str) -> String {
    use jarvis_base::pattern;
    pattern!(
        TRASH,
        r"\d{4}-\d\d-\d\dT\d\d-\d\d-\d\d-\d{3}Z-[0-9a-f]{6}|<trash \d+>",
        "g"
    );
    pattern!(WHEN, r#"\d{4}-\d\d-\d\dT[^"Z\s]{2,24}Z"#, "g");
    pattern!(TIME, r"\b\d{1,2}:\d{2}(?::\d{2})?(?: ?[AP]M)?\b", "g");
    pattern!(ID, r"\b1\d{12}-[a-z0-9]{3,8}\b|<id \d+>", "g");
    let text = TRASH.replace(text, "<trash>");
    let text = WHEN.replace(&text, "<when>");
    TIME.replace(&ID.replace(&text, "<id>"), "<time>")
}
