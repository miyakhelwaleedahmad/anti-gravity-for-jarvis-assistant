//! The one way in which a tool is used (`core/toolRegistryV2.ts`): it exists,
//! its arguments are right, the guard lets it through, it runs, it is tried
//! again or another tool takes over where that is harmless, and then somebody
//! looks whether it is true.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use jarvis_base::secrets::redact;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_core::plan;
use jarvis_core::plan::run::OUTCOME_UNKNOWN;
use jarvis_guard::permit::Running;
use jarvis_guard::risk::{Args, Seen, word};
use jarvis_guard::{Call, Guard, Who};
use jarvis_models::talk::Later;
use serde::Serialize;
use serde_json::Value;
use tokio::time::Instant;

use crate::about::{About, Category, Level};
use crate::books::Books;
pub use crate::books::Tried;
use crate::budget::{Sandbox, Work, apart};
use crate::lines::{Lines, Origin};

const TO_READ: Duration = Duration::from_secs(25);
const FRESH: Duration = Duration::from_secs(30);
const TO_LOOK: Duration = Duration::from_secs(5);
/// A look at the desktop of a slow PC.
const TO_LOOK_AT_WINDOWS: Duration = Duration::from_secs(60);
const AGAIN: u32 = 2;
const BEFORE_AGAIN: Duration = Duration::from_millis(500);

/// What a look at the effect of a call showed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Look {
    Verified(String),
    Failed(String),
    /// Nobody can tell.
    Unverifiable(String),
}

/// Something JARVIS can do. What it is for is in `tools.json`.
pub trait Tool: Send + Sync {
    /// The words for the model, or why it did not work.
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>>;

    /// Looks whether it did what it says. `None`: there is nothing to look at.
    fn look<'a>(&'a self, args: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        let _ = (args, output);
        Box::pin(async { None })
    }

    /// The time this call needs, when it is more than usual.
    fn needs(&self, args: &Args) -> Option<Duration> {
        let _ = args;
        None
    }
}

/// Hears of every try and every look: the health of the tools, the trace.
pub trait Watch: Send + Sync {
    fn tried(&self, tried: &Tried);
    fn looked(&self, tool: &str, good: bool, evidence: &str);
}

/// What became of a call.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub success: bool,
    pub output: String,
    /// The kind of failure, in a word or in its own words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The one that ran.
    pub tool: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attempt_number: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_fallback: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub from_cache: bool,
    #[serde(skip)]
    pub look: Option<Look>,
    /// What the tool said, when the look afterwards says otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
}

impl Outcome {
    fn no(tool: &str, error: impl Into<String>, output: impl Into<String>) -> Self {
        Self {
            tool: tool.to_owned(),
            error: Some(error.into()),
            output: output.into(),
            ..Self::default()
        }
    }
}

struct Entry {
    about: About,
    tool: Arc<dyn Tool>,
    offered: Value,
}

pub struct Registry {
    entries: Vec<Entry>,
    guard: Arc<Guard>,
    seen: Arc<dyn Seen + Send>,
    watch: Option<Arc<dyn Watch>>,
    sandbox: Sandbox,
    lines: Lines,
    books: Books,
    answers: Mutex<HashMap<String, (Instant, String)>>,
    /// Whatever changes something runs alone.
    line: tokio::sync::Mutex<()>,
    before_again: Duration,
    windows: bool,
}

/// A tool that answers with its own `"success": false` failed, whatever else it says.
fn says_it_failed(output: &str) -> Option<Option<String>> {
    if !output.trim_start().starts_with('{') {
        return None;
    }
    let answer: Value = serde_json::from_str(output).ok()?;
    (answer.get("success") == Some(&Value::Bool(false))).then(|| {
        let why = answer.get("error").and_then(Value::as_str).map(str::trim);
        why.filter(|why| !why.is_empty()).map(str::to_owned)
    })
}

fn is_window_close(tool: &str, args: &Args) -> bool {
    tool == "control_window" && ["close", "close_current"].contains(&word(args, "action").to_lowercase().as_str())
}

/// Several calls may share one permit's tries, one after the other.
type Let = Arc<tokio::sync::Mutex<Running>>;

/// One call on its way.
struct Trip<'a> {
    entry: &'a Entry,
    args: &'a Args,
    who: &'a Arc<Who>,
    stop: &'a Stop,
    call: Let,
    level: u8,
}

/// A good try, not yet written down: somebody looks first whether it is true.
struct Good {
    tool: String,
    args: Args,
    took: Duration,
    attempt: u32,
}

impl Registry {
    /// `data`: JARVIS's data folder. `windows`: whether this PC runs Windows.
    pub fn new(guard: Arc<Guard>, seen: Arc<dyn Seen + Send>, data: &Path, settings: &Settings, windows: bool) -> Self {
        let lines = Lines::new(data);
        Self {
            entries: Vec::new(),
            guard,
            seen,
            watch: None,
            sandbox: Sandbox::new(settings, lines.clone()),
            lines,
            books: Books::default(),
            answers: Mutex::default(),
            line: tokio::sync::Mutex::default(),
            before_again: BEFORE_AGAIN,
            windows,
        }
    }

    #[must_use]
    pub fn watched(mut self, by: Arc<dyn Watch>) -> Self {
        self.watch = Some(by);
        self
    }

    /// For tests: the first wait before a call is tried again.
    #[must_use]
    pub fn patient(mut self, before_again: Duration) -> Self {
        self.before_again = before_again;
        self
    }

    fn entry(&self, tool: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.about.name == tool)
    }

    /// # Errors
    /// Another tool may take over with the arguments and the permit of the
    /// first. One that is riskier would run without its own checks.
    pub fn add(&mut self, about: About, tool: Arc<dyn Tool>) -> Result<(), String> {
        let first = about.fallbacks.iter().filter_map(|name| self.entry(name));
        let first = first.map(|entry| (&about, &entry.about));
        let then = self.entries.iter().map(|entry| &entry.about);
        let then = then
            .filter(|other| other.name != about.name && other.fallbacks.contains(&about.name))
            .map(|other| (other, &about));
        for (one, other) in first.chain(then) {
            let risks = (other.highest_risk(), one.highest_risk());
            if risks.0 > risks.1 || other.floor > one.floor {
                return Err(format!(
                    "Tool \"{}\" cannot fall back to \"{}\": the fallback is riskier (risk {} vs {}, permission level {} vs {}) and would run without its own checks.",
                    one.name, other.name, risks.0, risks.1, other.floor, one.floor
                ));
            }
        }
        let entry = Entry {
            offered: about.offered(),
            about,
            tool,
        };
        match self.entries.iter_mut().find(|e| e.about.name == entry.about.name) {
            Some(old) => *old = entry,
            None => self.entries.push(entry),
        }
        Ok(())
    }

    // ── What there is ────────────────────────────────────────────────────────

    pub fn about(&self, tool: &str) -> Option<&About> {
        self.entry(tool).map(|entry| &entry.about)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|entry| entry.about.name.as_str())
    }

    /// As a model sees them. Names nobody knows are left out.
    pub fn offered(&self, tools: &[&str]) -> Vec<Value> {
        let entries = tools.iter().filter_map(|tool| self.entry(tool));
        entries.map(|entry| entry.offered.clone()).collect()
    }

    /// By what they work on, and by their names.
    pub fn groups(&self) -> Vec<(Category, Vec<&About>)> {
        let group = |category| {
            let mut tools: Vec<&About> = self.entries.iter().map(|entry| &entry.about).collect();
            tools.retain(|about| about.category == category);
            tools.sort_by(|a, b| a.name.cmp(&b.name));
            (category, tools)
        };
        let groups = Category::ALL.into_iter().map(group);
        groups.filter(|(_, tools)| !tools.is_empty()).collect()
    }

    /// What a model is told about the tools it is not offered now.
    pub fn overview(&self) -> String {
        if self.entries.is_empty() {
            return String::new();
        }
        let mut text = format!("JARVIS tool groups ({} tools): ", self.entries.len());
        for (i, (category, tools)) in self.groups().iter().enumerate() {
            let comma = if i == 0 { "" } else { ", " };
            let _ = write!(text, "{comma}{} {}", category.name(), tools.len());
        }
        text + ". Only the tools offered with this request can be called."
    }

    /// The last calls, the newest at the end.
    pub fn latest(&self, most: usize) -> Vec<Tried> {
        self.books.latest(most)
    }

    /// Until all of it is on the disk.
    pub async fn finish(&self) {
        self.lines.flush().await;
    }

    // ── A call ───────────────────────────────────────────────────────────────

    fn missing(&self, about: &About) -> Option<String> {
        about.missing(self.windows)
    }

    /// Everything a call goes through. It never panics and never lies: a
    /// failure has a word for its kind.
    pub async fn execute(&self, tool: &str, args: &Args, who: &Who, stop: &Stop) -> Outcome {
        let Some(entry) = self.entry(tool) else {
            let names: Vec<&str> = self.names().collect();
            return Outcome::no(
                tool,
                format!("Unknown tool: {tool}"),
                format!("Tool \"{tool}\" is not registered. Available: {}", names.join(", ")),
            );
        };
        let about = &entry.about;
        if let Some(why) = self.missing(about) {
            return Outcome::no(tool, "RISK_REFUSED", format!("Refused by safety policy: {why}."));
        }
        if let Err(no) = self.guard.level_fits(tool, about.floor) {
            return Outcome::no(tool, no.code(), no.what());
        }
        if let Some(wrong) = about.wrong(args) {
            let output = format!("Invalid arguments for tool \"{tool}\": {wrong}");
            return Outcome::no(tool, wrong, output);
        }
        if stop.is_stopped() {
            let output = format!("Execution of tool \"{tool}\" was aborted: Error: ABORTED");
            return Outcome::no(tool, "ABORTED", output);
        }
        let asked = Call {
            tool,
            args,
            risk: about.risk_of(args),
            floor: about.floor,
            effect: about.effect_of(args),
            undo: about.undo_of(args),
        };
        let permit = match self.guard.permit(asked, who, &*self.seen, stop).await {
            Ok(permit) => permit,
            Err(no) => return Outcome::no(tool, no.code(), no.what()),
        };
        let running = match permit.open(tool, args) {
            Ok(running) => running,
            Err(fault) => return Outcome::no(tool, "RISK_REFUSED", fault.to_string()),
        };

        let key =
            (about.level == Level::Low && about.cacheable).then(|| format!("{tool}::{}", Value::Object(args.clone())));
        if let Some(output) = key.as_ref().and_then(|key| self.known(key)) {
            return Outcome {
                success: true,
                output,
                tool: tool.to_owned(),
                from_cache: true,
                ..Outcome::default()
            };
        }
        self.guard.runs(&running);
        let trip = Trip {
            entry,
            args,
            who: &Arc::new(who.clone()),
            stop,
            level: running.level(),
            call: Arc::new(tokio::sync::Mutex::new(running)),
        };
        let outcome = if about.level == Level::Low {
            self.run(&trip).await
        } else {
            let _alone = self.line.lock().await;
            self.run(&trip).await
        };
        if let Some(key) = key.filter(|_| outcome.success) {
            let mut answers = self.answers.lock().unwrap_or_else(PoisonError::into_inner);
            answers.retain(|_, (at, _)| at.elapsed() < FRESH);
            answers.insert(key, (Instant::now(), outcome.output.clone()));
        }
        outcome
    }

    fn known(&self, key: &str) -> Option<String> {
        let answers = self.answers.lock().unwrap_or_else(PoisonError::into_inner);
        let (at, output) = answers.get(key)?;
        (at.elapsed() < FRESH).then(|| output.clone())
    }

    /// Runs it, and believes it only after a look.
    async fn run(&self, trip: &Trip<'_>) -> Outcome {
        let (mut outcome, good) = self.tries(trip).await;
        outcome.output = redact(&outcome.output);
        outcome.error = outcome.error.map(|error| redact(&error));
        if outcome.success {
            outcome = self.looked(trip, outcome).await;
        }
        if let Some(good) = good {
            let error = (!outcome.success).then(|| {
                let evidence = match &outcome.look {
                    Some(Look::Failed(evidence)) => evidence.as_str(),
                    _ => "not confirmed",
                };
                format!("VERIFICATION_FAILED: {evidence}")
            });
            self.note(&good.tool, &good.args, good.took, error.as_deref(), good.attempt);
        }
        outcome
    }

    fn note(&self, tool: &str, args: &Args, took: Duration, error: Option<&str>, attempt: u32) {
        let tried = self.books.note(tool, args, took, error, attempt);
        if let Some(watch) = &self.watch {
            watch.tried(&tried);
        }
    }

    /// The arguments of the call, in the words of the tool that takes over.
    fn for_other(first: &About, other: &str, args: &Args) -> Args {
        let mut args = args.clone();
        for (to, from) in first.fallback_args.get(other).into_iter().flatten() {
            if let (false, Some(value)) = (args.contains_key(to), args.get(from).cloned()) {
                args.insert(to.clone(), value);
            }
        }
        args
    }

    /// Those that may take over: for these arguments no riskier than what was
    /// let through, and with all they need.
    fn others<'r>(&'r self, trip: &Trip<'_>) -> Vec<(&'r Entry, Args)> {
        let first = &trip.entry.about;
        let mut others = Vec::new();
        for name in &first.fallbacks {
            let Some(entry) = self.entry(name) else {
                continue;
            };
            let about = &entry.about;
            let args = Self::for_other(first, name, trip.args);
            let call = Call {
                tool: name,
                args: &args,
                risk: about.risk_of(&args),
                floor: about.floor,
                effect: &about.effect,
                undo: about.reversible,
            };
            if self.guard.risk(call, trip.who, &*self.seen) > trip.level || about.floor > first.floor {
                tracing::warn!("{name} does not take over from {}: it is riskier here", first.name);
            } else if let Some(wrong) = about.wrong(&args) {
                tracing::debug!("{name} does not take over from {}: {wrong}", first.name);
            } else {
                others.push((entry, args));
            }
        }
        others
    }

    async fn tries(&self, trip: &Trip<'_>) -> (Outcome, Option<Good>) {
        let mut chain = vec![(trip.entry, trip.args.clone())];
        chain.extend(self.others(trip));
        let last = chain.len() - 1;
        for (i, (entry, args)) in chain.into_iter().enumerate() {
            let about = &entry.about;
            let name = about.name.as_str();
            let retry = &about.retry;
            let usual = if about.may_repeat(&args) { AGAIN } else { 0 };
            let again = retry.max_retries.unwrap_or(usual);
            let wait = retry.base_delay_ms.map_or(self.before_again, Duration::from_millis);
            let mut thrown = String::new();
            let mut attempt = 0;
            let from = |outcome: Outcome, attempt| Outcome {
                tool: name.to_owned(),
                attempt_number: Some(attempt),
                ..outcome
            };
            loop {
                let begun = Instant::now();
                let result = self.once(trip, entry, &args).await;
                let took = begun.elapsed();
                match result {
                    Ok(output) => {
                        let lower = output.to_lowercase();
                        let said = says_it_failed(&output);
                        let failed = said.is_some() || lower.starts_with("error:") || lower.starts_with("tool \"");
                        if failed {
                            self.note(name, &args, took, Some(&output), attempt);
                        }
                        // It may have happened: neither again nor by another tool.
                        if failed && i < last && !output.contains(OUTCOME_UNKNOWN) {
                            tracing::warn!("{name} failed; another tool takes over");
                            break;
                        }
                        let good = (!failed).then(|| Good {
                            tool: name.to_owned(),
                            args: args.clone(),
                            took,
                            attempt,
                        });
                        let outcome = Outcome {
                            success: !failed,
                            output,
                            error: said.flatten(),
                            from_fallback: (i > 0).then(|| name.to_owned()),
                            ..Outcome::default()
                        };
                        return (from(outcome, attempt), good);
                    }
                    Err(error) => {
                        self.note(name, &args, took, Some(&error), attempt);
                        if error.contains(OUTCOME_UNKNOWN) {
                            return (from(Outcome::no(name, error.clone(), error), attempt), None);
                        }
                        let too_slow = ["AbortError", "aborted", "timeout"].iter().any(|w| error.contains(w));
                        thrown = error;
                        if attempt >= again || (too_slow && retry.skip_retry_on_timeout.unwrap_or(true)) {
                            break;
                        }
                    }
                }
                tokio::time::sleep(wait * (1 << attempt)).await;
                attempt += 1;
            }
            if i == last {
                let output = format!(
                    "All tool attempts failed for \"{}\". Last error: {thrown}",
                    trip.entry.about.name
                );
                return (from(Outcome::no(name, thrown, output), attempt), None);
            }
        }
        // There is always one: the tool itself.
        (
            Outcome::no(&trip.entry.about.name, "All tools unavailable", "No tools available"),
            None,
        )
    }

    async fn once(&self, trip: &Trip<'_>, entry: &Entry, args: &Args) -> Result<String, String> {
        let stop = trip.stop.child();
        let work = Work::new(
            args.clone(),
            stop.clone(),
            Arc::clone(trip.who),
            Arc::clone(&trip.call),
            Arc::clone(&self.guard),
        );
        let tool = Arc::clone(&entry.tool);
        if entry.about.level != Level::Low || entry.about.asks_owner {
            let origin = Origin::new(&entry.about.name, trip.who);
            return Ok(self.sandbox.run(&entry.about, tool, work, origin).await);
        }
        let mut run = std::pin::pin!(apart(tool, work));
        tokio::select! {
            result = &mut run => return result,
            () = tokio::time::sleep(TO_READ) => stop.stop("the time is up"),
        }
        run.await
    }

    /// Looks at the effect. A failed look fails the call.
    async fn looked(&self, trip: &Trip<'_>, outcome: Outcome) -> Outcome {
        let Some(entry) = self.entry(&outcome.tool) else {
            return outcome;
        };
        let name = entry.about.name.as_str();
        let on_desktop = ["control_window", "control_app", "open_app"].contains(&name);
        let limit = if self.windows && on_desktop {
            TO_LOOK_AT_WINDOWS
        } else {
            TO_LOOK
        };
        let look = tokio::time::timeout(limit, entry.tool.look(trip.args, &outcome.output)).await;
        let look = match look {
            Ok(Some(Ok(look))) => look,
            Ok(Some(Err(error))) => Look::Unverifiable(format!("the check failed to run: {error}")),
            Ok(None) => match &entry.about.uncheckable {
                Some(why) => Look::Unverifiable(why.clone()),
                None => return outcome,
            },
            Err(_) => Look::Unverifiable(format!("the check took longer than {} s", limit.as_secs())),
        };
        // A window that may still be open is not closed.
        let look = match look {
            Look::Unverifiable(why) if is_window_close(name, trip.args) => {
                Look::Failed(format!("the close could not be checked: {why}"))
            }
            look => look,
        };
        let tell = |good, evidence: &str| {
            if let Some(watch) = &self.watch {
                watch.looked(name, good, evidence);
            }
        };
        match look {
            Look::Verified(evidence) => {
                tracing::info!("{name}: checked, {}", redact(&evidence));
                tell(true, &redact(&evidence));
                Outcome {
                    look: Some(Look::Verified(evidence)),
                    ..outcome
                }
            }
            Look::Unverifiable(_) => Outcome {
                look: Some(look),
                ..outcome
            },
            Look::Failed(evidence) => {
                let evidence = redact(&evidence);
                tell(false, &evidence);
                tracing::warn!("{name} reported success, but {evidence}");
                Outcome {
                    success: false,
                    output: format!("{name} reported success, but the check found that {evidence}."),
                    error: Some("VERIFICATION_FAILED".into()),
                    details: Some(outcome.output),
                    look: Some(Look::Failed(evidence)),
                    ..outcome
                }
            }
        }
    }
}

impl plan::Tools for Registry {
    fn facts(&self, tool: &str) -> Option<plan::Facts> {
        self.about(tool).map(About::facts)
    }

    fn past(&self, tool: &str) -> plan::Past {
        self.books.past(tool)
    }
}
