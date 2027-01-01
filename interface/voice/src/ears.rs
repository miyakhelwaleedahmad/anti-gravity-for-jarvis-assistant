//! JARVIS hears by himself, with Whisper in Rust and no Python program, when the owner
//! wants that (`JARVIS_STT_RUST=on`). On the line he is both programs at once: the one for
//! the wake word and the one that listens after it, and says and hears there what
//! `voice/wakeWords.py` and `voice/stt.py` do. What counts as an answer, an echo or a
//! command is decided where it always was (`ear.rs`, the guard).

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_base::text::first;
use jarvis_pc::microphone::{Microphone, Without};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;

use crate::line::Role;
use crate::name::{command, has_name, is_unfinished};
use crate::phrases::{Phrases, level};
use crate::whisper::{Said, Whisper};

/// The same call twice within this time is one.
const ONCE: Duration = Duration::from_secs(5);
/// Words that still come, or are still written down, are waited for so much longer.
const AT_MOST: Duration = Duration::from_secs(10);
/// A follow-up is over after this quiet.
const QUIET: Duration = Duration::from_millis(800);
const AGAIN: Duration = Duration::from_millis(500);
const LOOK: Duration = Duration::from_millis(100);
/// A microphone that is gone is looked for again after this time.
const MICROPHONE_AGAIN: Duration = Duration::from_secs(5);
/// More phrases than this are not kept while Whisper writes: they would come too late.
const MOST_WAITING: usize = 10;

/// Where the sound comes from. It belongs to the thread that opened it.
pub trait Sound {
    /// What was heard since the last call. Waits a moment.
    ///
    /// # Errors
    /// The microphone is gone.
    fn hear(&self) -> Result<Vec<i16>, String>;
}

pub trait Opens: Send + Sync {
    /// # Errors
    /// There is no microphone, or Windows does not let JARVIS use it.
    fn open(&self) -> Result<Box<dyn Sound>, String>;
}

/// Who writes down what was said.
pub trait Understands: Send + Sync {
    fn understand(&self, sound: &[i16]) -> Said;
}

impl Understands for Whisper {
    fn understand(&self, sound: &[i16]) -> Said {
        Self::understand(self, sound)
    }
}

impl Sound for Microphone {
    fn hear(&self) -> Result<Vec<i16>, String> {
        Self::hear(self, LOOK).map_err(|why| why.to_string())
    }
}

/// The microphone of this PC.
pub struct Windows;

impl Opens for Windows {
    fn open(&self) -> Result<Box<dyn Sound>, String> {
        let microphone = Microphone::open(Without::Noise).map_err(|why| why.to_string())?;
        Ok(Box::new(microphone))
    }
}

pub fn is_wanted(settings: &Settings) -> bool {
    settings.is_on("JARVIS_STT_RUST")
}

/// Whisper, when the owner wants it and the model is there. Without it the Python programs
/// hear as before, and the log says why.
pub async fn ready(settings: &Settings) -> Option<Whisper> {
    if !is_wanted(settings) {
        return None;
    }
    let of = settings.clone();
    let whisper = tokio::task::spawn_blocking(move || Whisper::load(&of)).await;
    match whisper.unwrap_or_else(|why| Err(why.to_string())) {
        Ok(whisper) => Some(whisper),
        Err(why) => {
            tracing::error!("JARVIS cannot hear without Python (JARVIS_STT_RUST): {why}. The Python programs hear");
            None
        }
    }
}

/// The times of the two Python programs, by the same settings.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// So much quiet ends a phrase, and it is at most so long.
    call: (Duration, Duration),
    /// The same after the call alone.
    order: (Duration, Duration),
    /// After the call alone somebody must begin to speak within this time.
    begins: Duration,
    /// A command that stops in the middle waits so long for the rest.
    rest: Duration,
    /// The name alone waits so long for the command.
    alone: Duration,
    /// So long a follow-up can go on in all.
    follow_up: Duration,
    /// A follow-up quieter than this share of the last call is not the owner.
    quietest: f64,
}

impl Limits {
    pub fn of(settings: &Settings) -> Self {
        let seconds = |name: &str, usual: f64, least: f64| {
            let set = settings.amount(name, usual);
            Duration::from_secs_f64(if (least..=3_600.0).contains(&set) { set } else { usual })
        };
        Self {
            call: (
                seconds("JARVIS_WW_PAUSE_THRESHOLD", 1.2, 0.2),
                seconds("JARVIS_WW_PHRASE_TIME_LIMIT", 8.0, 1.0),
            ),
            order: (
                seconds("JARVIS_STT_PAUSE_THRESHOLD", 0.8, 0.2),
                seconds("JARVIS_STT_PHRASE_TIME_LIMIT", 20.0, 1.0).min(Duration::from_secs(28)),
            ),
            begins: seconds("JARVIS_STT_LISTEN_TIMEOUT", 5.0, 0.5),
            rest: seconds("JARVIS_WW_COMPLETION_WAIT_S", 4.0, 0.0),
            alone: seconds("JARVIS_WW_WAKE_ALONE_WAIT_S", 6.0, 0.0),
            follow_up: seconds("JARVIS_FOLLOWUP_MAX_S", 30.0, 1.0),
            quietest: settings.amount("JARVIS_FOLLOWUP_MIN_LEVEL", 0.0).clamp(0.0, 1.0),
        }
    }
}

/// A phrase that is to be written down.
#[derive(Debug)]
pub struct Work {
    pub sound: Vec<i16>,
    /// Said after the call alone, and not while waiting for a call.
    is_order: bool,
}

/// The listening after the call alone.
enum Order {
    /// Nobody spoke yet; until then.
    Waits(Instant),
    /// It is written down.
    Written,
}

/// Time in which no call is needed.
#[derive(Clone, Copy)]
struct Open {
    since: Instant,
    until: Instant,
    long: Duration,
    /// Something was said in it.
    is_used: bool,
}

/// A command that is not whole: its beginning, or nothing after the name alone.
struct Begun {
    words: String,
    until: Instant,
}

type Told = Vec<(Role, Value)>;

/// All the rules, without a clock, a microphone or a line of its own.
pub struct Ears {
    limits: Limits,
    phrases: Phrases,
    /// Calls are listened for. Not while JARVIS speaks.
    listens: bool,
    order: Option<Order>,
    waiting: VecDeque<Work>,
    /// What is being written down now.
    at_work: Option<(bool, f64)>,
    open: Option<Open>,
    /// A follow-up so far, and when its last words came.
    follow_up: Option<(String, Instant)>,
    begun: Option<Begun>,
    called: Option<Instant>,
    /// How loud the last call was.
    owner: Option<f64>,
}

impl Ears {
    pub fn new(limits: Limits) -> Self {
        Self {
            phrases: Phrases::new(limits.call.0, limits.call.1),
            limits,
            listens: true,
            order: None,
            waiting: VecDeque::new(),
            at_work: None,
            open: None,
            follow_up: None,
            begun: None,
            called: None,
            owner: None,
        }
    }

    /// What the brain orders.
    pub fn ordered(&mut self, role: Role, what: &Value, now: Instant) -> Told {
        if role == Role::Hearing {
            if what["type"] == "listen_start" && self.order.is_none() {
                self.order = Some(Order::Waits(now + self.limits.begins));
                self.phrases.listen_for(self.limits.order.0, self.limits.order.1);
                self.phrases.cut();
            }
            return Told::new();
        }
        if what["type"] != "command" {
            return Told::new();
        }
        match what["payload"]["action"].as_str() {
            Some("pause") => self.pause(),
            Some("resume") => {
                self.resume();
                // It counts from the end of JARVIS's words, and not from their beginning.
                if let Some(open) = self.open.as_mut().filter(|open| !open.is_used) {
                    (open.since, open.until) = (now, now + open.long);
                }
            }
            Some("clear" | "reset") => {
                self.follow_up = None;
                self.waiting.retain(|work| work.is_order);
            }
            Some("context_active") => {
                let long = Duration::from_secs(what["payload"]["duration"].as_u64().unwrap_or(15).min(3_600));
                self.open = Some(Open {
                    since: now,
                    until: now + long,
                    long,
                    is_used: false,
                });
                self.follow_up = None;
                self.resume();
            }
            _ => {}
        }
        Told::new()
    }

    fn pause(&mut self) {
        self.listens = false;
    }

    fn resume(&mut self) {
        if !self.listens && self.order.is_none() {
            // What the microphone hears right now is JARVIS's last word, or began beside it.
            self.phrases.cut();
        }
        self.listens = true;
    }

    /// More sound from the microphone.
    pub fn sound(&mut self, sound: &[i16], now: Instant) -> Told {
        let is_order = matches!(self.order, Some(Order::Waits(_)));
        if !is_order && (!self.listens || self.order.is_some()) {
            self.phrases.cut();
            return Told::new();
        }
        for sound in self.phrases.take(sound) {
            if self.waiting.len() >= MOST_WAITING {
                tracing::warn!("more is said than can be written down; a phrase is left out");
                continue;
            }
            self.waiting.push_back(Work { sound, is_order });
            if is_order {
                self.order = Some(Order::Written);
                self.phrases.listen_for(self.limits.call.0, self.limits.call.1);
                self.phrases.cut();
                break;
            }
        }
        match self.order {
            Some(Order::Waits(until)) if now >= until && !self.phrases.is_speaking() => self.no_order("timeout"),
            _ => Told::new(),
        }
    }

    fn no_order(&mut self, why: &str) -> Told {
        self.order = None;
        self.phrases.listen_for(self.limits.call.0, self.limits.call.1);
        vec![(
            Role::Hearing,
            json!({"type": "stt_no_speech", "payload": {"reason": why}}),
        )]
    }

    /// There is no microphone: who waits for an order is told.
    pub fn is_deaf(&mut self, why: &str) -> Told {
        let what = json!({"type": "hardware_error", "payload": {"device": "stt", "error": first(why, 160)}});
        let mut told = vec![(Role::Hearing, what)];
        if matches!(self.order, Some(Order::Waits(_))) {
            told.extend(self.no_order("hardware_error"));
        }
        told
    }

    /// The next phrase to write down. One at a time, so they stay in their order.
    pub fn work(&mut self) -> Option<Work> {
        if self.at_work.is_some() {
            return None;
        }
        let work = self.waiting.pop_front()?;
        self.at_work = Some((work.is_order, level(&work.sound)));
        Some(work)
    }

    /// It is written down.
    pub fn written(&mut self, said: &Said, now: Instant) -> Told {
        let Some((is_order, loud)) = self.at_work.take() else {
            return Told::new();
        };
        let text = if said.is_speech() { said.text.trim() } else { "" };
        if !is_order {
            return if text.is_empty() {
                Told::new()
            } else {
                self.heard(text, loud, now)
            };
        }
        if text.is_empty() {
            return self.no_order("empty_transcript");
        }
        self.order = None;
        let what = json!({"type": "stt_result", "payload": {"text": text, "engine": "Whisper"}});
        vec![(Role::Hearing, what)]
    }

    /// A phrase while waiting for a call: a call, a follow-up, the rest of a command, or nothing.
    fn heard(&mut self, text: &str, loud: f64, now: Instant) -> Told {
        let name = has_name(text);
        if let Some(begun) = self.begun.take() {
            if name.is_none() {
                return self.call(format!("{} {text}", begun.words).trim());
            }
            // A new call takes the place of what was begun.
            self.called = None;
        }
        let Some(name) = name else {
            self.beside(text, loud, now);
            return Told::new();
        };
        if self.called.is_some_and(|at| now - at < ONCE) {
            tracing::debug!("the same call once more");
            return Told::new();
        }
        (self.called, self.owner) = (Some(now), Some(loud));
        if let Some(open) = &mut self.open {
            open.is_used = true;
        }
        let words = command(text, name);
        let wait = if words.is_empty() {
            self.limits.alone
        } else if is_unfinished(&words) {
            self.limits.rest
        } else {
            Duration::ZERO
        };
        if wait.is_zero() {
            return self.call(&words);
        }
        tracing::info!("\"{}\" is not whole; JARVIS waits for the rest", first(text, 60));
        self.begun = Some(Begun {
            words,
            until: now + wait,
        });
        Told::new()
    }

    /// Words without the name.
    fn beside(&mut self, text: &str, loud: f64, now: Instant) {
        let Some(open) = self.open.as_mut().filter(|open| now < open.until) else {
            // Not what was said: it was not for JARVIS.
            tracing::debug!("something without \"Jarvis\" was heard; it does nothing");
            return;
        };
        let share = self.owner.filter(|owner| *owner > 0.0).map(|owner| loud / owner);
        if share.is_some_and(|share| share < self.limits.quietest) {
            tracing::info!("a follow-up that is too quiet to be the owner does nothing");
            return;
        }
        let words = self.follow_up.take().map_or(String::new(), |(words, _)| words + " ");
        self.follow_up = Some((words + text, now));
        open.is_used = true;
        let last = open.since + self.limits.follow_up.max(open.long);
        open.until = open.until.max(now + open.long).min(last);
    }

    /// Somebody called JARVIS; the words are the command, if there are any.
    fn call(&mut self, words: &str) -> Told {
        let what = json!({"detected": true, "has_command": !words.is_empty(), "partial_command": ""});
        let mut told = vec![(Role::WakeWord, json!({"type": "wake_word", "payload": what}))];
        if !words.is_empty() {
            let what = json!({"type": "stt_result", "payload": {"text": words}});
            told.push((Role::WakeWord, what));
        }
        // The brain says when calls count again.
        self.pause();
        told
    }

    /// What is due by now.
    pub fn look(&mut self, now: Instant) -> Told {
        let still_comes = self.phrases.is_speaking() || self.at_work.is_some() || !self.waiting.is_empty();
        let is_due = |until: Instant| now >= until && (!still_comes || now > until + AT_MOST);
        if self.begun.as_ref().is_some_and(|begun| is_due(begun.until)) {
            let words = self.begun.take().map_or(String::new(), |begun| begun.words);
            return self.call(&words);
        }
        let Some((words, last)) = &self.follow_up else {
            return Told::new();
        };
        let wait = if is_unfinished(words) {
            QUIET.max(self.limits.rest)
        } else {
            QUIET
        };
        if !is_due(*last + wait) {
            return Told::new();
        }
        // Said without the name, so it may be anybody in the room: the brain is told.
        let what = json!({"type": "stt_result", "payload": {"text": words, "via": "follow_up"}});
        self.follow_up = None;
        vec![(Role::WakeWord, what)]
    }
}

/// What comes from the thread of the microphone.
enum Heard {
    Sound(Vec<i16>),
    Deaf(String),
}

/// Listens on a thread of its own, for the microphone belongs to one.
fn microphone(opens: Arc<dyn Opens>, to: UnboundedSender<Heard>, stop: Stop) -> std::io::Result<()> {
    let listen = move || {
        let mut is_told = false;
        while !stop.is_stopped() {
            let why = match opens.open() {
                Ok(sound) => loop {
                    if stop.is_stopped() {
                        return;
                    }
                    match sound.hear() {
                        Ok(sound) => {
                            is_told = false;
                            if to.send(Heard::Sound(sound)).is_err() {
                                return;
                            }
                        }
                        Err(why) => break why,
                    }
                },
                Err(why) => why,
            };
            if !std::mem::replace(&mut is_told, true) && to.send(Heard::Deaf(why)).is_err() {
                return;
            }
            let until = std::time::Instant::now() + MICROPHONE_AGAIN;
            while std::time::Instant::now() < until && !stop.is_stopped() {
                std::thread::sleep(LOOK);
            }
        }
    };
    std::thread::Builder::new()
        .name("microphone".into())
        .spawn(listen)
        .map(|_| ())
}

/// Keeps one place on the line: what is ordered there goes to `to`, what comes from `from`
/// is said there.
async fn place(
    at: SocketAddr,
    role: Role,
    token: String,
    mut from: UnboundedReceiver<Value>,
    to: UnboundedSender<(Role, Value)>,
    stop: Stop,
) {
    while !stop.is_stopped() {
        let line = stop.unless(tokio_tungstenite::connect_async(format!("ws://{at}")));
        let Ok(line) = line.await else { return };
        let Ok((line, _)) = line else {
            if stop.unless(tokio::time::sleep(AGAIN)).await.is_err() {
                return;
            }
            continue;
        };
        let (mut out, mut come) = line.split();
        let hello = json!({"type": "client_ready", "payload": {"role": role.name(), "token": token}});
        if out.send(Message::text(hello.to_string())).await.is_err() {
            continue;
        }
        loop {
            tokio::select! {
                () = stop.stopped() => return,
                come = come.next() => match come {
                    Some(Ok(Message::Text(text))) => {
                        let what = serde_json::from_str(&text).unwrap_or_default();
                        if to.send((role, what)).is_err() {
                            return;
                        }
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => {}
                },
                said = from.recv() => {
                    let Some(said) = said else { return };
                    if out.send(Message::text(said.to_string())).await.is_err() {
                        break;
                    }
                }
            }
        }
        // Without this a line that is refused would be asked for without end.
        if stop.unless(tokio::time::sleep(AGAIN)).await.is_err() {
            return;
        }
    }
}

/// Listens for JARVIS until it stops.
pub async fn listen(
    at: SocketAddr,
    settings: &Settings,
    opens: Arc<dyn Opens>,
    understands: Arc<dyn Understands>,
    stop: Stop,
) {
    let token = settings.secret("JARVIS_BRIDGE_TOKEN");
    let (to, mut orders) = unbounded_channel();
    let (to_call, from_call) = unbounded_channel();
    let (to_hearing, from_hearing) = unbounded_channel();
    for (role, from) in [(Role::WakeWord, from_call), (Role::Hearing, from_hearing)] {
        tokio::spawn(place(
            at,
            role,
            token.reveal().to_owned(),
            from,
            to.clone(),
            stop.clone(),
        ));
    }
    let (heard, mut sounds) = unbounded_channel();
    if let Err(why) = microphone(opens, heard, stop.clone()) {
        tracing::error!("JARVIS cannot listen: {why}");
        return;
    }
    let mut ears = Ears::new(Limits::of(settings));
    let mut writes: Option<tokio::task::JoinHandle<Said>> = None;
    let mut clock = tokio::time::interval(LOOK);
    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let written = async {
            match &mut writes {
                Some(work) => work.await,
                None => std::future::pending().await,
            }
        };
        let told = tokio::select! {
            () = stop.stopped() => return,
            Some((role, what)) = orders.recv() => ears.ordered(role, &what, Instant::now()),
            heard = sounds.recv() => match heard {
                Some(Heard::Sound(sound)) => ears.sound(&sound, Instant::now()),
                Some(Heard::Deaf(why)) => {
                    tracing::warn!("JARVIS cannot hear: {why}");
                    ears.is_deaf(&why)
                }
                None => return,
            },
            said = written => {
                writes = None;
                let said = said.unwrap_or_else(|why| {
                    tracing::error!("a phrase could not be written down: {why}");
                    Said { text: String::new(), sure: 0.0, no_speech: 1.0 }
                });
                ears.written(&said, Instant::now())
            }
            _ = clock.tick() => ears.look(Instant::now()),
        };
        for (role, what) in told {
            let to = if role == Role::WakeWord { &to_call } else { &to_hearing };
            let _ = to.send(what);
        }
        if writes.is_none()
            && let Some(work) = ears.work()
        {
            let understands = understands.clone();
            writes = Some(tokio::task::spawn_blocking(move || understands.understand(&work.sound)));
        }
    }
}
