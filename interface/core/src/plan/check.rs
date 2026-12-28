//! Looking at a plan before and while it runs: tools that do not exist, missing
//! arguments, "play" that would only search, too many failures
//! (`core/reflectionEngine.ts`, `core/plannerIntelligence.ts`). No model is asked.

use jarvis_base::hits;
use jarvis_base::numbers::fixed;
use jarvis_base::time::now_ms;
use serde::Serialize;
use serde_json::{Value, json};

use super::{Args, Past, Plan, Risk, State, Step, Tools, Trouble};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Approved,
    /// Steps were changed or left out.
    Modified,
    /// Nothing of it can run.
    Rejected,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Before {
    pub verdict: Verdict,
    pub issues: Vec<String>,
    pub patched_nodes: Vec<String>,
    pub blocked_nodes: Vec<String>,
    pub summary: String,
}

/// Before the first step. It leaves out what cannot work, and makes "play" play.
pub fn before(plan: &mut Plan, tools: &dyn Tools) -> Before {
    let (mut issues, mut patched, mut blocked) = (Vec::new(), Vec::new(), Vec::<String>::new());
    for step in &mut plan.steps {
        let (id, tool) = (step.id.clone(), step.tool.clone());
        if tools.facts(&tool).is_none() {
            issues.push(format!("Node \"{id}\": tool \"{tool}\" is not registered."));
            step.state = State::Skipped;
            step.error = Some(format!("PRE-CHECK: Tool \"{tool}\" not found in registry."));
            blocked.push(id);
            continue;
        }
        if step.args.is_empty() {
            issues.push(format!("Node \"{id}\" ({tool}): args are empty. Tool may fail."));
        }
        // "Open YouTube and play a song of Sanam" showed a page of results and said it was done.
        if tool == "youtube_search" && hits!(r"\b(?:play|watch|listen to|put on)\b", "i", &plan.goal) {
            let open = step
                .args
                .get("open")
                .and_then(Value::as_str)
                .unwrap_or("results")
                .to_owned();
            if open != "best" && open != "first" {
                step.args.insert("open".into(), "best".into());
                issues.push(format!(
                    "Node \"{id}\" (youtube_search): the request asks to play, so open=best (was {open})."
                ));
                patched.push(id.clone());
            }
        }
        if step.waits_for.iter().any(|on| blocked.contains(on)) {
            step.state = State::Skipped;
            step.error = Some("PRE-CHECK: Depends on a blocked node.".into());
            issues.push(format!("Node \"{id}\" blocked because its dependency was blocked."));
            blocked.push(id);
        }
    }
    let (all, left) = (plan.steps.len(), plan.count(State::Pending));
    let (verdict, summary) = if left == 0 && all > 0 {
        let why = issues.join("; ");
        (
            Verdict::Rejected,
            format!("PRE-CHECK REJECTED: All {all} node(s) were blocked. Issues: {why}"),
        )
    } else if blocked.is_empty() && patched.is_empty() {
        (
            Verdict::Approved,
            format!("PRE-CHECK APPROVED: {all} node(s) ready for execution."),
        )
    } else {
        let (out, changed) = (blocked.len(), patched.len());
        let what = format!("PRE-CHECK MODIFIED: {out} node(s) blocked, {changed} adjusted, {left} remaining.");
        (Verdict::Modified, what)
    };
    Before {
        verdict,
        issues,
        patched_nodes: patched,
        blocked_nodes: blocked,
        summary,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Signal {
    Continue,
    Warn,
    Abort,
    Replan,
}

/// While it runs. `finished`: the step that just ended; it is not one that hangs.
pub fn during(plan: &Plan, hangs_after_ms: u64, finished: Option<&str>) -> (Signal, String) {
    let hanging = plan
        .steps
        .iter()
        .filter(|step| step.state == State::Running && Some(step.id.as_str()) != finished);
    let hanging = hanging.filter(|step| {
        step.started
            .is_some_and(|at| now_ms().saturating_sub(at) > hangs_after_ms)
    });
    let hanging = hanging.count();
    if hanging > 0 {
        let seconds = hangs_after_ms as f64 / 1000.0;
        return (
            Signal::Abort,
            format!("{hanging} node(s) exceeded {seconds}s stall threshold."),
        );
    }
    let (done, failed) = (plan.count(State::Done), plan.count(State::Failed));
    let over = done + failed;
    if failed == 0 {
        return (
            Signal::Continue,
            format!("{done}/{} nodes complete, execution healthy.", plan.steps.len()),
        );
    }
    let share = failed as f64 / over as f64;
    let percent = (share * 100.0).round();
    if over >= 2 && share >= 0.75 {
        (
            Signal::Abort,
            format!("Failure cascade: {percent}% of settled nodes failed."),
        )
    } else if over >= 2 && share >= 0.5 {
        (
            Signal::Replan,
            format!("High failure rate: {percent}% of settled nodes failed."),
        )
    } else {
        (Signal::Warn, format!("{failed} node(s) failed so far, monitoring..."))
    }
}

fn missing(step: &Step, tools: &dyn Tools) -> Vec<String> {
    let needs = tools.facts(&step.tool).map(|facts| facts.needs).unwrap_or_default();
    needs.into_iter().filter(|name| !step.args.contains_key(name)).collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Validity {
    pub valid: bool,
    pub issues: Vec<Issue>,
    pub warnings: Vec<String>,
    pub suggested_fixes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    /// Always "error".
    pub severity: &'static str,
    pub node_id: String,
    pub message: String,
}

pub fn valid(plan: &Plan, tools: &dyn Tools) -> Validity {
    let mut v = Validity::default();
    for step in &plan.steps {
        let (id, tool) = (&step.id, &step.tool);
        let (message, fix) = if tools.facts(tool).is_none() {
            (
                format!("Tool \"{tool}\" is not registered."),
                format!("Replace \"{tool}\" with a registered tool or remove the node"),
            )
        } else {
            let missing = missing(step, tools).join(", ");
            if missing.is_empty() {
                continue;
            }
            (
                format!("Missing required args for \"{tool}\": {missing}"),
                format!("Add missing args [{missing}] to node \"{id}\""),
            )
        };
        v.issues.push(Issue {
            severity: "error",
            node_id: id.clone(),
            message,
        });
        v.suggested_fixes.push(fix);
    }
    for (first, second, reason) in [
        (
            "write_file",
            "delete_file",
            "Do not write then immediately delete the same resource",
        ),
        (
            "open_app",
            "close_app",
            "Do not open then immediately close the same app",
        ),
    ] {
        let at = |tool: &str| plan.steps.iter().position(|step| step.tool == tool);
        if at(first).is_some_and(|i| at(second) == Some(i + 1)) {
            v.warnings
                .push(format!("Suspicious sequence: {first} → {second}. {reason}."));
        }
    }
    for step in plan.steps.iter().filter(|step| step.waits_for.is_empty()) {
        if tools.facts(&step.tool).is_some_and(|facts| facts.risk == Risk::High) {
            v.warnings.push(format!(
                "High-risk tool \"{}\" runs as root node (no guard dependency). Consider adding a permission check step.",
                step.tool
            ));
        }
    }
    v.valid = v.issues.is_empty();
    v
}

/// Too few calls say nothing.
const ENOUGH_CALLS: u32 = 3;
const LOW: f64 = 0.45;
const HIGH_FAILURE_RATE: f64 = 0.4;
const SLOW_MS: f64 = 10_000.0;

/// How likely a tool works, from 0 to 1, by how it did so far.
pub fn confidence(tool: &str, tools: &dyn Tools) -> f64 {
    if tools.facts(tool).is_none() {
        return 0.0;
    }
    let past = tools.past(tool);
    if past.calls < ENOUGH_CALLS {
        return 0.75;
    }
    let mut score = f64::from(past.good) / f64::from(past.calls);
    if past.broken {
        score *= 0.3;
    } else if past.failed_in_a_row >= 2 {
        score *= (1.0 - f64::from(past.failed_in_a_row) * 0.15).max(0.1);
    }
    if past.usual_ms > SLOW_MS {
        score *= 0.75;
    }
    score.clamp(0.0, 1.0)
}

/// How risky the whole plan is by what is known before it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outlook {
    Low,
    Medium,
    High,
}

fn outlook_of(step: &Step, tools: &dyn Tools) -> Outlook {
    let Past {
        calls,
        good,
        broken,
        usual_ms,
        ..
    } = tools.past(&step.tool);
    if tools.facts(&step.tool).is_none() || !missing(step, tools).is_empty() {
        return Outlook::High;
    }
    if calls < ENOUGH_CALLS {
        return Outlook::Low;
    }
    if broken || f64::from(calls - good.min(calls)) / f64::from(calls) >= HIGH_FAILURE_RATE {
        Outlook::High
    } else if confidence(&step.tool, tools) < LOW || usual_ms > SLOW_MS {
        Outlook::Medium
    } else {
        Outlook::Low
    }
}

pub fn outlook(plan: &Plan, tools: &dyn Tools) -> Outlook {
    let steps = plan.steps.iter().filter(|step| step.state == State::Pending);
    let each: Vec<Outlook> = steps.map(|step| outlook_of(step, tools)).collect();
    let count = |level| each.iter().filter(|found| **found == level).count();
    let scores = plan.steps.iter().map(|step| confidence(&step.tool, tools));
    let average = if plan.steps.is_empty() {
        1.0
    } else {
        scores.sum::<f64>() / plan.steps.len() as f64
    };
    if !valid(plan, tools).valid || count(Outlook::High) >= 2 || average < 0.3 {
        Outlook::High
    } else if count(Outlook::High) >= 1 || count(Outlook::Medium) >= 2 || average < 0.6 {
        Outlook::Medium
    } else {
        Outlook::Low
    }
}

/// The step that is most likely to fail, and all that speaks against it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doubt {
    pub tool: String,
    pub reasons: Vec<String>,
}

impl Doubt {
    /// The reason to say aloud.
    pub fn why(&self) -> Option<&str> {
        let plain = |r: &&String| hits!("failure rate|not registered|missing required", "i", r);
        self.reasons.iter().find(plain).map(String::as_str)
    }
}

pub fn likely_to_fail(plan: &Plan, tools: &dyn Tools) -> Option<Doubt> {
    let steps = plan.steps.iter().filter(|step| step.state == State::Pending);
    let step = steps
        .into_iter()
        .find(|step| outlook_of(step, tools) == Outlook::High)?;
    let tool = &step.tool;
    let doubt = |reasons| Doubt {
        tool: tool.clone(),
        reasons,
    };
    let Some(facts) = tools.facts(tool) else {
        return Some(doubt(vec![format!(
            "Tool \"{tool}\" is not registered in the registry."
        )]));
    };
    let past = tools.past(tool);
    let score = confidence(tool, tools);
    let calls = f64::from(past.calls);
    let mut reasons = Vec::new();
    let known = past.calls >= ENOUGH_CALLS;
    if known {
        let good = f64::from(past.good) / calls;
        if good < 0.5 {
            reasons.push(format!("Low success rate: {}%", fixed(good * 100.0, 0)));
        }
        if past.broken {
            reasons.push(format!(
                "Tool is degraded ({} consecutive failures)",
                past.failed_in_a_row
            ));
        } else if past.failed_in_a_row >= 2 {
            reasons.push(format!("{} consecutive recent failures", past.failed_in_a_row));
        }
        if past.usual_ms > SLOW_MS {
            reasons.push(format!(
                "High avg latency: {}s (timeout risk)",
                fixed(past.usual_ms / 1000.0, 1)
            ));
        }
    } else {
        reasons.push("Insufficient execution history — using neutral confidence.".into());
    }
    if score < LOW {
        let others = facts.instead.iter().map(|other| (other, confidence(other, tools)));
        let best = others.reduce(|best, other| if other.1 > best.1 { other } else { best });
        if let Some((other, other_score)) = best.filter(|(_, other)| *other > score) {
            let percent = fixed(other_score * 100.0, 0);
            reasons.push(format!("Fallback \"{other}\" has higher confidence ({percent}%)"));
        }
    }
    if reasons.is_empty() {
        reasons.push(format!("Confidence based on {} historical calls", past.calls));
    }
    let bad = f64::from(past.calls - past.good.min(past.calls)) / calls.max(1.0);
    if known && (past.broken || bad >= HIGH_FAILURE_RATE) {
        reasons.push(format!("Historical failure rate: {}%", fixed(bad * 100.0, 0)));
    }
    let missing = missing(step, tools);
    if !missing.is_empty() {
        reasons.push(format!("Missing required args: {}", missing.join(", ")));
    }
    Some(doubt(reasons))
}

/// Another way for a failed step, the best one first.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Way {
    pub priority: usize,
    pub description: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replacement_tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replacement_args: Option<Args>,
}

pub fn other_ways(step: &Step, tools: &dyn Tools) -> Vec<Way> {
    let mut ways: Vec<Way> = Vec::new();
    let mut add = |description: String, kind, tool: Option<&str>, args| {
        ways.push(Way {
            priority: ways.len() + 1,
            description,
            kind,
            replacement_tool: tool.map(str::to_owned),
            replacement_args: args,
        });
    };
    for other in tools.facts(&step.tool).map(|facts| facts.instead).unwrap_or_default() {
        if tools.facts(&other).is_some() {
            let percent = (confidence(&other, tools) * 100.0).round();
            let what = format!("Use fallback tool \"{other}\" (confidence: {percent}%)");
            add(what, "use_fallback", Some(&other), Some(step.args.clone()));
        }
    }
    if matches!(step.trouble, None | Some(Trouble::Timeout | Trouble::Transient)) {
        let mut args = step.args.clone();
        args.insert("_retry".into(), json!(true));
        let what = "Retry with exponential backoff (transient error likely)".to_owned();
        add(what, "rephrase_args", Some(&step.tool), Some(args));
    }
    let what = format!("Replan entirely — tool \"{}\" has exhausted its options", step.tool);
    add(what, "replan", None, None);
    ways
}
