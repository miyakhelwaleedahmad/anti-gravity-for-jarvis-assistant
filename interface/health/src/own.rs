//! Everything the owner can say about JARVIS's own problems
//! (`core/selfHealService.ts`, `selfHealCommands.ts`, `selfHealScheduler.ts`):
//! what is on, which problems are open, repair now, and repair while the owner
//! is away or has just finished talking. Both of the last are off until the owner
//! switches them on, and a file that cannot be read means off.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_base::files;
use jarvis_base::secrets::redact;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_core::words::commands::{SelfHeal, self_heal};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::task::JoinHandle;

use crate::heal::{Begun, Plan, Run, Runs, Status, in_words};
use crate::mirror::Mirror;
use crate::problems::{Analysis, Cause, Hint, Problem, Problems, Related, State, Sure, Tried, With, plain_name};
use crate::relations::related;
use crate::{clip, iso, moment};

const VERSION: u32 = 1;
const MINUTE: i64 = 60_000;
/// So long the owner was quiet before what waits is repaired.
pub const QUIET: i64 = MINUTE;
const LOOK: Duration = Duration::from_secs(15);
const LOOKED_AT: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Idle,
    Conversation,
}

impl Mode {
    fn title(self) -> &'static str {
        match self {
            Self::Idle => "Idle healing",
            Self::Conversation => "Conversation healing",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Switched {
    at: String,
    mode: Mode,
    on: bool,
    source: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Switches {
    schema_version: u32,
    idle: bool,
    conversation: bool,
    changes: Vec<Switched>,
}

impl Default for Switches {
    fn default() -> Self {
        Self {
            schema_version: VERSION,
            idle: false,
            conversation: false,
            changes: Vec::new(),
        }
    }
}

/// Where the owner said it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    Typed,
    /// `woken`: "Jarvis" came first.
    Spoken {
        woken: bool,
    },
}

impl Said {
    fn name(self) -> &'static str {
        if self == Self::Typed { "cli" } else { "voice" }
    }
}

/// The answer to a self-healing command.
pub struct Reply {
    /// For the console.
    pub text: String,
    pub spoken: String,
    /// It ends with the repair, and gives its report.
    pub later: Option<JoinHandle<String>>,
}

impl Reply {
    fn same(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            spoken: text.clone(),
            text,
            later: None,
        }
    }

    fn new(text: impl Into<String>, spoken: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            spoken: spoken.into(),
            later: None,
        }
    }
}

/// What came of a wish about healing.
pub struct Acted {
    pub spoken: String,
    /// The repair, and how it stands.
    pub run: Option<(String, Status)>,
    pub end: Option<JoinHandle<Run>>,
}

struct One {
    id: String,
    related: Vec<Related>,
    notes: Vec<Hint>,
    tries: Vec<Tried>,
}

/// What was looked up before a repair.
pub struct Found {
    issues: Vec<One>,
    pub causes: Vec<Cause>,
    /// Why no notes were searched.
    unsearched: Option<String>,
}

impl Found {
    /// The cause that is worth saying, with something behind it.
    pub fn told(&self) -> String {
        let top = self.causes.iter().find(|cause| cause.confidence > Sure::Low);
        top.map(|cause| {
            let what = cause.cause.split(" (").next().unwrap_or_default();
            format!(" Possible cause, {} confidence: {what}.", cause.confidence.name())
        })
        .unwrap_or_default()
    }
}

/// What a look came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Looked {
    Nothing,
    Investigated,
    Queued,
    RanQueue,
    RanIdle,
}

struct Talk {
    /// Nobody speaks now.
    is_quiet: bool,
    last: i64,
    last_idle: Option<i64>,
    /// The repair that began while nobody was there.
    idle_run: Option<String>,
    /// Problem, and what broke.
    waiting: Vec<(String, String)>,
}

pub struct Own {
    pub problems: Arc<Problems>,
    pub runs: Arc<Runs>,
    notes: Arc<dyn Mirror>,
    file: PathBuf,
    idle_after: i64,
    idle_gap: i64,
    talk: Mutex<Talk>,
    follows: AtomicBool,
}

fn minutes(ms: i64) -> String {
    let n = (ms + MINUTE / 2) / MINUTE;
    format!("{n} minute{}", if n == 1 { "" } else { "s" })
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn last_error(issue: &Problem) -> String {
    let line = issue.last_message().split('\n').next().unwrap_or_default();
    clip(&redact(line), 200)
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

const HELP: &str = "Self-healing commands:
  self-heal status                 what is on, open issues, the last repair
  self-heal now                    investigate and repair now (also: \"Jarvis, heal yourself now\")
  self-heal issues [<id>]          the open issues, or one in detail
  self-heal history                earlier repairs and their results
  self-heal close <id> [<id> …]    close issues you know are over (kept, not deleted; they reopen if they fail again)
  self-heal idle on|off            healing while you are away (off by default)
  self-heal conversation on|off    healing during a conversation (off by default)
Error detection and recording are always on.";

impl Own {
    pub fn new(runs: Arc<Runs>, notes: Arc<dyn Mirror>, settings: &Settings) -> Arc<Self> {
        let problems = runs.problems.clone();
        let number = |name: &str, usual: u64, least: u64, most: u64| {
            i64::try_from(settings.whole(name, usual, least, most)).unwrap_or(i64::MAX) * MINUTE
        };
        let now = problems.now();
        Arc::new(Self {
            file: problems.folder().join("self-heal-settings.json"),
            idle_after: number("JARVIS_SELFHEAL_IDLE_MIN", 3, 1, 240),
            idle_gap: number("JARVIS_SELFHEAL_IDLE_GAP_MIN", 30, 5, 1_440),
            problems,
            runs,
            notes,
            talk: Mutex::new(Talk {
                is_quiet: true,
                last: now,
                last_idle: None,
                idle_run: None,
                waiting: Vec::new(),
            }),
            follows: AtomicBool::new(false),
        })
    }

    fn talk(&self) -> MutexGuard<'_, Talk> {
        self.talk.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // ── The switches ─────────────────────────────────────────────────────────

    fn switches(&self) -> Switches {
        let Ok(text) = std::fs::read_to_string(&self.file) else {
            return Switches::default();
        };
        match serde_json::from_str::<Value>(&text) {
            // Only a real `true` switches something on.
            Ok(read) if read["schemaVersion"] == VERSION => Switches {
                schema_version: VERSION,
                idle: read["idle"] == true,
                conversation: read["conversation"] == true,
                changes: serde_json::from_value(read["changes"].clone()).unwrap_or_default(),
            },
            Ok(_) => Switches::default(),
            Err(why) => {
                tracing::warn!(
                    "{} could not be read ({why}); idle and conversation healing are off",
                    self.file.display()
                );
                Switches::default()
            }
        }
    }

    /// Whether JARVIS heals itself while nobody is there, and during a talk.
    pub fn is_on(&self) -> (bool, bool) {
        let now = self.switches();
        (now.idle, now.conversation)
    }

    /// Switches one of them. Gives what is said.
    pub fn switch(&self, mode: Mode, on: bool, source: &str) -> String {
        let mut all = self.switches();
        let name = mode.title();
        let one = match mode {
            Mode::Idle => &mut all.idle,
            Mode::Conversation => &mut all.conversation,
        };
        if *one == on {
            return format!("{name} is already {}, sir.", on_off(on));
        }
        *one = on;
        all.changes.push(Switched {
            at: iso(self.problems.now()),
            mode,
            on,
            source: source.to_owned(),
        });
        let many = all.changes.len().saturating_sub(20);
        all.changes.drain(..many);
        let text = serde_json::to_string_pretty(&all).unwrap_or_default();
        if let Err(why) = files::replace(&self.file, &text) {
            return format!("{name} could not be saved ({why}); it stays {}, sir.", on_off(!on));
        }
        if mode == Mode::Conversation && !on {
            self.talk().waiting.clear();
        }
        let is_talk = mode == Mode::Conversation;
        if !on {
            let dropped = if is_talk { " Queued repairs are dropped." } else { "" };
            return format!("{name} is now off, sir. Saved.{dropped}");
        }
        let what = if is_talk {
            "while we talk I record errors and look up related ones at once; repairs that would interrupt you are \
             queued until you finish (a minute of quiet)"
                .to_owned()
        } else {
            format!(
                "after {} without conversation, at most once every {}, I look at new errors and make the permitted \
                 repairs (restarts of my own voice services only). I stop the moment you speak",
                minutes(self.idle_after),
                minutes(self.idle_gap)
            )
        };
        let asleep = if self.follows.load(Ordering::Relaxed) {
            ""
        } else {
            " The scheduler is not running in this JARVIS, so nothing acts until it starts."
        };
        format!("{name} is now on, sir. Saved: {what}. Code is never changed without your typed approval.{asleep}")
    }

    // ── What is so ───────────────────────────────────────────────────────────

    /// The text of "self-heal status".
    pub fn status(&self) -> String {
        let (idle, talks) = self.is_on();
        let follows = self.follows.load(Ordering::Relaxed);
        let open = self.problems.active().len();
        let mode = |is_on: bool, name: &str, how: String| match (is_on, follows) {
            (false, _) => format!("off (turn on: self-heal {name} on)"),
            (true, false) => "on, but the scheduler is not running, so it does not act".into(),
            (true, true) => how,
        };
        let idle = mode(
            idle,
            "idle",
            format!(
                "on (after {} of quiet, at most every {})",
                minutes(self.idle_after),
                minutes(self.idle_gap)
            ),
        );
        let talks = mode(
            talks,
            "conversation",
            "on (disruptive repairs wait until you finish)".into(),
        );
        let waiting: Vec<String> = self.talk().waiting.iter().map(|(id, _)| id.clone()).collect();
        let names = if waiting.is_empty() {
            String::new()
        } else {
            format!(" ({})", waiting.join(", "))
        };
        let now = self.runs.active();
        let now = now.map_or("none running".into(), |run| {
            format!("{} {}", run.run_id, run.status.name())
        });
        let last = self.runs.latest().map_or("none yet".into(), |run| {
            let end = run.finished_at.map(|at| format!(" ({at})")).unwrap_or_default();
            format!("{} {}{end}: {}", run.run_id, run.status.name(), run.summary)
        });
        let vault = match self.notes.folder() {
            Ok(folder) => format!("issue notes in {folder}; your own notes are searched, never changed"),
            Err(why) => format!("off ({why})"),
        };
        [
            "Self-healing status:".to_owned(),
            "  Error detection: on (always)".into(),
            "  Error recording: on (always)".into(),
            format!("  Idle healing: {idle}"),
            format!("  Conversation healing: {talks}"),
            "  Manual healing: always available (self-heal now, or say \"Jarvis, heal yourself now\")".into(),
            format!("  Queued until you finish: {}{names}", waiting.len()),
            format!(
                "  Open issues: {open}{}",
                if open == 0 { "" } else { " (self-heal issues)" }
            ),
            format!("  Repair now: {now}"),
            format!("  Last repair: {last}"),
            format!("  Obsidian: {vault}"),
        ]
        .join("\n")
    }

    fn causes_of(causes: &[Cause], id: &str) -> Vec<Cause> {
        let is_its = |cause: &&Cause| cause.issue_ids.iter().any(|one| one == id);
        causes.iter().filter(is_its).cloned().collect()
    }

    /// The open problems, for the console.
    pub fn list(&self) -> String {
        let open = self.problems.active();
        if open.is_empty() {
            return "No open issue is recorded, sir.".into();
        }
        let (all, causes) = (self.problems.all(), self.runs.causes());
        let mut lines = vec![format!("Open issues ({}):", open.len())];
        for issue in &open {
            lines.push(format!(
                "  {}  {}  {}  ({}, came back {}): {}",
                issue.issue_id,
                issue.status.name(),
                issue.component,
                count(size(issue.occurrence_count), "failure"),
                count(size(issue.recurrence_count), "time"),
                last_error(issue)
            ));
            let related = related(issue, &all);
            if !related.is_empty() {
                let first = related
                    .iter()
                    .take(3)
                    .map(|one| format!("{} ({})", one.issue_id, one.reasons[0]));
                let more = match related.len() {
                    n if n > 3 => format!(" and {} more", n - 3),
                    _ => String::new(),
                };
                lines.push(format!("    related: {}{more}", first.collect::<Vec<_>>().join(", ")));
            }
            for cause in Self::causes_of(&causes, &issue.issue_id).iter().take(2) {
                lines.push(format!(
                    "    possible cause (confidence {}): {}",
                    cause.confidence.name(),
                    cause.cause
                ));
            }
        }
        lines.push("Details: self-heal issues <id>. Repair: self-heal now.".into());
        lines.join("\n")
    }

    /// One problem, for the console.
    pub fn about(&self, issue: &Problem) -> String {
        let related = related(issue, &self.problems.all());
        let causes = Self::causes_of(&self.runs.causes(), &issue.issue_id);
        let place = &issue.source_location;
        let at = match place.line_of() {
            Some(line) => match &place.symbol {
                Some(name) => format!("{line} in {name}"),
                None => line,
            },
            None => match &place.reason {
                Some(why) => format!("{} ({why})", place.status()),
                None => place.status().into(),
            },
        };
        let known = &issue.diagnosis;
        let tries = known.attempts.clone().unwrap_or_else(|| self.runs.tries_of(issue));
        let mut lines = vec![
            format!(
                "{} — {} — {} ({}, {})",
                issue.issue_id,
                issue.status.name(),
                issue.component,
                issue.category.name(),
                issue.severity.name()
            ),
            format!(
                "  First seen {}; last seen {}; {} failures; came back {} times after being fixed.",
                issue.first_seen, issue.last_seen, issue.occurrence_count, issue.recurrence_count
            ),
            format!("  Last error: {}", last_error(issue)),
            format!("  Where: {at}"),
        ];
        lines.extend(issue.blocked_reason.iter().map(|why| format!("  Blocked: {why}")));
        lines.extend(issue.next_action.iter().map(|next| format!("  Next action: {next}")));
        lines.push(format!(
            "  Related: {}",
            if related.is_empty() { "none found" } else { "" }
        ));
        lines.extend(related.iter().map(|one| {
            let before = if one.resolved { " (fixed before)" } else { "" };
            format!("    {}{before}: {}", one.issue_id, one.reasons.join("; "))
        }));
        let nothing = "none found (no evidence links it to other errors)";
        lines.push(format!(
            "  Possible causes: {}",
            if causes.is_empty() { nothing } else { "" }
        ));
        for cause in &causes {
            lines.push(format!("    confidence {}: {}", cause.confidence.name(), cause.cause));
            lines.push(format!("      evidence: {}", cause.evidence.join("; ")));
        }
        let notes = known
            .notes
            .iter()
            .flatten()
            .map(|note| format!("{} ({})", note.title, note.path));
        let notes = notes.collect::<Vec<_>>().join(", ");
        lines.push(format!(
            "  Notes that may help: {}",
            match (known.analyzed_at.is_some(), notes.is_empty()) {
                (false, _) => "not searched yet (self-heal now searches them)".into(),
                (true, true) => "none found".into(),
                (true, false) => notes,
            }
        ));
        let tries: Vec<String> = tries
            .iter()
            .map(|one| format!("{} {}", one.run_id, one.result))
            .collect();
        let tries = if tries.is_empty() {
            "none".into()
        } else {
            tries.join(", ")
        };
        lines.push(format!("  Earlier repair attempts: {tries}"));
        lines.join("\n")
    }

    /// The repairs of before, the latest first.
    fn earlier(&self) -> Vec<Run> {
        let issues = self.problems.all();
        let mut ids: Vec<&String> = issues.iter().flat_map(|issue| &issue.run_ids).collect();
        let (latest, now) = (self.runs.latest(), self.runs.active());
        ids.extend(latest.iter().chain(&now).map(|run| &run.run_id));
        let mut seen = std::collections::HashSet::new();
        ids.retain(|id| seen.insert(*id));
        let mut runs: Vec<Run> = ids.into_iter().filter_map(|id| self.runs.get(id)).collect();
        runs.sort_by(|a, b| b.started_at.cmp(&a.started_at));
        runs.truncate(10);
        runs
    }

    fn history(&self) -> Reply {
        let runs = self.earlier();
        let mut lines = Vec::new();
        if !runs.is_empty() {
            lines.push(format!("Repair history (latest {}):", runs.len()));
        }
        lines.extend(runs.iter().map(|run| {
            let ids = if run.issue_ids.is_empty() {
                String::new()
            } else {
                format!(" [{}]", run.issue_ids.join(", "))
            };
            let status = run.status.name();
            format!("  {}  {status}  {}: {}{ids}", run.run_id, run.started_at, run.summary)
        }));
        if runs.is_empty() {
            lines.push("No repair has run yet, sir.".into());
        }
        let mut solved: Vec<Problem> = self.problems.all();
        solved.retain(|issue| issue.status == State::Resolved && issue.resolved_at.is_some());
        solved.sort_by(|a, b| b.resolved_at.cmp(&a.resolved_at));
        if !solved.is_empty() {
            lines.push("Recently resolved (verified):".into());
        }
        lines.extend(solved.iter().take(5).map(|issue| {
            format!(
                "  {}  {}  {}: {}",
                issue.issue_id,
                issue.component,
                issue.resolved_at.as_deref().unwrap_or_default(),
                issue
                    .verification
                    .as_ref()
                    .map(|proof| proof.evidence.as_str())
                    .unwrap_or_default()
            )
        }));
        let spoken = match runs.first() {
            Some(last) => format!(
                "{}; the latest {}. The details are in the console, sir.",
                count(runs.len(), "earlier repair"),
                in_words(last.status)
            ),
            None => "No repair has run yet, sir.".into(),
        };
        Reply::new(lines.join("\n"), spoken)
    }

    /// Closes problems by hand. They stay, and open again when they fail again.
    pub fn close(&self, ids: &[String], source: &str) -> (usize, String) {
        let run = self.runs.active();
        let mut closed = 0;
        let mut lines = Vec::new();
        for id in ids {
            let line = match self.problems.get(id) {
                None => "no issue with this id is recorded.".into(),
                Some(issue) if !issue.is_active() => format!("already closed ({}).", issue.status.name()),
                Some(issue) => match run.as_ref().filter(|run| run.issue_ids.contains(id)) {
                    Some(run) => format!(
                        "a repair is working on it now ({}); wait for it, or say \"stop healing\" first.",
                        run.run_id
                    ),
                    None => {
                        let why = format!("closed by you ({source})");
                        match self.problems.turn(id, State::Cancelled, &why, &With::default()) {
                            Ok(_) => {
                                closed += 1;
                                format!("closed ({}). It reopens if it fails again.", issue.component)
                            }
                            Err(why) => format!("could not be closed: {why}"),
                        }
                    }
                },
            };
            lines.push(format!("  {id}: {line}"));
        }
        (
            closed,
            format!("Closed {closed} of {}, sir:\n{}", ids.len(), lines.join("\n")),
        )
    }

    // ── Repairing ────────────────────────────────────────────────────────────

    /// Looks up what may belong to these problems, and keeps it with each.
    pub fn look_into(&self, issues: &[Problem]) -> Found {
        let (all, causes) = (self.problems.all(), self.runs.causes());
        let mut unsearched = Some("there was nothing to search for".to_owned());
        let mut found = Vec::new();
        for issue in issues.iter().take(LOOKED_AT) {
            let part = issue.component.replace([':', '_'], " ");
            let question = format!("{} {part} {}", plain_name(issue), last_error(issue));
            let notes = match self.notes.search(&question) {
                Ok(notes) => {
                    unsearched = None;
                    notes
                }
                Err(why) => {
                    unsearched = Some(why);
                    Vec::new()
                }
            };
            let one = One {
                id: issue.issue_id.clone(),
                related: related(issue, &all),
                notes,
                tries: self.runs.tries_of(issue),
            };
            let kept = self.problems.analysed(
                &issue.issue_id,
                Analysis {
                    related: one.related.clone(),
                    causes: Self::causes_of(&causes, &issue.issue_id),
                    notes: one.notes.clone(),
                    attempts: one.tries.clone(),
                },
            );
            if let Err(why) = kept {
                tracing::warn!("what was found about {} is not kept: {why}", issue.issue_id);
            }
            found.push(one);
        }
        Found {
            issues: found,
            causes,
            unsearched,
        }
    }

    /// Looks into the problems and repairs what may be repaired.
    pub fn heal(&self, only_last: bool, source: Option<&str>) -> (Found, Begun) {
        self.talk().waiting.clear();
        let mut open = self.problems.active();
        if only_last {
            open.truncate(1);
        }
        let found = self.look_into(&open);
        (found, self.runs.start(only_last, source))
    }

    fn heal_now(self: &Arc<Self>, source: &str) -> Reply {
        let open = self.problems.active();
        let (found, begun) = self.heal(false, Some(source));
        // As they stand now that the repair has begun.
        let now = |issue: Problem| self.problems.get(&issue.issue_id).unwrap_or(issue);
        let open: Vec<Problem> = open.into_iter().map(now).collect();
        if open.is_empty() && begun.run.issue_ids.is_empty() {
            return Reply::same("No open issue is recorded, so there is nothing to repair, sir.");
        }
        let reply = &begun.reply;
        let spoken = if reply.is_empty() { "Healing, sir." } else { reply };
        let mut answer = Reply::new(Self::plan(&open, &found, reply), format!("{spoken}{}", found.told()));
        let me = self.clone();
        answer.later = begun.end.map(|end| {
            tokio::spawn(async move {
                match end.await {
                    Ok(run) => me.report(&run),
                    Err(_) => "The repair ended without a report, sir.".into(),
                }
            })
        });
        answer
    }

    /// What is done, step by step, for the console.
    fn plan(open: &[Problem], found: &Found, reply: &str) -> String {
        let first = open.iter().take(5).map(|issue| {
            let error = clip(&last_error(issue), 80);
            format!(
                "{} ({}, {}): {error}",
                issue.issue_id,
                plain_name(issue),
                issue.status.name()
            )
        });
        let more = if open.len() > 5 { "; …" } else { "" };
        let first = first.collect::<Vec<_>>().join("; ");
        let mut paths = Vec::new();
        let notes = found.issues.iter().flat_map(|one| &one.notes).filter(|note| {
            let is_new = !paths.contains(&&note.path);
            paths.push(&note.path);
            is_new
        });
        let notes: Vec<String> = notes
            .map(|note| format!("\"{}\" ({})", note.title, note.path))
            .collect();
        let notes = match &found.unsearched {
            Some(why) => format!("not searched: {why}"),
            None if notes.is_empty() => "searched; none matched".into(),
            None => format!("may help: {} (read only)", notes.join(", ")),
        };
        let now = found.issues.iter().filter_map(|one| {
            let open = one.related.iter().filter(|other| !other.resolved);
            let open: Vec<String> = open
                .map(|other| format!("{} ({})", other.issue_id, other.reasons[0]))
                .collect();
            (!open.is_empty()).then(|| format!("{} ↔ {}", one.id, open.join(", ")))
        });
        let now: Vec<String> = now.collect();
        let now = if now.is_empty() {
            "none found".into()
        } else {
            now.join("; ")
        };
        let before = found
            .issues
            .iter()
            .flat_map(|one| &one.related)
            .filter(|other| other.resolved);
        let before = before.take(3).map(|other| {
            let how = other.reasons.last().map(String::as_str).unwrap_or_default();
            format!("{} ({how})", other.issue_id)
        });
        let before = before.collect::<Vec<_>>().join("; ");
        let before = if before.is_empty() {
            before
        } else {
            format!(". Happened before: {before}")
        };
        let causes = found.causes.iter().take(3).map(|cause| {
            let evidence: Vec<&str> = cause.evidence.iter().take(3).map(String::as_str).collect();
            format!(
                "(confidence {}) {}. Evidence: {}",
                cause.confidence.name(),
                cause.cause,
                evidence.join("; ")
            )
        });
        let causes = causes.collect::<Vec<_>>().join(" | ");
        let causes = if causes.is_empty() {
            "none found; each error looks separate".into()
        } else {
            causes
        };
        let tries = found.issues.iter().filter(|one| !one.tries.is_empty()).map(|one| {
            let last = &one.tries[one.tries.len().saturating_sub(3)..];
            let last: Vec<String> = last
                .iter()
                .map(|run| format!("{} {}", run.run_id, run.result))
                .collect();
            format!("{}: {}", one.id, last.join(", "))
        });
        let tries = tries.collect::<Vec<_>>().join("; ");
        [
            "Manual self-healing, sir.".to_owned(),
            format!("1. Pending errors: {} open — {first}{more}", open.len()),
            format!("2. Your Obsidian notes: {notes}"),
            format!("3. Related errors: {now}{before}"),
            format!("   Possible causes: {causes}"),
            format!(
                "4. Earlier repair attempts: {}",
                if tries.is_empty() { "none" } else { &tries }
            ),
            format!(
                "5. Plan: {}",
                if reply.is_empty() {
                    "see the report below"
                } else {
                    reply
                }
            ),
            "6–7. The permitted repairs (restarts of JARVIS's own voice services) and their checks run now; code is \
             never changed without your typed approval."
                .into(),
            "8. The report follows when the checks finish.".into(),
        ]
        .join("\n")
    }

    /// What was repaired, and what remains.
    pub fn report(&self, run: &Run) -> String {
        if run.status == Status::NothingToRepair {
            return "Nothing to repair, sir.".into();
        }
        let left = self.problems.active();
        let remain = if left.is_empty() {
            "No open issue remains, sir.".to_owned()
        } else {
            let first = left.iter().take(5).map(|issue| {
                let more = issue.blocked_reason.as_ref().or(issue.next_action.as_ref());
                let more = more.map(|more| format!(": {}", clip(more, 100))).unwrap_or_default();
                format!(
                    "{} ({}, {}{more})",
                    issue.issue_id,
                    plain_name(issue),
                    issue.status.name()
                )
            });
            let first: Vec<String> = first.collect();
            format!("Still open: {} — {}.", count(left.len(), "issue"), first.join("; "))
        };
        format!("{}\n{remain}", run.spoken())
    }

    /// "Heal yourself", "fix the last problem", "continue the repair", "stop
    /// healing", "why can't you fix it". `check`: how JARVIS is now, in words, for
    /// when there is nothing to repair. The handle ends with the repair.
    pub fn act(&self, action: &str, source: Option<&str>, check: impl FnOnce() -> String) -> Acted {
        let said = |spoken: String| Acted {
            spoken,
            run: None,
            end: None,
        };
        match action {
            "stop" => return said(self.runs.stop()),
            "explain" => return said(self.runs.why_not()),
            "continue" => {
                let (spoken, end) = self.runs.resume();
                return Acted { end, ..said(spoken) };
            }
            _ => {}
        }
        let (found, begun) = self.heal(action == "last", source);
        let (run, reply) = (begun.run, begun.reply);
        let spoken = if run.status == Status::NothingToRepair && run.issue_ids.is_empty() {
            format!(
                "No open issue is recorded, so there is nothing to repair, sir. {}",
                check()
            )
        } else if reply.is_empty() {
            format!("{}{}", run.spoken(), found.told())
        } else {
            format!("{reply}{}", found.told())
        };
        Acted {
            spoken,
            run: Some((run.run_id, run.status)),
            end: begun.end,
        }
    }

    // ── The owner's words ────────────────────────────────────────────────────

    /// Does a self-healing command, or gives `None` when the text is none.
    pub fn answer(self: &Arc<Self>, text: &str, said: Said) -> Option<Reply> {
        // Without "Jarvis" it may have been meant for somebody else.
        let may_change = said != Said::Spoken { woken: false };
        Some(match self_heal(text)? {
            SelfHeal::Help { unknown } => {
                let head = unknown.map(|text| format!("\"{text}\" is not a self-heal command.\n"));
                Reply::new(
                    format!("{}{HELP}", head.unwrap_or_default()),
                    "The self-heal commands are status, now, issues, history, idle on or off, and conversation on or \
                     off, sir.",
                )
            }
            SelfHeal::AlwaysOn => {
                Reply::same("Error detection and recording are always on, sir; they cannot be switched off.")
            }
            SelfHeal::Close { .. } if !may_change => {
                Reply::same("To close issues, say \"Jarvis\" first, sir. Nothing was changed.")
            }
            SelfHeal::Close { ids } => {
                let (closed, text) = self.close(&ids, said.name());
                let spoken = match closed {
                    0 => "Nothing was closed, sir; the reasons are in the console.".into(),
                    n => format!("{} closed, sir.", count(n, "issue")),
                };
                Reply::new(text, spoken)
            }
            SelfHeal::Mode { .. } if !may_change => {
                Reply::same("To change the self-healing settings, say \"Jarvis\" first, sir. Nothing was changed.")
            }
            SelfHeal::Mode { mode, on } => {
                let mode = if mode == "idle" { Mode::Idle } else { Mode::Conversation };
                Reply::same(self.switch(mode, on, said.name()))
            }
            SelfHeal::Status => {
                let (idle, talks) = self.is_on();
                let spoken = format!(
                    "Idle healing is {} and conversation healing is {}; error detection and recording are always on. \
                     {}, sir.",
                    on_off(idle),
                    on_off(talks),
                    count(self.problems.active().len(), "open issue")
                );
                Reply::new(self.status(), spoken)
            }
            SelfHeal::Issues { id: Some(id) } => match self.problems.get(&id) {
                None => Reply::same(format!("No issue {id} is recorded, sir.")),
                Some(issue) => {
                    let (part, status) = (&issue.component, issue.status.name());
                    let spoken = format!("{part}: {status}. The details are in the console, sir.");
                    Reply::new(self.about(&issue), spoken)
                }
            },
            SelfHeal::Issues { id: None } => {
                let text = self.list();
                match self.problems.active().len() {
                    0 => Reply::same(text),
                    n => Reply::new(
                        text,
                        format!("{}; the list is in the console, sir.", count(n, "open issue")),
                    ),
                }
            }
            SelfHeal::History => self.history(),
            SelfHeal::Now => self.heal_now(said.name()),
        })
    }

    // ── By itself ────────────────────────────────────────────────────────────

    /// Somebody speaks (the owner or JARVIS), or stopped speaking.
    pub fn talks(&self, is_quiet: bool) {
        let mut talk = self.talk();
        talk.is_quiet = is_quiet;
        talk.last = self.problems.now();
        let Some(id) = talk.idle_run.take() else { return };
        drop(talk);
        if self.runs.active().is_some_and(|run| run.run_id == id) {
            tracing::info!(
                "you are talking: the idle repair {id} stops (a restart under way finishes; nothing new starts)"
            );
            self.runs.stop();
        }
    }

    /// Looks every 15 seconds whether there is something to do, until `stop`.
    pub async fn keep(self: Arc<Self>, stop: &Stop) {
        self.begin();
        let look = async {
            loop {
                tokio::time::sleep(LOOK).await;
                self.look();
            }
        };
        let _ = stop.unless(look).await;
        self.follows.store(false, Ordering::Relaxed);
    }

    /// From now on `look` is asked.
    pub fn begin(&self) {
        self.follows.store(true, Ordering::Relaxed);
        self.talk().last = self.problems.now();
    }

    /// One look, and at most one thing done.
    pub fn look(&self) -> Looked {
        let (idle, talks) = self.is_on();
        if !talks {
            self.talk().waiting.clear();
        }
        if !(idle || talks) || self.runs.active().is_some() {
            return Looked::Nothing;
        }
        let now = self.problems.now();
        let (quiet_for, last_idle) = {
            let talk = self.talk();
            (if talk.is_quiet { now - talk.last } else { 0 }, talk.last_idle)
        };
        // New, or changed since somebody looked into it.
        let fresh = || {
            let mut open = self.problems.active();
            open.retain(|issue| {
                let looked = issue.diagnosis.analyzed_at.as_deref().and_then(moment);
                looked.is_none_or(|looked| issue.last_seen() > looked)
            });
            open
        };
        let may_restart = |issue: &Problem| matches!(self.runs.plan(issue), Plan::Restart { .. });

        if quiet_for < QUIET {
            let fresh = if talks { fresh() } else { Vec::new() };
            if fresh.is_empty() {
                return Looked::Nothing;
            }
            self.look_into(&fresh);
            let mut talk = self.talk();
            let before = talk.waiting.len();
            for issue in fresh.into_iter().filter(may_restart) {
                if !talk.waiting.iter().any(|(id, _)| *id == issue.issue_id) {
                    talk.waiting.push((issue.issue_id, issue.component));
                }
            }
            if talk.waiting.len() == before {
                return Looked::Investigated;
            }
            let names: Vec<&str> = talk.waiting.iter().map(|(id, _)| id.as_str()).collect();
            tracing::info!(
                "{} repair(s) queued until you finish talking: {}",
                names.len() - before,
                names.join(", ")
            );
            return Looked::Queued;
        }

        let waiting = std::mem::take(&mut self.talk().waiting);
        let still = waiting.iter().filter_map(|(id, _)| self.problems.get(id));
        let still = still.filter(|issue| issue.is_active() && may_restart(issue)).count();
        if still > 0 {
            tracing::info!("you have finished: running {still} queued repair(s)");
            self.heal(false, None);
            return Looked::RanQueue;
        }

        let is_too_soon = last_idle.is_some_and(|last| now - last < self.idle_gap);
        if !idle || quiet_for < self.idle_after || is_too_soon {
            return Looked::Nothing;
        }
        let fresh = fresh();
        if fresh.is_empty() {
            return Looked::Nothing;
        }
        self.talk().last_idle = Some(now);
        if !fresh.iter().any(may_restart) {
            self.look_into(&fresh);
            tracing::info!(
                "idle: investigated {} error(s); none can be repaired at runtime",
                fresh.len()
            );
            return Looked::Investigated;
        }
        let (_, begun) = self.heal(false, None);
        tracing::info!("idle: repairing ({}); it stops if you speak", begun.run.run_id);
        self.talk().idle_run = Some(begun.run.run_id);
        Looked::RanIdle
    }
}

fn size(n: u64) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}
