//! A plan: steps, each a call of a tool, and which of them waits for which
//! (`core/taskGraphEngine.ts`). Steps of one answer of a model do not wait for
//! each other, unless one says so with `_depends_on`.

pub mod check;
pub mod judge;
pub mod recover;
pub mod run;

use jarvis_base::replaced;
use jarvis_models::talk::ToolCall;
use serde::Serialize;
use serde_json::{Map, Value};

pub type Args = Map<String, Value>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Pending,
    Running,
    Done,
    Failed,
    /// Failed, and waits for its next try.
    Retry,
    /// Left out: refused before the start, or the plan was stopped.
    Skipped,
}

impl State {
    pub fn is_over(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Skipped)
    }
}

/// How a failed step is dealt with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Trouble {
    Timeout,
    Abort,
    Permission,
    /// May work the next time.
    Transient,
    /// The same call fails the same way.
    Fatal,
}

/// What a look afterwards showed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    /// `false`: it could not be looked at.
    pub verified: bool,
    pub evidence: String,
}

#[derive(Clone, Debug, Default)]
pub struct Step {
    pub id: String,
    pub tool: String,
    pub args: Args,
    pub waits_for: Vec<String>,
    pub state: State,
    pub tries: u32,
    /// Tries after the first.
    pub may_retry: u32,
    pub result: Option<String>,
    pub error: Option<String>,
    pub trouble: Option<Trouble>,
    pub check: Option<Check>,
    /// It never ran because this step failed. The two are tried again together.
    pub blocked_by: Option<String>,
    /// Milliseconds since 1970.
    pub started: Option<u64>,
    pub ended: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlanState {
    #[default]
    Building,
    Running,
    Completed,
    Failed,
    Interrupted,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub id: String,
    /// The owner's words.
    pub goal: String,
    pub steps: Vec<Step>,
    pub state: PlanState,
}

/// What is known about a tool before it is used.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    pub risk: Risk,
    /// The arguments it cannot do without.
    pub needs: Vec<String>,
    /// Tools that can do the same.
    pub instead: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Risk {
    /// Only reads.
    #[default]
    Low,
    Medium,
    High,
}

/// How a tool did so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Past {
    pub calls: u32,
    pub good: u32,
    pub failed_in_a_row: u32,
    /// It failed so often that it counts as broken.
    pub broken: bool,
    pub usual_ms: f64,
    pub last_failure: Option<String>,
}

/// The tools JARVIS has, as a plan needs to know them.
pub trait Tools: Send + Sync {
    /// `None`: there is no such tool.
    fn facts(&self, tool: &str) -> Option<Facts>;
    fn past(&self, tool: &str) -> Past;
}

/// The arguments as an object. A model that writes no JSON gives its words as `raw`.
fn arguments(written: &str) -> Args {
    match serde_json::from_str(written) {
        Ok(Value::Object(args)) => args,
        _ => Args::from_iter([("raw".to_owned(), written.into())]),
    }
}

impl Plan {
    /// The calls of one answer.
    ///
    /// # Errors
    /// Steps that wait for each other in a circle.
    pub fn from_calls(goal: &str, calls: &[ToolCall]) -> Result<Self, String> {
        let names: Vec<String> = calls
            .iter()
            .enumerate()
            .map(|(i, call)| {
                format!(
                    "task_{}_{}",
                    i + 1,
                    replaced!(&call.function.name, "[^a-z0-9]", "gi", "_")
                )
            })
            .collect();
        let steps = calls.iter().enumerate().map(|(i, call)| {
            let mut args = arguments(&call.function.arguments);
            let waits = args.remove("_depends_on").unwrap_or_default();
            let waits = waits.as_array().into_iter().flatten().filter_map(Value::as_u64);
            let waits = waits.filter_map(|n| usize::try_from(n).ok()).filter(|n| *n != i);
            Step {
                id: names[i].clone(),
                tool: call.function.name.clone(),
                args,
                waits_for: waits.filter_map(|n| names.get(n).cloned()).collect(),
                may_retry: 2,
                ..Step::default()
            }
        });
        let plan = Self {
            id: format!("graph_{}", jarvis_base::time::now_ms()),
            goal: goal.to_owned(),
            steps: steps.collect(),
            state: PlanState::Building,
        };
        match plan.circle() {
            Some(id) => Err(format!("[TaskGraph] Circular dependency detected at node \"{id}\"")),
            None => Ok(plan),
        }
    }

    /// A step that waits for itself, over others.
    fn circle(&self) -> Option<&str> {
        fn follow<'p>(plan: &'p Plan, id: &'p str, way: &mut Vec<&'p str>, seen: &mut Vec<&'p str>) -> Option<&'p str> {
            if way.contains(&id) {
                return Some(id);
            }
            if seen.contains(&id) {
                return None;
            }
            seen.push(id);
            way.push(id);
            let found = plan
                .step(id)?
                .waits_for
                .iter()
                .find_map(|on| follow(plan, on, way, seen));
            way.pop();
            found
        }
        let mut seen = Vec::new();
        self.steps
            .iter()
            .find_map(|step| follow(self, &step.id, &mut Vec::new(), &mut seen))
    }

    pub fn step(&self, id: &str) -> Option<&Step> {
        self.steps.iter().find(|step| step.id == id)
    }

    fn step_mut(&mut self, id: &str) -> Option<&mut Step> {
        self.steps.iter_mut().find(|step| step.id == id)
    }

    /// Steps that change something are not tried again by themselves: a text
    /// would be typed three times.
    pub fn retry_only_what_reads(&mut self, tools: &dyn Tools) {
        for step in &mut self.steps {
            if tools.facts(&step.tool).is_some_and(|facts| facts.risk != Risk::Low) {
                step.may_retry = 0;
            }
        }
    }

    pub fn count(&self, state: State) -> usize {
        self.steps.iter().filter(|step| step.state == state).count()
    }

    /// The steps that never ran because this one failed, also over others.
    fn blocked_by(&self, id: &str) -> Vec<String> {
        let mut reached = vec![id.to_owned()];
        loop {
            let more = self
                .steps
                .iter()
                .filter(|step| step.state == State::Failed && step.blocked_by.is_some());
            let more = more.filter(|step| step.waits_for.iter().any(|on| reached.contains(on)));
            let more: Vec<String> = more
                .map(|step| step.id.clone())
                .filter(|id| !reached.contains(id))
                .collect();
            if more.is_empty() {
                reached.remove(0);
                return reached;
            }
            reached.extend(more);
        }
    }

    /// Failed steps, and those that waited for them, may run again.
    pub fn reset(&mut self, ids: &[String]) {
        for id in ids {
            if self.step(id).is_none_or(|step| step.state != State::Failed) {
                continue;
            }
            for id in std::iter::once(id.clone()).chain(self.blocked_by(id)) {
                if let Some(step) = self.step_mut(&id) {
                    step.state = State::Pending;
                    step.error = None;
                    step.blocked_by = None;
                }
            }
        }
        self.state = PlanState::Running;
    }

    /// For the log.
    pub fn in_short(&self) -> String {
        let state = serde_json::to_value(self.state).unwrap_or_default();
        format!(
            "Graph \"{}\": {}/{} done, {} failed. Status: {}",
            self.id,
            self.count(State::Done),
            self.steps.len(),
            self.count(State::Failed),
            state.as_str().unwrap_or_default()
        )
    }
}
