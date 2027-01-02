//! JARVIS's own ears with a made-up microphone and a made-up Whisper: what they say on the
//! line, and when.

mod bench;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bench::until;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_voice::ears::{Ears, GOOGLE, Limits, Opens, Sound, Text, Understands, WHISPER, listen};
use jarvis_voice::line::{Hears, Line, Role};
use jarvis_voice::whisper::RATE;
use serde_json::{Value, json};
use tokio::time::Instant;

fn said(text: &str) -> Text {
    Text {
        words: text.into(),
        by: GOOGLE,
    }
}

fn sound(loud: i16, ms: u64) -> Vec<i16> {
    let long = RATE * usize::try_from(ms).unwrap() / 1_000;
    (0..long).map(|i| if i / 16 % 2 == 0 { loud } else { -loud }).collect()
}

/// A room with a clock of its own.
struct Room {
    ears: Ears,
    now: Instant,
    told: Vec<(Role, Value)>,
}

impl Room {
    fn with(more: &[(&'static str, &str)]) -> Self {
        let settings = Settings::of(more.iter().copied());
        let mut room = Self {
            ears: Ears::new(Limits::of(&settings)),
            now: Instant::now(),
            told: vec![],
        };
        room.hears(40, 1_000);
        room
    }

    /// The time goes on with the sound, and the rules are looked at ten times a second.
    fn hears(&mut self, loud: i16, ms: u64) {
        for _ in 0..ms / 100 {
            self.now += Duration::from_millis(100);
            self.told.extend(self.ears.sound(&sound(loud, 100), self.now));
            self.told.extend(self.ears.look(self.now));
        }
    }

    /// Somebody speaks, and Whisper writes this.
    fn says(&mut self, text: &str) {
        self.says_so_loud(text, 2_000);
    }

    fn says_so_loud(&mut self, text: &str, loud: i16) {
        self.hears(loud, 800);
        self.hears(40, 1_400);
        self.is_written(said(text));
    }

    /// The next phrase is there, and this is what it says.
    fn is_written(&mut self, text: Text) {
        let work = self.ears.work().unwrap_or_else(|| panic!("nobody heard {text:?}"));
        self.told.extend(self.ears.written(work.number, text, self.now));
    }

    fn orders(&mut self, what: Value) {
        self.told.extend(self.ears.ordered(Role::WakeWord, &what, self.now));
    }

    fn does(&mut self, action: &str) {
        self.orders(json!({"type": "command", "payload": {"action": action}}));
    }

    fn opens(&mut self, seconds: u64) {
        self.orders(json!({"type": "command", "payload": {"action": "context_active", "duration": seconds}}));
    }

    /// The short form of what was told since the last look.
    fn told(&mut self) -> Vec<String> {
        let short = |(role, what): (Role, Value)| {
            let (kind, with) = (what["type"].as_str().unwrap().to_owned(), &what["payload"]);
            let text = with["text"].as_str().or(with["reason"].as_str()).unwrap_or_default();
            let via = with["via"].as_str().unwrap_or_default();
            format!("{} {kind} {text} {via}", role.name()).trim().to_owned()
        };
        std::mem::take(&mut self.told).into_iter().map(short).collect()
    }
}

const CALL: &str = "wakeword wake_word";

#[test]
fn a_call_with_its_command_and_nobody_without_the_name() {
    let mut room = Room::with(&[]);
    room.says("Shall we go?");
    assert!(room.told().is_empty());
    room.says("Jarvis, open YouTube.");
    assert_eq!(room.told(), [CALL, "wakeword stt_result open YouTube."]);
    // JARVIS answers now; the brain says when calls count again.
    room.hears(2_000, 800);
    room.hears(40, 1_400);
    assert!(room.ears.work().is_none());
    room.does("resume");
    room.hears(40, 1_000);
    room.says("Close Notepad, Jarvis.");
    assert!(room.told().len() == 2);
}

#[test]
fn the_name_alone_waits_for_the_command() {
    let mut room = Room::with(&[]);
    room.says("Hey Jarvis.");
    assert!(room.told().is_empty());
    room.says("What time is it?");
    assert_eq!(room.told(), [CALL, "wakeword stt_result What time is it?"]);
    room.does("resume");
    room.hears(40, 6_000);
    room.says("Jarvis.");
    room.hears(40, 5_000);
    assert!(room.told().is_empty());
    room.hears(40, 1_200);
    assert_eq!(room.told(), [CALL]);
}

#[test]
fn a_sentence_that_stops_in_the_middle_waits_for_its_end() {
    let mut room = Room::with(&[]);
    room.says("Jarvis, tell me a story about");
    assert!(room.told().is_empty());
    // Still speaking when the time is over: it is waited for.
    room.hears(40, 2_500);
    room.hears(2_000, 2_500);
    assert!(room.told().is_empty());
    room.hears(40, 1_400);
    room.is_written(said("the moon."));
    assert_eq!(
        room.told(),
        [CALL, "wakeword stt_result tell me a story about the moon."]
    );

    room.does("resume");
    room.hears(40, 6_000);
    room.says("Jarvis, open the");
    room.hears(40, 4_200);
    assert_eq!(room.told(), [CALL, "wakeword stt_result open the"]);
}

#[test]
fn the_same_call_within_five_seconds_is_one() {
    let mut room = Room::with(&[]);
    room.says("Jarvis, stop.");
    assert_eq!(room.told().len(), 2);
    room.does("resume");
    room.hears(40, 300);
    room.says("Jarvis, stop.");
    assert!(room.told().is_empty());
    room.hears(40, 5_000);
    room.says("Jarvis, stop.");
    assert_eq!(room.told().len(), 2);
}

#[test]
fn a_follow_up_says_that_it_is_one() {
    let mut room = Room::with(&[]);
    room.opens(15);
    room.hears(40, 1_000);
    room.says("And tomorrow?");
    assert!(room.told().is_empty());
    room.hears(40, 1_000);
    assert_eq!(room.told(), ["wakeword stt_result And tomorrow? follow_up"]);
    // Every one of them makes it longer, up to half a minute in all.
    for _ in 0..12 {
        room.says("More.");
        room.hears(40, 1_000);
    }
    let all = room.told().len();
    assert!((7..=10).contains(&all), "{all}");
}

#[test]
fn a_follow_up_counts_from_the_end_of_the_answer() {
    let mut room = Room::with(&[]);
    room.opens(5);
    room.does("pause");
    room.hears(3_000, 20_000);
    room.does("resume");
    room.hears(40, 1_000);
    room.says("Thank you.");
    room.hears(40, 1_000);
    assert_eq!(room.told(), ["wakeword stt_result Thank you. follow_up"]);
    room.does("resume");
    room.hears(40, 20_000);
    room.says("Nobody means you.");
    room.hears(40, 1_000);
    assert!(room.told().is_empty());
}

#[test]
fn who_is_far_away_is_not_the_owner_when_the_owner_wants_that() {
    let mut room = Room::with(&[("JARVIS_FOLLOWUP_MIN_LEVEL", "0.5")]);
    room.says_so_loud("Jarvis, what is the weather?", 4_000);
    room.told();
    room.opens(15);
    room.hears(40, 1_000);
    room.says_so_loud("The television says something.", 900);
    room.hears(40, 1_000);
    assert!(room.told().is_empty());
    room.says_so_loud("And tomorrow?", 3_500);
    room.hears(40, 1_000);
    assert_eq!(room.told().len(), 1);
}

#[test]
fn listening_after_the_call_alone() {
    let mut room = Room::with(&[]);
    room.does("pause");
    let start = json!({"type": "listen_start", "payload": {}});
    let ask = |room: &mut Room| {
        let told = room.ears.ordered(Role::Hearing, &start, room.now);
        assert!(told.is_empty());
    };
    ask(&mut room);
    room.hears(40, 1_000);
    room.hears(2_000, 600);
    room.hears(40, 1_000);
    room.is_written(said("Open YouTube."));
    assert_eq!(room.told(), ["stt stt_result Open YouTube."]);

    // Nobody says anything.
    ask(&mut room);
    room.hears(40, 5_200);
    assert_eq!(room.told(), ["stt stt_no_speech timeout"]);

    // A noise, and nobody understands it.
    ask(&mut room);
    room.hears(40, 500);
    room.hears(2_000, 400);
    room.hears(40, 1_000);
    room.is_written(said(" "));
    assert_eq!(room.told(), ["stt stt_no_speech empty_transcript"]);

    // The microphone is pulled out.
    ask(&mut room);
    room.told.extend(room.ears.is_deaf("gone"));
    assert_eq!(room.told(), ["stt hardware_error", "stt stt_no_speech hardware_error"]);
    // And calls are still not listened for: the brain did not say so.
    room.hears(2_000, 600);
    room.hears(40, 1_500);
    assert!(room.ears.work().is_none());
}

#[test]
fn what_was_said_first_counts_first() {
    let mut room = Room::with(&[]);
    let phrase = |room: &mut Room| {
        room.hears(2_000, 800);
        room.hears(40, 1_400);
    };
    for _ in 0..4 {
        phrase(&mut room);
    }
    let works: Vec<u64> = std::iter::from_fn(|| room.ears.work())
        .map(|work| work.number)
        .collect();
    assert_eq!(works.len(), 3, "not more than three at the same time");
    // The short one is there before the long one.
    let mut is = |number: u64, text: &str| {
        let told = room.ears.written(number, said(text), room.now);
        room.told.extend(told);
        room.told()
    };
    assert!(is(works[1], "the moon.").is_empty());
    assert!(is(works[2], "").is_empty());
    let all = is(works[0], "Jarvis, tell me a story about");
    assert_eq!(all, [CALL, "wakeword stt_result tell me a story about the moon."]);
    // Somebody else's number does nothing.
    assert!(is(99, "Jarvis, stop.").is_empty());
    assert!(room.ears.work().is_some(), "the fourth has its turn now");
}

/// Google answers late. A "yes" to somebody in the room must not become the answer to a question
/// that JARVIS asked only after it.
#[test]
fn what_was_said_before_a_question_is_no_answer_to_it() {
    let mut room = Room::with(&[]);
    room.hears(2_000, 800);
    room.hears(40, 1_400);
    room.opens(15);
    room.is_written(said("Yes."));
    room.hears(40, 2_000);
    assert!(room.told().is_empty());
    room.says("Yes.");
    room.hears(40, 2_000);
    assert_eq!(room.told(), ["wakeword stt_result Yes. follow_up"]);

    // While JARVIS asks, calls do not count, and the time begins at the end of his words.
    room.hears(40, 20_000);
    room.hears(2_000, 800);
    room.hears(40, 1_400);
    room.opens(15);
    room.does("pause");
    room.hears(40, 1_000);
    room.does("resume");
    room.is_written(said("Yes."));
    room.hears(40, 2_000);
    assert!(room.told().is_empty());
}

#[test]
fn an_order_is_heard_when_much_else_waits() {
    let mut room = Room::with(&[]);
    for _ in 0..12 {
        room.hears(2_000, 800);
        room.hears(40, 1_400);
    }
    room.ears
        .ordered(Role::Hearing, &json!({"type": "listen_start"}), room.now);
    room.hears(40, 500);
    room.hears(2_000, 600);
    room.hears(40, 1_000);
    let mut works = Vec::new();
    while let Some(work) = room.ears.work() {
        works.push(work.number);
        let told = room.ears.written(work.number, said("close Notepad"), room.now);
        room.told.extend(told);
    }
    assert_eq!(works.len(), 11, "ten that waited, and the order");
    assert_eq!(room.told(), ["stt stt_result close Notepad"]);
}

#[test]
fn what_is_nearly_the_name_is_a_call_as_today() {
    // Google wrote it. Nothing comes after it, so it is the call alone.
    let mut room = Room::with(&[("JARVIS_WW_WAKE_ALONE_WAIT_S", "0")]);
    room.says("Jarves");
    assert_eq!(room.told(), [CALL]);
    room.does("resume");
    room.hears(40, 6_000);
    for other in ["Travis", "service", "Jarves open YouTube"] {
        room.says(other);
        assert!(room.told().is_empty(), "{other}");
    }
    // Whisper has its own rule, and was asked already.
    room.hears(2_000, 800);
    room.hears(40, 1_400);
    room.is_written(Text {
        words: "Jarves".into(),
        by: WHISPER,
    });
    assert!(room.told().is_empty());
}

#[test]
fn it_says_who_wrote_it_down() {
    for by in [GOOGLE, WHISPER] {
        let mut room = Room::with(&[]);
        room.hears(2_000, 800);
        room.hears(40, 1_400);
        room.is_written(Text {
            words: "Jarvis, stop.".into(),
            by,
        });
        assert_eq!(room.told[1].1["payload"]["engine"], by);
        room.told();
        room.ears
            .ordered(Role::Hearing, &json!({"type": "listen_start"}), room.now);
        room.hears(40, 500);
        room.hears(2_000, 600);
        room.hears(40, 1_000);
        room.is_written(Text {
            words: "Yes.".into(),
            by,
        });
        assert_eq!(room.told[0].1["payload"]["engine"], by);
    }
}

/// A microphone that gives this, piece by piece, and then silence.
struct Tape(Mutex<Vec<Vec<i16>>>);

struct Plays(Arc<Tape>);

impl Sound for Plays {
    fn hear(&self) -> Result<Vec<i16>, String> {
        std::thread::sleep(Duration::from_millis(5));
        let mut left = self.0.0.lock().unwrap();
        if left.is_empty() {
            return Ok(sound(40, 30));
        }
        match left.remove(0) {
            gone if gone.is_empty() => Err("it was pulled out".into()),
            sound => Ok(sound),
        }
    }
}

struct Opening(Arc<Tape>);

impl Opens for Opening {
    fn open(&self) -> Result<Box<dyn Sound>, String> {
        Ok(Box::new(Plays(self.0.clone())))
    }
}

struct Writes;

impl Understands for Writes {
    fn understand(&self, sound: &[i16]) -> Text {
        assert!(sound.len() > RATE / 2);
        said("Jarvis, what time is it?")
    }
}

#[derive(Default)]
struct Notes(Mutex<Vec<String>>);

impl Hears for Notes {
    fn came(&self, _: Role) {}
    fn left(&self, _: Role) {}
    fn told(&self, role: Role, kind: &str, with: &Value) {
        let text = with["text"].as_str().unwrap_or_default();
        self.0
            .lock()
            .unwrap()
            .push(format!("{} {kind} {text}", role.name()).trim().to_owned());
    }
}

/// The whole way: the thread of the microphone, both places on the line, and the token.
#[tokio::test]
async fn on_the_line() {
    let settings = Settings::of([("JARVIS_BRIDGE_TOKEN", bench::TOKEN)]);
    let line = Arc::new(Line::new(&settings).unwrap());
    let port = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (at, stop) = (port.local_addr().unwrap(), Stop::new());
    let notes = Arc::new(Notes::default());
    tokio::spawn(line.clone().listen(port, notes.clone(), stop.clone()));
    let tape = Arc::new(Tape(Mutex::new(vec![])));
    let (opening, ends) = (Arc::new(Opening(tape.clone())), stop.clone());
    let ears = tokio::spawn(async move { listen(at, &settings, opening, Arc::new(Writes), ends).await });
    until(|| line.is_here(Role::WakeWord) && line.is_here(Role::Hearing)).await;
    *tape.0.lock().unwrap() = vec![sound(40, 500), sound(2_000, 700), sound(40, 1_500)];
    until(|| notes.0.lock().unwrap().len() >= 2).await;
    assert_eq!(*notes.0.lock().unwrap(), [CALL, "wakeword stt_result what time is it?"]);
    notes.0.lock().unwrap().clear();
    *tape.0.lock().unwrap() = vec![vec![]];
    until(|| !notes.0.lock().unwrap().is_empty()).await;
    assert_eq!(*notes.0.lock().unwrap(), ["stt hardware_error"]);
    stop.stop("the test is over");
    tokio::time::timeout(Duration::from_secs(5), ears)
        .await
        .unwrap()
        .unwrap();
}
