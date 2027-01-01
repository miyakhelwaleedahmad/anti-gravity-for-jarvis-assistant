//! A task, whoever has it, and what it comes to (`core/agents/types.ts`).

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use jarvis_guard::question::{Caller, Goal, Source as Asked};
use jarvis_models::fault::ModelFault;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokio::sync::watch;

use crate::board::{Conflict, Finding, Source};
use crate::limits::{Purse, Spent};
use crate::scope::Scope;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum State {
    Created,
    Validating,
    /// Waits for the tasks before it, or for a place.
    Starting,
    Running,
    /// For its helpers.
    Waiting,
    Completed,
    Failed,
    Cancelled,
    TimedOut,
}

impl State {
    pub fn is_over(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled | Self::TimedOut)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Created => "CREATED",
            Self::Validating => "VALIDATING",
            Self::Starting => "STARTING",
            Self::Running => "RUNNING",
            Self::Waiting => "WAITING",
            Self::Completed => "COMPLETED",
            Self::Failed => "FAILED",
            Self::Cancelled => "CANCELLED",
            Self::TimedOut => "TIMED_OUT",
        }
    }

    /// "timed_out"
    pub fn low(self) -> String {
        self.name().to_lowercase()
    }

    pub(crate) fn event(self) -> &'static str {
        match self {
            Self::Completed => "TASK_COMPLETED",
            Self::Cancelled => "TASK_CANCELLED",
            Self::TimedOut => "TASK_TIMED_OUT",
            _ => "TASK_FAILED",
        }
    }
}

/// Who stopped a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StoppedBy {
    User,
    Parent,
    ParentFailed,
    /// Its time was over.
    Timeout,
    /// It did nothing any more.
    Idle,
    Shutdown,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Cancelled {
    pub requested: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<StoppedBy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

/// Why something failed, as a word and the purse that was empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cause {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<Purse>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub code: String,
    pub message: String,
    /// "toolCalls" is no failure of a model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<Purse>,
    /// All of them, when the parts of a task failed for more than one. `code` is the one to act on first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub causes: Vec<Cause>,
}

/// Why an agent's work ends without a result.
#[derive(Clone, Debug)]
pub enum Trouble {
    Spent {
        purse: Purse,
        task: String,
    },
    Model(ModelFault),
    /// The model that must answer gave nothing usable.
    NoModel(String),
    /// Nobody else can check. `unnamed`: because the model did not say who it is.
    NotIndependent {
        why: String,
        unnamed: bool,
    },
    /// A helper's failure, told as its own.
    Carried(Failure),
    Other(String),
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spent { purse, task } => write!(f, "The {} budget is used up (task {task}).", purse.name()),
            Self::Model(fault) => fault.fmt(f),
            Self::NotIndependent { why, .. } => {
                write!(f, "independent QA unavailable: {why}; human review required")
            }
            Self::NoModel(why) | Self::Other(why) => f.write_str(why),
            Self::Carried(failure) => f.write_str(&failure.message),
        }
    }
}

impl Trouble {
    pub(crate) fn failure(&self) -> Failure {
        use jarvis_models::fault::{Rule, Why};
        let (code, budget) = match self {
            Self::Carried(failure) => return failure.clone(),
            Self::Spent { purse, .. } => ("BUDGET_EXCEEDED", Some(*purse)),
            Self::NotIndependent { unnamed: true, .. } => ("MODEL_IDENTITY_UNCONFIRMED", None),
            Self::Model(fault) if fault.rule == Some(Rule::Strict) && fault.why == Why::OtherModel => {
                ("MODEL_IDENTITY_UNCONFIRMED", None)
            }
            Self::NoModel(_) | Self::NotIndependent { .. } => ("MODEL_UNAVAILABLE", None),
            Self::Model(fault) if matches!(fault.rule, Some(Rule::Strict | Rule::WaitedTooLong)) => {
                ("MODEL_UNAVAILABLE", None)
            }
            Self::Model(_) | Self::Other(_) => ("AGENT_ERROR", None),
        };
        Failure {
            code: code.into(),
            message: self.to_string(),
            budget,
            causes: Vec::new(),
        }
    }
}

/// What an agent's work comes to.
#[derive(Clone, Debug, Default)]
pub struct Made {
    pub summary: String,
    pub confidence: f64,
    pub limitations: Vec<String>,
    pub data: Map<String, Value>,
}

impl Made {
    pub fn new(summary: impl Into<String>, confidence: f64) -> Self {
        Self {
            summary: summary.into(),
            confidence,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn but(mut self, limitations: Vec<String>) -> Self {
        self.limitations = limitations;
        self
    }

    /// `data`: an object.
    #[must_use]
    pub fn with(mut self, data: Value) -> Self {
        if let Value::Object(data) = data {
            self.data.extend(data);
        }
        self
    }
}

/// What a task came to, for the one who gave it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Done {
    pub task_id: String,
    pub agent_id: String,
    pub role: &'static str,
    pub status: State,
    pub summary: String,
    pub findings: Vec<Finding>,
    pub sources: Vec<Source>,
    pub confidence: f64,
    pub limitations: Vec<String>,
    pub data: Map<String, Value>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Failure>,
    pub usage: Spent,
    pub duration_ms: u64,
}

impl Done {
    pub fn is_good(&self) -> bool {
        self.status == State::Completed
    }

    pub fn code(&self) -> &str {
        self.error.as_ref().map_or("", |failure| &failure.code)
    }

    /// Its failure in words.
    pub fn why(&self) -> &str {
        self.error.as_ref().map_or("", |failure| &failure.message)
    }
}

/// What the owner's task came to.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub root_task_id: String,
    pub status: State,
    pub answer: String,
    pub findings: Vec<Finding>,
    pub sources: Vec<Source>,
    pub confidence: f64,
    pub conflicts: Vec<Conflict>,
    pub limitations: Vec<String>,
    pub recommended_next_actions: Vec<String>,
    pub duration_ms: u64,
    #[serde(skip)]
    pub specialist: Arc<Done>,
}

/// A wish for a helper.
#[derive(Clone, Debug, Default)]
pub struct Wanted {
    pub role: &'static str,
    /// Its own name, when it is not the role's.
    pub name: String,
    pub description: String,
    /// The little it has to know.
    pub input: Map<String, Value>,
    /// 1 to 10; 5 when nobody says.
    pub priority: Option<u8>,
    /// Tasks whose results it needs before it begins.
    pub dependencies: Vec<String>,
    /// Said when somebody asks why.
    pub reason: String,
    /// The task that failed before.
    pub retry_of: Option<String>,
}

impl Wanted {
    pub fn new(role: &'static str, description: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            role,
            description: description.into(),
            reason: reason.into(),
            ..Self::default()
        }
    }

    /// `input`: an object.
    #[must_use]
    pub fn given(mut self, input: Value) -> Self {
        if let Value::Object(input) = input {
            self.input = input;
        }
        self
    }

    #[must_use]
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }
}

/// There is no helper, and all the reasons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub code: &'static str,
    pub reasons: Vec<String>,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Child agent not created ({}): {}",
            self.code,
            self.reasons.join("; ")
        )
    }
}

/// Waits for what always comes: the crew keeps the other end until it is told.
pub(crate) async fn come<T>(mut told: watch::Receiver<Option<Arc<T>>>) -> Arc<T> {
    let known = told
        .wait_for(Option::is_some)
        .await
        .ok()
        .and_then(|known| known.clone());
    match known {
        Some(known) => known,
        None => std::future::pending().await,
    }
}

/// A helper at work. Its result always comes.
#[derive(Clone, Debug)]
pub struct Helper {
    pub task: String,
    pub agent: String,
    pub role: &'static str,
    pub name: String,
    pub(crate) done: watch::Receiver<Option<Arc<Done>>>,
}

impl Helper {
    pub(crate) async fn done(&self) -> Arc<Done> {
        come(self.done.clone()).await
    }
}

/// What the owner, or a goal, wants from a specialist.
#[derive(Clone, Debug, Default)]
pub struct Order {
    /// The owner's words. A question about an action shows them.
    pub request: String,
    pub source: Asked,
    /// The phone it was asked from: it is asked and told, and not the PC.
    pub caller: Option<Caller>,
    pub specialist: String,
    /// The task, when it is said otherwise than the request.
    pub task: Option<String>,
    pub input: Map<String, Value>,
    pub priority: Option<u8>,
    pub within: Option<Duration>,
    pub budget: Option<Spent>,
    pub goal: Option<Goal>,
}

pub struct Begun {
    pub root: String,
    pub task: String,
    pub(crate) answer: watch::Receiver<Option<Arc<Answer>>>,
}

impl Begun {
    pub async fn answer(self) -> Arc<Answer> {
        come(self.answer).await
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Progress {
    pub note: String,
    pub at: i64,
}

/// A task as it is told and kept.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub task_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_task_id: Option<String>,
    pub root_task_id: String,
    pub agent_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_agent_id: Option<String>,
    pub role: &'static str,
    pub description: String,
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub input: Map<String, Value>,
    pub status: State,
    pub created_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<i64>,
    pub priority: u8,
    pub dependencies: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Arc<Done>>,
    pub cancellation: Cancelled,
    pub deadline: i64,
    pub depth: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_of: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Agent {
    pub agent_id: String,
    pub role: &'static str,
    pub name: String,
    pub permissions: Scope,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_agent_id: Option<String>,
    pub depth: usize,
    pub permanent: bool,
    pub created_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    pub usage: Spent,
}

/// Something that happened, for the window, the log and whoever waits for it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: String,
    /// Counted from 1 in each of the owner's tasks.
    pub seq: u64,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub at: i64,
    pub root_task_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_agent_id: Option<String>,
    pub data: Value,
}
