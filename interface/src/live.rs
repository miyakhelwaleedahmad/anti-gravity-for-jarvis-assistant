//! What JARVIS reports about itself (`GET /api/live`), and which look that is.

use std::time::Duration;

use serde::Deserialize;

use crate::energy::CoreState;

/// The feed this program understands (`FEED_VERSION` in system/interfaceFeed.ts).
pub const FEED_VERSION: u32 = 1;

/// How long a finished task, a failure and an alert are shown.
const DONE: Duration = Duration::from_millis(2500);
const FAILED: Duration = Duration::from_secs(6);
const ALERT: Duration = Duration::from_secs(8);

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Live {
    pub v: u32,
    pub boot: String,
    pub rev: u64,
    pub state: String,
    pub speaking: bool,
    pub approval: Option<Approval>,
    pub outcome: Option<Outcome>,
    pub alert: Option<Alert>,
    /// Whether JARVIS may use the camera. An older JARVIS does not say; then not.
    #[serde(default)]
    pub camera: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Approval {
    pub id: String,
    pub action: String,
    pub target: String,
    pub why: String,
    pub effect: String,
    pub risk: u8,
    pub reversible: String,
    pub source: String,
    pub agent: Option<String>,
    pub needs_code: bool,
    pub age_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Outcome {
    pub status: String,
    pub ago_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Alert {
    pub severity: String,
    pub message: String,
    pub ago_ms: u64,
}

/// The look, and the words when they differ from the look's own.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub state: CoreState,
    pub detail: Option<String>,
    /// This look ends by itself, without news from JARVIS.
    pub short: bool,
}

impl Shown {
    fn just(state: CoreState) -> Self {
        Self {
            state,
            detail: None,
            short: false,
        }
    }
}

/// One look's worth of a question. "See the request" beside it shows all of it.
fn glance(text: &str) -> String {
    const MOST: usize = 160;
    match text.char_indices().nth(MOST) {
        Some((at, _)) => format!("{}… (long: see the request)", &text[..at]),
        None => text.to_owned(),
    }
}

impl Live {
    /// `since`: the time since this answer arrived.
    pub fn shown(&self, since: Duration) -> Shown {
        if let Some(a) = &self.approval {
            let detail = Some(glance(&format!("{}: {}", a.action, a.target)));
            return Shown {
                state: CoreState::NeedsApproval,
                detail,
                short: false,
            };
        }
        match self.state.as_str() {
            "LISTENING" => Shown::just(CoreState::Listening),
            "PROCESSING_STT" => Shown::just(CoreState::Understanding),
            "PLANNING" => Shown::just(CoreState::Thinking),
            "EXECUTING" | "OBSERVING" => Shown::just(CoreState::Working),
            "REFLECTING" => Shown::just(CoreState::Checking),
            "REPAIRING" => Shown::just(CoreState::Fixing),
            "SPEAKING" => Shown::just(CoreState::Speaking),
            "INTERRUPTED" => Shown::just(CoreState::Stopped),
            "IDLE" if self.speaking => Shown::just(CoreState::Speaking),
            "IDLE" => self.at_rest(since),
            // A state this program does not know is named, not guessed.
            other => Shown {
                state: CoreState::Warning,
                detail: Some(format!("JARVIS reports a state this window does not know: {other}")),
                short: false,
            },
        }
    }

    fn at_rest(&self, since: Duration) -> Shown {
        let recent = |ago_ms: u64, limit: Duration| Duration::from_millis(ago_ms).saturating_add(since) < limit;
        if let Some(a) = self
            .alert
            .as_ref()
            .filter(|a| a.severity != "info" && recent(a.ago_ms, ALERT))
        {
            let state = if a.severity == "critical" {
                CoreState::Error
            } else {
                CoreState::Warning
            };
            return Shown {
                state,
                detail: Some(a.message.clone()),
                short: true,
            };
        }
        match &self.outcome {
            Some(o) if o.status == "failed" && recent(o.ago_ms, FAILED) => Shown {
                state: CoreState::Error,
                detail: Some("The last task did not work.".into()),
                short: true,
            },
            Some(o) if o.status == "completed" && recent(o.ago_ms, DONE) => Shown {
                state: CoreState::Done,
                detail: None,
                short: true,
            },
            _ => Shown::just(CoreState::Ready),
        }
    }
}
