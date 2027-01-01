//! What the page says and decides, without a browser.

use std::fmt::Write as _;

use serde::Deserialize;
use sha2::{Digest as _, Sha256};

/// JARVIS now, as the door tells it (`jarvis_door::live::Status`).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Status {
    pub boot: String,
    pub rev: u64,
    pub state: String,
    pub speaking: bool,
    pub approval: Option<Asked>,
    pub phone: Phone,
}

/// What this phone may do.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Phone {
    /// The power of the PC.
    pub full: bool,
    /// The number of the key behind the owner's finger. `None`: it was paired without.
    pub finger: Option<String>,
    /// The PC knows this page.
    pub session: bool,
    /// Waits for an answer from this page, and from nobody else.
    pub asked: Option<Question>,
}

/// A question of JARVIS. All of it comes from the guard at the PC.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Question {
    pub id: String,
    pub seal: String,
    pub action: String,
    pub target: String,
    pub details: Option<String>,
    pub why: String,
    pub effect: String,
    pub risk: u8,
    pub risk_name: String,
    pub detail: Option<String>,
    pub undo: String,
    pub agent: Option<String>,
    pub code: Option<String>,
    pub finger: bool,
    /// Milliseconds to answer.
    pub left: u64,
}

impl Question {
    /// "Risk 3 of 4, high. It cannot be undone."
    pub fn risk(&self) -> String {
        let detail = self
            .detail
            .as_ref()
            .map_or_else(String::new, |detail| format!(" ({detail})"));
        let undo = match self.undo.as_str() {
            "yes" => "It can be undone.",
            "partial" => "It can only partly be undone.",
            "no" => "It cannot be undone.",
            _ => "Whether it can be undone is not known.",
        };
        format!("Risk {} of 4, {}{detail}. {undo}", self.risk, self.risk_name)
    }

    pub fn why(&self) -> String {
        let agent = self.agent.as_ref().map(|agent| format!("Asked by {agent}. "));
        format!("{}{}", agent.unwrap_or_default(), self.why)
    }

    /// Why this phone cannot say yes to it.
    pub fn cannot(&self, has_finger: bool) -> Option<&'static str> {
        (self.finger && !has_finger).then_some(
            "This needs your fingerprint or face, and this phone was paired without it. Answer at the PC. To change \
             it, say \"forget my phone\" at the PC and pair this phone again.",
        )
    }
}

/// "1:05 left to answer"
pub fn left(ms: u64) -> String {
    let seconds = ms / 1_000;
    format!("{}:{:02} left to answer", seconds / 60, seconds % 60)
}

/// For this hour of the phone.
pub fn hello(hour: u32) -> &'static str {
    match hour {
        5..12 => "Good morning, sir.",
        12..18 => "Good afternoon, sir.",
        _ => "Good evening, sir.",
    }
}

/// What the finger signs when the phone is paired. The PC has the same (`jarvis_door::finger::to_pair`).
pub fn to_pair(host: &str, code: &str, key: &str) -> Vec<u8> {
    Sha256::digest(format!("jarvis-finger-1\n{host}\n{code}\n{key}")).to_vec()
}

pub fn unhex(text: &str) -> Vec<u8> {
    let byte = |pair: &[u8]| {
        std::str::from_utf8(pair)
            .ok()
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
    };
    text.as_bytes().chunks(2).filter_map(byte).collect()
}

/// A question that this page cannot answer: one of the PC or of another phone.
pub fn elsewhere(now: &Status) -> Option<String> {
    let asked = now.approval.as_ref().filter(|_| now.phone.asked.is_none())?;
    let what = format!("{} {}", asked.action, asked.target);
    Some(format!(
        "JARVIS waits for an answer, at the PC or on the phone that asked: {}",
        what.trim()
    ))
}

/// How the page shows it: nothing to do, at work, a question, or no line to the PC.
pub fn mood(now: &Status) -> &'static str {
    if now.approval.is_some() {
        "yes"
    } else if doing(now) == "Ready" {
        "ready"
    } else {
        "busy"
    }
}

/// A question that is open, here or at the PC.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Asked {
    pub action: String,
    pub target: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Line {
    pub id: serde_json::Value,
    pub from: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Talk {
    /// Nothing new since the line the page named.
    pub same: bool,
    pub messages: Vec<Line>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Goal {
    pub title: Option<String>,
    pub status: Option<String>,
    pub progress: Option<Progress>,
    pub waiting_for: Option<String>,
    pub blocked: Option<String>,
    pub outcome: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Progress {
    pub percent: Option<f64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Goals {
    pub goals: Vec<Goal>,
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// What the phone signs. The PC has the same lines (`jarvis_door::phone::signed`).
pub fn signed(host: &str, path: &str, sent_at: u64, once: &str, body: &[u8]) -> String {
    let body = hex(&Sha256::digest(body));
    format!("jarvis-phone-1\n{host}\n{path}\n{sent_at}\n{once}\n{body}")
}

/// What JARVIS does, in a few words.
pub fn doing(now: &Status) -> String {
    if now.phone.asked.is_some() {
        return "Needs your yes".into();
    }
    if now.approval.is_some() {
        return "Waiting".into();
    }
    let word = match now.state.as_str() {
        _ if now.speaking => "Speaking",
        "IDLE" | "INTERRUPTED" => "Ready",
        "LISTENING" | "PROCESSING_STT" => "Listening",
        "SPEAKING" => "Speaking",
        "PLANNING" => "Thinking",
        "REPAIRING" => "Repairing himself",
        _ => "Working",
    };
    word.to_owned()
}

/// How a goal is, under its title.
pub fn how(goal: &Goal) -> String {
    let status = goal
        .status
        .as_deref()
        .unwrap_or("unknown")
        .replace('_', " ")
        .to_lowercase();
    let percent = goal.progress.as_ref().and_then(|progress| progress.percent);
    let percent = percent.map(|percent| format!("{percent:.0} %"));
    let more = [&goal.blocked, &goal.waiting_for, &goal.outcome];
    let more = more.into_iter().flatten().find(|text| !text.is_empty()).cloned();
    let all: Vec<String> = [Some(status), percent, more].into_iter().flatten().collect();
    all.join(" · ")
}

/// Why nothing came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The PC sleeps, or Tailscale is off on one of the two.
    NotReached,
    /// The PC answers, and JARVIS does not run there.
    NoJarvis,
    /// The PC does not know this phone, or not any more.
    Unknown,
    /// The clocks differ; the time of the PC.
    Clock(u64),
    /// The PC does not know this page any more; a new session is needed.
    Session,
    Refused(String),
}

impl Trouble {
    pub fn told(&self) -> String {
        match self {
            Self::NotReached => {
                "The PC cannot be reached. Is it on? If yes, turn Tailscale off and on again on this phone.".into()
            }
            Self::NoJarvis => {
                "The PC is on, but JARVIS does not answer there. Start JARVIS with the Rust brain and JARVIS_PHONE=on."
                    .into()
            }
            Self::Unknown => "The PC does not know this phone. Pair it.".into(),
            Self::Clock(_) => "The clocks of the phone and the PC differ too much.".into(),
            Self::Session => "This page was open for too long without a word. Try again.".into(),
            Self::Refused(why) => why.clone(),
        }
    }

    /// From an answer that is not a good one.
    pub fn of(status: u16, body: &str) -> Self {
        let body: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
        match (status, body["known"].as_bool(), body["now"].as_u64()) {
            (502..=504, _, _) => Self::NoJarvis,
            (409, ..) if body["session"] == false => Self::Session,
            (401, Some(false), _) => Self::Unknown,
            (401, Some(true), Some(now)) => Self::Clock(now),
            _ => Self::Refused(body["error"].as_str().unwrap_or("The PC refused it.").to_owned()),
        }
    }
}

/// Milliseconds until the next try, after so many that failed in a row.
pub fn pause(failed: u32) -> i32 {
    (1_000 << failed.min(4)).min(15_000)
}
