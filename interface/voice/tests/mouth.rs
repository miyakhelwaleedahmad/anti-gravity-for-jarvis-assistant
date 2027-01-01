//! What JARVIS says, moment by moment: the time a speech may take, and the
//! voice from the internet. The clock stands still here, and goes on when told.

mod bench;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bench::{Program, connect, until};
use futures_util::StreamExt as _;
use futures_util::stream::once;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_core::request::around::Voice as _;
use jarvis_health::ledger::{Ledger, Part};
use jarvis_models::talk::Later;
use jarvis_models::usage::Usage;
use jarvis_models::wire::{Answer, Ask, Wire, WireFault};
use jarvis_voice::line::{Hears, Line, Role};
use jarvis_voice::mouth::Mouth;
use jarvis_voice::online::{Online, with_head};
use jarvis_voice::own::Sounds;
use serde_json::{Value, json};

/// The test tells the mouth itself what the program reports.
struct Nobody;

impl Hears for Nobody {
    fn came(&self, _: Role) {}
    fn left(&self, _: Role) {}
    fn told(&self, _: Role, _: &str, _: &Value) {}
}

/// The voice from the internet. It answers when the test lets it.
struct Cloud {
    may: tokio::sync::Semaphore,
    asked: Mutex<Vec<String>>,
}

impl Wire for Cloud {
    fn send(&self, ask: Ask) -> Later<'_, Result<Answer, WireFault>> {
        Box::pin(async move {
            let text = ask.body.unwrap()["input"].as_str().unwrap().to_owned();
            self.asked.lock().unwrap().push(text.clone());
            self.may.acquire().await.unwrap().forget();
            let (status, bytes) = if text.contains("no credit") {
                (402, b"{}".to_vec())
            } else {
                (200, with_head(&[0; 4_800]))
            };
            Ok(Answer {
                status,
                wait: None,
                try_again: None,
                head: vec![("content-type".into(), "audio/wav".into())],
                body: once(async move { Ok(bytes) }).boxed(),
            })
        })
    }
}

struct Room {
    line: Arc<Line>,
    mouth: Arc<Mouth>,
    ledger: Arc<Ledger>,
    cloud: Arc<Cloud>,
    tts: Program,
    _stop: Stop,
}

async fn room(more: &[(&'static str, &str)]) -> Room {
    let mut all = vec![("JARVIS_BRIDGE_TOKEN", bench::TOKEN)];
    all.extend(more);
    let settings = Settings::of(all);
    let line = Arc::new(Line::new(&settings).unwrap());
    let cloud = Arc::new(Cloud {
        may: tokio::sync::Semaphore::new(0),
        asked: Mutex::default(),
    });
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("mouth-{}", std::process::id()));
    let usage = Arc::new(Usage::new(&folder, &settings));
    let online = Online::new(&settings, cloud.clone(), usage);
    let ledger = Arc::new(Ledger::default());
    let mouth = Mouth::new(line.clone(), Some(online), ledger.clone(), &settings, |_| {});
    let port = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let number = port.local_addr().unwrap().port();
    let stop = Stop::new();
    tokio::spawn(line.clone().listen(port, Arc::new(Nobody), stop.clone()));
    let (keeps, ends) = (mouth.clone(), stop.clone());
    tokio::spawn(async move { keeps.keep(&ends).await });
    let tts = connect(number, "tts").await;
    until(|| line.is_here(Role::Speaking)).await;
    Room {
        line,
        mouth,
        ledger,
        cloud,
        tts,
        _stop: stop,
    }
}

const ONLINE: [(&str, &str); 2] = [("JARVIS_TTS_GEMINI", "on"), ("JARVIS_TTS_API_KEY", "k-1")];

/// The clock goes on, and everybody has a turn.
async fn later(ms: u64) {
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    tokio::time::advance(Duration::from_millis(ms)).await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn how_long_a_speech_may_take() {
    let room = room(&[]).await;
    tokio::time::pause();
    // A word takes 1.4 s, but nothing is given up before twelve.
    room.mouth.say("Yes.");
    later(11_900).await;
    assert!(room.mouth.is_open());
    later(200).await;
    assert!(!room.mouth.is_open());
    // Twenty words take nine seconds, and three to spare.
    room.mouth.say(&"word ".repeat(40));
    later(19_900).await;
    assert!(room.mouth.is_open(), "17 s and 3 s");
    later(200).await;
    assert!(!room.mouth.is_open());
    // However long it is, two minutes are the end.
    room.mouth.say(&"word ".repeat(2_000));
    later(119_900).await;
    assert!(room.mouth.is_open());
    // It asks for more, and gets no more than half a minute, and never above two minutes.
    room.mouth.told("speaking_delay", &json!({"extra_ms": 9_000_000}));
    later(119_000).await;
    assert!(room.mouth.is_open());
    later(1_200).await;
    assert!(!room.mouth.is_open());
    room.mouth.say("No.");
    room.mouth.told("speaking_delay", &json!({"extra_ms": 9_000_000}));
    later(34_300).await;
    assert!(room.mouth.is_open(), "1.4 s, 30 s and 3 s");
    later(200).await;
    assert!(!room.mouth.is_open());
}

#[tokio::test]
async fn small_things_that_were_wrong_once() {
    let room = room(&[]).await;
    tokio::time::pause();
    // The same words are said again when the first time is two seconds ago.
    let mut tts = room.tts;
    room.mouth.say("Done, sir.");
    later(1_900).await;
    room.mouth.say("Done, sir.");
    assert_eq!(tts.next().await["payload"]["id"], "tts-1");
    room.mouth.say("Now, sir.");
    later(2_100).await;
    room.mouth.say("Now, sir.");
    assert_eq!(tts.next().await["payload"]["text"], "Now, sir.");
    assert_eq!(tts.next().await["payload"]["text"], "Now, sir.");
    let all = json!({"ids": ["tts-1", "tts-2", "tts-3"], "outcome": "played"});
    room.mouth.told("speaking_end", &all);
    assert!(!room.mouth.is_open());

    // It was said to its end, so the same words are a new answer, however soon.
    room.mouth.say("Now, sir.");
    assert_eq!(tts.next().await["payload"]["id"], "tts-4");
    room.mouth
        .told("speaking_end", &json!({"ids": ["tts-4"], "outcome": "played"}));

    // The program speaks by itself: JARVIS is heard, and does not listen.
    room.mouth.told("speaking_start", &json!({}));
    assert!(room.mouth.is_open() && room.mouth.is_heard());
    // An end without names is the end of all.
    room.mouth.told("speaking_end", &json!({}));
    assert!(!room.mouth.is_open());
    assert_eq!(room.mouth.outcome().unwrap().outcome, "played", "it told nothing new");

    // Cut short by the program itself: no news, and no failure.
    room.mouth.say("One more thing.");
    let id = tts.next().await["payload"]["id"].clone();
    room.mouth
        .told("speaking_end", &json!({"ids": [id], "outcome": "interrupted"}));
    assert_eq!(room.mouth.outcome().unwrap().outcome, "played");
    // It goes when nothing was to be said: that is nobody's fault. And it comes back as new.
    room.mouth.left();
    assert_eq!(room.mouth.outcome().unwrap().outcome, "played");
    room.mouth.came();
    assert!(room.mouth.outcome().is_none());

    // Two are stopped. That one of them ends is not the end of what came after.
    room.mouth.say("The first.");
    room.mouth.say("The second.");
    let ids = [
        tts.next().await["payload"]["id"].clone(),
        tts.next().await["payload"]["id"].clone(),
    ];
    room.mouth.told("speaking_start", &json!({}));
    room.mouth.hush();
    room.mouth.say("The third.");
    room.mouth
        .told("speaking_end", &json!({"ids": [ids[0]], "outcome": "interrupted"}));
    assert!(room.mouth.is_open() && room.mouth.is_speaking());
    // A name nobody knows ends nothing.
    room.mouth.hush();
    later(700).await;
    room.mouth.told("speaking_end", &json!({"ids": ["tts-99"]}));
    assert!(room.mouth.is_open());
    room.mouth.told("speaking_end", &json!({"ids": [ids[1]]}));
    assert!(!room.mouth.is_open());
    // The last words are known, and how long ago they were over.
    later(1_500).await;
    let last = room.mouth.last().unwrap();
    assert_eq!((last.text.as_str(), last.ago.as_millis()), ("The third.", 1_500));
    assert_eq!(room.ledger.history(Part::BrainToTts).len(), 2);
    assert!(room.line.is_here(Role::Speaking));
}

#[tokio::test]
async fn the_voice_from_the_internet_keeps_the_order() {
    let Room {
        mouth, cloud, mut tts, ..
    } = room(&ONLINE).await;
    mouth.say("First, sir.");
    mouth.say("Second: no credit.");
    mouth.say("Third, sir.");
    until(|| cloud.asked.lock().unwrap().len() == 1).await;
    cloud.may.add_permits(1);
    let first = tts.next().await["payload"].clone();
    assert_eq!(
        (&first["text"], &first["engine"]),
        (&json!("First, sir."), &json!("gemini-lite"))
    );
    let sound = PathBuf::from(first["audio"].as_str().unwrap());
    assert_eq!(std::fs::read(&sound).unwrap().len(), 4_844);
    // The key has no credit any more: from now on the usual voice speaks. What comes
    // now still waits for what is before it.
    until(|| cloud.asked.lock().unwrap().len() == 2).await;
    cloud.may.add_permits(1);
    let second = tts.next().await["payload"].clone();
    assert!(second["text"] == "Second: no credit." && second["audio"].is_null());
    assert_eq!(tts.next().await["payload"]["text"], "Third, sir.");
    assert_eq!(cloud.asked.lock().unwrap().len(), 2, "it is not asked again");
    let _ = std::fs::remove_file(sound);
}

#[tokio::test]
async fn one_that_waits_is_not_overtaken() {
    let Room {
        mouth, cloud, mut tts, ..
    } = room(&ONLINE).await;
    mouth.say("no credit");
    until(|| cloud.asked.lock().unwrap().len() == 1).await;
    cloud.may.add_permits(1);
    // Without a sound of its own, and still after the first.
    until(|| mouth.online().unwrap().may_take().is_zero()).await;
    mouth.say("The next.");
    assert_eq!(tts.next().await["payload"]["text"], "no credit");
    assert_eq!(tts.next().await["payload"]["text"], "The next.");
}

#[tokio::test]
async fn a_stop_also_ends_what_is_still_being_made() {
    let Room {
        mouth, cloud, mut tts, ..
    } = room(&ONLINE).await;
    mouth.say("A long story.");
    mouth.say("And its end.");
    until(|| cloud.asked.lock().unwrap().len() == 1).await;
    mouth.hush();
    assert_eq!(tts.next().await["payload"]["action"], "stop");
    // It is not asked for the second one, and waits for no answer.
    mouth.say("Yes, sir?");
    until(|| cloud.asked.lock().unwrap().len() == 2).await;
    assert_eq!(*cloud.asked.lock().unwrap(), ["A long story.", "Yes, sir?"]);
    cloud.may.add_permits(2);
    assert_eq!(tts.next().await["payload"]["text"], "Yes, sir?");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(tts.all().is_empty());
}

// ── JARVIS's own mouth ───────────────────────────────────────────────────────

/// A voice that needs a moment for a sentence, and a loudspeaker.
#[derive(Default)]
struct Here {
    did: Mutex<Vec<String>>,
    is_mute: bool,
}

impl Sounds for Here {
    fn make(&self, text: &str) -> Result<Vec<u8>, String> {
        std::thread::sleep(Duration::from_millis(30));
        if text.contains("cannot") {
            return Err("no such voice".into());
        }
        self.did.lock().unwrap().push(format!("made {text}"));
        // A tenth of a second, or a minute.
        let long = if text.contains("long") { 48_000 * 60 } else { 4_800 };
        Ok(with_head(&vec![0; long]))
    }

    fn play(&self, _: Vec<u8>) -> Result<(), String> {
        if self.is_mute {
            return Err("no loudspeaker".into());
        }
        self.did.lock().unwrap().push("plays".into());
        Ok(())
    }

    fn hush(&self) {
        self.did.lock().unwrap().push("hush".into());
    }
}

async fn alone(here: Here) -> (Arc<Mouth>, Arc<Ledger>, Arc<Here>, Stop) {
    let settings = Settings::of([("JARVIS_BRIDGE_TOKEN", bench::TOKEN), ("JARVIS_TTS_WINDOWS", "on")]);
    assert!(
        jarvis_voice::programs::all(&settings, false)
            .iter()
            .all(|one| one.name != "TTS")
    );
    let line = Arc::new(Line::new(&settings).unwrap());
    let ledger = Arc::new(Ledger::default());
    let mouth = Mouth::new(line.clone(), None, ledger.clone(), &settings, |_| {});
    let port = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (at, stop) = (port.local_addr().unwrap(), Stop::new());
    let (keeps, ends) = (mouth.clone(), stop.clone());
    tokio::spawn(async move { keeps.keep(&ends).await });
    tokio::spawn(line.clone().listen(port, Arc::new(Passes(mouth.clone())), stop.clone()));
    let here = Arc::new(here);
    let (sounds, ends) = (here.clone(), stop.clone());
    tokio::spawn(async move { jarvis_voice::own::speak(at, &settings, sounds, ends).await });
    until(|| line.is_here(Role::Speaking)).await;
    (mouth, ledger, here, stop)
}

/// What the program reports goes to the mouth, as in JARVIS.
struct Passes(Arc<Mouth>);

impl Hears for Passes {
    fn came(&self, _: Role) {}
    fn left(&self, _: Role) {}
    fn told(&self, _: Role, kind: &str, what: &Value) {
        self.0.told(kind, what);
    }
}

#[tokio::test]
async fn jarvis_speaks_itself_and_a_stop_ends_it() {
    let (mouth, ledger, here, stop) = alone(Here::default()).await;
    let did = || std::mem::take(&mut *here.did.lock().unwrap());
    let history = || format!("{:?}", ledger.history(Part::BrainToTts));
    mouth.say("One.");
    mouth.say("Two.");
    assert!(mouth.is_speaking());
    until(|| !mouth.is_open() && !mouth.is_speaking()).await;
    assert_eq!(did(), ["made One.", "plays", "made Two.", "plays"]);
    assert!(history().contains("windows"), "{}", history());

    // A long one is stopped, what waits behind it goes, and a new one is said.
    mouth.say("A long story.");
    mouth.say("And then.");
    until(|| here.did.lock().unwrap().contains(&"plays".to_owned())).await;
    mouth.hush();
    mouth.say("Stopped, sir.");
    until(|| !mouth.is_open() && !mouth.is_speaking()).await;
    assert_eq!(
        did(),
        ["made A long story.", "plays", "hush", "made Stopped, sir.", "plays"]
    );

    // One that cannot be made does not hold up the next.
    mouth.say("This cannot be said.");
    mouth.say("This can.");
    until(|| !mouth.is_open() && !mouth.is_speaking()).await;
    assert_eq!(did(), ["made This can.", "plays"]);

    // The end of JARVIS is silence.
    mouth.say("A long goodbye.");
    until(|| here.did.lock().unwrap().contains(&"plays".to_owned())).await;
    stop.stop("the end");
    until(|| here.did.lock().unwrap().contains(&"hush".to_owned())).await;
}

#[tokio::test]
async fn without_a_loudspeaker_jarvis_goes_on() {
    let here = Here {
        is_mute: true,
        ..Here::default()
    };
    let (mouth, ledger, _, _stop) = alone(here).await;
    mouth.say("One.");
    until(|| !mouth.is_open() && !mouth.is_speaking()).await;
    let look = format!("{:?}", ledger.history(Part::BrainToTts));
    assert!(
        look.contains("no_audio_device") || look.contains("no loudspeaker"),
        "{look}"
    );
}
