//! Running a plan: three steps at once at most, a step after those it waits
//! for, and a failed step again when that may help.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_base::hits;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_base::time::now_ms;
use jarvis_models::talk::Later;
use tokio::time::Instant;

use super::{Check, Plan, PlanState, State, Step, Trouble};

const AT_ONCE: usize = 3;
const BEFORE_AGAIN: Duration = Duration::from_secs(1);
/// New plans for the same words.
const NEW_PLANS: u32 = 2;
/// Words whose new plans are counted. The oldest are forgotten.
const COUNTED: usize = 100;

/// An action that may have happened: never done again by itself.
pub const OUTCOME_UNKNOWN: &str = "TIMEOUT (outcome unknown)";

/// A step that went well.
#[derive(Clone, Debug, Default)]
pub struct Done {
    pub result: String,
    pub check: Option<Check>,
}

/// Whatever does the steps: the registry with the guard before it.
pub trait Hands: Send + Sync {
    /// One call. It ends itself when `stop` says so.
    fn run<'a>(&'a self, step: &'a Step, stop: &'a Stop) -> Later<'a, Result<Done, String>>;
}

/// A plan that others may look at while it runs.
pub type Shared = Arc<Mutex<Plan>>;

pub fn look(plan: &Shared) -> MutexGuard<'_, Plan> {
    plan.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Each tool is used once at a time, and not again at once.
type Line = Arc<tokio::sync::Mutex<Option<Instant>>>;

pub struct Runner {
    gap: Duration,
    lines: Mutex<HashMap<String, Line>>,
    /// How often a plan was made anew for these words.
    anew: Mutex<VecDeque<(String, u32)>>,
}

/// JARVIS's own levels refused it. Trying again cannot raise them.
pub fn is_permission_denial(text: &str) -> bool {
    hits!(
        r"PERMISSION_DENIED|permission level \d|^permission denied\.?$|full[- ]control session",
        "i",
        text.trim()
    )
}

pub fn trouble(error: &str) -> Trouble {
    let e = error.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| e.contains(word));
    // It said that it worked, and nothing is there: doing it again blindly is no repair.
    if e.starts_with("verification_failed") || error.contains(OUTCOME_UNKNOWN) {
        Trouble::Fatal
    } else if has(&["abort", "cancelled"]) {
        Trouble::Abort
    } else if has(&["timeout", "timed out"]) {
        Trouble::Timeout
    } else if is_permission_denial(error) || has(&["allowlist", "policy", "no open application"]) {
        Trouble::Fatal
    } else if has(&["permission", "access denied"]) {
        Trouble::Permission
    } else if has(&[
        "not registered",
        "not found",
        "missing required argument",
        "expects type",
        "must be one of",
        "invalid arguments for tool",
        "unknown tool",
        "is not set",
        "api key",
        "unauthorized",
        "rate_limited",
        "rate limit",
    ]) || hits!(r"unknown \w+ action", &e)
    {
        Trouble::Fatal
    } else {
        Trouble::Transient
    }
}

impl Runner {
    pub fn new(settings: &Settings) -> Self {
        Self {
            gap: Duration::from_millis(settings.amount("JARVIS_MIN_TOOL_GAP_MS", 250.0) as u64),
            lines: Mutex::default(),
            anew: Mutex::default(),
        }
    }

    /// Whether a new plan may be made for the same words. Asking counts.
    pub fn may_plan_anew(&self, goal: &str) -> bool {
        let mut anew = self.anew.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, times)) = anew.iter_mut().find(|(known, _)| known == goal) {
            if *times >= NEW_PLANS {
                return false;
            }
            *times += 1;
            return true;
        }
        if anew.len() >= COUNTED {
            anew.pop_front();
        }
        anew.push_back((goal.to_owned(), 1));
        true
    }

    /// Whether these words had all their new plans.
    fn is_worn_out(&self, goal: &str) -> bool {
        let anew = self.anew.lock().unwrap_or_else(PoisonError::into_inner);
        anew.iter().any(|(known, times)| known == goal && *times >= NEW_PLANS)
    }

    /// The owner may ask for the same again.
    pub fn forget(&self, goal: &str) {
        self.anew
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(known, _)| known != goal);
    }

    /// Until every step is over, or `stop`.
    pub async fn run(&self, plan: &Shared, hands: &dyn Hands, stop: &Stop) {
        let goal = look(plan).goal.clone();
        if self.is_worn_out(&goal) {
            tracing::warn!("these words had {NEW_PLANS} new plans; not run again");
            let mut plan = look(plan);
            plan.state = PlanState::Failed;
            for step in plan.steps.iter_mut().filter(|step| step.state == State::Pending) {
                step.state = State::Skipped;
                step.error = Some("Skipped by planner retry guard".into());
            }
            self.forget(&goal);
            return;
        }
        look(plan).state = PlanState::Running;
        let rounds = look(plan).steps.len() * 5;
        for _ in 0..rounds {
            if stop.is_stopped() {
                break;
            }
            let ready = {
                let mut plan = look(plan);
                if plan.steps.iter().all(|step| step.state.is_over()) {
                    break;
                }
                let ready = ready(&plan);
                if ready.is_empty() {
                    give_up_what_waits(&mut plan);
                    break;
                }
                ready
            };
            let steps = ready.iter().take(AT_ONCE).map(|id| self.step(plan, id, hands, stop));
            futures_util::future::join_all(steps).await;
        }
        let mut plan = look(plan);
        if stop.is_stopped() && !plan.steps.iter().all(|step| step.state.is_over()) {
            plan.state = PlanState::Interrupted;
            for step in plan.steps.iter_mut().filter(|step| !step.state.is_over()) {
                step.state = State::Skipped;
            }
            return;
        }
        let over = plan.steps.iter().all(|step| step.state.is_over());
        let good = over && plan.count(State::Failed) == 0;
        plan.state = if good { PlanState::Completed } else { PlanState::Failed };
        if good {
            self.forget(&goal);
        }
    }

    async fn step(&self, plan: &Shared, id: &str, hands: &dyn Hands, stop: &Stop) {
        let change = |with: &dyn Fn(&mut Step)| {
            if let Some(step) = look(plan).step_mut(id) {
                with(step);
            }
        };
        change(&|step| {
            step.state = State::Running;
            step.started = Some(now_ms());
        });
        let Some(step) = look(plan).step(id).cloned() else {
            return;
        };
        let line = {
            let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(lines.entry(step.tool.clone()).or_default())
        };
        let outcome = {
            let mut last = line.lock().await;
            // From start to start, and never before the first call: a slow tool needs no wait.
            if let Some(last) = *last {
                tokio::time::sleep_until(last + self.gap).await;
            }
            *last = Some(Instant::now());
            if stop.is_stopped() {
                Err("interrupted".to_owned())
            } else {
                hands.run(&step, stop).await
            }
        };
        let error = match outcome {
            Ok(done) => {
                change(&|step| {
                    step.result = Some(done.result.clone());
                    step.check.clone_from(&done.check);
                    step.state = State::Done;
                    step.ended = Some(now_ms());
                });
                return;
            }
            Err(error) => error,
        };
        let trouble = trouble(&error);
        let tries = step.tries + 1;
        let again =
            !matches!(trouble, Trouble::Fatal | Trouble::Abort) && tries <= step.may_retry && !stop.is_stopped();
        tracing::warn!(
            "step {id} failed, try {tries} of {} ({trouble:?}): {error}",
            step.may_retry + 1
        );
        change(&|step| {
            step.error = Some(error.clone());
            step.tries = tries;
            step.trouble = Some(trouble);
            step.state = if again { State::Retry } else { State::Failed };
            step.ended = Some(now_ms());
        });
        if again {
            let _ = stop.unless(tokio::time::sleep(BEFORE_AGAIN * (1 << (tries - 1)))).await;
            change(&|step| step.state = State::Pending);
        }
    }
}

fn ready(plan: &Plan) -> Vec<String> {
    let is_over = |id: &String| {
        plan.step(id)
            .is_some_and(|step| matches!(step.state, State::Done | State::Skipped))
    };
    let ready = plan
        .steps
        .iter()
        .filter(|step| step.state == State::Pending && step.waits_for.iter().all(is_over));
    ready.map(|step| step.id.clone()).collect()
}

/// Nothing can start any more: what waits for a failed step did not run
/// because of it.
fn give_up_what_waits(plan: &mut Plan) {
    fn cause<'p>(plan: &'p Plan, step: &Step, seen: &mut Vec<String>) -> Option<&'p Step> {
        for id in &step.waits_for {
            if seen.contains(id) {
                continue;
            }
            seen.push(id.clone());
            let Some(on) = plan.step(id) else { continue };
            // The one that really failed, also over one that did not run.
            let found = match on.state {
                State::Failed => on.blocked_by.as_ref().and_then(|id| plan.step(id)).or(Some(on)),
                State::Pending => cause(plan, on, seen),
                _ => None,
            };
            if found.is_some() {
                return found;
            }
        }
        None
    }
    for i in 0..plan.steps.len() {
        if plan.steps[i].state != State::Pending {
            continue;
        }
        let cause = cause(plan, &plan.steps[i], &mut Vec::new()).map(|step| (step.id.clone(), step.tool.clone()));
        let step = &mut plan.steps[i];
        step.state = State::Failed;
        step.error = Some(match &cause {
            Some((_, tool)) => format!("Did not run: it depends on \"Call {tool}\", which failed."),
            None => "Deadlock: dependencies never resolved".into(),
        });
        step.blocked_by = cause.map(|(id, _)| id);
    }
}
