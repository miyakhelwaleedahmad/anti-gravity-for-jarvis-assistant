//! JARVIS says something without being asked (`core/firstWords.ts`). The
//! self-aware layer proposes a subject: a goal that is due or needs the owner, what
//! ended while they were away, a tool that stopped working. Every limit is held
//! here, whatever it proposes: at most three a day, none at night, 45 minutes
//! between two, a subject once a day, only at a good moment, and what the owner
//! did not want twice stays away for a month. At first it is only shown.
//!
//! `data/mind/first_words.json` holds what kind it was and when, and no words.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use jarvis_base::chance::in_36;
use jarvis_base::files;
use jarvis_base::text::{first, length};
use jarvis_core::plan::judge::plain_reason;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::Time;
use crate::heal::Later;
use crate::place::one_line;

pub const A_DAY: usize = 3;
const QUIET_FROM: i8 = 22;
const QUIET_UNTIL: i8 = 8;
const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const BETWEEN: i64 = 45 * MINUTE;
const UNWANTED: i64 = 30 * DAY;
const KEPT: usize = 200;
/// After two weeks of only showing, the window asks whether JARVIS may speak.
pub const TRIAL: i64 = 14 * DAY;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    GoalDue,
    GoalNeedsYou,
    WhileAway,
    ToolStopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Off,
    Show,
    Speak,
}

impl Mode {
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "off" => Self::Off,
            "show" => Self::Show,
            "speak" => Self::Speak,
            _ => return None,
        })
    }

    pub fn told(self) -> String {
        match self {
            Self::Off => "I will not speak first, sir. Ask me, and I answer as always.".into(),
            Self::Show => "I will only show in the window what I would have said, sir.".into(),
            Self::Speak => format!(
                "I may speak first, sir: at most {A_DAY} times a day, and never from ten at night to eight in the \
                 morning."
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Useful,
    Unwanted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Word {
    pub id: String,
    pub kind: Kind,
    /// The goal or the tool; empty for "while you were away".
    pub about: String,
    pub at: i64,
    /// "shown" or "spoken"
    #[serde(default)]
    pub how: String,
    #[serde(default)]
    pub verdict: Option<Verdict>,
    /// Only while JARVIS runs, and never on the disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Clone, Debug)]
struct Stored {
    mode: Mode,
    since: i64,
    words: Vec<Word>,
}

/// What became of a proposal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// "shown" or "spoken"
    Taken(&'static str),
    /// Ask again in a while.
    Later(&'static str),
    /// Not this subject today.
    No(&'static str),
}

impl Answer {
    pub fn as_json(&self) -> Value {
        match self {
            Self::Taken(how) => json!({"taken": true, "how": how}),
            Self::Later(why) => json!({"taken": false, "again": "later", "why": why}),
            Self::No(why) => json!({"taken": false, "again": "no", "why": why}),
        }
    }
}

/// What the window shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub mode: Mode,
    pub since: i64,
    pub trial_over: bool,
    pub today: usize,
    pub words: Vec<Word>,
}

/// JARVIS, as this needs it.
pub trait Moment: Send + Sync {
    /// The owner is there, and nothing fills the screen. Not known counts as no.
    fn is_good(&self) -> bool;
    /// The owner is asked something just now.
    fn is_asked(&self) -> bool;
    /// The words for a subject; `None`: there is nothing to say any more.
    fn words(&self, kind: Kind, about: &str, since: Option<i64>) -> Option<String>;
    /// Says it now. `false`: somebody speaks.
    fn speak<'a>(&'a self, text: &'a str) -> Later<'a, bool>;
}

pub struct FirstWords {
    file: PathBuf,
    now: Time,
    zone: TimeZone,
    all: Mutex<Stored>,
    texts: Mutex<HashMap<String, String>>,
    /// Two proposals at once must not both be the third of the day.
    one_at_a_time: tokio::sync::Mutex<u64>,
}

fn read(text: &str) -> Option<Stored> {
    let file: Value = serde_json::from_str(text).ok()?;
    let words = file["words"].as_array().filter(|_| file["v"] == 1)?;
    let words = words
        .iter()
        .filter_map(|word| serde_json::from_value::<Word>(word.clone()).ok());
    let mut words: Vec<Word> = words.collect();
    words.drain(..words.len().saturating_sub(KEPT));
    Some(Stored {
        mode: Mode::named(file["mode"].as_str()?)?,
        since: file["since"].as_i64().unwrap_or(0),
        words,
    })
}

impl FirstWords {
    /// `mind`: `data/mind`. `zone`: the owner's, for the night.
    pub fn open(mind: &Path, now: Time, zone: TimeZone) -> Self {
        let file = mind.join("first_words.json");
        let known = std::fs::read_to_string(&file).ok().as_deref().and_then(read);
        let is_new = known.is_none();
        // A file that cannot be read never makes JARVIS speak: it begins again with only showing.
        let mut all = known.unwrap_or(Stored {
            mode: Mode::Show,
            since: 0,
            words: Vec::new(),
        });
        if all.since == 0 {
            all.since = now();
        }
        let me = Self {
            file,
            now,
            zone,
            all: Mutex::new(all),
            texts: Mutex::default(),
            one_at_a_time: tokio::sync::Mutex::new(0),
        };
        if is_new {
            me.save(&me.all());
        }
        me
    }

    fn all(&self) -> MutexGuard<'_, Stored> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, all: &Stored) {
        let text = json!({"v": 1, "mode": all.mode, "since": all.since, "words": all.words});
        if let Err(why) = files::replace(&self.file, &text.to_string()) {
            tracing::warn!("what JARVIS said first could not be saved: {why}");
        }
    }

    pub fn mode(&self) -> Mode {
        self.all().mode
    }

    pub fn set(&self, mode: Mode) {
        let mut all = self.all();
        if all.mode != mode {
            (all.mode, all.since) = (mode, (self.now)());
            self.save(&all);
        }
    }

    /// What the owner thinks of one. `false`: there is no such one.
    pub fn judge(&self, id: &str, verdict: Verdict) -> bool {
        let mut all = self.all();
        let Some(word) = all.words.iter_mut().find(|word| word.id == id) else {
            return false;
        };
        word.verdict = Some(verdict);
        self.save(&all);
        true
    }

    fn day(&self, at: i64) -> Option<(jiff::civil::Date, i8)> {
        let there = self.zone.to_datetime(Timestamp::from_millisecond(at).ok()?);
        Some((there.date(), there.hour()))
    }

    fn today(&self, all: &Stored, now: i64) -> usize {
        let day = |at: i64| self.day(at).map(|(day, _)| day);
        all.words.iter().filter(|word| day(word.at) == day(now)).count()
    }

    /// The newest first.
    pub fn view(&self) -> View {
        let now = (self.now)();
        let all = self.all();
        let texts = self.texts.lock().unwrap_or_else(PoisonError::into_inner);
        let words = all.words.iter().rev().map(|word| Word {
            text: texts.get(&word.id).cloned(),
            ..word.clone()
        });
        View {
            mode: all.mode,
            since: all.since,
            trial_over: all.mode == Mode::Show && now - all.since > TRIAL,
            today: self.today(&all, now),
            words: words.collect(),
        }
    }

    /// What is on the disk: the mode, and the verdict about one.
    pub fn on_disk(&self, id: &str) -> Option<(Mode, Option<Verdict>)> {
        let all = read(&std::fs::read_to_string(&self.file).ok()?)?;
        let word = all.words.iter().find(|word| word.id == id);
        Some((all.mode, word.and_then(|word| word.verdict)))
    }

    /// Whether it may be said at all, before anybody looks for the words.
    fn may(&self, kind: Kind, about: &str) -> Result<Mode, Answer> {
        let now = (self.now)();
        let all = self.all();
        let of_kind = || all.words.iter().filter(|word| word.kind == kind);
        if all.mode == Mode::Off {
            return Err(Answer::Later("speaking first is off"));
        }
        if of_kind().any(|word| word.about == about && now - word.at < DAY) {
            return Err(Answer::No("said today"));
        }
        let judged = of_kind()
            .filter(|word| now - word.at < UNWANTED)
            .filter_map(|word| word.verdict);
        let last: Vec<Verdict> = judged.collect();
        if matches!(last[..], [.., Verdict::Unwanted, Verdict::Unwanted]) {
            return Err(Answer::No("the owner does not want this kind"));
        }
        if self
            .day(now)
            .is_none_or(|(_, hour)| !(QUIET_UNTIL..QUIET_FROM).contains(&hour))
        {
            return Err(Answer::Later("quiet hours"));
        }
        if self.today(&all, now) >= A_DAY {
            return Err(Answer::Later("enough for today"));
        }
        if all.words.last().is_some_and(|word| now - word.at < BETWEEN) {
            return Err(Answer::Later("too soon after the last one"));
        }
        Ok(all.mode)
    }

    /// The layer proposes a subject.
    pub async fn offer(&self, kind: Kind, about: &str, since: Option<i64>, moment: &dyn Moment) -> Answer {
        let mut counted = self.one_at_a_time.lock().await;
        let mode = match self.may(kind, about) {
            Ok(mode) => mode,
            Err(answer) => return answer,
        };
        if !moment.is_good() {
            return Answer::Later("not a good moment");
        }
        if moment.is_asked() {
            return Answer::Later("an approval waits");
        }
        let Some(text) = moment.words(kind, about, since) else {
            return Answer::No("nothing to say about it");
        };
        if mode == Mode::Speak && !moment.speak(&text).await {
            return Answer::Later("JARVIS is busy");
        }
        let how = if mode == Mode::Speak { "spoken" } else { "shown" };
        let now = (self.now)();
        let id = format!("fw_{}_{}", in_36(now.unsigned_abs()), in_36(*counted));
        *counted += 1;
        tracing::info!(
            "{}: {text}",
            if mode == Mode::Speak {
                "said"
            } else {
                "only shown, not said"
            }
        );
        let mut all = self.all();
        let mut texts = self.texts.lock().unwrap_or_else(PoisonError::into_inner);
        all.words.push(Word {
            id: id.clone(),
            kind,
            about: about.to_owned(),
            at: now,
            how: how.into(),
            verdict: None,
            text: None,
        });
        let many = all.words.len().saturating_sub(KEPT);
        for old in all.words.drain(..many) {
            texts.remove(&old.id);
        }
        texts.insert(id, text);
        self.save(&all);
        Answer::Taken(how)
    }
}

// ── The words ────────────────────────────────────────────────────────────────

/// A background goal, as the words need it.
#[derive(Clone, Debug, Default)]
pub struct Goal {
    pub id: String,
    pub title: String,
    /// "completed", "failed", "paused" …
    pub status: String,
    pub due: Option<i64>,
    pub blocked: Option<String>,
    /// "approval", "review" …
    pub waiting_for: Option<String>,
    /// When it ended, or was changed last.
    pub ended: i64,
}

/// A tool that fails now.
#[derive(Clone, Debug, Default)]
pub struct Failing {
    pub name: String,
    pub in_a_row: u64,
    /// The error of the last time.
    pub why: String,
}

fn cut(text: &str, most: usize) -> String {
    let text = one_line(text);
    if length(&text) > most {
        format!("{}…", first(&text, most - 1))
    } else {
        text
    }
}

fn in_time(ms: i64) -> String {
    match ((ms + MINUTE / 2) / MINUTE).max(1) {
        1 => "1 minute".into(),
        n if n < 90 => format!("{n} minutes"),
        n => format!("{} hours", (n + 30) / 60),
    }
}

/// The words for a subject, from JARVIS's own records.
pub fn words(
    kind: Kind,
    about: &str,
    since: Option<i64>,
    goals: &[Goal],
    failing: &[Failing],
    now: i64,
) -> Option<String> {
    match kind {
        Kind::ToolStopped => {
            // It may work again meanwhile.
            let tool = failing.iter().find(|tool| tool.name == about)?;
            let often = match tool.in_a_row {
                0 => String::new(),
                1 => ": it failed the last time".into(),
                n => format!(": it failed {n} times in a row"),
            };
            let why = plain_reason(&tool.why);
            let why = if why.is_empty() {
                String::new()
            } else {
                format!(", because {why}")
            };
            Some(format!(
                "Sir, my {} has stopped working{often}{why}.",
                about.replace('_', " ")
            ))
        }
        Kind::WhileAway => {
            let since = since?;
            let ended = goals
                .iter()
                .filter(|goal| matches!(goal.status.as_str(), "completed" | "failed") && goal.ended >= since);
            let ended: Vec<&Goal> = ended.collect();
            let mut said: Vec<String> = ended
                .iter()
                .take(2)
                .map(|goal| {
                    let end = if goal.status == "completed" {
                        "is done"
                    } else {
                        "could not be finished"
                    };
                    format!("\"{}\" {end}", cut(&goal.title, 60))
                })
                .collect();
            if ended.len() > 2 {
                said.push(format!("{} more ended", ended.len() - 2));
            }
            (!said.is_empty()).then(|| format!("Welcome back, sir. While you were away, {}.", said.join("; ")))
        }
        Kind::GoalDue | Kind::GoalNeedsYou => {
            let goal = goals.iter().find(|goal| goal.id == about)?;
            let is_over = matches!(
                goal.status.as_str(),
                "completed" | "failed" | "cancelled" | "expired" | "paused"
            );
            if is_over {
                return None;
            }
            let title = cut(&goal.title, 80);
            if kind == Kind::GoalDue {
                return Some(match goal.due? - now {
                    left if left > 0 => format!("Sir, \"{title}\" must be done in {}.", in_time(left)),
                    _ => format!("Sir, the time for \"{title}\" is over, and it is not done."),
                });
            }
            let waits = match (&goal.blocked, goal.waiting_for.as_deref()) {
                (Some(why), _) => format!("is stuck: {}", cut(why, 100)),
                (None, Some("approval")) => "needs your approval".into(),
                (None, Some("review")) => "is finished and waits for your check".into(),
                _ => return None,
            };
            Some(format!("Sir, \"{title}\" {waits}."))
        }
    }
}
