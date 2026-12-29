//! What each part of JARVIS did, and how it is by that (`monitoring/healthLedger.ts`).
//! A part is well because it did its work, never because its program runs.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use jarvis_base::hits;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::clip;

const KEPT: usize = 50;
/// What worked longer ago says nothing about now.
pub const OLD: i64 = 15 * 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    BrainToTts,
    SttToBrain,
    WakeToStt,
    BrainToLlm,
    ToolExecution,
}

impl Part {
    pub const ALL: [Self; 5] = [
        Self::BrainToTts,
        Self::SttToBrain,
        Self::WakeToStt,
        Self::BrainToLlm,
        Self::ToolExecution,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::BrainToTts => "brain_to_tts",
            Self::SttToBrain => "stt_to_brain",
            Self::WakeToStt => "wake_to_stt",
            Self::BrainToLlm => "brain_to_llm",
            Self::ToolExecution => "tool_execution",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|part| part.name() == name)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::BrainToTts => "speech output",
            Self::SttToBrain => "speech recognition",
            Self::WakeToStt => "wake word",
            Self::BrainToLlm => "language model",
            Self::ToolExecution => "tools",
        }
    }

    /// The service it cannot work without.
    fn needs(self) -> Option<&'static str> {
        match self {
            Self::BrainToTts => Some("tts"),
            Self::SttToBrain => Some("stt"),
            Self::WakeToStt => Some("wakeword"),
            _ => None,
        }
    }

    /// The part before it.
    fn follows(self) -> Option<Self> {
        (self == Self::SttToBrain).then_some(Self::WakeToStt)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Unknown,
    Healthy,
    Stale,
    Degraded,
    Failing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Did {
    pub pipeline: Part,
    pub ok: bool,
    pub cause: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<String>,
    pub at: i64,
    /// The backup did it, and not the main one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub backup: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub pipeline: Part,
    pub state: State,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<Did>,
    pub failures_in_row: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked_by: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub backup_answers: bool,
}

/// Whether a failed call is a fault of the tool, and not a no or a wrong wish.
pub fn is_fault(error: &str) -> bool {
    if hits!(r"^VERIFICATION_FAILED\b", error) {
        return true;
    }
    !error.is_empty()
        && !hits!(
            r"permission|denied|not approved|did not approve|cancel|refused|blocked|rate.?limit|not found|no such|does not exist|invalid|validation|required|unknown tool|not allowed|policy|needs full control|interrupted|superseded|aborted",
            "i",
            error
        )
}

pub struct Ledger {
    did: Mutex<[VecDeque<Did>; 5]>,
    told: broadcast::Sender<Did>,
}

impl Default for Ledger {
    fn default() -> Self {
        Self {
            did: Mutex::default(),
            told: broadcast::channel(256).0,
        }
    }
}

fn at(part: Part) -> usize {
    Part::ALL.iter().position(|one| *one == part).unwrap_or_default()
}

fn seconds(ms: i64) -> i64 {
    (ms + 500).div_euclid(1_000)
}

impl Ledger {
    fn did(&self) -> MutexGuard<'_, [VecDeque<Did>; 5]> {
        self.did.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn listen(&self) -> broadcast::Receiver<Did> {
        self.told.subscribe()
    }

    pub fn note(&self, did: Did) {
        let did = Did {
            cause: clip(&did.cause, 240),
            ..did
        };
        {
            let mut all = self.did();
            let list = &mut all[at(did.pipeline)];
            list.push_back(did.clone());
            if list.len() > KEPT {
                list.pop_front();
            }
        }
        let _ = self.told.send(did);
    }

    pub fn history(&self, part: Part) -> Vec<Did> {
        self.did()[at(part)].iter().cloned().collect()
    }

    /// `connected`: the services that are there, when that is known.
    pub fn status(&self, part: Part, connected: Option<&[String]>, now: i64) -> Status {
        let all = self.history(part);
        let label = part.label();
        let own: Vec<&Did> = all.iter().filter(|did| !did.backup).collect();
        let last = own.last().copied().cloned();
        let bad = own.iter().rev().take_while(|did| !did.ok).count();
        let is = |state: State, detail: String| Status {
            pipeline: part,
            state,
            detail,
            last: last.clone(),
            failures_in_row: bad,
            blocked_by: None,
            backup_answers: false,
        };
        if let (Some(service), Some(connected)) = (part.needs(), connected)
            && !connected.iter().any(|one| one == service)
        {
            return Status {
                blocked_by: Some(format!("{service} not connected")),
                ..is(
                    State::Failing,
                    format!("{label}: its service ({service}) is not connected"),
                )
            };
        }
        if let Some(before) = part.follows() {
            let up = self.status(before, connected, now);
            if up.state == State::Failing {
                let detail = format!(
                    "{label}: depends on the {}, which is failing ({})",
                    before.label(),
                    up.detail
                );
                return Status {
                    blocked_by: Some(up.detail),
                    ..is(State::Failing, detail)
                };
            }
        }
        let Some(done) = &last else {
            return is(
                State::Unknown,
                format!("{label}: not verified yet (no outcome observed this run)"),
            );
        };
        let ago = seconds(now - done.at);
        let cause = &done.cause;
        if done.ok {
            return if now - done.at > OLD {
                let minutes = (ago + 30).div_euclid(60);
                is(
                    State::Stale,
                    format!("{label}: last worked {minutes} min ago ({cause})"),
                )
            } else {
                is(State::Healthy, format!("{label}: working ({cause}, {ago} s ago)"))
            };
        }
        let failed = |once: &str| {
            if bad >= 2 {
                format!("failed {bad} times in a row")
            } else {
                once.to_owned()
            }
        };
        if all.last().is_some_and(|newest| newest.backup && newest.ok) {
            let detail = format!(
                "{label}: the backup answers, the main one {} ({cause})",
                failed("failed")
            );
            return Status {
                backup_answers: true,
                ..is(State::Degraded, detail)
            };
        }
        let state = if bad >= 2 { State::Failing } else { State::Degraded };
        is(state, format!("{label}: {} ({cause})", failed("last attempt failed")))
    }

    pub fn all(&self, connected: Option<&[String]>, now: i64) -> Vec<Status> {
        Part::ALL
            .iter()
            .map(|part| self.status(*part, connected, now))
            .collect()
    }
}
