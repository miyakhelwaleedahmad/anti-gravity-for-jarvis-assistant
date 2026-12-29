//! A task failed: what kind of failure it is, and what is done about it
//! (`core/goalRecovery.ts`). What may have changed something outside JARVIS is
//! never simply done again.

use std::fmt::Write as _;

use jarvis_base::hits;
use jarvis_base::settings::Settings;
use jarvis_base::signature::signature;

use crate::life::{Class, Effects, Task, TaskStatus, Waits};
use crate::{clip, iso};

/// Stands in a message when JARVIS stopped waiting for something that may still happen.
pub const UNKNOWN: &str = jarvis_core::plan::run::OUTCOME_UNKNOWN;

const NO_MODEL: &str = "MODEL_UNAVAILABLE";
const OTHER_MODEL: &str = "MODEL_IDENTITY_UNCONFIRMED";
pub const NO_TOOLS_LEFT: &str = "TOOL_BUDGET_EXHAUSTED";
pub const NOT_CHECKED: &str = "VERIFICATION_INCONCLUSIVE";

/// How a question to the owner ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Denied,
    TimedOut,
    /// There is nobody to ask.
    Unavailable,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Failure {
    /// When whoever tells of it knows.
    pub class: Option<Class>,
    /// A word for machines.
    pub code: String,
    pub message: String,
    pub asked: Option<Asked>,
    /// The tool it was.
    pub tool: String,
    /// Every cause, when there is more than one. `code` leads.
    pub causes: Vec<String>,
}

impl Failure {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            ..Self::default()
        }
    }

    pub fn of(class: Class, message: impl Into<String>) -> Self {
        Self {
            class: Some(class),
            ..Self::new(message)
        }
    }

    #[must_use]
    pub fn coded(mut self, code: &str) -> Self {
        code.clone_into(&mut self.code);
        self
    }

    fn others(&self) -> impl Iterator<Item = &str> {
        self.causes.iter().map(String::as_str).filter(|one| *one != self.code)
    }

    /// Its name, the same each time it happens.
    pub fn signature(&self) -> String {
        let mut message = String::new();
        if of_code(&self.code).is_some() {
            message.push_str(&self.code);
            let mut others: Vec<&str> = self.others().collect();
            others.sort_unstable();
            if !others.is_empty() {
                let _ = write!(message, " (+{})", others.join("+"));
            }
            message.push_str(": ");
        }
        message.push_str(&self.message);
        signature(&self.part(), &self.tool, &message)
    }

    /// The part of JARVIS it belongs to.
    pub fn part(&self) -> String {
        if self.tool.is_empty() {
            "goal_task".into()
        } else {
            format!("tool:{}", self.tool)
        }
    }

    pub fn classify(&self) -> Class {
        if let Some(class) = self.class {
            return class;
        }
        if self.asked.is_some() || self.code == "APPROVAL_DENIED" {
            return Class::Approval;
        }
        // Before the words about time: "ran past its 15 s" would do it again.
        if self.may_have_happened() {
            return Class::OutcomeUnknown;
        }
        // Of several causes the model's decides, and never a budget next to it.
        let is_cause = |code: &&str| self.causes.iter().any(|one| one == code);
        let model = [OTHER_MODEL, NO_MODEL].into_iter().find(is_cause);
        if let Some(class) = of_code(model.unwrap_or(&self.code)) {
            return class;
        }
        let text = format!("{} {}", self.code, self.message);
        if hits!(
            r"\b(BUDGET|budget (?:is )?(?:used|exceeded|exhausted)|BudgetExceeded)",
            "i",
            &text
        ) {
            Class::Budget
        } else if hits!(r"\bDEPENDENCY_FAILED\b|depends on .* ended", "i", &text) {
            Class::Dependency
        } else if hits!(
            r"\b(PERMISSION_DENIED|RISK_REFUSED|NOT_ALLOWED|permission level|full control|refused by safety policy|outside (?:its|the) scope)\b",
            "i",
            &text
        ) {
            Class::Permission
        } else if hits!(
            r"\b(RATE_LIMITED|rate[- ]limit|429|503|502|504|overloaded|ECONNRESET|ECONNREFUSED|ETIMEDOUT|ENOTFOUND|EAI_AGAIN|fetch failed|socket hang up|network|timed? ?out|TIMED_OUT|STALLED|ROOT_LIMIT|temporarily unavailable|service unavailable)\b",
            "i",
            &text
        ) {
            Class::Transient
        } else if hits!(
            r"\b(conflict|contradict|disagree|insufficient evidence|low confidence|no sources?|not verified|verification found)\b",
            "i",
            &text
        ) {
            Class::Evidence
        } else if hits!(
            r"\b(NOT_A_SPECIALIST|SPAWN_REJECTED|unknown tool|not registered|invalid argument|not supported|cannot do that|no such specialist)\b",
            "i",
            &text
        ) {
            Class::InvalidPlan
        } else if hits!(r"\b(INTERRUPTED|shutting down|restart(?:ed)?|paused by)\b", "i", &text) {
            Class::Interrupted
        } else {
            Class::Unrecoverable
        }
    }

    fn may_have_happened(&self) -> bool {
        self.code.contains(UNKNOWN) || self.message.contains(UNKNOWN)
    }
}

fn of_code(code: &str) -> Option<Class> {
    Some(match code {
        NO_MODEL => Class::Dependency,
        OTHER_MODEL => Class::Configuration,
        NO_TOOLS_LEFT => Class::Budget,
        NOT_CHECKED => Class::Inconclusive,
        _ => return None,
    })
}

fn cause(code: &str) -> &str {
    match code {
        NO_MODEL => "a part's model did not answer",
        OTHER_MODEL => "the provider did not confirm the configured model",
        NO_TOOLS_LEFT => "the agents' tool budget ran out (JARVIS_AGENT_BUDGET_TOOL_CALLS)",
        "BUDGET_EXCEEDED" => "an agent's model-call budget ran out",
        other => other,
    }
}

/// The time to the next try: each one waits longer than the one before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Again {
    pub first_ms: f64,
    pub times: f64,
    pub most_ms: f64,
}

impl Default for Again {
    fn default() -> Self {
        Self {
            first_ms: 30_000.0,
            times: 4.0,
            most_ms: 1_800_000.0,
        }
    }
}

impl Again {
    pub fn of(settings: &Settings) -> Self {
        let usual = Self::default();
        Self {
            first_ms: settings.amount("JARVIS_GOAL_RETRY_BASE_MS", usual.first_ms),
            most_ms: settings.amount("JARVIS_GOAL_RETRY_MAX_MS", usual.most_ms),
            ..usual
        }
    }

    #[allow(clippy::cast_possible_truncation, reason = "a time to wait, far below the limit")]
    pub fn after(&self, attempt: u32) -> i64 {
        let turns = i32::try_from(attempt.saturating_sub(1)).unwrap_or(i32::MAX);
        (self.first_ms * self.times.powi(turns)).round().min(self.most_ms) as i64
    }
}

/// What becomes of the goal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// It goes on; its other tasks may still do it.
    GoOn,
    PlanAnew,
    Wait(Waits),
    /// The owner must look.
    Block,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub task: TaskStatus,
    pub again_at: Option<i64>,
    pub waits: Option<Waits>,
    pub then: Then,
    /// In words, for the history.
    pub action: String,
    /// What to do otherwise the next time.
    pub advice: Option<String>,
    /// Whether this try counts.
    pub counts: bool,
}

impl Decision {
    fn new(task: TaskStatus, then: Then, action: impl Into<String>) -> Self {
        Self {
            task,
            again_at: None,
            waits: None,
            then,
            action: action.into(),
            advice: None,
            counts: false,
        }
    }

    fn advising(mut self, advice: impl Into<String>) -> Self {
        self.advice = Some(advice.into());
        self
    }

    fn counted(mut self) -> Self {
        self.counts = true;
        self
    }

    fn again(mut self, at: i64) -> Self {
        self.again_at = Some(at);
        self
    }
}

/// `tools`: how many calls the try made, when that is known.
pub fn decide(task: &Task, failure: &Failure, class: Class, tools: Option<u64>, now: i64, again: &Again) -> Decision {
    let mut decision = decide_one(task, failure, class, tools, now, again);
    let also: Vec<&str> = failure.others().map(cause).collect();
    if !also.is_empty() {
        let _ = write!(decision.action, "; also: {}", also.join("; "));
    }
    decision
}

fn decide_one(task: &Task, failure: &Failure, class: Class, tools: Option<u64>, now: i64, again: &Again) -> Decision {
    use TaskStatus::{Blocked, Failed, NeedsReview, Ready, Retry, Waiting};
    let has_tries = task.attempts < task.max_attempts;
    let has_acted = task.side_effects == Effects::Possible && tools != Some(0);
    let what = clip(&failure.message, 200);

    if class == Class::OutcomeUnknown || failure.may_have_happened() {
        let action = "needs review: JARVIS stopped waiting for it or stopped it part way, so it may have acted; check \
                      before it runs again";
        return Decision::new(NeedsReview, Then::Block, action);
    }
    match class {
        Class::Approval if matches!(failure.asked, Some(Asked::TimedOut | Asked::Unavailable)) => {
            let action = "waiting: nobody answered the approval request; say \"resume goal\" when you are there to \
                          answer it";
            let mut decision = Decision::new(Waiting, Then::Wait(Waits::Approval), action);
            decision.waits = Some(Waits::Approval);
            return decision;
        }
        Class::Approval => {
            let action = "blocked: the action was not approved; the goal waits for you to change it or resume it";
            return Decision::new(Blocked, Then::Block, action)
                .advising("the user declined an action; find a way that does not need it, or ask first");
        }
        Class::Permission => {
            return Decision::new(Blocked, Then::Block, format!("blocked: {what}"))
                .advising("the step needs a permission the goal does not have");
        }
        Class::Budget => {
            let action = "waiting: the goal's budget is used up";
            return Decision::new(Ready, Then::Wait(Waits::Budget), action);
        }
        Class::Interrupted if has_acted => {
            let action = "needs review: stopped while it could have been acting on the desktop, browser or files; check \
                          before it runs again";
            return Decision::new(NeedsReview, Then::Block, action);
        }
        Class::Interrupted => {
            let action = "will run again (it was interrupted and changes nothing outside JARVIS)";
            return Decision::new(Ready, Then::GoOn, action);
        }
        Class::Configuration => {
            let action =
                format!("blocked: {what}; check the model setting (the provider did not confirm the configured model)");
            return Decision::new(Blocked, Then::Block, action)
                .advising("the configured model could not be confirmed; the owner must correct the model setting");
        }
        Class::Inconclusive => {
            return Decision::new(NeedsReview, Then::Block, format!("needs review: {what}"));
        }
        Class::InvalidPlan => {
            let advice = format!("a step failed because it could not work as planned ({what}); plan it differently");
            return Decision::new(Failed, Then::PlanAnew, "re-planning: this step cannot work as planned")
                .advising(advice)
                .counted();
        }
        Class::Transient | Class::Dependency | Class::Evidence | Class::Unrecoverable | Class::OutcomeUnknown => {}
    }

    if has_acted {
        let action = format!(
            "blocked: it failed after acting on the desktop, browser or files ({what}); repeating it might act twice"
        );
        return Decision::new(Blocked, Then::Block, action).counted();
    }
    if class == Class::Unrecoverable || !has_tries {
        let action = if has_tries {
            format!("failed: {what}")
        } else {
            format!("failed after {} attempt(s): {what}", task.attempts)
        };
        return Decision::new(Failed, Then::GoOn, action)
            .advising(format!("\"{}\" failed: {what}", task.title))
            .counted();
    }
    let wait = again.after(task.attempts);
    if class == Class::Dependency {
        let at = now + wait * 2;
        let action = format!("retry at {}: something it needs is unavailable ({what})", iso(at));
        let mut decision = Decision::new(Retry, Then::GoOn, action).again(at).counted();
        decision.waits = Some(Waits::Service);
        return decision;
    }
    let at = now + wait;
    if class == Class::Evidence {
        let action = format!("retry at {} with other sources: {what}", iso(at));
        let advice = format!(
            "the previous attempt's evidence was weak or contradictory ({what}); use different, more reliable sources \
             and cite them"
        );
        return Decision::new(Retry, Then::GoOn, action)
            .advising(advice)
            .again(at)
            .counted();
    }
    Decision::new(Retry, Then::GoOn, format!("retry at {}: {what}", iso(at)))
        .again(at)
        .counted()
}
