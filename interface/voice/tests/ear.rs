//! Who has the microphone when something does not come, or comes too late. The
//! usual scenes are played with the whole program (`brain/tests/outside.rs`).

mod bench;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bench::{Program, connect, until};
use jarvis_base::events::Events;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_core::plan::judge::Thinks;
use jarvis_core::plan::{Facts, Past, Tools};
use jarvis_core::request::around::{Goals, Memory, Said, Voice as _, World};
use jarvis_core::request::states::State;
use jarvis_core::request::{Parts, Requests};
use jarvis_core::tool::{Outcome, Toolbox};
use jarvis_core::words::delegation::Clock;
use jarvis_core::words::route::Myself;
use jarvis_guard::files::{Folders, ThisDisk};
use jarvis_guard::gate::Front;
use jarvis_guard::question::{About, Question, Source};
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
    /// What the owner said, as it reached JARVIS.
    asked: Mutex<Vec<String>>,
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
    fn add(&self, who: By, text: &str, _: bool) {
        if who == By::User {
            self.asked.lock().unwrap().push(text.to_owned());
        }
    }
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
    guard: Arc<Guard>,
    rest: Arc<Rest>,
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
        asked: Mutex::default(),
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
    let guard = Arc::new(Guard::new(folders, Arc::new(ThisDisk), rest.clone(), &data, &settings));
    let parts = ear::Parts {
        line: line.clone(),
        mouth: mouth.clone(),
        requests: requests.clone(),
        guard: guard.clone(),
        ledger: ledger.clone(),
        orders: rest.clone(),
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
        guard,
        rest,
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

    fn asked(&self) -> Vec<String> {
        self.rest.asked.lock().unwrap().clone()
    }

    /// Everything the wake word is told in the next moment.
    async fn orders(&mut self) -> Vec<String> {
        tokio::time::sleep(Duration::from_millis(150)).await;
        let all = self.wake.all().into_iter();
        all.map(|one| one["payload"]["action"].as_str().unwrap().to_owned())
            .collect()
    }

    /// JARVIS asks the owner something, and says it.
    async fn question(&self, tts: Option<&mut Program>) -> tokio::task::JoinHandle<bool> {
        let question = Question::new(About {
            tool: Some("files"),
            action: Some("delete"),
            target: "a.txt",
            risk: 2,
            source: Source::Voice,
            ..About::default()
        });
        let guard = self.guard.clone();
        let asked = tokio::spawn(async move { guard.gate.ask(question, &Stop::new()).await.approved });
        until(|| self.guard.gate.waiting().is_some()).await;
        if let Some(tts) = tts {
            self.mouth.speak("Shall I delete it, sir?", false);
            speaks(tts).await;
            until(|| self.guard.gate.hears_answer() && !self.guard.gate.still_asking()).await;
        }
        asked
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

    // The hearing in Rust says who wrote it down.
    let with = json!({"text": "Jarvis, heal yourself now", "engine": "Whisper"});
    room.wake.say("stt_result", with);
    until(|| room.way.heard_by() == Some("Whisper")).await;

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

#[tokio::test]
async fn what_is_not_for_jarvis() {
    let mut room = room(&[], 0).await;
    let (stt, mut tts) = (room.comes(Role::Hearing).await, room.comes(Role::Speaking).await);
    let eyes = room.comes(Role::Eyes).await;
    // Not the wake word after all; sounds while nobody speaks; a program of another kind with a trouble of its own.
    room.wake.say("wake_word", json!({"detected": false}));
    room.wake.say("speech_detected", json!({}));
    eyes.say("hardware_error", json!({"device": "screen", "error": "no screen"}));
    assert!(room.orders().await.is_empty());
    assert!(room.ledger.history(Part::WakeToStt).iter().all(|did| did.ok));
    // Another language in the room, without "Jarvis" before it; with it, it is the owner.
    room.wake.say(
        "stt_result",
        json!({"text": "what kya hai is this", "via": "follow_up"}),
    );
    assert_eq!(room.orders().await, ["resume"]);
    // A stray word, and nothing at all.
    room.wake.say("stt_result", json!({"text": "purple"}));
    assert_eq!(room.orders().await, ["resume"]);
    room.wake.say("stt_result", json!({"text": "  "}));
    assert!(room.orders().await.is_empty());
    // Its own voice, coming back.
    room.mouth.speak("The sky is blue today, sir.", false);
    speaks(&mut tts).await;
    room.no_echo_any_more().await;
    room.orders().await;
    room.wake.say("stt_result", json!({"text": "the sky is blue today"}));
    assert_eq!(room.orders().await, ["resume"]);
    assert!(room.asked().is_empty(), "{:?}", room.asked());

    stt.say(
        "stt_result",
        json!({"text": "why is water wet", "engine": "Google STT"}),
    );
    assert_eq!(speaks(&mut tts).await, "Because it is so, sir.");
    assert_eq!(room.asked(), ["why is water wet"]);
    assert_eq!(room.way.heard_by(), Some("Google STT"));
}

#[tokio::test]
async fn a_command_in_two_parts() {
    let mut room = room(&[], 0).await;
    let _tts = room.comes(Role::Speaking).await;
    let first = |room: &Room| {
        let part = json!({"detected": true, "has_command": false, "partial_command": "Search"});
        room.wake.say("wake_word", part);
    };
    first(&room);
    assert_eq!(room.order().await, "context_active 10");
    room.wake.say("stt_result", json!({"text": "cats on the internet"}));
    until(|| room.asked().len() == 1).await;
    assert_eq!(room.asked(), ["search cats on the internet"]);
    until(|| room.requests.states.now() == State::Idle || room.mouth.is_open()).await;
    room.mouth.hush();
    // The second part comes too late: it stands alone.
    first(&room);
    room.orders().await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(11)).await;
    tokio::time::resume();
    room.wake.say("stt_result", json!({"text": "why is water wet"}));
    until(|| room.asked().len() == 2).await;
    assert_eq!(room.asked()[1], "why is water wet");
}

#[tokio::test]
async fn jarvis_asks_and_the_owner_answers() {
    let mut room = room(&[], 0).await;
    let (mut stt, mut tts) = (room.comes(Role::Hearing).await, room.comes(Role::Speaking).await);
    let asked = room.question(Some(&mut tts)).await;
    room.orders().await;
    // "Jarvis" is the beginning of the answer: nothing is broken off, and the hearing listens.
    room.says_jarvis();
    assert_eq!(stt.next().await["type"], "listen_start");
    assert!(!room.orders().await.contains(&"clear".to_owned()));
    stt.say("stt_result", json!({"text": "approve"}));
    assert!(asked.await.unwrap(), "the answer reached the question");
    assert!(room.asked().is_empty(), "and is no command");
    // The same yes once more, a moment later, stops nothing and asks nothing.
    room.wake
        .say("wake_word", json!({"detected": true, "has_command": true}));
    room.wake.say("stt_result", json!({"text": "approve"}));
    let orders = room.orders().await;
    assert!(
        !orders.contains(&"clear".to_owned()) && room.asked().is_empty(),
        "{orders:?}"
    );

    // A yes before JARVIS has said its question approves nothing.
    let early = room.question(None).await;
    assert!(room.guard.gate.still_asking());
    room.wake.say("stt_result", json!({"text": "yes"}));
    room.orders().await;
    assert!(room.guard.gate.waiting().is_some() && room.asked().is_empty());
    early.abort();
}

#[tokio::test]
async fn jarvis_is_stopped_by_its_name() {
    let mut room = room(&[("JARVIS_FOLLOWUP_SECONDS", "200")], 60_000).await;
    let mut tts = room.comes(Role::Speaking).await;
    let hears = |room: &Room, text: &str| room.wake.say("stt_result", json!({"text": text}));
    hears(&room, "why is water wet");
    until(|| room.requests.states.now() == State::Planning).await;
    // Small talk does not stop the work, and waits for nothing.
    hears(&room, "thank you");
    hears(&room, "why is snow white");
    let told = tts.next().await["payload"].clone();
    assert!(told["text"].as_str().unwrap().starts_with("One moment, sir."), "{told}");
    // A newer one takes the place of the one that waits.
    hears(&room, "why is grass green");
    until(|| room.asked().len() == 1).await;
    room.orders().await;
    // Its name ends the work and what waited.
    let mut stt = room.comes(Role::Hearing).await;
    room.says_jarvis();
    assert_eq!(stt.next().await["type"], "listen_start");
    let orders = room.orders().await;
    assert!(orders.contains(&"clear".to_owned()), "{orders:?}");
    stt.say("stt_no_speech", json!({"reason": "timeout"}));
    room.orders().await;
    assert_eq!(
        room.asked(),
        ["why is water wet"],
        "nothing that waited is asked after all"
    );
    // Two minutes are the most without its name.
    assert_eq!(room.way.follow_up(), 120);
    // What was on the screen is old after ten seconds.
    let eyes = room.comes(Role::Eyes).await;
    eyes.say("vision_frame", json!({"active_window": "Chrome", "ocr_text": "a page"}));
    until(|| room.way.screen().is_some()).await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(11)).await;
    assert!(room.way.screen().is_none());
}

#[tokio::test]
async fn the_newest_one_waits_and_a_broken_loudspeaker_is_of_the_voice() {
    let mut room = room(&[("JARVIS_STT_SESSION_MAX_MS", "1000")], 1_500).await;
    let mut tts = room.comes(Role::Speaking).await;
    let hears = |room: &Room, text: &str| room.wake.say("stt_result", json!({"text": text}));
    hears(&room, "why is water wet");
    until(|| room.requests.states.now() == State::Planning).await;
    hears(&room, "why is snow white");
    assert!(speaks(&mut tts).await.starts_with("One moment"));
    room.no_echo_any_more().await;
    hears(&room, "why is grass green");
    until(|| room.asked().len() == 2).await;
    assert_eq!(room.asked(), ["why is water wet", "why is grass green"]);
    room.requests.interrupt("the test");
    room.mouth.hush();
    room.orders().await;

    // The microphone program tells of the loudspeaker: the voice is in trouble, not the ear.
    let mut stt = room.comes(Role::Hearing).await;
    stt.say("hardware_error", json!({"device": "tts", "error": "unplugged"}));
    until(|| room.mouth.outcome().is_some_and(|one| one.outcome == "no_audio_device")).await;
    assert!(room.faults().is_empty());

    // The hearing forgot that it listens. JARVIS speaks meanwhile, and then the wake word waits
    // for the hearing only as long as one listening can take.
    until(|| !room.mouth.is_speaking()).await;
    room.requests.states.reset();
    room.says_jarvis();
    stt.next().await;
    room.mouth.told("speaking_start", &json!({}));
    room.mouth.told("speaking_end", &json!({}));
    let orders = room.orders().await;
    assert!(!orders.contains(&"resume".to_owned()), "{orders:?}");
    assert_eq!(room.order().await, "resume");
}

/// Its question says "approve", and the microphone hears it.
#[tokio::test]
async fn its_own_voice_approves_nothing() {
    let mut room = room(&[], 0).await;
    let mut tts = room.comes(Role::Speaking).await;
    let asked = room.question(None).await;
    room.mouth.speak("Say approve or cancel, sir.", false);
    let id = tts.next().await["payload"]["id"].clone();
    tts.say("speaking_start", json!({"ids": [id]}));
    until(|| room.mouth.is_heard()).await;
    room.wake.say("stt_result", json!({"text": "approve"}));
    room.orders().await;
    assert!(room.guard.gate.waiting().is_some() && !asked.is_finished());
    // It is over: now the owner's yes counts.
    tts.say("speaking_end", json!({"ids": [id], "outcome": "played"}));
    until(|| room.guard.gate.hears_answer() && !room.guard.gate.still_asking()).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    room.wake.say("stt_result", json!({"text": "approve"}));
    assert!(asked.await.unwrap());
    assert!(room.asked().is_empty());
}
