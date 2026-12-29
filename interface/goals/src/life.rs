//! What a goal is, and how it may change (`core/goalLifecycle.ts`). It is
//! written to `data/runtime/goals.json` just as today's brain writes it, so
//! that both can read the file.

use jarvis_agents::limits::Spent;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::when::Schedule;

/// Changes of one goal that are kept.
const HISTORY: usize = 200;
/// Of a request of the owner.
const HISTORY_OF_A_REQUEST: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pending,
    /// Its plan is being made.
    Planning,
    /// Planned; waits for a free place.
    Ready,
    Executing,
    /// The same, for a request of the owner.
    InProgress,
    /// For a time, a yes, a look by the owner, something to spend, or a service.
    Waiting,
    /// It failed in a way that is worth another try, later.
    Retry,
    /// Stopped by the owner; goes on when asked.
    Paused,
    /// Goes no further without the owner.
    Blocked,
    Completed,
    /// Given up.
    Failed,
    Cancelled,
    /// Its last moment passed.
    Expired,
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Planning => "planning",
            Self::Ready => "ready",
            Self::Executing => "executing",
            Self::InProgress => "in_progress",
            Self::Waiting => "waiting",
            Self::Retry => "retry",
            Self::Paused => "paused",
            Self::Blocked => "blocked",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Expired => "expired",
        }
    }

    pub fn is_over(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled | Self::Expired)
    }

    /// It goes on by itself, now or later.
    pub fn is_live(self) -> bool {
        !self.is_over() && !matches!(self, Self::Paused | Self::Blocked)
    }

    pub fn may_become(self, to: Self) -> bool {
        use Status::{Blocked, Cancelled, Completed, Expired, Failed, Paused, Pending, Planning, Ready, Waiting};
        self == to
            || match self {
                Paused => matches!(to, Pending | Ready | Waiting | Cancelled | Expired),
                Blocked => matches!(
                    to,
                    Pending | Planning | Ready | Waiting | Paused | Cancelled | Expired | Failed
                ),
                // Only when the owner asks for it.
                Failed => to == Pending,
                Completed | Cancelled | Expired => false,
                _ => true,
            }
    }

    /// Why it may not become `to`.
    pub fn problem(self, to: Self) -> Option<String> {
        if self.may_become(to) {
            None
        } else if self.is_over() {
            Some(format!("the goal has already ended ({})", self.name()))
        } else {
            Some(format!("{} → {} is not an allowed change", self.name(), to.name()))
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// What the owner asked for just now. The others are worked on by `run`.
    #[default]
    Request,
    /// Finished once.
    Temporary,
    /// Goes on, step by step.
    Permanent,
    /// Again and again, by the clock: each time makes a temporary one.
    Recurring,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Request => "request",
            Self::Temporary => "temporary",
            Self::Permanent => "permanent",
            Self::Recurring => "recurring",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        [Self::Temporary, Self::Permanent, Self::Recurring]
            .into_iter()
            .find(|kind| kind.name() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    /// Waits for the tasks before it.
    Pending,
    Ready,
    Running,
    Waiting,
    Retry,
    Completed,
    Failed,
    Blocked,
    Cancelled,
    /// Cut off in the middle; doing it again might do it twice.
    NeedsReview,
}

impl TaskStatus {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Ready => "ready",
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Retry => "retry",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Blocked => "blocked",
            Self::Cancelled => "cancelled",
            Self::NeedsReview => "needs_review",
        }
    }

    pub fn is_over(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }

    /// Nothing happens to it by itself.
    pub fn rests(self) -> bool {
        self.is_over() || matches!(self, Self::Blocked | Self::NeedsReview | Self::Waiting)
    }
}

/// What a goal or a task waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Waits {
    Schedule,
    /// The owner's yes to an action.
    Approval,
    /// The owner's look at the result.
    Review,
    Budget,
    Service,
    /// Something that happens. Nothing sets it today; an old file may have it.
    Trigger,
}

impl Waits {
    pub fn name(self) -> &'static str {
        match self {
            Self::Schedule => "schedule",
            Self::Approval => "approval",
            Self::Review => "review",
            Self::Budget => "budget",
            Self::Service => "service",
            Self::Trigger => "trigger",
        }
    }

    /// Only the owner ends it.
    pub fn is_for_the_owner(self) -> bool {
        matches!(self, Self::Approval | Self::Review)
    }
}

/// What went wrong with a task, as far as it decides what comes next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    /// The network, a limit, a time that was too short: it may work later.
    Transient,
    InvalidPlan,
    Dependency,
    Permission,
    Approval,
    /// The result is not good enough.
    Evidence,
    Budget,
    Interrupted,
    /// It may have happened, or not.
    OutcomeUnknown,
    Unrecoverable,
    /// A setting must change first.
    Configuration,
    /// A check did not happen: the owner looks.
    Inconclusive,
}

impl Class {
    pub fn name(self) -> &'static str {
        match self {
            Self::Transient => "transient",
            Self::InvalidPlan => "invalid_plan",
            Self::Dependency => "dependency",
            Self::Permission => "permission",
            Self::Approval => "approval",
            Self::Evidence => "evidence",
            Self::Budget => "budget",
            Self::Interrupted => "interrupted",
            Self::OutcomeUnknown => "outcome_unknown",
            Self::Unrecoverable => "unrecoverable",
            Self::Configuration => "configuration",
            Self::Inconclusive => "inconclusive",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Measure {
    TasksCompleted,
    MinConfidence,
    Verified,
    Sources,
    /// A model looks whether it is so.
    #[default]
    Judge,
}

/// When a goal is reached.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Criterion {
    #[serde(default)]
    pub id: String,
    pub description: String,
    pub kind: Measure,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub met: Option<bool>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub evidence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskFailure {
    pub at: i64,
    pub attempt_id: String,
    pub class: Class,
    pub message: String,
    /// What was done about it.
    pub action: String,
    /// What should be done otherwise the next time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verified {
    pub verdict: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// What a task came to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskResult {
    pub status: String,
    pub summary: String,
    pub confidence: f64,
    pub findings: Vec<String>,
    pub sources: Vec<Source>,
    /// The specialist, and with its helpers in `agents`.
    pub agent: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verification: Option<Verified>,
    pub conflicts: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Spent>,
    pub finished_at: i64,
    /// "run", or "archive": read from the agents' files after a restart.
    pub origin: String,
}

/// Who has a task now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lease {
    pub owner: String,
    pub claimed_at: i64,
    pub expires_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub at: i64,
    pub note: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub partial: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effects {
    #[default]
    None,
    /// It may change something outside JARVIS: the screen, the browser, files, git.
    Possible,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub title: String,
    pub description: String,
    pub specialist: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
    pub status: TaskStatus,
    #[serde(default)]
    pub side_effects: Effects,
    #[serde(default)]
    pub attempts: u32,
    pub max_attempts: u32,
    /// The try that runs now. What comes from another one is ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_attempt_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lease: Option<Lease>,
    /// The agents' task of the last try: the name of their file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<TaskResult>,
    #[serde(default)]
    pub failures: Vec<TaskFailure>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<Checkpoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting_for: Option<Waits>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub milestone_id: Option<String>,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<i64>,
}

impl Task {
    /// A newer plan took its place.
    pub fn is_replaced(&self) -> bool {
        self.status == TaskStatus::Cancelled && self.failures.iter().any(|one| one.action.starts_with("replaced"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Pending,
    Active,
    Completed,
    Failed,
    Skipped,
}

impl Step {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Active => "active",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }
}

/// A step of a permanent goal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Milestone {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub success_criteria: Vec<Criterion>,
    pub status: Step,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    /// JARVIS thought of it, not the owner.
    #[serde(default, skip_serializing_if = "crate::is_not")]
    pub proposed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatchUp {
    /// After JARVIS was off, the last missed time is made up for.
    One,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Plans {
    Model,
    /// The whole goal is one task.
    Single,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Policy {
    /// The specialists for the screen and the browser may be used.
    #[serde(default, skip_serializing_if = "crate::is_not")]
    pub allow_desktop: bool,
    /// Tasks of this goal at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_parallel_tasks: Option<usize>,
    /// Permanent: the time between two looks when nothing is to do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_interval_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_cycles_per_day: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catch_up: Option<CatchUp>,
    /// Permanent: after so many bad rounds the owner must look.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_consecutive_failures: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_after: Option<i64>,
    /// Its last moment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planner: Option<Plans>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    Goal,
    Day,
}

/// What a goal may spend.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Budget {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_calls: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    /// Tries of tasks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tasks: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<Period>,
}

impl Budget {
    /// What is used up.
    pub fn problem(&self, used: &Usage) -> Option<String> {
        [
            (used.tasks, self.max_tasks, "task runs"),
            (used.spent.llm_calls, self.llm_calls, "model calls"),
            (used.spent.tool_calls, self.tool_calls, "tool calls"),
            (used.spent.tokens, self.tokens, "tokens"),
        ]
        .into_iter()
        .find_map(|(used, most, what)| {
            let most = most.filter(|most| used >= *most)?;
            Some(format!("{used} of {most} {what} used"))
        })
    }

    /// What the agents may still spend. Without a limit it is all there is.
    pub fn left(&self, used: &Usage) -> Spent {
        let left = |most: Option<u64>, used: u64| most.map_or(u64::MAX, |most| most.saturating_sub(used));
        Spent {
            llm_calls: left(self.llm_calls, used.spent.llm_calls),
            tool_calls: left(self.tool_calls, used.spent.tool_calls),
            tokens: left(self.tokens, used.spent.tokens),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    #[serde(flatten)]
    pub spent: Spent,
    #[serde(default)]
    pub tasks: u64,
    #[serde(default)]
    pub period_start: i64,
}

impl Usage {
    pub fn since(now: i64) -> Self {
        Self {
            period_start: now,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub at: i64,
    pub event: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Status>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Status>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub percent: u32,
    pub note: String,
    pub updated_at: i64,
}

fn usual_priority() -> u8 {
    5
}

fn usual_retries() -> u32 {
    3
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    pub id: String,
    /// The owner's words, or its title.
    pub description: String,
    pub status: Status,
    /// "voice" or "cli"
    pub source: String,
    #[serde(default)]
    pub retries: u32,
    #[serde(default = "usual_retries")]
    pub max_retries: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_summary: Option<String>,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<i64>,
    pub updated_at: i64,
    #[serde(default)]
    pub metadata: Map<String, Value>,
    /// 1 to 10: the higher goes first.
    #[serde(default = "usual_priority")]
    pub priority: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel_reason: Option<String>,

    #[serde(default)]
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub objective: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub success_criteria: Vec<Criterion>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<Task>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub milestones: Vec<Milestone>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<Schedule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_run_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run_at: Option<i64>,
    #[serde(default)]
    pub policy: Policy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<Budget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<Entry>,
    /// Of one run of a recurring goal: the goal, and which time it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_goal_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting_for: Option<Waits>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_reason: Option<String>,
    #[serde(default)]
    pub cycles: u32,
    /// Bad rounds in a row.
    #[serde(default)]
    pub consecutive_failures: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lessons_used: Vec<String>,
    /// In one line, for the owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    /// What today's brain writes and this one does not use stays in the file.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Goal {
    /// What it is really about.
    pub fn aim(&self) -> &str {
        self.objective.as_deref().unwrap_or(&self.description)
    }

    /// It is worked on here, and not in the owner's talk.
    pub fn is_managed(&self) -> bool {
        self.kind != Kind::Request
    }

    pub fn note(&mut self, at: i64, event: &str, reason: impl Into<String>, task: Option<&str>) {
        self.history.push(Entry {
            at,
            event: event.to_owned(),
            reason: reason.into(),
            from: None,
            to: None,
            task_id: task.map(str::to_owned),
        });
        self.forget_old();
    }

    fn forget_old(&mut self) {
        let most = if self.is_managed() {
            HISTORY
        } else {
            HISTORY_OF_A_REQUEST
        };
        let many = self.history.len().saturating_sub(most);
        self.history.drain(..many);
    }

    /// The only way a status changes. `false`: it may not, and nothing did.
    pub fn turn(&mut self, now: i64, to: Status, reason: impl Into<String>) -> bool {
        self.turn_by(now, to, "status", reason, None)
    }

    pub fn turn_by(
        &mut self,
        now: i64,
        to: Status,
        event: &str,
        reason: impl Into<String>,
        task: Option<&str>,
    ) -> bool {
        let from = self.status;
        let reason = reason.into();
        if let Some(problem) = from.problem(to) {
            tracing::warn!("the goal {} did not change: {problem}. {reason}", self.id);
            return false;
        }
        self.status = to;
        self.updated_at = now;
        if matches!(to, Status::Executing | Status::InProgress) && self.started_at.is_none() {
            self.started_at = Some(now);
        }
        if to.is_over() {
            self.completed_at = Some(now);
        }
        if to != Status::Waiting {
            self.waiting_for = None;
        }
        if to != Status::Blocked {
            self.blocked_reason = None;
        }
        if from != to {
            self.history.push(Entry {
                at: now,
                event: event.to_owned(),
                reason,
                from: Some(from),
                to: Some(to),
                task_id: task.map(str::to_owned),
            });
            self.forget_old();
        }
        true
    }

    /// The step of a permanent goal that is worked on.
    pub fn step(&self) -> Option<&Milestone> {
        self.milestones.iter().find(|step| step.status == Step::Active)
    }

    /// The tasks that count now.
    pub fn scope(&self) -> impl Iterator<Item = &Task> {
        let step = self.step().map(|step| step.id.as_str());
        let is_in = move |task: &&Task| match (self.kind, step) {
            (Kind::Permanent, Some(step)) => task.milestone_id.as_deref() == Some(step),
            (Kind::Permanent, None) => false,
            _ => true,
        };
        self.tasks.iter().filter(|task| !task.is_replaced()).filter(is_in)
    }

    pub fn needs_a_plan(&self) -> bool {
        match self.kind {
            Kind::Recurring => false,
            _ if self.metadata.get("replan") == Some(&Value::Bool(true)) => true,
            Kind::Permanent if self.step().is_none() => true,
            _ => self.scope().next().is_none(),
        }
    }

    /// Nothing more happens to its tasks by itself.
    pub fn is_worked_out(&self) -> bool {
        let mut scope = self.scope().peekable();
        scope.peek().is_some() && scope.all(|task| task.status.rests())
    }

    pub fn task(&self, id: &str) -> Option<&Task> {
        self.tasks.iter().find(|task| task.id == id)
    }

    pub fn task_mut(&mut self, id: &str) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|task| task.id == id)
    }

    /// Whether a task may begin now.
    pub fn may_begin(&self, task: &Task, now: i64) -> bool {
        let is_done = |id: &String| {
            self.task(id)
                .is_some_and(|before| before.status == TaskStatus::Completed)
        };
        task.depends_on.iter().all(is_done)
            && match task.status {
                TaskStatus::Pending | TaskStatus::Ready => true,
                TaskStatus::Retry => task.next_attempt_at.unwrap_or(0) <= now,
                _ => false,
            }
    }
}
