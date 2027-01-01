//! Who has the microphone, and what a heard sentence does (the voice loop of
//! `jarvis.ts`, `core/listenSession.ts`, `core/voiceApprovalListen.ts`). One
//! task takes everything in the order it happens, so nothing overtakes
//! anything, and only one listens at a time.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_base::text::first;
use jarvis_base::time::now_ms;
use jarvis_core::request::Requests;
use jarvis_core::request::around::{Screen, Voice as _};
use jarvis_core::request::states::State;
use jarvis_core::words::input;
use jarvis_core::words::route::Busy;
use jarvis_guard::Guard;
use jarvis_guard::question::{self, Caller, Heard, Source};
use jarvis_health::ledger::{Did, Ledger, Part};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::Instant;

use crate::line::{Hears, Line, Role};
use crate::mouth::Mouth;
use crate::words;

/// A command in two parts: so long the second may take.
const REST: Duration = Duration::from_secs(10);
/// The words after "Jarvis" follow it at once.
const WORDS_FOLLOW: Duration = Duration::from_secs(5);
const SCREEN_HOLDS: Duration = Duration::from_secs(10);
/// More pictures than this only cost memory.
const BETWEEN_SCREENS: Duration = Duration::from_secs(1);
const ONE_MOMENT: &str = "One moment, sir. I will get to that right after this.";
/// It does not repeat the command: JARVIS would hear it and do it.
const TOO_LATE: &str = "Sorry, sir. Your last request waited too long, so I skipped it. Please say it again.";

/// Orders to JARVIS itself, which no model has to see.
pub trait Orders: Send + Sync {
    /// What JARVIS says to it, or `None` when it is no such order. `woken`: said
    /// with "Jarvis", so it was meant for it.
    fn heard(&self, text: &str, woken: bool) -> Option<String>;
}

/// What happens to the ear.
enum Happened {
    Came(Role),
    Left(Role),
    Told(Role, String, Value),
    /// JARVIS begins to be heard, or has said everything.
    Speech(bool),
    /// A request has its answer.
    Answered,
    Ask(String, Source, Option<Caller>),
}

/// How long things may take.
#[derive(Clone, Copy, Debug)]
struct Limits {
    follow_up: u64,
    /// A command that waits for the end of another one.
    waits: Duration,
    /// One listening: the wait for a word, the words, and writing them down.
    session: Duration,
    /// Listening without any answer.
    listening: Duration,
    /// The hearing program may need so long to connect.
    ready: Duration,
}

impl Limits {
    fn of(settings: &Settings) -> Self {
        let from = |name: &str, usual: f64, least: f64| {
            let set = settings.amount(name, usual);
            Duration::from_millis(if set >= least { set } else { usual } as u64)
        };
        Self {
            follow_up: settings.amount("JARVIS_FOLLOWUP_SECONDS", 15.0).round().min(120.0) as u64,
            waits: Duration::from_millis(
                settings
                    .amount("JARVIS_QUEUED_COMMAND_MAX_AGE_MS", 30_000.0)
                    .max(1_000.0) as u64,
            ),
            session: from("JARVIS_STT_SESSION_MAX_MS", 45_000.0, 1_000.0),
            listening: from("JARVIS_LISTENING_WATCHDOG_MS", 35_000.0, 1_000.0).min(Duration::from_secs(300)),
            ready: from("JARVIS_STT_READY_TIMEOUT_MS", 5_000.0, 1.0),
        }
    }
}

/// The parts the ear works with.
#[derive(Clone)]
pub struct Parts {
    pub line: Arc<Line>,
    pub mouth: Arc<Mouth>,
    pub requests: Arc<Requests>,
    pub guard: Arc<Guard>,
    pub ledger: Arc<Ledger>,
    pub orders: Arc<dyn Orders>,
}

/// What others may know of the ear.
#[derive(Default)]
struct Shown {
    /// Which program wrote the last sentence down.
    heard_by: Option<&'static str>,
    /// What the program for the screen saw last.
    screen: Option<(Screen, Instant)>,
}

/// The way to the ear, for everybody else.
#[derive(Clone)]
pub struct Way {
    to: UnboundedSender<Happened>,
    shown: Arc<Mutex<Shown>>,
    follow_up: u64,
}

impl Way {
    /// A request that was typed, or came from the window.
    pub fn ask(&self, text: &str, source: Source) {
        let _ = self.to.send(Happened::Ask(text.to_owned(), source, None));
    }

    /// A request from the owner's phone. Who asked is asked and answered there.
    pub fn ask_from(&self, text: &str, caller: Caller) {
        let _ = self
            .to
            .send(Happened::Ask(text.to_owned(), Source::Phone, Some(caller)));
    }

    fn shown(&self) -> MutexGuard<'_, Shown> {
        self.shown.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn heard_by(&self) -> Option<&'static str> {
        self.shown().heard_by
    }

    /// What was on the screen in the last moments.
    pub fn screen(&self) -> Option<Screen> {
        let shown = self.shown();
        let (screen, at) = shown.screen.as_ref()?;
        (at.elapsed() < SCREEN_HOLDS).then(|| screen.clone())
    }

    /// Seconds after an answer in which the owner needs no "Jarvis".
    pub fn follow_up(&self) -> u64 {
        self.follow_up
    }
}

/// Speech goes to the mouth, all the rest to the ear.
struct Switch {
    mouth: Arc<Mouth>,
    way: UnboundedSender<Happened>,
}

impl Hears for Switch {
    fn came(&self, role: Role) {
        if role == Role::Speaking {
            self.mouth.came();
        }
        let _ = self.way.send(Happened::Came(role));
    }

    fn left(&self, role: Role) {
        if role == Role::Speaking {
            self.mouth.left();
        }
        let _ = self.way.send(Happened::Left(role));
    }

    fn told(&self, role: Role, kind: &str, what: &Value) {
        // A broken loudspeaker is known by its name, whoever reports it.
        let of_speech = kind.starts_with("speaking_") || (kind == "hardware_error" && what["device"] == "tts");
        if of_speech {
            self.mouth.told(kind, what);
        } else {
            let _ = self.way.send(Happened::Told(role, kind.to_owned(), what.clone()));
        }
    }
}

pub struct Ear {
    parts: Parts,
    limits: Limits,
    news: UnboundedReceiver<Happened>,
    way: Way,
    /// The hearing program has the microphone since then.
    hearing: Option<Instant>,
    /// It was asked to listen before it was there.
    asked_early: Option<Instant>,
    /// That it is not there was told already.
    is_told: bool,
    /// The wake word goes on when the hearing is over, at the latest then.
    resume_at: Option<Instant>,
    /// The first part of a command, until when the second may come.
    began: Option<(String, Instant)>,
    /// "Jarvis …" was heard while JARVIS asked: its words decide.
    held: Option<Instant>,
    /// Commands that came while JARVIS was busy. One: a newer one takes its place.
    waiting: VecDeque<(String, Instant)>,
}

impl Ear {
    /// The ear, the way to it, and what the port of the voice programs is given.
    pub fn new(parts: Parts, settings: &Settings) -> (Self, Way, Arc<dyn Hears>) {
        let (to, news) = unbounded_channel();
        let limits = Limits::of(settings);
        let way = Way {
            to: to.clone(),
            shown: Arc::default(),
            follow_up: limits.follow_up,
        };
        let (speech, guard) = (to.clone(), Arc::downgrade(&parts.guard));
        parts.mouth.follow(move |on| {
            if let Some(guard) = guard.upgrade() {
                guard.gate.speaks(on);
            }
            let _ = speech.send(Happened::Speech(on));
        });
        let switch = Switch {
            mouth: parts.mouth.clone(),
            way: to,
        };
        let ear = Self {
            parts,
            limits,
            news,
            way: way.clone(),
            hearing: None,
            asked_early: None,
            is_told: false,
            resume_at: None,
            began: None,
            held: None,
            waiting: VecDeque::new(),
        };
        (ear, way, Arc::new(switch))
    }

    /// Listens until JARVIS stops.
    pub async fn listen(mut self, stop: Stop) {
        loop {
            let next = self.next_look();
            let look = async {
                match next {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                biased;
                () = stop.stopped() => return,
                news = self.news.recv() => match news {
                    Some(news) => self.take(news),
                    None => return,
                },
                () = look => self.look(),
            }
        }
    }

    fn take(&mut self, news: Happened) {
        match news {
            Happened::Came(Role::Hearing) => {
                if self.asked_early.take().is_some() {
                    self.tell_hearing();
                }
                self.is_told = false;
            }
            Happened::Left(Role::Hearing) if self.hearing.is_some() && self.asked_early.is_none() => {
                self.fault(Part::SttToBrain, "the hearing program went away while it listened");
                self.end_hearing();
                self.next_waiting();
            }
            Happened::Came(_) | Happened::Left(_) => {}
            Happened::Told(role, kind, what) => self.told(role, &kind, &what),
            Happened::Speech(true) => self.wake_word("pause", None),
            Happened::Speech(false) => {
                self.parts.requests.speech_ended();
                self.wake_word_on();
                self.next_waiting();
                self.idle();
            }
            Happened::Answered => {
                self.next_waiting();
                self.idle();
            }
            Happened::Ask(text, source, caller) => self.ask(text, source, caller),
        }
    }

    // ── Time ─────────────────────────────────────────────────────────────────

    fn next_look(&self) -> Option<Instant> {
        let stuck = self.hearing.map(|since| since + self.limits.listening);
        let early = self.asked_early.filter(|_| !self.is_told);
        let early = early.map(|since| since + self.limits.ready);
        [stuck, early, self.resume_at].into_iter().flatten().min()
    }

    fn look(&mut self) {
        let now = Instant::now();
        if self.resume_at.is_some_and(|at| at <= now) {
            self.resume_at = None;
            self.wake_word_on();
        }
        if let Some(since) = self.asked_early.filter(|_| !self.is_told)
            && now - since >= self.limits.ready
        {
            self.is_told = true;
            let ms = (now - since).as_millis();
            self.fault(Part::SttToBrain, &format!("not ready to listen after {ms} ms"));
            self.go_on_with_wake_word();
        }
        if self.hearing.is_some_and(|since| now - since >= self.limits.listening) {
            // The owner waited for this: it is a fault, and silence is none.
            self.fault(
                Part::SttToBrain,
                "listening timed out: STT sent no transcript and no \"no speech\"",
            );
            self.end_hearing();
            self.next_waiting();
        }
    }

    fn fault(&self, part: Part, why: &str) {
        self.note(part, false, why);
    }

    fn note(&self, pipeline: Part, ok: bool, cause: &str) {
        self.parts.ledger.note(Did {
            pipeline,
            ok,
            cause: first(cause, 200).to_owned(),
            correlation_id: None,
            at: now_ms() as i64,
            backup: false,
        });
    }

    // ── The microphone ───────────────────────────────────────────────────────

    fn wake_word(&self, action: &str, seconds: Option<u64>) {
        self.parts.line.order(Role::WakeWord, action, seconds);
    }

    /// The hearing program records now, and has not been forgotten there.
    fn is_hearing(&self) -> bool {
        self.hearing.is_some_and(|since| since.elapsed() < self.limits.session)
    }

    /// The wake word may listen again, unless the hearing records: both would
    /// hear the same sentence, and JARVIS would answer it twice.
    fn wake_word_on(&mut self) {
        match self.hearing.filter(|_| self.is_hearing()) {
            Some(since) => self.resume_at = Some(since + self.limits.session),
            None => self.wake_word("resume", None),
        }
    }

    /// For a while the wake-word program takes everything it hears.
    fn go_on_with_wake_word(&self) {
        self.wake_word("context_active", Some(REST.as_secs()));
    }

    fn tell_hearing(&self) -> bool {
        self.parts.line.send(Role::Hearing, &json!({"type": "listen_start"}))
    }

    fn hear(&mut self) {
        self.hearing = Some(Instant::now());
        if self.tell_hearing() {
            self.asked_early = None;
        } else {
            tracing::info!("the hearing program is not there yet; it listens as soon as it is");
            self.asked_early = Some(self.asked_early.unwrap_or_else(Instant::now));
            self.is_told = false;
            self.go_on_with_wake_word();
        }
    }

    fn end_hearing(&mut self) {
        self.hearing = None;
        self.asked_early = None;
        if self.parts.requests.states.now() == State::Listening {
            self.parts.requests.states.go(State::Idle);
        }
        self.wake_word("resume", None);
    }

    // ── What the programs tell ───────────────────────────────────────────────

    fn told(&mut self, role: Role, kind: &str, what: &Value) {
        match kind {
            "wake_word" => {
                self.note(Part::WakeToStt, true, "wake word detected");
                if what["detected"] == true {
                    let words = what["partial_command"].as_str().unwrap_or_default();
                    self.woken(what["has_command"] == true, words);
                }
            }
            "stt_result" => {
                let text = what["text"].as_str().unwrap_or_default();
                if !text.is_empty() {
                    self.note(Part::SttToBrain, true, "transcript produced");
                    // The wake-word program asks Google; the hearing program says when it does.
                    let by_google = role == Role::WakeWord || what["engine"] == "Google STT";
                    self.way.shown().heard_by = Some(if by_google { "Google STT" } else { "Whisper" });
                }
                self.heard(text, what["via"] == "follow_up");
            }
            "stt_no_speech" => {
                let why = what["reason"].as_str().unwrap_or("no_speech");
                tracing::info!("nothing was heard ({}); back to the wake word", first(why, 60));
                self.end_hearing();
                self.next_waiting();
            }
            "vision_frame" => {
                let mut shown = self.way.shown();
                let is_new = shown
                    .screen
                    .as_ref()
                    .is_none_or(|(_, at)| at.elapsed() >= BETWEEN_SCREENS);
                if is_new {
                    let word = |name: &str| what[name].as_str().unwrap_or_default().to_owned();
                    let screen = Screen {
                        window: word("active_window"),
                        text: word("ocr_text"),
                    };
                    shown.screen = Some((screen, Instant::now()));
                }
            }
            "speech_detected" => {
                if self.is_speaking() {
                    self.break_in();
                }
            }
            "hardware_error" => {
                let part = match role {
                    Role::Hearing => Part::SttToBrain,
                    Role::WakeWord => Part::WakeToStt,
                    _ => return,
                };
                let why = what["error"].as_str().filter(|why| !why.is_empty());
                let why = why.unwrap_or("the microphone cannot be used");
                self.fault(part, &format!("hardware_error: {}", first(why, 160)));
            }
            _ => tracing::debug!("{} said \"{}\"", role.name(), first(kind, 40)),
        }
    }

    fn is_speaking(&self) -> bool {
        self.parts.mouth.is_heard() || self.parts.requests.states.now() == State::Speaking
    }

    fn is_busy(&self) -> bool {
        matches!(
            self.parts.requests.states.now(),
            State::Planning | State::Executing | State::Observing | State::Reflecting | State::Repairing
        )
    }

    /// The owner speaks while JARVIS speaks or works: it stops.
    fn break_in(&mut self) {
        self.waiting.clear();
        self.parts.requests.interrupt("the owner spoke");
        self.wake_word("clear", None);
        self.wake_word("pause", None);
    }

    /// "Jarvis". `has_words`: more came with it, and follows as a sentence.
    fn woken(&mut self, has_words: bool, partial: &str) {
        if !has_words {
            let partial = input::normal(partial);
            if input::is_unfinished(&partial) {
                self.began = Some((partial, Instant::now() + REST));
                self.go_on_with_wake_word();
            }
        }
        let gate = &self.parts.guard.gate;
        if gate.hears_answer() {
            // The beginning of the answer, and no interruption.
            if !has_words {
                self.hear();
            }
            return;
        }
        if has_words && (gate.still_asking() || gate.just_approved()) {
            self.held = Some(Instant::now());
            return;
        }
        if self.is_speaking() || self.is_busy() {
            self.break_in();
            if !has_words {
                self.listen_now();
            }
            return;
        }
        self.wake_word("pause", None);
        if !has_words && self.hearing.is_none() {
            self.listen_now();
        }
    }

    fn listen_now(&mut self) {
        self.parts.requests.states.go(State::Listening);
        self.hear();
    }

    // ── A sentence ───────────────────────────────────────────────────────────

    fn heard(&mut self, text: &str, follow_up: bool) {
        (self.hearing, self.asked_early) = (None, None);
        if let Some(text) = self.sort_out(text, follow_up) {
            self.command(text);
        } else if self.parts.requests.states.now() == State::Listening {
            // Nothing came of it. JARVIS listens for its name again.
            self.parts.requests.states.go(State::Idle);
        }
    }

    /// The command in what was heard, or `None` when there is none, or when it
    /// is done with already.
    fn sort_out(&mut self, raw: &str, follow_up: bool) -> Option<String> {
        if raw.trim().is_empty() {
            return None;
        }
        // Before the echo: the question itself says "approve".
        let gate = &self.parts.guard.gate;
        if gate.heard(raw, follow_up) {
            self.wake_word("resume", None);
            return None;
        }
        let was_held = self.held.take().is_some_and(|at| at.elapsed() < WORDS_FOLLOW);
        if (was_held || gate.still_asking()) && question::heard(raw) == Heard::Yes {
            tracing::info!("a yes that is too early, or once more: it approves nothing and stops nothing");
            self.wake_word("resume", None);
            return None;
        }
        if was_held && (self.is_speaking() || self.is_busy()) {
            self.break_in();
        }
        let no = |ear: &Self, why: &str| {
            tracing::info!("\"{}\": {why}", first(raw, 60));
            ear.wake_word("resume", None);
            None
        };
        if follow_up && let Some(why) = input::not_for_me(raw) {
            return no(self, &why);
        }
        let mut text = input::normal(raw);
        if let Some((before, until)) = self.began.take()
            && Instant::now() <= until
        {
            text = input::joined(&before, &text);
        }
        if text.is_empty() {
            return no(self, "no words are left of it");
        }
        let is_fixed = || self.parts.requests.route(&text).is_some();
        let last = self.parts.mouth.last();
        if let Some(why) = last.and_then(|last| words::echo(&text, &last, is_fixed)) {
            return no(self, &format!("JARVIS heard itself ({why})"));
        }
        if let Some(answer) = self.parts.orders.heard(&text, !follow_up) {
            self.wake_word("resume", None);
            self.parts.mouth.speak(&answer, false);
            return None;
        }
        if !words::says_something(&text) {
            return no(self, "a single word that says nothing");
        }
        Some(text)
    }

    fn command(&mut self, text: String) {
        self.wake_word("resume", None);
        if self.is_speaking() {
            self.break_in();
        }
        if self.is_busy() {
            let route = self.parts.requests.route(&text);
            match route.map(|route| route.while_busy()) {
                Some(Busy::Ignore) => tracing::info!("small talk; the work goes on"),
                Some(Busy::Run) => self.ask(text, Source::Voice, None),
                None => {
                    self.waiting = VecDeque::from([(text, Instant::now())]);
                    self.parts.mouth.speak(ONE_MOMENT, false);
                }
            }
            return;
        }
        self.parts.requests.states.go(State::ProcessingStt);
        self.ask(text, Source::Voice, None);
    }

    fn ask(&self, text: String, source: Source, caller: Option<Caller>) {
        let (requests, way) = (self.parts.requests.clone(), self.way.to.clone());
        tokio::spawn(async move {
            requests.ask_for(&text, source, caller).await;
            let _ = way.send(Happened::Answered);
        });
    }

    /// The command that waited for the end of another one.
    fn next_waiting(&mut self) {
        if self.is_busy() || self.is_speaking() {
            return;
        }
        let Some((text, since)) = self.waiting.pop_front() else {
            return;
        };
        if since.elapsed() > self.limits.waits {
            self.parts.mouth.speak(TOO_LATE, false);
            return;
        }
        self.parts.requests.states.go(State::ProcessingStt);
        self.ask(text, Source::Voice, None);
    }

    /// Nothing is said and nothing is worked on: for a while the owner needs no "Jarvis".
    fn idle(&mut self) {
        let states = &self.parts.requests.states;
        if states.now() == State::Interrupted {
            states.reset();
        }
        if states.now() != State::Idle || self.parts.mouth.is_speaking() || self.parts.mouth.is_heard() {
            return;
        }
        self.wake_word_on();
        if self.limits.follow_up > 0 && !self.is_hearing() {
            self.wake_word("context_active", Some(self.limits.follow_up));
        }
    }
}
