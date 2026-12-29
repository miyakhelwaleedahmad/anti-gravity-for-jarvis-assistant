//! After a plan: what failed, of what kind, what to do about it, and what to
//! say (`core/reflectionEngine.ts`). A model is asked only about a failure
//! nobody knows, and only while something can still be tried.

use jarvis_base::pattern::Pattern;
use jarvis_base::text::first;
use jarvis_base::{found, hits, pattern, replaced};
use jarvis_models::fault::ModelFault;
use jarvis_models::route::Category;
use jarvis_models::router::Router;
use jarvis_models::talk::{Later, Message, Reply, Request, Role, Tell};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::LazyLock;

use super::run::{OUTCOME_UNKNOWN, is_permission_denial};
use super::{Plan, PlanState, State, Step};
use crate::say::results::without_rules;

/// Whoever answers a question for the brain: the router, or a script in a test.
pub trait Thinks: Send + Sync {
    fn ask(&self, request: Request) -> Later<'_, Result<Reply, ModelFault>>;

    /// The reply in pieces, as it comes.
    fn stream<'a>(&'a self, request: Request, tell: Tell<'a>) -> Later<'a, Result<(), ModelFault>> {
        Box::pin(async move {
            tell(&self.ask(request).await?.content);
            Ok(())
        })
    }
}

impl Thinks for Router {
    fn ask(&self, request: Request) -> Later<'_, Result<Reply, ModelFault>> {
        Box::pin(Router::ask(self, request))
    }

    fn stream<'a>(&'a self, request: Request, tell: Tell<'a>) -> Later<'a, Result<(), ModelFault>> {
        Box::pin(Router::stream(self, request, tell))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    ToolError,
    PlanError,
    NetworkError,
    ContextError,
    AbortError,
    /// It may have happened: never done again by itself.
    OutcomeUnknown,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Remedy {
    RetrySame,
    RetryWithDelay,
    FallbackTool,
    Replan,
    Abort,
    None,
}

impl Remedy {
    fn name(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Success,
    Partial,
    Failure,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Judgement {
    pub outcome: Outcome,
    /// By their ids.
    pub failed_nodes: Vec<String>,
    pub succeeded_nodes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_class: Option<Kind>,
    pub repair_strategy: Remedy,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repair_args: Option<Value>,
    pub summary: String,
    pub should_speak: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_message: Option<String>,
}

/// The first rule that fits an error decides.
static RULES: LazyLock<Vec<(Pattern, Kind, Remedy)>> = LazyLock::new(|| {
    use Kind::{AbortError, ContextError, NetworkError, PlanError, ToolError};
    use Remedy::{Abort, FallbackTool, Replan, RetrySame, RetryWithDelay};
    [
        (
            "TIMEOUT|ECONNREFUSED|ENOTFOUND|rate.?limit|network|fetch failed|ECONNRESET",
            NetworkError,
            RetryWithDelay,
        ),
        ("ABORTED|interrupt", AbortError, Abort),
        (
            "Unknown tool|not registered|Missing required|Invalid argument|parse|JSON|expects type|must be one of",
            PlanError,
            Replan,
        ),
        (
            r"PERMISSION_DENIED|permission level \d|allowlist|policy|no open application",
            ContextError,
            Abort,
        ),
        ("ENOENT", ContextError, RetrySame),
        (
            "Permission denied|blocked by safety|cancelled by user|protected file",
            ContextError,
            Abort,
        ),
        ("not found", ContextError, RetrySame),
        ("^Error:|threw an error|failed:", ToolError, FallbackTool),
    ]
    .map(|(rule, kind, remedy)| (Pattern::fixed(rule, "i"), kind, remedy))
    .into()
});

fn classify(error: &str) -> (Kind, Remedy) {
    if error.contains(OUTCOME_UNKNOWN) {
        return (Kind::OutcomeUnknown, Remedy::Abort);
    }
    let rule = RULES.iter().find(|(rule, ..)| rule.hits(error));
    rule.map_or((Kind::Unknown, Remedy::RetrySame), |(_, kind, remedy)| (*kind, *remedy))
}

/// The kind most steps failed with, and the strictest remedy of those.
fn prevailing(each: &[(Kind, Remedy)]) -> (Kind, Remedy) {
    let mut kind = (Kind::Unknown, 0);
    for (found, _) in each {
        let count = each.iter().filter(|(other, _)| other == found).count();
        if count > kind.1 {
            kind = (*found, count);
        }
    }
    let by_strictness = [
        Remedy::Abort,
        Remedy::Replan,
        Remedy::FallbackTool,
        Remedy::RetryWithDelay,
        Remedy::RetrySame,
    ];
    let remedy = by_strictness
        .into_iter()
        .find(|remedy| each.contains(&(kind.0, *remedy)));
    (kind.0, remedy.unwrap_or(Remedy::RetrySame))
}

pattern!(
    /// Refused before the tool ran: nothing happened, so a new plan is safe.
    REFUSED_BEFORE,
    "missing required argument|expects type|must be one of|unknown tool|not registered",
    "i"
);

fn error_of(step: &Step) -> &str {
    step.error.as_deref().unwrap_or("")
}

/// What becomes of the plan. `thinks`: asked about an unknown failure.
pub async fn judge(plan: &Plan, thinks: Option<&dyn Thinks>) -> Judgement {
    let ids = |state| {
        plan.steps
            .iter()
            .filter(|step| step.state == state)
            .map(|step| step.id.clone())
            .collect()
    };
    let succeeded: Vec<String> = ids(State::Done);
    let good = succeeded.len();
    if plan.state == PlanState::Interrupted && plan.count(State::Skipped) > 0 {
        return Judgement {
            outcome: Outcome::Failure,
            failed_nodes: ids(State::Skipped),
            succeeded_nodes: succeeded,
            failure_class: Some(Kind::AbortError),
            repair_strategy: Remedy::Abort,
            repair_args: None,
            summary: format!("Task interrupted by user. {good} node(s) completed before interrupt."),
            should_speak: false,
            voice_message: None,
        };
    }
    let failed: Vec<&Step> = plan.steps.iter().filter(|step| step.state == State::Failed).collect();
    if failed.is_empty() {
        let results = plan.steps.iter().filter(|step| step.state == State::Done);
        let results: Vec<&str> = results
            .filter_map(|step| step.result.as_deref())
            .filter(|r| !r.is_empty())
            .collect();
        let results = results.join(" | ");
        let short = !results.is_empty() && jarvis_base::text::length(&results) < 150;
        return Judgement {
            outcome: Outcome::Success,
            failed_nodes: Vec::new(),
            succeeded_nodes: succeeded,
            failure_class: None,
            repair_strategy: Remedy::None,
            repair_args: None,
            summary: format!("All {good} task(s) completed successfully."),
            should_speak: true,
            voice_message: Some(if short {
                results
            } else {
                "I have completed the task successfully, sir.".into()
            }),
        };
    }

    let each: Vec<(Kind, Remedy)> = failed.iter().map(|step| classify(error_of(step))).collect();
    let (mut kind, mut remedy) = prevailing(&each);
    let unknown_outcome = failed.iter().find(|step| error_of(step).contains(OUTCOME_UNKNOWN));
    if unknown_outcome.is_some() {
        (kind, remedy) = (Kind::OutcomeUnknown, Remedy::Abort);
    }
    let worn_out = failed
        .iter()
        .all(|step| step.tries >= step.may_retry && !REFUSED_BEFORE.hits(error_of(step)));
    let mut advice = String::new();
    // Not once every try is spent: the answer would be thrown away.
    if kind == Kind::Unknown
        && !worn_out
        && let Some(thinks) = thinks
    {
        (kind, remedy, advice) = advised(&failed, &plan.goal, thinks).await;
    }
    if worn_out {
        remedy = Remedy::Abort;
    }

    let outcome = if good > 0 { Outcome::Partial } else { Outcome::Failure };
    let listed = failed
        .iter()
        .map(|step| format!("  - {} [{}]: {}", step.tool, step.id, first(error_of(step), 120)));
    let title = if good > 0 {
        "Partial success"
    } else {
        "All tasks failed"
    };
    let mut summary = vec![
        format!("{title}: {good}/{} nodes completed.", plan.steps.len()),
        format!("Failure class: {}", json!(kind).as_str().unwrap_or_default()),
        format!("Repair strategy: {}", remedy.name()),
    ];
    if !advice.is_empty() {
        summary.push(format!("LLM diagnosis: {advice}"));
    }
    summary.push(format!("Failed nodes:\n{}", listed.collect::<Vec<_>>().join("\n")));
    let gives_up = remedy == Remedy::Abort;
    Judgement {
        outcome,
        failed_nodes: ids(State::Failed),
        succeeded_nodes: succeeded,
        failure_class: Some(kind),
        repair_strategy: remedy,
        repair_args: Some(details(remedy, &failed, plan, &advice)),
        summary: summary.join("\n"),
        should_speak: gives_up,
        voice_message: gives_up.then(|| {
            unknown_outcome
                .map(|step| maybe_happened(plan, step))
                .or_else(|| refusal(&failed))
                .unwrap_or_else(|| failure(kind, failed[0]))
        }),
    }
}

fn details(remedy: Remedy, failed: &[&Step], plan: &Plan, advice: &str) -> Value {
    let ids: Vec<&str> = failed.iter().map(|step| step.id.as_str()).collect();
    match remedy {
        Remedy::RetrySame => json!({ "nodeIds": ids, "resetStatus": true }),
        Remedy::RetryWithDelay => json!({ "nodeIds": ids, "delayMs": 3000, "resetStatus": true }),
        Remedy::FallbackTool => json!({ "nodeIds": ids, "useFallback": true }),
        Remedy::Replan => {
            let tools: Vec<&str> = failed.iter().map(|step| step.tool.as_str()).collect();
            let errors: Vec<&str> = failed.iter().map(|step| first(error_of(step), 100)).collect();
            let context = format!(
                "Previously failed tools: {}. Errors: {}",
                tools.join(", "),
                errors.join("; ")
            );
            let context = if advice.is_empty() {
                context
            } else {
                format!("{context} Diagnosis: {advice}")
            };
            json!({ "goal": plan.goal, "failedTools": tools, "context": context })
        }
        Remedy::Abort => json!({ "reason": "max_retries_exceeded_or_unrecoverable" }),
        Remedy::None => json!({}),
    }
}

/// What a model makes of failures nobody knows.
async fn advised(failed: &[&Step], goal: &str, thinks: &dyn Thinks) -> (Kind, Remedy, String) {
    const ASKED: &str = r#"You are a diagnostic AI. Analyze the following tool execution failures and respond with ONLY a JSON object with these fields:
{
  "failureClass": "tool_error|plan_error|network_error|context_error|unknown",
  "repairStrategy": "retry_same|retry_with_delay|fallback_tool|replan|abort",
  "context": "one sentence explanation of why it failed and what to try next"
}
Do not include any other text."#;
    let one = |step: &&Step| {
        let args = json!(step.args).to_string();
        format!(
            "Tool: {}\nArgs: {}\nError: {}",
            step.tool,
            first(&args, 200),
            error_of(step)
        )
    };
    let failures = failed.iter().map(one).collect::<Vec<_>>().join("\n\n");
    let request = Request {
        messages: vec![
            Message::new(Role::System, ASKED),
            Message::new(
                Role::User,
                format!("Goal: \"{goal}\"\n\nFailed tool executions:\n{failures}"),
            ),
        ],
        category: Some(Category::RepairPlan),
        ..Request::default()
    };
    let told: Value = match thinks.ask(request).await {
        Ok(reply) => {
            let text = replaced!(&reply.content, r"<think>[\s\S]*?<\/think>", "g", "");
            let json = found!(r"\{[\s\S]*\}", &text).map(|hit| hit.all().to_owned());
            json.and_then(|json| serde_json::from_str(&json).ok())
                .unwrap_or_default()
        }
        Err(fault) => {
            tracing::warn!("no advice about the failure: {fault}");
            Value::Null
        }
    };
    // Only what is on the list: a model cannot invent a remedy.
    let kind = serde_json::from_value(told["failureClass"].clone())
        .ok()
        .filter(|kind| *kind != Kind::OutcomeUnknown);
    let remedy = serde_json::from_value(told["repairStrategy"].clone()).ok();
    let context = told["context"].as_str().unwrap_or("").to_owned();
    (
        kind.unwrap_or(Kind::Unknown),
        remedy.unwrap_or(Remedy::RetrySame),
        context,
    )
}

// ── What is said ─────────────────────────────────────────────────────────────

pub const FULL_CONTROL_HINT: &str =
    "That needs full control mode, sir. Say 'enable full control mode', then ask again.";
pub const NOT_APPROVED: &str = "Cancelled, sir. You did not approve it, so nothing was done.";
pub const TOO_OFTEN: &str = "I've done that too many times in the last minute, sir. Try again in a minute.";
const CHROME_NOT_RUNNING: &str = "My own Chrome is not running, sir, so I couldn't do that. I only see the Chrome I \
    open myself, not your everyday one.";

/// It reported success, and the look afterwards showed something else.
pub fn check_failed(text: &str) -> String {
    match found!(r"the check found that (.*?)\.?$", text.trim()) {
        Some(hit) => format!("I tried, sir, but I could not confirm it worked: {}.", hit.text(1)),
        None => "I tried, sir, but I could not confirm it worked.".into(),
    }
}

/// A refusal the owner can do something about, plainly.
fn refusal(failed: &[&Step]) -> Option<String> {
    let begins = |word: &str| {
        failed
            .iter()
            .map(|step| error_of(step))
            .find(|error| error.starts_with(word))
    };
    if let Some(error) = begins("VERIFICATION_FAILED") {
        return Some(check_failed(error));
    }
    if begins("APPROVAL_DENIED").is_some() {
        return Some(NOT_APPROVED.into());
    }
    if begins("RATE_LIMITED").is_some() {
        return Some(TOO_OFTEN.into());
    }
    let reasons: Vec<String> = failed
        .iter()
        .map(|step| {
            replaced!(
                error_of(step),
                r"^(RISK_REFUSED|APPROVAL_DENIED|RATE_LIMITED):\s*",
                "",
                ""
            )
        })
        .collect();
    if reasons.iter().any(|reason| is_permission_denial(reason)) {
        return Some(FULL_CONTROL_HINT.into());
    }
    let is_about_a_browser = |r: &&String| {
        hits!(
            r"^I don't close the [\w ]+ browser through app, window or process control:",
            r
        ) || hits!(
            r#"^".*" is a page open in [\w ]+, not an app\. Ask me to close the .* tab instead\.$"#,
            r
        )
    };
    if let Some(reason) = reasons.iter().find(is_about_a_browser) {
        return Some(format!("I couldn't do that, sir. {reason}"));
    }
    // Whole sentences the tools wrote for the owner.
    let plain: Vec<String> = reasons.iter().map(|r| replaced!(r, r"^Error:\s*", "i", "")).collect();
    let is_a_limit = |r: &&String| {
        r.starts_with("Your everyday Chrome is the browser for this")
            || r.starts_with("Obscura is the browser for this")
    };
    let asks_which = |r: &&String| hits!(r#"^Which .{1,30} window, sir\? ".*\?$"#, r);
    if let Some(reason) = plain.iter().find(is_a_limit).or_else(|| plain.iter().find(asks_which)) {
        return Some(reason.clone());
    }
    let loads = |r: &&String| hits!(r"^.+ is still loading on this PC; ask me again in a moment\.$", r);
    if let Some(reason) = reasons.iter().find(loads) {
        return Some(format!("I couldn't do that yet, sir. {reason}"));
    }
    let says_why = |r: &&String| {
        hits!(
            "allowlist|policy|no open application|no process found|window matching .* not found|no active window",
            "i",
            r
        )
    };
    let reason = reasons
        .iter()
        .find(says_why)
        .filter(|r| jarvis_base::text::length(r) <= 160)?;
    let reason = replaced!(reason, r"^Refused by safety policy:\s*", "", "");
    Some(format!(
        "I couldn't do that, sir. {}",
        without_rules(&replaced!(&reason, r"^Error:\s*", "i", ""))
    ))
}

/// An action that may have happened, in the owner's words.
fn maybe_happened(plan: &Plan, step: &Step) -> String {
    let after = error_of(step)
        .split_once(OUTCOME_UNKNOWN)
        .map_or("", |(_, after)| after);
    let after = replaced!(after, r"^:\s*", "", "");
    if let Some(hit) = found!(
        r"^(.+?) was stopped after (\d+ seconds?); part of it may already have run",
        &after
    ) {
        return format!(
            "{} was stopped after {}, sir. Part of it may already have run, so please check before trying again.",
            hit.text(1),
            hit.text(2)
        );
    }
    let action = if plan.steps.len() <= 1 {
        // A note for a new plan stands behind the owner's words: it is never said.
        let goal = replaced!(&plan.goal, r"\n\n\[SYSTEM NOTE:[\s\S]*$", "", "");
        format!("\"{}\"", goal.trim())
    } else {
        let action = step
            .args
            .get("action")
            .and_then(Value::as_str)
            .map(|a| format!(" {a}"))
            .unwrap_or_default();
        format!("the {}{action} step", step.tool)
    };
    if let Some(hit) = found!(
        r"lost contact with its Chrome after .+?, so it does not know whether that happened; (.+?)\. It was not tried again",
        &after
    ) {
        return format!(
            "I lost contact with my Chrome during {action}, sir, so I can't tell whether it worked; {}. Please check \
             before asking me to try again.",
            hit.text(1)
        );
    }
    let waited = found!(r"stopped waiting for it after (\d+ seconds?)", &after);
    let waited = waited.map(|hit| format!(" after {}", hit.text(1))).unwrap_or_default();
    format!("I stopped waiting for {action}{waited}, sir. It may still finish, so check before asking me to try again.")
}

/// Obscura's long reasons, in a sentence that can be spoken.
fn obscura(reason: &str) -> Option<&'static str> {
    let says = [
        (
            "^Obscura is not set up",
            "Obscura is not set up yet, sir. Set JARVIS_OBSCURA_PATH in .env to the full path of obscura.exe.",
        ),
        (
            "JARVIS_OBSCURA_PATH must point|Obscura was not found at|JARVIS_OBSCURA_PATH is a folder",
            "I can't start Obscura, sir: JARVIS_OBSCURA_PATH in .env does not point to obscura.exe.",
        ),
        (
            "local or private network address|ended on a local network address",
            "I don't open local or private network addresses in Obscura, sir.",
        ),
        (
            "^The page did not open",
            "The page did not open in Obscura, sir; it gave up after 30 seconds.",
        ),
        (
            r"pixels; at most [\d,]+ fit in one message",
            "That screenshot is too large for Obscura, sir; I can take one up to about 1600 by 1200.",
        ),
        (
            r"^Obscura stopped \d+ times",
            "Obscura kept stopping, sir, so I have switched it off for a few minutes.",
        ),
        (
            "^Obscura did not start within|^Obscura could not start",
            "Obscura did not start, sir.",
        ),
        (
            "is not available|not used: Obscura's|is not an Obscura tool JARVIS uses|has no action",
            "I don't use that in Obscura, sir.",
        ),
    ];
    says.into_iter()
        .find(|(rule, _)| Pattern::new(rule, "").is_ok_and(|rule| rule.hits(reason)))
        .map(|(_, said)| said)
}

/// JARVIS gives up, and says why when the reason is short enough.
fn failure(kind: Kind, step: &Step) -> String {
    let base = match kind {
        Kind::NetworkError => "I couldn't reach a service I needed, sir.",
        Kind::PlanError => "I couldn't work out how to do that, sir.",
        Kind::ToolError => "One of my tools failed, sir.",
        Kind::ContextError => "I'm missing something I need to do that, sir.",
        Kind::AbortError => return "Task aborted as requested, sir.".into(),
        Kind::OutcomeUnknown => {
            "I stopped waiting for that, sir. It may still finish, so check before asking me to try again."
        }
        Kind::Unknown => "I encountered an unexpected error and have been unable to complete the task, sir.",
    };
    let reason = error_of(step).split('\n').next().unwrap_or("");
    let reason = replaced!(reason, r"^Error:\s*", "i", "").trim().to_owned();
    if step.tool.starts_with("obscura_")
        && let Some(said) = obscura(&reason)
    {
        return said.into();
    }
    if reason.contains("JARVIS's own Chrome is not running") {
        return CHROME_NOT_RUNNING.into();
    }
    if !reason.is_empty() && jarvis_base::text::length(&reason) <= 120 {
        format!("{base} {reason}")
    } else {
        base.into()
    }
}

/// Why a tool failed last, in plain words; empty when it is not clear.
pub fn plain_reason(error: &str) -> &'static str {
    let e = error.to_lowercase();
    if hits!(r"api.?key|\b401\b|\b403\b|unauthori[sz]ed|invalid key|missing key", &e) {
        "its key is missing or was refused"
    } else if hits!(r"\b402\b|quota|credit|\b429\b|rate.?limit", &e) {
        "its service has no credit left or is busy"
    } else if hits!("enotfound|econnrefused|econnreset|fetch failed|network|dns", &e) {
        "its service could not be reached"
    } else if hits!("timed? ?out|etimedout|did not answer", &e) {
        "it did not answer in time"
    } else if hits!(
        "enoent|not installed|is not recognized|cannot find the (?:file|path)",
        &e
    ) {
        "a program or file it needs is missing"
    } else if e.starts_with("verification_failed") {
        "it said \"done\" and nothing had happened"
    } else {
        ""
    }
}
