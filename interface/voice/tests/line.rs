//! The port of the voice programs and what is said through it, with real
//! connections, and the programs themselves.

mod bench;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bench::{Program, connect, until};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_core::request::around::Voice as _;
use jarvis_health::ledger::{Ledger, Part, State};
use jarvis_voice::line::{Hears, Line, Role};
use jarvis_voice::mouth::Mouth;
use jarvis_voice::programs::{How, Programs, Reports, Which};
use serde_json::{Value, json};
use tokio::time::Instant;

fn settings(more: &[(&'static str, &str)]) -> Settings {
    let mut all = vec![("JARVIS_BRIDGE_TOKEN", bench::TOKEN)];
    all.extend(more);
    Settings::of(all)
}

#[derive(Default)]
struct Hall {
    heard: Mutex<Vec<String>>,
    mouth: Mutex<Option<Arc<Mouth>>>,
}

impl Hall {
    fn note(&self, text: String) {
        self.heard.lock().unwrap().push(text);
    }
}

impl Hears for Hall {
    fn came(&self, role: Role) {
        self.note(format!("{} came", role.name()));
    }
    fn left(&self, role: Role) {
        self.note(format!("{} left", role.name()));
    }
    fn told(&self, role: Role, kind: &str, _: &Value) {
        self.note(format!("{} {kind}", role.name()));
    }
}

async fn open(settings: &Settings) -> (Arc<Line>, Arc<Hall>, u16, Stop) {
    let line = Arc::new(Line::new(settings).unwrap());
    let port = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let number = port.local_addr().unwrap().port();
    let (hall, stop) = (Arc::new(Hall::default()), Stop::new());
    tokio::spawn(line.clone().listen(port, hall.clone(), stop.clone()));
    (line, hall, number, stop)
}

#[test]
fn only_on_this_pc_and_never_without_a_token() {
    assert!(Line::new(&Settings::default()).is_err_and(|why| why.contains("JARVIS_BRIDGE_TOKEN")));
    assert!(Line::new(&Settings::of([("JARVIS_BRIDGE_DEV_MODE", "true")])).is_ok());
    for host in ["0.0.0.0", "192.168.1.5", "example.com"] {
        assert!(Line::new(&settings(&[("BRIDGE_HOST", host)])).is_err(), "{host}");
    }
    assert!(
        Line::new(&settings(&[("BRIDGE_HOST", "localhost")]))
            .unwrap()
            .at
            .ip()
            .is_loopback()
    );
}

#[tokio::test]
async fn who_gets_in_and_what_waits() {
    let (line, hall, port, stop) = open(&settings(&[("JARVIS_BRIDGE_MAX_PAYLOAD_MB", "0.01")])).await;
    // An order waits for its program, and what only holds now does not.
    line.order(Role::Speaking, "stop", None);
    line.order(Role::WakeWord, "pause", None);
    line.order(Role::WakeWord, "clear", None);
    assert!(!line.is_here(Role::Speaking) && line.here().is_empty());
    let mut tts = connect(port, "tts").await;
    let mut wake = connect(port, "wakeword").await;
    assert_eq!(tts.next().await["payload"]["action"], "stop");
    assert_eq!(wake.next().await["payload"]["action"], "clear");
    until(|| line.here() == ["tts", "wakeword"]).await;

    // Half a minute later nobody wants it any more.
    line.order(Role::Hearing, "old", None);
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(31)).await;
    tokio::time::resume();
    line.order(Role::Hearing, "new", None);
    let mut stt = connect(port, "stt").await;
    assert_eq!(stt.next().await["payload"]["action"], "new");
    drop(stt);
    until(|| !line.is_here(Role::Hearing)).await;

    // The newer one of two takes the place. That the older one goes changes nothing.
    let mut newer = connect(port, "tts").await;
    until(|| {
        hall.heard
            .lock()
            .unwrap()
            .iter()
            .filter(|one| *one == "tts came")
            .count()
            == 2
    })
    .await;
    drop(tts);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(line.is_here(Role::Speaking));
    assert!(line.send(Role::Speaking, &json!({"type": "x"})));
    assert_eq!(newer.next().await["type"], "x");

    // Of a kind nobody knows: it is heard by nobody.
    let odd = connect(port, "toaster").await;
    odd.say("stt_result", json!({"text": "hello"}));
    // Something that is no message breaks nothing.
    newer.raw("no message");
    newer.say("speaking_start", json!({}));
    until(|| hall.heard.lock().unwrap().contains(&"tts speaking_start".to_owned())).await;
    assert!(!hall.heard.lock().unwrap().iter().any(|one| one.contains("stt_result")));
    // Too much at once is refused, and that program is out.
    newer.say("speaking_end", json!({"detail": "a".repeat(20_000)}));
    until(|| hall.heard.lock().unwrap().contains(&"tts left".to_owned())).await;
    assert!(!line.is_here(Role::Speaking));
    // The end lets everybody go.
    stop.stop("the end");
    until(|| line.here().is_empty()).await;
}

/// A connection that says one thing. Whether it is let in, and what it is told.
async fn tries(port: u16, origin: Option<&str>, says: &str) -> Result<Vec<String>, String> {
    use futures_util::{SinkExt as _, StreamExt as _};
    use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest as _};
    let mut request = format!("ws://127.0.0.1:{port}").into_client_request().unwrap();
    if let Some(origin) = origin {
        request.headers_mut().insert("origin", origin.parse().unwrap());
    }
    let (mut line, _) = tokio_tungstenite::connect_async(request)
        .await
        .map_err(|e| e.to_string())?;
    line.send(Message::text(says)).await.unwrap();
    let mut told = Vec::new();
    let read = async {
        while let Some(Ok(what)) = line.next().await {
            told.push(what.to_string());
        }
    };
    // Whoever is let in is not told that it is over.
    match tokio::time::timeout(Duration::from_millis(1_500), read).await {
        Ok(()) => Err(told.join("|")),
        Err(_) => Ok(told),
    }
}

#[tokio::test]
async fn strangers_stay_out() {
    let more = [("JARVIS_BRIDGE_ALLOWED_ORIGINS", "http://known.test, http://other.test")];
    let (line, hall, port, _stop) = open(&settings(&more)).await;
    let ready = |token: Value| json!({"type": "client_ready", "payload": {"role": "tts", "token": token}}).to_string();
    let long = "a".repeat(600);
    for wrong in [json!("wrong"), json!(""), Value::Null, json!(12), json!(long)] {
        let out = tries(port, None, &ready(wrong.clone())).await.unwrap_err();
        assert!(out.contains("Authentication required"), "{wrong}: {out}");
    }
    // The token has to come first, and in a message.
    let early = json!({"type": "stt_result", "payload": {"text": "open notepad", "token": bench::TOKEN}});
    assert!(tries(port, None, &early.to_string()).await.is_err());
    assert!(tries(port, None, "hello").await.is_err());
    // A page in a browser does not even get so far, with the right token.
    for page in ["http://evil.test", "null"] {
        let out = tries(port, Some(page), &ready(json!(bench::TOKEN))).await.unwrap_err();
        assert!(out.contains("401"), "{page}: {out}");
    }
    assert!(hall.heard.lock().unwrap().is_empty() && line.here().is_empty());
    // One that the owner named gets in, and one that is no page.
    for from in [Some("http://other.test"), Some(""), None] {
        assert!(tries(port, from, &ready(json!(bench::TOKEN))).await.is_ok(), "{from:?}");
    }
    until(|| hall.heard.lock().unwrap().len() == 6).await;

    // Without a token only when the owner said so.
    let (_, hall, port, _stop) = open(&Settings::of([("JARVIS_BRIDGE_DEV_MODE", "true")])).await;
    assert!(tries(port, None, &ready(Value::Null)).await.is_ok());
    assert_eq!(hall.heard.lock().unwrap()[0], "tts came");
}

#[tokio::test]
async fn who_says_nothing_has_to_go() {
    use futures_util::StreamExt as _;
    let (_, _, port, _stop) = open(&settings(&[])).await;
    let (mut line, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}"))
        .await
        .unwrap();
    assert!(
        line.next()
            .await
            .unwrap()
            .unwrap()
            .to_text()
            .unwrap()
            .contains("connected")
    );
    tokio::time::pause(); // the ten seconds pass at once
    let began = Instant::now();
    while let Some(Ok(_)) = line.next().await {}
    let took = began.elapsed().as_millis();
    assert!((9_000..=10_010).contains(&took), "{took}");
}

/// The mouth hears its program itself.
struct ToMouth(Arc<Hall>);

impl Hears for ToMouth {
    fn came(&self, role: Role) {
        self.0.came(role);
        let mouth = self.0.mouth.lock().unwrap().clone().unwrap();
        mouth.came();
    }
    fn left(&self, role: Role) {
        self.0.left(role);
        let mouth = self.0.mouth.lock().unwrap().clone().unwrap();
        mouth.left();
    }
    fn told(&self, _: Role, kind: &str, what: &Value) {
        let mouth = self.0.mouth.lock().unwrap().clone().unwrap();
        mouth.told(kind, what);
    }
}

struct Room {
    line: Arc<Line>,
    mouth: Arc<Mouth>,
    ledger: Arc<Ledger>,
    /// When speech began (`true`) and ended.
    turns: Arc<Mutex<Vec<bool>>>,
    port: u16,
    stop: Stop,
}

async fn room(more: &[(&'static str, &str)]) -> Room {
    let settings = settings(more);
    let line = Arc::new(Line::new(&settings).unwrap());
    let port = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let number = port.local_addr().unwrap().port();
    let ledger = Arc::new(Ledger::default());
    let mouth = Mouth::new(line.clone(), None, ledger.clone(), &settings, |_| {});
    let (turns, stop) = (Arc::<Mutex<Vec<bool>>>::default(), Stop::new());
    let told = turns.clone();
    mouth.follow(move |on| told.lock().unwrap().push(on));
    let hall = Arc::new(Hall::default());
    *hall.mouth.lock().unwrap() = Some(mouth.clone());
    tokio::spawn(line.clone().listen(port, Arc::new(ToMouth(hall)), stop.clone()));
    let (keeps, ends) = (mouth.clone(), stop.clone());
    tokio::spawn(async move { keeps.keep(&ends).await });
    Room {
        line,
        mouth,
        ledger,
        turns,
        port: number,
        stop,
    }
}

async fn text_of(program: &mut Program) -> (String, String) {
    let what = program.next().await;
    let word = |name: &str| what["payload"][name].as_str().unwrap_or_default().to_owned();
    (word("text"), word("id"))
}

#[tokio::test]
async fn nothing_is_lost_while_the_voice_is_away() {
    let room = room(&[]).await;
    for text in ["one", "two", "three", "four", "five"] {
        room.mouth.say(text);
    }
    // Nothing will end this turn, so it is over at once: JARVIS does not wait and stays able to hear.
    assert!(!room.mouth.is_open() && !room.mouth.is_speaking());
    assert_eq!(room.turns.lock().unwrap()[..], [false; 5]);
    assert_eq!(room.mouth.outcome().unwrap().outcome, "not_connected");
    let mut tts = connect(room.port, "tts").await;
    let mut said = Vec::new();
    for _ in 0..3 {
        said.push(text_of(&mut tts).await.0);
    }
    assert_eq!(said, ["one", "four", "five"], "the first and the newest");
    assert!(room.mouth.is_speaking());
    // What waits is not said any more when the owner said stop.
    drop(tts);
    until(|| !room.mouth.is_open()).await;
    room.mouth.say("six");
    room.mouth.hush();
    room.mouth.say("seven");
    let mut tts = connect(room.port, "tts").await;
    assert_eq!(
        tts.next().await["payload"]["action"],
        "stop",
        "it stops nothing that is newer"
    );
    assert_eq!(text_of(&mut tts).await.0, "seven");
    // That it was away is no failure of the voice.
    let status = room.ledger.status(Part::BrainToTts, None, 0);
    assert_eq!(status.state, State::Unknown);
    room.stop.stop("the end");
}

#[tokio::test]
async fn sent_is_not_spoken() {
    let room = room(&[]).await;
    let mut tts = connect(room.port, "tts").await;
    until(|| room.line.is_here(Role::Speaking)).await;
    room.mouth.say("**Hello**, sir.");
    room.mouth.say("Hello, sir.");
    room.mouth.speak("Hello, sir.", true);
    let (text, first) = text_of(&mut tts).await;
    assert_eq!(text, "Hello, sir.");
    let (_, second) = text_of(&mut tts).await;
    assert_ne!(first, second, "said again only when it must be");
    tts.say("speaking_start", json!({"ids": [first]}));
    until(|| room.mouth.is_heard()).await;
    tts.say(
        "speaking_end",
        json!({"ids": [first], "outcome": "played", "engine": "edge-tts"}),
    );
    until(|| room.mouth.outcome().is_some_and(|one| one.outcome == "played")).await;
    // The second one is still to come, so the turn is not over.
    assert!(room.mouth.is_open() && *room.turns.lock().unwrap() == [true]);
    // An end that comes twice says nothing about a newer sentence.
    tts.say("speaking_end", json!({"ids": [first], "outcome": "synthesis_failed"}));
    tts.say(
        "speaking_end",
        json!({"ids": [second], "outcome": "playback_failed", "detail": "no device"}),
    );
    until(|| !room.mouth.is_open()).await;
    assert_eq!(*room.turns.lock().unwrap(), [true, false]);
    let last = room.mouth.outcome().unwrap();
    assert_eq!(
        (last.outcome.as_str(), last.detail.as_str()),
        ("playback_failed", "no device")
    );
    let did: Vec<(bool, String)> = room
        .ledger
        .history(Part::BrainToTts)
        .into_iter()
        .map(|did| (did.ok, did.cause))
        .collect();
    let expected = [(true, "played (edge-tts)"), (false, "playback_failed: no device")];
    assert_eq!(did, expected.map(|(ok, cause)| (ok, cause.to_owned())));

    // Stopped by the owner: what was on the way is over when its end comes, and that is no failure.
    room.mouth.say("A long story.");
    let (_, id) = text_of(&mut tts).await;
    tts.say("speaking_start", json!({"ids": [id]}));
    until(|| room.mouth.is_heard()).await;
    room.mouth.hush();
    assert_eq!(tts.next().await["payload"]["action"], "stop");
    assert!(room.mouth.is_heard() && !room.mouth.is_speaking());
    tts.say("speaking_end", json!({"ids": [id], "outcome": "interrupted"}));
    until(|| !room.mouth.is_heard()).await;
    assert_eq!(room.mouth.outcome().unwrap().outcome, "cancelled");
    assert_eq!(room.ledger.history(Part::BrainToTts).len(), 2);
    // The same words may be said again after a stop.
    room.mouth.say("A long story.");
    assert_eq!(text_of(&mut tts).await.0, "A long story.");
    // It goes away in the middle.
    drop(tts);
    until(|| !room.mouth.is_open()).await;
    assert_eq!(room.mouth.outcome().unwrap().outcome, "not_connected");
}

#[tokio::test]
async fn a_voice_that_never_ends_is_given_up() {
    let room = room(&[("JARVIS_SPEAKING_WATCHDOG_MS", "200")]).await;
    let mut tts = connect(room.port, "tts").await;
    until(|| room.line.is_here(Role::Speaking)).await;
    let began = Instant::now();
    room.mouth.say("Yes.");
    let (_, id) = text_of(&mut tts).await;
    // 1.4 s for the word, and 3 s to spare; it asks for a second more.
    tokio::time::sleep(Duration::from_millis(500)).await;
    tts.say("speaking_delay", json!({"extra_ms": 1_000, "reason": "retry"}));
    until(|| !room.mouth.is_open()).await;
    let took = began.elapsed();
    assert!((5_800..7_000).contains(&took.as_millis()), "{took:?}");
    assert_eq!(room.mouth.outcome().unwrap().outcome, "timed_out");
    assert_eq!(room.ledger.history(Part::BrainToTts).len(), 1);
    // Its end comes after all: too late for anything.
    tts.say("speaking_end", json!({"ids": [id], "outcome": "played"}));
    tts.say(
        "hardware_error",
        json!({"device": "tts", "error": "the loudspeaker is gone"}),
    );
    until(|| room.mouth.outcome().unwrap().outcome == "no_audio_device").await;
    assert_eq!(room.ledger.history(Part::BrainToTts).len(), 2);
}

#[derive(Default)]
struct Notes {
    broke: Mutex<Vec<(String, String)>>,
    told: Mutex<Vec<String>>,
}

impl Reports for Notes {
    fn broke(&self, program: &str, why: &str) {
        self.broke.lock().unwrap().push((program.into(), why.into()));
    }
    fn tell(&self, text: &str) {
        self.told.lock().unwrap().push(text.into());
    }
}

/// Whether this PC has a Python. Under Wine there is none.
fn has_python() -> bool {
    let name = if cfg!(windows) { "python" } else { "python3" };
    let asked = std::process::Command::new(name).arg("--version").output();
    asked.is_ok_and(|ran| ran.status.success())
}

#[tokio::test]
async fn the_programs_are_kept_running() {
    if !has_python() {
        eprintln!("not tried: there is no Python here");
        return;
    }
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("programs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("voice")).unwrap();
    // It tells what it knows and that it began, and waits.
    let good = "import os, subprocess, sys, time\n\
        print('error: these are only words', flush=True)\n\
        kid = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)'])\n\
        open('kids.txt', 'a').write(f'{kid.pid} ')\n\
        print(os.environ.get('JARVIS_BRIDGE_TOKEN'), os.environ.get('GROQ_API_KEY'), os.environ.get('JARVIS_TTS_RATE'), flush=True)\n\
        open('began.txt', 'a').write('x')\n\
        open('knows.txt', 'w').write(' '.join(sorted(os.environ)))\n\
        time.sleep(60)\n";
    std::fs::write(folder.join("voice/end.py"), "open('ended.txt', 'a').write('x')\n").unwrap();
    let bad = "import sys\n\
        print('[TTS] Queued: Error: failed to open', file=sys.stderr)\n\
        raise ValueError('no microphone')\n";
    std::fs::write(folder.join("voice/tts.py"), good).unwrap();
    std::fs::write(folder.join("voice/stt.py"), bad).unwrap();
    let which = |name, file, after| Which {
        name,
        file,
        after: Duration::from_millis(after),
    };
    let all = vec![
        which("TTS", "voice/tts.py", 0),
        which("STT", "voice/stt.py", 50),
        which("Vision", "voice/none.py", 0),
        which("End", "voice/end.py", 0),
    ];
    let settings = settings(&[
        ("GROQ_API_KEY", "a-secret"),
        ("JARVIS_TTS_API_KEY", "a-secret"),
        ("JARVIS_TTS_RATE", "+5%"),
    ]);
    let (notes, stop) = (Arc::new(Notes::default()), Stop::new());
    let reports: Arc<dyn Reports> = notes.clone();
    let (programs, tasks) = Programs::start(all, &folder, &settings, &reports, &stop);
    assert_eq!(programs.how("Vision"), None, "it is not there");
    let began = || {
        std::fs::read_to_string(folder.join("began.txt"))
            .unwrap_or_default()
            .len()
    };
    until(|| began() == 1).await;
    assert_eq!(programs.how("TTS"), Some(How::Runs));
    // It has its own settings and the token, and no other key.
    until(|| folder.join("knows.txt").exists()).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let knows = std::fs::read_to_string(folder.join("knows.txt")).unwrap();
    assert!(
        knows.contains("JARVIS_BRIDGE_TOKEN") && knows.contains("JARVIS_TTS_RATE"),
        "{knows}"
    );
    assert!(!knows.contains("API_KEY"), "{knows}");
    assert!(
        std::env::var_os("CARGO_PKG_NAME").is_some() && !knows.contains("CARGO_PKG_NAME"),
        "nor what JARVIS itself was started with: {knows}"
    );

    // One that is ready ends, and that is no break. It runs again when it is asked to.
    until(|| programs.how("End") == Some(How::Ended)).await;
    programs.restart("End").await.unwrap();
    until(|| {
        std::fs::read_to_string(folder.join("ended.txt"))
            .unwrap_or_default()
            .len()
            == 2
    })
    .await;
    until(|| programs.how("End") == Some(How::Ended)).await;

    // A wish of the owner: the old one ends first.
    programs.restart("tts").await.unwrap();
    until(|| began() == 2).await;
    // What the old one had started ended with it.
    #[cfg(target_os = "linux")]
    {
        let kids = std::fs::read_to_string(folder.join("kids.txt")).unwrap();
        let first = kids.split(' ').next().unwrap().to_owned();
        let runs = || {
            let about = std::fs::read_to_string(format!("/proc/{first}/stat")).unwrap_or_default();
            !about.is_empty() && !about.contains(") Z ")
        };
        until(|| !runs()).await;
    }
    assert!(
        programs
            .restart("Vision")
            .await
            .unwrap_err()
            .contains("is not started by JARVIS")
    );

    // What it only says is no mistake, whatever the words are.
    tokio::time::sleep(Duration::from_millis(700)).await;
    // The one that breaks says why, once for its words and once for its end.
    until(|| notes.broke.lock().unwrap().len() >= 2).await;
    {
        let broke = notes.broke.lock().unwrap();
        assert!(broke.iter().all(|(program, _)| program == "stt"));
        let words = &broke.iter().find(|(_, why)| why.contains("Traceback")).unwrap().1;
        assert!(
            words.contains("ValueError: no microphone")
                && words.contains("line 3, in <module>")
                && !words.contains("Queued"),
            "{words}"
        );
        assert!(broke.iter().any(|(_, why)| why == "Process exited with code 1"));
    }
    assert_eq!(programs.how("STT"), Some(How::Waits), "it begins again after a while");
    // The end of JARVIS is the end of all of them.
    stop.stop("the end");
    for task in tasks {
        tokio::time::timeout(Duration::from_secs(10), task)
            .await
            .unwrap()
            .unwrap();
    }
    assert!(programs.restart("TTS").await.is_err());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn which_programs_there_are() {
    let names = |more: &[(&'static str, &str)]| -> Vec<&str> {
        let all = jarvis_voice::programs::all(&settings(more), false);
        all.iter().map(|one| one.name).collect()
    };
    assert_eq!(names(&[]), ["TTS", "STT", "WakeWord"]);
    assert_eq!(names(&[("JARVIS_VISION", "off")]), ["TTS", "STT", "WakeWord"]);
    assert_eq!(names(&[("JARVIS_VISION", "on")]), ["TTS", "STT", "WakeWord", "Vision"]);
    // Whoever hears without them needs none of the two.
    let all = jarvis_voice::programs::all(&settings(&[]), true);
    assert_eq!(all.iter().map(|one| one.name).collect::<Vec<_>>(), ["TTS"]);
}

#[tokio::test(start_paused = true)]
async fn what_breaks_too_often_stays_off() {
    // No such program at all: every start fails at once.
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("never-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("voice")).unwrap();
    std::fs::write(folder.join("voice/tts.py"), "").unwrap();
    let own = if cfg!(windows) {
        ".venv/Scripts/python.exe"
    } else {
        ".venv/bin/python"
    };
    std::fs::create_dir_all(folder.join(own).parent().unwrap()).unwrap();
    std::fs::write(folder.join(own), "this is no program").unwrap();
    let which = Which {
        name: "TTS",
        file: "voice/tts.py",
        after: Duration::ZERO,
    };
    let (notes, stop) = (Arc::new(Notes::default()), Stop::new());
    let reports: Arc<dyn Reports> = notes.clone();
    let began = Instant::now();
    let (programs, tasks) = Programs::start(vec![which], &folder, &settings(&[]), &reports, &stop);
    for task in tasks {
        task.await.unwrap();
    }
    // After three, six and nine seconds, and then never again.
    assert_eq!(began.elapsed().as_secs(), 18);
    assert_eq!(notes.broke.lock().unwrap().len(), 4);
    let told = "Sir, my TTS module has failed repeatedly and has been disabled.";
    assert_eq!(*notes.told.lock().unwrap(), [told]);
    assert_eq!(programs.how("TTS"), Some(How::Off));
    let why = programs.restart("TTS").await.unwrap_err();
    assert!(why.contains("was disabled after repeated crashes"), "{why}");
    let _ = std::fs::remove_dir_all(&folder);
}
