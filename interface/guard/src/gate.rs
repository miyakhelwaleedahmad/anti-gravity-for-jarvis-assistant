//! Asking the owner, and waiting for the answer (`security/approvalGate.ts`).
//!
//! Only an answer to the question on display counts:
//! - typed: APPROVE, YES or CONFIRM; for level 4 only `APPROVE <code>`;
//! - spoken: "approve", "confirm" or "yes" within 20 seconds after JARVIS has
//!   finished asking, and never above the owner's limit for the voice.
//!
//! Anything else, silence, or no way to answer is a no. One question is on
//! display at a time. Answers come in through `typed`, `heard` and `phoned` and
//! no other way: nothing that a page, a tool or a model says can reach them.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_base::numbers::number;
use jarvis_base::pattern;
use jarvis_base::secrets::redact;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_base::text::first;
use jarvis_base::time::now_ms;
use tokio::sync::oneshot;
use tokio::time::Instant;

use crate::audit::Audit;
use crate::question::{Caller, Heard, Question, Source, VoiceLimit, heard};
use crate::remote::FINGER_FROM;

/// From when JARVIS has finished asking.
const VOICE_ANSWER: Duration = Duration::from_secs(20);
/// The phone may have to be taken out of a pocket first.
const PHONE_ANSWER: Duration = Duration::from_secs(120);
/// JARVIS's own voice can still reach the microphone just after it stops.
const ECHO: Duration = Duration::from_millis(300);
/// Nothing said the question by then: no loudspeaker is connected.
const SPEECH_STARTS: Duration = Duration::from_secs(10);
/// The longest JARVIS waits for its own voice to finish asking.
const SPEECH_ENDS: Duration = Duration::from_secs(90);
/// Asked while JARVIS was speaking, all of it ends at once. If the voice starts
/// again within this time, the question was said apart.
const QUEUE_ENDS: Duration = Duration::from_secs(1);
const LOOK: Duration = Duration::from_millis(100);
const KEPT: usize = 50;
/// Milliseconds after a yes in which "Jarvis, approve" is that yes once more.
const ONCE_MORE: u64 = 10_000;
const USUAL_GRACE: Duration = Duration::from_millis(1_500);

/// Where questions are shown and said.
pub trait Front: Send + Sync {
    /// On the console.
    fn show(&self, text: &str);
    /// Aloud, also when the same was said before.
    fn say(&self, text: &str);
    /// JARVIS has finished asking and listens, for this long.
    fn listening(&self, _for: Duration) {}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decider {
    Console,
    Voice,
    /// The owner's paired phone.
    Phone,
    /// The owner's yes to the call this belongs to.
    Scope,
    Timeout,
    Unavailable,
    Cancelled,
}

impl Decider {
    pub fn word(self) -> &'static str {
        match self {
            Self::Console => "console",
            Self::Voice => "voice",
            Self::Phone => "phone",
            Self::Scope => "scope",
            Self::Timeout => "timeout",
            Self::Unavailable => "unavailable",
            Self::Cancelled => "cancelled",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decided {
    pub question: String,
    pub tool: Option<String>,
    pub action: String,
    pub target: String,
    pub risk: u8,
    pub approved: bool,
    pub by: Decider,
    /// As it was given, at most 40 signs, without keys.
    pub answer: Option<String>,
    /// For `Scope`: the question whose yes covered this one.
    pub part_of: Option<String>,
    /// The agents' task it was asked for.
    pub root_task: Option<String>,
    /// Milliseconds since 1970.
    pub at: u64,
}

/// An answer from the owner's paired phone, after the door has checked the phone
/// and its signature (`crate::remote`).
#[derive(Clone, Copy, Debug)]
pub struct Phoned<'a> {
    pub question: &'a str,
    /// `Question::seal`, as the phone was given it.
    pub seal: &'a [u8],
    pub from: &'a Caller,
    pub words: &'a str,
    /// The owner's fingerprint or face was asked for this very seal, and it holds.
    pub finger: bool,
}

enum Answer {
    Typed(String),
    Spoken(String),
    Phoned(String),
}

struct Pending {
    question: Question,
    typed_too: bool,
    aloud: bool,
    /// Spoken answers count between these; nothing while JARVIS still asks.
    listening: Option<(Instant, Instant)>,
    typed_from: Instant,
    told_voice_cannot: bool,
    answer: Option<oneshot::Sender<Answer>>,
}

impl Pending {
    /// Until when this phone may answer. `None`: it was not asked from there, or it is too late.
    fn may_answer(&self, caller: &Caller, now: Instant) -> Option<Instant> {
        let (_, until) = self.listening?;
        let is_open = self.answer.is_some() && now < until;
        (is_open && self.question.caller.as_ref() == Some(caller)).then_some(until)
    }
}

#[derive(Clone, Copy, Default)]
struct Speech {
    started: Option<Instant>,
    ended: Option<Instant>,
}

impl Speech {
    fn is_on(self) -> bool {
        self.started.is_some_and(|s| self.ended.is_none_or(|e| s > e))
    }
}

#[derive(Default)]
struct Inner {
    pending: Option<Pending>,
    withdrawn: Option<Instant>,
    speech: Speech,
    decisions: VecDeque<Decided>,
    console: bool,
    phone: bool,
}

pub struct Gate {
    inner: Mutex<Inner>,
    /// One question at a time; the others wait in their order.
    turn: tokio::sync::Mutex<()>,
    front: Arc<dyn Front>,
    audit: Arc<Audit>,
    voice: VoiceLimit,
    typed_answer: Duration,
    grace: Duration,
}

fn whole_ms(settings: &Settings, name: &str) -> Option<f64> {
    settings.text(name).map(number).filter(|n| n.is_finite())
}

/// Lets `Pending` go when the asking ends, however it ends.
struct Display<'g>(&'g Gate);

impl Drop for Display<'_> {
    fn drop(&mut self) {
        let mut inner = self.0.lock();
        // Still there: nobody answered, the call was stopped.
        if inner.pending.take().is_some_and(|p| p.answer.is_some()) {
            inner.withdrawn = Some(Instant::now());
        }
    }
}

impl Gate {
    pub fn new(front: Arc<dyn Front>, audit: Arc<Audit>, settings: &Settings) -> Self {
        let seconds = whole_ms(settings, "JARVIS_APPROVAL_TIMEOUT_S").map_or(30.0, |n| n.round().clamp(10.0, 120.0));
        let grace = whole_ms(settings, "JARVIS_APPROVAL_GRACE_MS").filter(|n| (0.0..=60_000.0).contains(n));
        Self {
            inner: Mutex::default(),
            turn: tokio::sync::Mutex::new(()),
            front,
            audit,
            voice: VoiceLimit::of(settings),
            typed_answer: Duration::from_secs_f64(seconds),
            grace: grace.map_or(USUAL_GRACE, |ms| Duration::from_secs_f64(ms / 1000.0)),
        }
    }

    /// Nothing in here can break half-way, so a lock that broke is still good.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The highest risk a spoken yes may approve.
    pub fn voice_limit(&self) -> VoiceLimit {
        self.voice
    }

    /// There is a console that hands its lines to `typed`.
    pub fn has_console(&self, yes: bool) {
        self.lock().console = yes;
    }

    /// The owner's paired phone may answer: `phoned`.
    pub fn has_phone(&self, yes: bool) {
        self.lock().phone = yes;
    }

    /// The question that waits for an answer from this phone, and for how many milliseconds.
    pub fn asked_of(&self, caller: &Caller) -> Option<(Question, u64)> {
        let now = Instant::now();
        let inner = self.lock();
        let p = inner.pending.as_ref().filter(|_| inner.phone)?;
        let until = p.may_answer(caller, now)?;
        Some((p.question.clone(), (until - now).as_millis() as u64))
    }

    /// An answer from the owner's paired phone. It counts for the one question it
    /// was given for, from the phone, the session and the user that asked, in
    /// time and once. The words are those of the console; level 4 needs its code
    /// here, too.
    ///
    /// # Errors
    /// Why it does not count. The question stays open then.
    pub fn phoned(&self, reply: &Phoned<'_>) -> Result<(), &'static str> {
        const GONE: &str = "This question is not open any more, or it was asked somewhere else.";
        let now = Instant::now();
        let mut inner = self.lock();
        let may = inner.phone;
        let p = inner
            .pending
            .as_mut()
            .filter(|p| may && p.question.id == reply.question);
        let p = p.filter(|p| p.may_answer(reply.from, now).is_some()).ok_or(GONE)?;
        if p.question.seal() != *reply.seal {
            return Err("This answer was given for something else.");
        }
        if p.question.risk >= FINGER_FROM && !reply.finger && p.question.is_approved_by(reply.words) {
            return Err("This needs your fingerprint or face.");
        }
        let answer = p.answer.take().ok_or(GONE)?;
        answer.send(Answer::Phoned(reply.words.to_owned())).map_err(|_| GONE)
    }

    /// JARVIS's voice started or stopped speaking.
    pub fn speaks(&self, on: bool) {
        let now = Some(Instant::now());
        let speech = &mut self.lock().speech;
        if on {
            speech.started = now;
        } else {
            speech.ended = now;
        }
    }

    /// The question that waits for an answer, in a few words.
    pub fn waiting(&self) -> Option<String> {
        let inner = self.lock();
        let q = &inner.pending.as_ref()?.question;
        Some(format!("{} — {} (level {})", q.action, q.target, q.risk))
    }

    /// The question itself, for the window. Its code is not told.
    pub fn asked(&self) -> Option<Question> {
        self.lock().pending.as_ref().map(|pending| pending.question.clone())
    }

    /// The latest decisions, the oldest first.
    pub fn decisions(&self, most: usize) -> Vec<Decided> {
        let inner = self.lock();
        let left_out = inner.decisions.len().saturating_sub(most);
        inner.decisions.iter().skip(left_out).cloned().collect()
    }

    /// The question is on display, and no spoken answer counts yet: JARVIS is still asking.
    pub fn still_asking(&self) -> bool {
        let now = Instant::now();
        self.lock()
            .pending
            .as_ref()
            .is_some_and(|p| p.aloud && p.listening.is_none_or(|(from, _)| now < from))
    }

    /// A spoken answer counts now, or in a moment.
    pub fn hears_answer(&self) -> bool {
        let now = Instant::now();
        let inner = self.lock();
        let p = inner.pending.as_ref().filter(|p| p.aloud);
        p.and_then(|p| p.listening).is_some_and(|(_, until)| now <= until)
    }

    /// The owner said yes just now: said once more, it is that yes again.
    pub fn just_approved(&self) -> bool {
        let last = self.decisions(1).pop();
        last.is_some_and(|last| last.approved && now_ms().saturating_sub(last.at) <= ONCE_MORE)
    }

    /// A line of the console. True when it was taken as the answer; it must then
    /// not run as a command.
    pub fn typed(&self, line: &str) -> bool {
        let now = Instant::now();
        let mut inner = self.lock();
        let Some(p) = inner.pending.as_mut().filter(|p| p.typed_too && p.answer.is_some()) else {
            return false;
        };
        if p.listening.is_some_and(|(_, until)| now > until) {
            return false;
        }
        if now < p.typed_from {
            tracing::info!(
                "\"{}\" was typed as the question appeared; it is not taken as the answer. Answer again.",
                first(line, 20)
            );
            return true;
        }
        if let Some(answer) = p.answer.take() {
            let _ = answer.send(Answer::Typed(line.to_owned()));
        }
        true
    }

    /// Something that was heard. True when it was taken as the answer; it must
    /// then not run as a command. `follow_up`: heard without "Jarvis", so it may
    /// be anybody in the room.
    pub fn heard(&self, text: &str, follow_up: bool) -> bool {
        pattern!(NO_WORDS, r"[^a-z0-9\s]", "g");
        pattern!(SPACE, r"\s+", "g");
        let words = |text: &str| {
            SPACE
                .replace(&NO_WORDS.replace(&text.to_lowercase(), " "), " ")
                .trim()
                .to_owned()
        };
        let kind = heard(text);
        let now = Instant::now();
        let mut inner = self.lock();
        let speech = inner.speech;
        let Some(p) = inner.pending.as_mut().filter(|p| p.aloud && p.answer.is_some()) else {
            if kind == Heard::Yes {
                tracing::info!(
                    "\"{}\" was heard and no question is open: it approves nothing.",
                    first(text, 60)
                );
            }
            return false;
        };
        // While JARVIS speaks, and just after it, the microphone hears JARVIS.
        let echo = speech.is_on() || speech.ended.is_some_and(|e| now < e + ECHO);
        if echo || !p.listening.is_some_and(|(from, until)| (from..=until).contains(&now)) {
            return false;
        }
        if kind == Heard::Other {
            let said = words(text);
            if !said.is_empty() && words(&p.question.said(self.voice)).contains(&said) {
                return false; // the question, heard back
            }
            if follow_up {
                tracing::info!(
                    "\"{}\" was heard without \"Jarvis\": not an answer, ignored.",
                    first(text, 60)
                );
                return true;
            }
        }
        if kind == Heard::Yes && !self.voice.may_approve(&p.question) {
            // Heard, and not enough. The question stays open for a typed answer.
            if !std::mem::replace(&mut p.told_voice_cannot, true) {
                let how = if p.question.is_strong() {
                    "the code shown"
                } else {
                    "approve"
                };
                self.front.say(&format!(
                    "Voice cannot approve this one, sir. Type {how} in the console."
                ));
            }
            return true;
        }
        if let Some(answer) = p.answer.take() {
            let _ = answer.send(Answer::Spoken(text.to_owned()));
        }
        // What is no answer is a no here, and still runs as a command.
        kind != Heard::Other
    }

    /// Asks the owner and waits. Everything but a clear yes in time is a no.
    pub async fn ask(&self, question: Question, stop: &Stop) -> Decided {
        let told = question.clone();
        let result = stop
            .unless(async {
                let _turn = self.turn.lock().await;
                self.ask_now(question).await
            })
            .await;
        match result {
            // A yes that comes just as its call is stopped approves nothing.
            Ok((approved, by, answer)) if !(approved && stop.is_stopped()) => {
                self.record(&told, approved, by, answer.as_deref(), None)
            }
            _ => self.record(&told, false, Decider::Cancelled, None, None),
        }
    }

    /// A question that the owner's yes to `part_of` answered already.
    pub(crate) fn covered(&self, question: &Question, part_of: Option<&str>) -> Decided {
        self.record(question, true, Decider::Scope, None, part_of)
    }

    async fn ask_now(&self, question: Question) -> (bool, Decider, Option<String>) {
        let asked = question.clone();
        let aloud = question.source == Source::Voice;
        let from_phone = question.caller.is_some();
        let limit = if aloud && !question.is_strong() {
            VOICE_ANSWER
        } else if from_phone {
            PHONE_ANSWER
        } else {
            self.typed_answer
        };
        self.audit.asked(&question);
        self.front.show(&question.shown(limit.as_secs(), self.voice));

        let start = Instant::now();
        let (send, mut answer) = oneshot::channel();
        let (after_withdrawal, can_answer, queued) = {
            let mut inner = self.lock();
            // A "yes" typed for a question that was just withdrawn must not
            // approve the next one, and the time to answer grows by as much.
            let after = inner
                .withdrawn
                .map_or(Duration::ZERO, |w| (w + self.grace).saturating_duration_since(start));
            // A question from background work, or from the phone, can turn up while
            // somebody types something else at the PC.
            let grace = if question.goal.is_some() || question.source == Source::Phone {
                self.grace.max(after)
            } else {
                after
            };
            let console = inner.console;
            inner.pending = Some(Pending {
                question,
                typed_too: console,
                aloud,
                listening: (!aloud).then_some((start, start + limit + after)),
                typed_from: start + grace,
                told_voice_cannot: false,
                answer: Some(send),
            });
            (after, console || inner.phone && from_phone, inner.speech.is_on())
        };
        let display = Display(self);
        if !aloud && !can_answer {
            self.front
                .show("  No console, phone or voice to answer on: the answer is no.");
            self.lock().pending.take();
            return (false, Decider::Unavailable, None);
        }
        if aloud {
            self.front.say(&asked.said(self.voice));
        }

        let mut saying = Saying {
            start,
            queued,
            late: false,
            waits: aloud,
        };
        let got = loop {
            tokio::select! {
                biased;
                got = &mut answer => break got.ok(),
                () = tokio::time::sleep(LOOK) => {}
            }
            let now = Instant::now();
            let mut inner = self.lock();
            let speech = inner.speech;
            let Some(p) = inner.pending.as_mut() else { break None };
            match saying.look(now, speech) {
                Look::Nothing => {}
                Look::StillAsking => p.listening = None,
                Look::Listen => {
                    let from = speech.ended.map_or(now, |e| now.max(e + ECHO));
                    p.listening = Some((from, from + limit + after_withdrawal));
                    drop(inner);
                    self.front.listening(limit + after_withdrawal);
                    continue;
                }
            }
            if p.listening.is_some_and(|(_, until)| now >= until) {
                p.answer = None; // too late: this is no withdrawal
                break None;
            }
        };
        drop(display);
        match got {
            None => {
                self.front.show("  No answer in time: the answer is no.");
                (false, Decider::Timeout, None)
            }
            Some(Answer::Typed(line)) => (asked.is_approved_by(&line), Decider::Console, Some(line)),
            Some(Answer::Phoned(words)) => (asked.is_approved_by(&words), Decider::Phone, Some(words)),
            Some(Answer::Spoken(text)) => {
                let yes = self.voice.may_approve(&asked) && heard(&text) == Heard::Yes;
                (yes, Decider::Voice, Some(text))
            }
        }
    }

    fn record(
        &self,
        q: &Question,
        approved: bool,
        by: Decider,
        answer: Option<&str>,
        part_of: Option<&str>,
    ) -> Decided {
        let decided = Decided {
            question: q.id.clone(),
            tool: q.tool.clone(),
            action: q.action.clone(),
            target: q.target.clone(),
            risk: q.risk,
            approved,
            by,
            answer: answer.map(|a| first(&redact(a), 40).to_owned()),
            part_of: part_of.map(str::to_owned),
            root_task: q.agent_ids.as_ref().map(|ids| ids.root_task.clone()),
            at: now_ms(),
        };
        tracing::info!(
            "{}: {} ({}).",
            q.action,
            if approved { "approved" } else { "not approved" },
            by.word()
        );
        self.audit.decided(q, &decided);
        let mut inner = self.lock();
        inner.decisions.push_back(decided.clone());
        if inner.decisions.len() > KEPT {
            inner.decisions.pop_front();
        }
        decided
    }
}

enum Look {
    Nothing,
    /// The question is being said after all: no answer counts yet.
    StillAsking,
    /// It has been said, or nothing is there to say it.
    Listen,
}

/// Follows JARVIS's own voice saying the question.
struct Saying {
    start: Instant,
    /// JARVIS was speaking already when it was asked.
    queued: bool,
    /// Nothing had said it in time, and now something does.
    late: bool,
    waits: bool,
}

impl Saying {
    fn look(&mut self, now: Instant, speech: Speech) -> Look {
        let started = speech.started.is_some_and(|s| s >= self.start);
        let over = now - self.start >= SPEECH_ENDS;
        if self.waits {
            let ended = speech.ended.filter(|e| *e > self.start);
            let quiet_since = ended.unwrap_or(self.start);
            let said = if speech.is_on() {
                over
            } else if started {
                true
            } else if self.queued {
                over || ended.is_some_and(|e| now - e >= QUEUE_ENDS)
            } else {
                over || now - quiet_since >= SPEECH_STARTS
            };
            if !said {
                return Look::Nothing;
            }
            self.waits = false;
            // The online voice can fail, and the offline one take over later.
            self.late = !self.queued && !started;
            return Look::Listen;
        }
        if !self.late {
            return Look::Nothing;
        }
        if started && !speech.is_on() || over {
            self.late = false;
            return if started { Look::Listen } else { Look::Nothing };
        }
        if started { Look::StillAsking } else { Look::Nothing }
    }
}
