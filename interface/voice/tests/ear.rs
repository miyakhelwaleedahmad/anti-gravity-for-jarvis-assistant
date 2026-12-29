//! Who has the microphone when something does not come, or comes too late. The
//! usual scenes are played with the whole program (`brain/tests/outside.rs`).

mod bench;

use std::sync::Arc;
use std::time::Duration;

use bench::{Program, connect, until};
use jarvis_base::events::Events;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_core::plan::judge::Thinks;
use jarvis_core::plan::{Facts, Past, Tools};
use jarvis_core::request::around::{Goals, Memory, Said, World};
use jarvis_core::request::states::State;
use jarvis_core::request::{Parts, Requests};
use jarvis_core::tool::{Outcome, Toolbox};
use jarvis_core::words::delegation::Clock;
use jarvis_core::words::route::Myself;
use jarvis_guard::files::{Folders, ThisDisk};
use jarvis_guard::gate::Front;
use jarvis_guard::risk::Args;
use jarvis_guard::{Guard, Who};
use jarvis_health::ledger::{Ledger, Part};
use jarvis_models::fault::ModelFault;
use jarvis_models::talk::{Later, Reply, Request, Role as By};
use jarvis_voice::ear::{self, Ear, Orders};
use jarvis_voice::line::{Line, Role};
use jarvis_voice::mouth::Mouth;
use serde_json::{Value, json};

/// The rest of JARVIS: a model that answers after a while, and no tools.
struct Rest {
    thinks: Duration,
}

impl Thinks for Rest {
    fn ask(&self, _: Request) -> Later<'_, Result<Reply, ModelFault>> {
        Box::pin(async {
            tokio::time::sleep(self.thinks).await;
            Ok(Reply {
                content: "Because it is so, sir.".into(),
                tool_calls: Vec::new(),
                usage: None,
                model: None,
            })
        })
    }
}
impl Tools for Rest {
    fn facts(&self, _: &str) -> Option<Facts> {
        None
    }
    fn past(&self, _: &str) -> Past {
        Past::default()
    }
}
impl Toolbox for Rest {
    fn can(&self, _: &str) -> bool {
        false
    }
    fn offered(&self, _: &[&str]) -> Vec<Value> {
        Vec::new()
    }
    fn overview(&self) -> String {
        String::new()
    }
    fn acts(&self, _: &str, _: &Args) -> bool {
        false
    }
    fn execute<'a>(&'a self, tool: &'a str, _: &'a Args, _: &'a Who, _: &'a Stop) -> Later<'a, Outcome> {
        Box::pin(async move { Outcome::no(tool, "none", "there is no such tool") })
    }
}
impl Memory for Rest {
    fn lines(&self, _: usize) -> Vec<Said> {
        Vec::new()
    }
    fn add(&self, _: By, _: &str, _: bool) {}
    fn context<'a>(&'a self, _: &'a str, _: bool) -> Later<'a, String> {
        Box::pin(async { String::new() })
    }
}
impl World for Rest {
    fn clock(&self) -> Clock {
        Clock {
            now_ms: 1_798_459_200_000,
            zone: "UTC".into(),
        }
    }
}
impl Goals for Rest {}
impl Myself for Rest {
    fn how_i_am(&self) -> String {
        "I am well, sir.".into()
    }
    fn what_i_can_do(&self, _: bool) -> String {
        String::new()
    }
    fn my_tools(&self) -> String {
        String::new()
    }
}
impl Orders for Rest {
    fn heard(&self, text: &str, woken: bool) -> Option<String> {
        (text == "heal yourself now").then(|| format!("healing {woken}"))
    }
}
impl Front for Rest {
    fn show(&self, _: &str) {}
    fn say(&self, _: &str) {}
}

struct Room {
    line: Arc<Line>,
    mouth: Arc<Mouth>,
    requests: Arc<Requests>,
    ledger: Arc<Ledger>,
    way: ear::Way,
    port: u16,
    wake: Program,
    _stop: Stop,
}

async fn room(more: &[(&'static str, &str)], thinks: u64) -> Room {
    let mut all = vec![("JARVIS_BRIDGE_TOKEN", bench::TOKEN)];
    all.extend(more);
    let settings = Settings::of(all);
    let rest = Arc::new(Rest {
        thinks: Duration::from_millis(thinks),
    });
    let line = Arc::new(Line::new(&settings).unwrap());
    let ledger = Arc::new(Ledger::default());
    let mouth = Mouth::new(line.clone(), None, ledger.clone(), &settings, |_| {});
    let parts = Parts {
        thinks: rest.clone(),
        tools: rest.clone(),
        memory: rest.clone(),
        world: rest.clone(),
        voice: mouth.clone(),
        goals: rest.clone(),
        me: rest.clone(),
    };
    let requests = Arc::new(Requests::new(parts, Events::default(), &settings));
    let data = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ear-{}", std::process::id()));
    let folders = Folders {
        style: jarvis_base::paths::HERE,
        jarvis: "/jarvis".into(),
        temp: "/tmp".into(),
        home: "/home".into(),
    };
    let guard = Guard::new(folders, Arc::new(ThisDisk), rest.clone(), &data, &settings);
    let parts = ear::Parts {
        line: line.clone(),
        mouth: mouth.clone(),
        requests: requests.clone(),
        guard: Arc::new(guard),
        ledger: ledger.clone(),
        orders: rest,
    };
    let (ear, way, hears) = Ear::new(parts, &settings);
    let port = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let number = port.local_addr().unwrap().port();
    let stop = Stop::new();
    tokio::spawn(line.clone().listen(port, hears, stop.clone()));
    tokio::spawn(ear.listen(stop.clone()));
    let wake = connect(number, "wakeword").await;
    until(|| line.is_here(Role::WakeWord)).await;
    Room {
        line,
        mouth,
        requests,
        ledger,
        way,
        port: number,
        wake,
        _stop: stop,
    }
}

impl Room {
    async fn comes(&self, role: Role) -> Program {
        let program = connect(self.port, role.name()).await;
        until(|| self.line.is_here(role)).await;
        program
    }

    /// The next order for the wake word.
    async fn order(&mut self) -> String {
        let what = self.wake.next().await;
        let action = what["payload"]["action"].as_str().unwrap().to_owned();
        match what["payload"]["duration"].as_u64() {
            Some(seconds) => format!("{action} {seconds}"),
            None => action,
        }
    }

    /// Words that come as soon as JARVIS begins to speak are taken for its own.
    async fn no_echo_any_more(&self) {
        let began = || self.mouth.last().and_then(|last| last.began);
        until(|| !self.mouth.is_open() && began().is_some_and(|ago| ago > Duration::from_millis(500))).await;
    }

    fn says_jarvis(&self) {
        self.wake
            .say("wake_word", json!({"detected": true, "has_command": false}));
    }

    fn faults(&self) -> Vec<String> {
        let all = self.ledger.history(Part::SttToBrain).into_iter();
        all.filter(|did| !did.ok).map(|did| did.cause).collect()
    }
}

/// Says a sentence as the speaking program does: at once.
async fn speaks(tts: &mut Program) -> String {
    let what = tts.next().await;
    let id = what["payload"]["id"].clone();
    tts.say("speaking_start", json!({"ids": [id]}));
    tts.say("speaking_end", json!({"ids": [id], "outcome": "played"}));
    what["payload"]["text"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn the_hearing_program_is_not_there_yet() {
    let mut room = room(&[("JARVIS_STT_READY_TIMEOUT_MS", "300")], 0).await;
    room.says_jarvis();
    assert_eq!(room.order().await, "pause");
    // Meanwhile the wake-word program takes what is said.
    assert_eq!(room.order().await, "context_active 10");
    assert_eq!(room.requests.states.now(), State::Listening);
    assert_eq!(room.order().await, "context_active 10", "once more when it takes long");
    assert!(
        room.faults()[0].starts_with("not ready to listen after 3"),
        "{:?}",
        room.faults()
    );
    // As soon as it is there it listens.
    let mut stt = room.comes(Role::Hearing).await;
    assert_eq!(stt.next().await["type"], "listen_start");
    stt.say("stt_no_speech", json!({"reason": "timeout"}));
    assert_eq!(room.order().await, "resume");
    until(|| room.requests.states.now() == State::Idle).await;
    assert_eq!(room.faults().len(), 1, "silence is no fault");
}

#[tokio::test]
async fn it_never_stays_deaf() {
    let mut room = room(&[("JARVIS_LISTENING_WATCHDOG_MS", "1000")], 0).await;
    let mut stt = room.comes(Role::Hearing).await;
    room.says_jarvis();
    assert_eq!(room.order().await, "pause");
    assert_eq!(stt.next().await["type"], "listen_start");
    // It never answers.
    assert_eq!(room.order().await, "resume");
    assert!(
        room.faults()[0].starts_with("listening timed out"),
        "{:?}",
        room.faults()
    );
    until(|| room.requests.states.now() == State::Idle).await;
    // The next "Jarvis" works, and this time the program goes away in the middle.
    room.says_jarvis();
    assert_eq!(room.order().await, "pause");
    assert_eq!(stt.next().await["type"], "listen_start");
    drop(stt);
    assert_eq!(room.order().await, "resume");
    assert!(
        room.faults()[1].contains("went away while it listened"),
        "{:?}",
        room.faults()
    );
    // When it goes while nobody speaks to it, nothing was lost.
    drop(room.comes(Role::Hearing).await);
    until(|| !room.line.is_here(Role::Hearing)).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(room.wake.all().is_empty() && room.faults().len() == 2);
}

/// Both listened, and one sentence was answered twice (the owner's PC, 2026-12-05).
#[tokio::test]
async fn only_one_listens_at_a_time() {
    let mut room = room(&[], 0).await;
    let (mut stt, mut tts) = (room.comes(Role::Hearing).await, room.comes(Role::Speaking).await);
    room.says_jarvis();
    assert_eq!(room.order().await, "pause");
    stt.next().await;
    // JARVIS says something of its own accord while the owner speaks.
    room.mouth.speak("Your goal is done, sir.", false);
    speaks(&mut tts).await;
    assert_eq!(room.order().await, "pause");
    room.no_echo_any_more().await;
    assert!(room.wake.all().is_empty(), "it does not listen beside the other one");
    stt.say("stt_result", json!({"text": "how are you"}));
    assert_eq!(room.order().await, "resume");
    assert_eq!(speaks(&mut tts).await, "I am well, sir.");
    assert_eq!(room.way.heard_by(), Some("Whisper"));
}

#[tokio::test]
async fn a_command_that_waited_too_long_is_not_done() {
    let mut room = room(
        &[
            ("JARVIS_QUEUED_COMMAND_MAX_AGE_MS", "1000"),
            ("JARVIS_FOLLOWUP_SECONDS", "0"),
        ],
        1_500,
    )
    .await;
    let mut tts = room.comes(Role::Speaking).await;
    let hears = |text: &str| room.wake.say("stt_result", json!({"text": text}));
    hears("why is water wet");
    until(|| room.requests.states.now() == State::Planning).await;
    hears("why is snow white");
    assert!(speaks(&mut tts).await.starts_with("One moment, sir."));
    assert_eq!(speaks(&mut tts).await, "Because it is so, sir.");
    assert!(
        speaks(&mut tts)
            .await
            .starts_with("Sorry, sir. Your last request waited too long")
    );
    until(|| !room.mouth.is_open()).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(tts.all().is_empty(), "and it is not asked after all");
    // Without a time for a second question it always needs its name.
    let orders = room.wake.all();
    assert!(
        !orders.iter().any(|one| one["payload"]["action"] == "context_active"),
        "{orders:?}"
    );
    assert_eq!(room.way.follow_up(), 0);
}

#[tokio::test]
async fn orders_to_jarvis_itself_and_the_screen() {
    let room = room(&[], 0).await;
    let mut tts = room.comes(Role::Speaking).await;
    room.wake
        .say("stt_result", json!({"text": "heal yourself now", "via": "follow_up"}));
    assert_eq!(speaks(&mut tts).await, "healing false", "not said to JARVIS for sure");
    room.no_echo_any_more().await;
    room.wake
        .say("stt_result", json!({"text": "Jarvis, heal yourself now"}));
    assert_eq!(speaks(&mut tts).await, "healing true");
    assert_eq!(room.way.heard_by(), Some("Google STT"));

    assert!(room.way.screen().is_none());
    let eyes = room.comes(Role::Eyes).await;
    let frame = |window: &str| json!({"active_window": window, "ocr_text": "a page", "data": "..."});
    eyes.say("vision_frame", frame("Chrome"));
    until(|| room.way.screen().is_some()).await;
    // The next one is too soon.
    eyes.say("vision_frame", frame("Notepad"));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let screen = room.way.screen().unwrap();
    assert_eq!((screen.window.as_str(), screen.text.as_str()), ("Chrome", "a page"));
}
