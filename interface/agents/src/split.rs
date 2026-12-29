//! Whether an agent takes helpers or does its work itself
//! (`core/agents/spawnPolicy.ts`). Helpers cost questions to a model, places and
//! time, so splitting has to be worth it. What is done already is taken from
//! there, and nobody hands on the whole of their own task.

use jarvis_core::words::alike::alike;
use serde::{Deserialize, Serialize};

const SAME_TASK: f64 = 0.8;
/// Below so much work a helper is not worth it.
const WORTH_IT: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Way {
    /// A helper does it.
    Spawn,
    #[serde(rename = "SELF")]
    Itself,
    /// It is done already.
    Reuse,
    /// Somebody does it right now.
    Subscribe,
    /// Nobody here can.
    AskParent,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Part {
    pub description: String,
    pub role: String,
    /// Other parts of the list that come first.
    pub depends_on: Vec<usize>,
    /// About one for each call of a tool or a model.
    pub estimated_units: usize,
    pub capabilities: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub index: usize,
    pub action: Way,
    pub reason: String,
    /// The task that did it, or does it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub existing_task_id: Option<String>,
}

#[allow(
    clippy::struct_excessive_bools,
    reason = "the questions that were asked, each with its answer"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Questions {
    pub divisible: bool,
    pub independent: bool,
    pub parallelism_helps: bool,
    pub enough_work: bool,
    pub budget_left: bool,
    pub depth_available: bool,
    pub capabilities_available: bool,
    pub duplicate_work: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Decision {
    pub decision: Way,
    pub reasons: Vec<String>,
    pub plan: Vec<Step>,
    pub questions: Questions,
}

/// Another task of the same request.
#[derive(Clone, Debug, Default)]
pub struct Other {
    pub task: String,
    pub role: String,
    pub description: String,
}

/// The one who decides, and how things are.
#[derive(Clone, Debug, Default)]
pub struct Around {
    pub own_task: String,
    pub own_capabilities: Vec<String>,
    pub can_spawn: bool,
    /// Helpers it may still have.
    pub child_slots_left: usize,
    /// Helpers there may still be, for everybody.
    pub global_slots_left: usize,
    pub concurrency: usize,
    pub llm_calls_left: u64,
    pub tool_calls_left: u64,
    pub allowed_child_roles: Vec<String>,
    pub known_roles: Vec<String>,
    pub active: Vec<Other>,
    pub finished: Vec<Other>,
}

pub fn decide(parts: &[Part], around: &Around) -> Decision {
    let units: usize = parts.iter().map(|part| part.estimated_units.max(1)).sum();
    let alone = parts.iter().filter(|part| part.depends_on.is_empty()).count();
    let knows = |role: &String| around.known_roles.contains(role) && around.allowed_child_roles.contains(role);
    let can_itself = |part: &Part| {
        part.capabilities
            .iter()
            .all(|one| around.own_capabilities.contains(one))
    };
    let n = parts.len() as u64;
    let mut questions = Questions {
        divisible: parts.len() >= 2,
        independent: alone >= 2,
        parallelism_helps: alone >= 2 && around.concurrency > 1,
        enough_work: units >= WORTH_IT,
        budget_left: around.llm_calls_left >= n || around.tool_calls_left >= 2 * n,
        depth_available: around.can_spawn && around.child_slots_left > 0 && around.global_slots_left > 0,
        capabilities_available: parts.iter().all(|part| knows(&part.role)),
        duplicate_work: false,
    };

    let mut plan: Vec<Step> = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let same = |all: &[Other]| {
            let found = all
                .iter()
                .find(|other| other.role == part.role && alike(&other.description, &part.description) >= SAME_TASK);
            found.map(|other| other.task.clone())
        };
        let (action, reason, existing) = if alike(&part.description, &around.own_task) >= SAME_TASK {
            let why = "this is the agent's own whole task; delegating it would only pass it down";
            (Way::Itself, why.to_owned(), None)
        } else if let Some(done) = same(&around.finished) {
            (Way::Reuse, "a finished task already answered this".into(), Some(done))
        } else if let Some(running) = same(&around.active) {
            let why = "another agent is already doing this; follow its findings";
            (Way::Subscribe, why.into(), Some(running))
        } else if !knows(&part.role) {
            let nobody = format!("no allowed child role \"{}\"", part.role);
            if can_itself(part) {
                (Way::Itself, format!("{nobody}; the agent can do it itself"), None)
            } else {
                let lacks = part.capabilities.join(", ");
                (Way::AskParent, format!("{nobody} and the agent lacks {lacks}"), None)
            }
        } else {
            (Way::Spawn, "independent part of the work".into(), None)
        };
        questions.duplicate_work |= existing.is_some();
        plan.push(Step {
            index,
            action,
            reason,
            existing_task_id: existing,
        });
    }

    let mut reasons = Vec::new();
    let mut never: Vec<&str> = Vec::new();
    if !around.can_spawn {
        never.push("at the depth limit: this agent may not create children");
    } else if around.child_slots_left == 0 {
        never.push("this agent already has its maximum number of active children");
    } else if around.global_slots_left == 0 {
        never.push("the system has its maximum number of active agents");
    }
    if !questions.budget_left {
        never.push("not enough budget left for children");
    }
    // A part that needs what this agent cannot goes to a helper however small it is.
    let mut not_worth_it: Vec<String> = Vec::new();
    if !questions.enough_work {
        not_worth_it.push(format!(
            "too little work to split ({units} unit(s), threshold {WORTH_IT})"
        ));
    }
    let to_helpers = |plan: &[Step]| plan.iter().filter(|step| step.action == Way::Spawn).count();
    if !questions.divisible && to_helpers(&plan) <= 1 {
        not_worth_it.push("the work is not divisible".into());
    }
    for step in plan.iter_mut().filter(|step| step.action == Way::Spawn) {
        let part = &parts[step.index];
        match (never.first(), not_worth_it.first()) {
            (Some(why), _) if can_itself(part) => (step.action, step.reason) = (Way::Itself, (*why).to_owned()),
            (Some(why), _) => {
                step.action = Way::AskParent;
                step.reason = format!("{why}, and the agent lacks the capability");
            }
            (None, Some(why)) if can_itself(part) => (step.action, step.reason) = (Way::Itself, why.clone()),
            _ => {}
        }
    }
    reasons.extend(never.iter().map(|why| (*why).to_owned()));
    let said = plan
        .iter()
        .any(|step| step.action == Way::Itself && not_worth_it.contains(&step.reason));
    if never.is_empty() && said {
        reasons.append(&mut not_worth_it);
    }

    let wanted = to_helpers(&plan);
    let places = around.child_slots_left;
    if never.is_empty() && wanted > places {
        for step in plan.iter_mut().filter(|step| step.action == Way::Spawn).skip(places) {
            step.action = Way::Itself;
            step.reason = "no child slot left; done by the agent itself".into();
        }
        reasons.push(format!("only {places} child slot(s) left for {wanted} part(s)"));
    }
    let helpers = to_helpers(&plan);
    if helpers > 0 {
        reasons.push(format!("{helpers} part(s) for children"));
        if questions.parallelism_helps {
            reasons.push(format!("{alone} independent part(s) can run at the same time"));
        } else if !questions.independent {
            reasons.push("parts depend on each other; children run in order".into());
        }
    }
    if questions.duplicate_work {
        reasons.push("some parts duplicate work already done or running".into());
    }
    let has = |way| plan.iter().any(|step| step.action == way);
    let decision = if helpers > 0 {
        Way::Spawn
    } else if has(Way::AskParent) {
        Way::AskParent
    } else if has(Way::Subscribe) {
        Way::Subscribe
    } else if has(Way::Reuse) && !has(Way::Itself) {
        Way::Reuse
    } else {
        Way::Itself
    };
    if reasons.is_empty() {
        let why = if decision == Way::Itself {
            "doing the work directly is cheaper"
        } else {
            "see the plan"
        };
        reasons.push(why.into());
    }
    Decision {
        decision,
        reasons,
        plan,
        questions,
    }
}
