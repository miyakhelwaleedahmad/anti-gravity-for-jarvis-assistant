//! What JARVIS says, one after another, until each is over
//! (`bridge/nodeBridge.ts`, `core/conversationBus.ts`). The speaking program
//! says what became of it: sent is not spoken.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use jarvis_base::hits;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_base::text::first;
use jarvis_base::time::now_ms;
use jarvis_core::request::around::Voice;
use jarvis_core::say::spoken::plain;
use jarvis_health::ledger::{Did, Ledger, Part};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::line::{Line, Role};
use crate::online::Online;
use crate::words::{Last, time_to_say};

/// So many sentences wait for a speaking program that is away.
const WAITING: usize = 3;
/// The same sentence twice within this time is said once.
const TWICE: Duration = Duration::from_secs(2);
/// Speech that does not end is given up, but never before this.
const USUAL_LIMIT: u64 = 12_000;
const LONGEST: Duration = Duration::from_secs(120);
const SPARE: Duration = Duration::from_secs(3);
const STOPPED: usize = 32;
/// A sound that nobody fetched is of an earlier run.
const OLD_SOUND: Duration = Duration::from_secs(10 * 60);

/// What became of the last words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub outcome: String,
    pub detail: String,
    pub at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
}

/// Failures of the speech itself. That the owner stopped it is none, and a
/// program that is away is shown as that.
fn is_failure(outcome: &str) -> bool {
    ["synthesis_failed", "no_audio_device", "playback_failed", "timed_out"].contains(&outcome)
}

struct Said {
    text: String,
    sent: Instant,
}

#[derive(Default)]
struct State {
    /// For a speaking program that is away.
    waiting: Vec<String>,
    /// Sent, and not over.
    on_the_way: Vec<String>,
    /// Stopped while they were on the way: their end still comes.
    stopped: VecDeque<String>,
    counted: u64,
    last: Option<Said>,
    /// Said once more, the last sentence would be a mistake.
    is_fresh: bool,
    began: Option<Instant>,
    ended: Option<Instant>,
    /// The loudspeaker is on.
    is_heard: bool,
    /// Something was sent, and nobody said yet that all of it is over.
    is_open: bool,
    /// How long what is on the way takes.
    expected: Duration,
    /// Given up then.
    until: Option<Instant>,
    outcome: Option<Outcome>,
    /// Waiting for its sound from the internet, in order.
    to_make: VecDeque<(String, String)>,
    is_making: bool,
    /// Ends the making.
    stop: Stop,
}

type Follower = Arc<dyn Fn(bool) + Send + Sync>;

pub struct Mouth {
    me: Weak<Self>,
    line: Arc<Line>,
    online: Option<Online>,
    ledger: Arc<Ledger>,
    state: Mutex<State>,
    /// Told when speech begins (`true`) and when everything was said.
    followers: Mutex<Vec<Follower>>,
    console: Box<dyn Fn(&str) + Send + Sync>,
    limit: Duration,
    sounds: PathBuf,
    news: Notify,
}

impl Mouth {
    /// `console`: where the whole of an answer is written.
    pub fn new(
        line: Arc<Line>,
        online: Option<Online>,
        ledger: Arc<Ledger>,
        settings: &Settings,
        console: impl Fn(&str) + Send + Sync + 'static,
    ) -> Arc<Self> {
        let limit = settings.whole("JARVIS_SPEAKING_WATCHDOG_MS", USUAL_LIMIT, 100, 600_000);
        let sounds = std::env::temp_dir().join("jarvis-gemini-tts");
        clear(&sounds);
        Arc::new_cyclic(|me| Self {
            me: me.clone(),
            line,
            online,
            ledger,
            state: Mutex::default(),
            followers: Mutex::default(),
            console: Box::new(console),
            limit: Duration::from_millis(limit),
            sounds,
            news: Notify::new(),
        })
    }

    pub fn follow(&self, who: impl Fn(bool) + Send + Sync + 'static) {
        let mut followers = self.followers.lock().unwrap_or_else(PoisonError::into_inner);
        followers.push(Arc::new(who));
    }

    fn tell(&self, speaks: bool) {
        let followers = self.followers.lock().unwrap_or_else(PoisonError::into_inner).clone();
        for follower in followers {
            follower(speaks);
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The loudspeaker is on.
    pub fn is_heard(&self) -> bool {
        self.lock().is_heard
    }

    /// Something is being said, or will be in a moment.
    pub fn is_open(&self) -> bool {
        self.lock().is_open
    }

    /// The last words, to know them when they come back through the microphone.
    pub fn last(&self) -> Option<Last> {
        let state = self.lock();
        let last = state.last.as_ref()?;
        let since = state.ended.map_or(last.sent, |ended| ended.max(last.sent));
        Some(Last {
            text: last.text.clone(),
            ago: since.elapsed(),
            began: state.began.map(|began| began.elapsed()),
        })
    }

    pub fn outcome(&self) -> Option<Outcome> {
        self.lock().outcome.clone()
    }

    pub fn online(&self) -> Option<&Online> {
        self.online.as_ref()
    }

    /// How long speech may take now before it is given up.
    fn allowed(&self, state: &State) -> Duration {
        if state.expected.is_zero() {
            return self.limit;
        }
        (state.expected + SPARE).max(self.limit).min(LONGEST)
    }

    /// Counts the time for what is on the way from now on.
    fn wait_for_it(&self, state: &mut State) {
        state.until = state.is_open.then(|| Instant::now() + self.allowed(state));
        self.news.notify_one();
    }

    fn expect(&self, more: Duration) {
        let mut state = self.lock();
        state.expected = (state.expected + more).min(LONGEST);
        self.wait_for_it(&mut state);
    }

    fn note(&self, state: &mut State, outcome: &str, detail: &str, engine: &str) {
        if outcome == "interrupted" {
            return;
        }
        let engine = first(engine, 40);
        state.outcome = Some(Outcome {
            outcome: outcome.to_owned(),
            detail: first(detail, 200).to_owned(),
            at: now_ms() as i64,
            engine: (!engine.is_empty()).then(|| engine.to_owned()),
        });
        let ok = outcome == "played";
        if !ok && !is_failure(outcome) {
            return;
        }
        let more = |text: &str, how: fn(&str) -> String| if text.is_empty() { String::new() } else { how(text) };
        let cause = if ok {
            format!("played{}", more(engine, |engine| format!(" ({engine})")))
        } else {
            format!("{outcome}{}", more(first(detail, 120), |detail| format!(": {detail}")))
        };
        self.ledger.note(Did {
            pipeline: Part::BrainToTts,
            ok,
            cause,
            correlation_id: None,
            at: now_ms() as i64,
            backup: false,
        });
    }

    /// Says a sentence after the ones before it. `again`: also when it was just
    /// said, as a question that comes a second time.
    pub fn speak(&self, text: &str, again: bool) {
        let text = plain(text);
        if text.is_empty() {
            return;
        }
        let mut state = self.lock();
        let same = state.is_fresh && state.last.as_ref().is_some_and(|last| last.text == text);
        if same && !again && state.last.as_ref().is_some_and(|last| last.sent.elapsed() < TWICE) {
            tracing::debug!("the same sentence twice: said once");
            return;
        }
        state.last = Some(Said {
            text: text.clone(),
            sent: Instant::now(),
        });
        state.is_fresh = true;
        if !self.line.is_here(Role::Speaking) {
            // Asked three times before the voice is there, it is answered once.
            state.waiting.retain(|before| *before != text);
            if state.waiting.len() >= WAITING {
                state.waiting.remove(1); // the first and the newest are worth more
            }
            state.waiting.push(text);
            tracing::warn!("the speaking program is not there; the words wait for it");
            self.note(
                &mut state,
                "not_connected",
                "tts.py is not connected; the reply is queued",
                "",
            );
            let is_over = state.on_the_way.is_empty();
            drop(state);
            if is_over {
                self.close();
            }
            return;
        }
        state.expected = (state.expected + time_to_say(&text)).min(LONGEST);
        self.hand_on(state, text);
    }

    fn hand_on(&self, mut state: MutexGuard<'_, State>, text: String) {
        state.counted += 1;
        let id = format!("tts-{}", state.counted);
        state.on_the_way.push(id.clone());
        state.is_open = true;
        let is_made = self.online.as_ref().is_some_and(|online| !online.may_take().is_zero());
        // One that waits for its sound is not overtaken.
        if !is_made && !state.is_making {
            self.send(&text, &id, None);
            self.wait_for_it(&mut state);
            return;
        }
        state.to_make.push_back((id, text));
        self.wait_for_it(&mut state);
        if !state.is_making
            && let Some(me) = self.me.upgrade()
        {
            state.is_making = true;
            tokio::spawn(async move { me.make().await });
        }
    }

    fn send(&self, text: &str, id: &str, sound: Option<(&Path, &str)>) {
        let mut what = json!({"type": "tts", "payload": {"text": text, "id": id}});
        if let Some((file, engine)) = sound {
            what["payload"]["audio"] = file.to_string_lossy().into();
            what["payload"]["engine"] = engine.into();
        }
        self.line.send(Role::Speaking, &what);
    }

    /// Makes the sounds of the waiting sentences, one after another.
    async fn make(&self) {
        loop {
            let (id, text, stop) = {
                let mut state = self.lock();
                let Some((id, text)) = state.to_make.pop_front() else {
                    state.is_making = false;
                    return;
                };
                (id, text, state.stop.clone())
            };
            let Some(online) = &self.online else { continue };
            let mut sound = None;
            let may_take = online.may_take();
            if !may_take.is_zero() {
                self.expect(may_take); // making is not speaking
                if let Some(made) = online.make(&text, &stop).await {
                    let number = id.trim_start_matches("tts-");
                    let file = self.sounds.join(format!("tts-{}-{number}.wav", std::process::id()));
                    let (folder, to) = (self.sounds.clone(), file.clone());
                    let written = tokio::task::spawn_blocking(move || {
                        std::fs::create_dir_all(folder)?;
                        std::fs::write(to, made.wav)
                    });
                    match written.await {
                        Ok(Ok(())) => sound = Some((file, made.engine)),
                        _ => tracing::warn!("the sound could not be saved; the usual voice speaks"),
                    }
                }
            }
            let state = self.lock();
            let is_wanted = state.on_the_way.contains(&id) && self.line.is_here(Role::Speaking);
            if is_wanted {
                self.send(
                    &text,
                    &id,
                    sound.as_ref().map(|(file, engine)| (file.as_path(), *engine)),
                );
            } else if let Some((file, _)) = sound {
                let _ = std::fs::remove_file(file);
            }
        }
    }

    // ── What the speaking program reports ────────────────────────────────────

    /// It is there. What waited for it is said now.
    pub fn came(&self) {
        let waiting = {
            let mut state = self.lock();
            state.outcome = None;
            std::mem::take(&mut state.waiting)
        };
        for text in waiting {
            let mut state = self.lock();
            state.expected = (state.expected + time_to_say(&text)).min(LONGEST);
            self.hand_on(state, text);
        }
    }

    pub fn left(&self) {
        let mut state = self.lock();
        if !state.is_open {
            return;
        }
        state.on_the_way.clear();
        self.note(
            &mut state,
            "not_connected",
            "tts.py disconnected before the reply ended",
            "",
        );
        drop(state);
        self.close();
    }

    pub fn told(&self, kind: &str, what: &Value) {
        match kind {
            "speaking_start" => {
                let mut state = self.lock();
                (state.is_heard, state.is_open) = (true, true);
                state.began = Some(Instant::now());
                // The making of the sound is not a part of the speech.
                self.wait_for_it(&mut state);
                drop(state);
                self.tell(true);
            }
            "speaking_delay" => {
                let more = what["extra_ms"].as_f64().filter(|ms| *ms > 0.0);
                if let Some(more) = more {
                    self.expect(Duration::from_millis(more.min(30_000.0) as u64));
                }
            }
            "speaking_end" => self.ended(what),
            "hardware_error" => {
                let why = what["error"].as_str().filter(|why| !why.is_empty());
                let why = why.unwrap_or("audio output device unavailable");
                self.note(&mut self.lock(), "no_audio_device", why, "");
            }
            _ => {}
        }
    }

    fn ended(&self, what: &Value) {
        let mut state = self.lock();
        if let Some(ids) = what["ids"].as_array() {
            let ids: Vec<&str> = ids.iter().filter_map(Value::as_str).collect();
            let before = state.on_the_way.len();
            state.on_the_way.retain(|id| !ids.contains(&id.as_str()));
            if state.on_the_way.len() == before {
                let was_stopped = !ids.is_empty() && ids.iter().all(|id| state.stopped.iter().any(|s| s == id));
                state.stopped.retain(|id| !ids.contains(&id.as_str()));
                let is_over = was_stopped && state.on_the_way.is_empty();
                drop(state);
                // Too late or a second time: it says nothing about a newer one.
                if is_over {
                    self.close();
                }
                return;
            }
        } else {
            state.on_the_way.clear();
        }
        let text = |name: &str| what[name].as_str().unwrap_or_default();
        if !text("outcome").is_empty() {
            self.note(&mut state, text("outcome"), text("detail"), text("engine"));
        }
        let is_over = state.on_the_way.is_empty();
        drop(state);
        if is_over {
            self.close();
        }
    }

    /// Nothing is said any more.
    fn close(&self) {
        let mut state = self.lock();
        (state.is_heard, state.ended, state.is_fresh) = (false, Some(Instant::now()), false);
        (state.is_open, state.expected, state.until) = (false, Duration::ZERO, None);
        drop(state);
        self.tell(false);
    }

    /// Gives up speech that does not end, until JARVIS stops.
    pub async fn keep(&self, stop: &Stop) {
        loop {
            let until = self.lock().until;
            let wait = async {
                match until {
                    Some(until) => tokio::time::sleep_until(until).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                () = stop.stopped() => return,
                () = self.news.notified() => continue,
                () = wait => {}
            }
            let mut state = self.lock();
            if state.until.is_none_or(|until| until > Instant::now()) {
                continue;
            }
            tracing::warn!("the speaking program did not say that it is ready; JARVIS listens again");
            if !state.on_the_way.is_empty() {
                state.on_the_way.clear();
                state.to_make.clear();
                self.note(
                    &mut state,
                    "timed_out",
                    "no speaking_end within the speaking watchdog",
                    "",
                );
            }
            drop(state);
            self.close();
        }
    }
}

impl Voice for Mouth {
    fn say(&self, text: &str) {
        self.speak(text, false);
    }

    fn show(&self, text: &str) {
        (self.console)(text);
    }

    fn hush(&self) {
        let mut state = self.lock();
        state.waiting.clear();
        state.to_make.clear();
        std::mem::take(&mut state.stop).stop("not wanted any more");
        (state.is_fresh, state.expected) = (false, Duration::ZERO);
        if !state.on_the_way.is_empty() {
            let ids = std::mem::take(&mut state.on_the_way);
            state.stopped.extend(ids);
            let many = state.stopped.len().saturating_sub(STOPPED);
            state.stopped.drain(..many);
            self.note(&mut state, "cancelled", "stopped before it finished", "");
        }
        self.wait_for_it(&mut state);
        drop(state);
        self.line.order(Role::Speaking, "stop", None);
    }

    fn is_speaking(&self) -> bool {
        !self.lock().on_the_way.is_empty()
    }
}

/// Sounds of an earlier run that were never played.
fn clear(folder: &Path) {
    let Ok(files) = std::fs::read_dir(folder) else {
        return;
    };
    for file in files.flatten() {
        let is_ours = hits!(r"^tts-\d+-\d+\.wav$", &file.file_name().to_string_lossy());
        let age = file.metadata().and_then(|about| about.modified()).ok();
        let is_old = age.is_some_and(|at| at.elapsed().is_ok_and(|age| age > OLD_SOUND));
        if is_ours && is_old {
            let _ = std::fs::remove_file(file.path());
        }
    }
}
