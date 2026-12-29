//! What an agent may use (`core/agents/permissions.ts`). A helper never gets
//! more than the one it helps, and a wish for more is refused and not made
//! smaller, so that it is seen. No model chooses permissions. A scope only
//! narrows what an agent may try: each call still goes through the guard.

use std::collections::BTreeSet;

use jarvis_guard::risk::{Args, word};
use jarvis_tools::about::About;
use serde::{Deserialize, Serialize};

/// They change JARVIS's own permissions, stop the owner's request, make agents
/// by another way than the crew's, or choose the owner's models.
const NEVER: [&str; 7] = [
    "enable_full_control_session",
    "disable_full_control_session",
    "cancel_current_action",
    "delegate_task",
    "agent_status",
    "cancel_agent_task",
    "model_settings",
];
const NEVER_ACTION: &str = "control_system:restart_jarvis";
/// Level 4 needs a code typed by the owner.
pub const MOST_RISK: u8 = 3;

/// The tools, as far as a scope needs to know them.
pub trait Known {
    fn about(&self, tool: &str) -> Option<&About>;
    fn names(&self) -> Vec<&str>;
}

/// `tools`: a name for all of a tool, or `name:action` for one action.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scope {
    pub tools: Vec<String>,
    /// The highest risk of one call, 0 to 4.
    pub max_risk: u8,
    /// Whether it may have helpers.
    pub can_spawn: bool,
}

/// What a helper is wished to have, within what it may.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Wish {
    pub tools: Option<Vec<String>>,
    pub max_risk: Option<u8>,
    pub can_spawn: Option<bool>,
}

pub fn parts(entry: &str) -> (&str, Option<&str>) {
    entry
        .split_once(':')
        .map_or((entry, None), |(tool, action)| (tool, Some(action)))
}

/// Whether `entries` allow this. All of a tool needs an entry for all of it.
pub fn covers(entries: &[String], wanted: &str) -> bool {
    let (tool, action) = parts(wanted);
    entries.iter().map(|entry| parts(entry)).any(|(known, only)| {
        known == tool && (only.is_none() || (only == action && action.is_some_and(|action| !action.is_empty())))
    })
}

/// Never for an agent, whatever its role says. A tool that writes to people or plans for later belongs in
/// `NEVER` too; there is none yet.
pub fn is_never(entry: &str) -> bool {
    NEVER.contains(&parts(entry).0) || entry == NEVER_ACTION
}

fn once(entries: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    entries.into_iter().filter(|entry| seen.insert(entry.clone())).collect()
}

/// A tool with one action that is never given is taken apart, so that this action stays out.
fn without_never(entries: Vec<String>, tools: &dyn Known) -> Vec<String> {
    let kept = entries.into_iter().filter(|entry| !is_never(entry)).flat_map(|entry| {
        let has_one = parts(NEVER_ACTION).0 == entry;
        let actions = tools.about(&entry).and_then(|about| about.actions.as_ref());
        match actions.filter(|_| has_one) {
            None => vec![entry],
            Some(actions) => {
                let all = actions.iter().map(|action| format!("{entry}:{}", action.name));
                all.filter(|entry| entry != NEVER_ACTION).collect()
            }
        }
    });
    once(kept)
}

/// What JARVIS hands down: every tool an agent may have at all.
pub fn of_jarvis(tools: &dyn Known) -> Scope {
    Scope {
        tools: without_never(tools.names().into_iter().map(str::to_owned).collect(), tools),
        max_risk: MOST_RISK,
        can_spawn: true,
    }
}

/// What both allow. The narrower entry wins.
fn both(a: &[String], b: &[String]) -> Vec<String> {
    let of = |all: &[String], other: &[String]| -> Vec<String> {
        all.iter().filter(|entry| covers(other, entry)).cloned().collect()
    };
    let all = once(of(a, b).into_iter().chain(of(b, a)));
    let whole: Vec<String> = all.clone();
    all.into_iter()
        .filter(|entry| parts(entry).1.is_none() || !whole.iter().any(|known| known == parts(entry).0))
        .collect()
}

/// What the helper gets: what the one it helps has, its role allows and is
/// wished for. The second list says what was wished for beyond that.
pub fn for_helper(
    parent: &Scope,
    role: &Scope,
    allowed: Option<&[String]>,
    wish: &Wish,
    may_be_deeper: bool,
    known: &dyn Known,
) -> (Scope, Vec<String>) {
    let mut too_much = Vec::new();
    for tool in allowed
        .unwrap_or_default()
        .iter()
        .chain(wish.tools.as_deref().unwrap_or_default())
    {
        if is_never(tool) {
            too_much.push(format!("tool \"{tool}\" is never given to agents"));
        } else if !covers(&parent.tools, tool) {
            too_much.push(format!("tool \"{tool}\" is not in the parent's scope"));
        } else if !covers(&role.tools, tool) {
            too_much.push(format!("tool \"{tool}\" is not allowed for this role"));
        }
    }
    if let Some(risk) = wish.max_risk.filter(|risk| *risk > parent.max_risk) {
        too_much.push(format!("maxRisk {risk} is above the parent's {}", parent.max_risk));
    }
    if wish.can_spawn == Some(true) && !parent.can_spawn {
        too_much.push("canSpawn requested but the parent cannot spawn".into());
    }
    let mut tools = both(&parent.tools, &role.tools);
    for wished in [allowed, wish.tools.as_deref()].into_iter().flatten() {
        tools = both(&tools, wished);
    }
    let risks = [parent.max_risk, role.max_risk, wish.max_risk.unwrap_or(MOST_RISK)];
    let scope = Scope {
        tools: without_never(tools, known),
        max_risk: risks.into_iter().fold(MOST_RISK, u8::min),
        can_spawn: parent.can_spawn && role.can_spawn && may_be_deeper && wish.can_spawn != Some(false),
    };
    (scope, too_much)
}

/// Why an agent may not make this call: a code, and the words.
///
/// # Errors
/// It may not. `risk` is asked only for a call that is in its scope.
pub fn may(scope: &Scope, tool: &str, args: &Args, risk: impl FnOnce() -> u8) -> Result<u8, (&'static str, String)> {
    let action = args.get("action").and_then(|action| action.as_str());
    let entry = action.map_or_else(
        || tool.to_owned(),
        |_| format!("{tool}:{}", word(args, "action").to_lowercase()),
    );
    if is_never(&entry) {
        return Err(("AGENT_TOOL_DENIED", format!("{entry} is never available to agents")));
    }
    if !covers(&scope.tools, &entry) {
        let why = format!("{entry} is outside this agent's permissions");
        return Err(("AGENT_SCOPE_DENIED", why));
    }
    let risk = risk();
    if risk > scope.max_risk {
        let most = scope.max_risk;
        let why = format!("{entry} is risk {risk}; this agent may make calls up to risk {most}");
        return Err(("AGENT_RISK_DENIED", why));
    }
    Ok(risk)
}
