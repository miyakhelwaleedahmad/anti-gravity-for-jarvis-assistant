//! "Heal yourself" (`core/repairRun.ts`): the voice programs that broke are
//! started again, and then it is looked whether what had failed works. Nothing
//! else is done here: a mistake in the code, the language model, something that is
//! missing on the PC or a tool that failed wait for the owner, with the reason.
//!
//! There is one repair at a time, with at most so many tries and minutes. The
//! same failure twice ends it. A repair that was cut off by the end of JARVIS goes
//! on only when the owner says so. Each is kept in `data/repairs/runs`.

use std::pin::Pin;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_base::chance::in_36;
use jarvis_base::secrets::redact;
use jarvis_base::settings::Settings;
use jarvis_base::signature::{Kind, signature};
use jarvis_base::{files, hits, replaced};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokio::sync::broadcast::error::RecvError;

use crate::ledger::{Did, Ledger, Part};
use crate::place::Where;
use crate::problems::{Problem, Problems, State, Tried, With};
use crate::{clip, iso, moment};

pub const CHECK_PHRASE: &str = "Speech check.";
const ADVICE: &str = "Say \"propose a code repair\" if it points at JARVIS's code, or check this PC";

pub type Later<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// JARVIS's voice programs, as a repair needs them.
pub trait Voices: Send + Sync {
    /// Ends a program and starts it again. `Err`: why it cannot be done.
    fn restart(&self, which: Voice) -> Later<'_, Result<(), String>>;
    fn is_connected(&self, which: Voice) -> bool;
    /// Speaks the words of the check, also when they were just said.
    fn check(&self, text: &str);
    /// Tells the owner, as soon as nobody speaks.
    fn tell(&self, text: &str);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    Speaking,
    Hearing,
    WakeWord,
}

impl Voice {
    /// As it stands in the files.
    pub fn label(self) -> &'static str {
        match self {
            Self::Speaking => "TTS",
            Self::Hearing => "STT",
            Self::WakeWord => "WakeWord",
        }
    }

    /// As the program calls itself.
    pub fn role(self) -> &'static str {
        match self {
            Self::Speaking => "tts",
            Self::Hearing => "stt",
            Self::WakeWord => "wakeword",
        }
    }

    pub fn part(self) -> Part {
        match self {
            Self::Speaking => Part::BrainToTts,
            Self::Hearing => Part::SttToBrain,
            Self::WakeWord => Part::WakeToStt,
        }
    }

    fn said(self) -> &'static str {
        said(self.label())
    }
}

fn said(label: &str) -> &str {
    match label {
        "TTS" => "speech output",
        "STT" => "speech recognition",
        "WakeWord" => "the wake word",
        other => other,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Status {
    Planned,
    Repairing,
    Verifying,
    AwaitingApproval,
    Succeeded,
    WaitingForEvidence,
    Failed,
    Blocked,
    Cancelled,
    NothingToRepair,
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Self::Planned => "PLANNED",
            Self::Repairing => "REPAIRING",
            Self::Verifying => "VERIFYING",
            Self::AwaitingApproval => "AWAITING_APPROVAL",
            Self::Succeeded => "SUCCEEDED",
            Self::WaitingForEvidence => "WAITING_FOR_EVIDENCE",
            Self::Failed => "FAILED",
            Self::Blocked => "BLOCKED",
            Self::Cancelled => "CANCELLED",
            Self::NothingToRepair => "NOTHING_TO_REPAIR",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Planned | Self::Repairing | Self::Verifying | Self::AwaitingApproval
        )
    }
}

/// How something stands after a look at it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Stands {
    /// Seen to work.
    Verified,
    Failing,
    /// It cannot work before something else does.
    Blocked,
    NotVerified,
    Skipped,
}

impl Stands {
    pub fn name(self) -> &'static str {
        match self {
            Self::Verified => "VERIFIED",
            Self::Failing => "FAILING",
            Self::Blocked => "BLOCKED",
            Self::NotVerified => "NOT_VERIFIED",
            Self::Skipped => "SKIPPED",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub name: String,
    pub state: Stands,
    pub detail: String,
}

/// A problem that came back so often that starting again does not hold.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Again {
    pub label: String,
    pub count: u64,
    pub last_error: String,
}

impl Again {
    fn told(&self) -> String {
        format!(
            "{} has come back {} times after being fixed, so restarts are not holding and a deeper cause is likely \
             (last error: {})",
            said(&self.label),
            self.count,
            self.last_error
        )
    }
}

/// What a repair does about one problem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    Restart {
        which: Voice,
        again: Option<Again>,
    },
    Blocked(String),
    /// It is no fault.
    Skip(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub max_attempts: u64,
    pub max_minutes: u64,
    /// No model is asked here; kept for the file.
    pub token_cap: u64,
    #[serde(default)]
    pub tokens_used: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attempt {
    pub n: u64,
    pub label: String,
    pub started_at: String,
    pub action: String,
    /// "passed", "failed", "waiting", "blocked" or "cancelled".
    pub result: String,
    pub evidence: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Turn {
    pub at: String,
    pub from: Option<Status>,
    pub to: Status,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub run_id: String,
    pub status: Status,
    /// "all" or "last".
    pub scope: String,
    pub issue_ids: Vec<String>,
    pub started_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub budget: Limits,
    pub attempts: Vec<Attempt>,
    pub items: Vec<Item>,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurring: Option<Vec<Again>>,
    pub history: Vec<Turn>,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Run {
    fn turn(&mut self, to: Status, reason: &str, at: String) {
        if self.status == to {
            return;
        }
        self.history.push(Turn {
            at,
            from: Some(self.status),
            to,
            reason: clip(&redact(reason), 300),
        });
        self.status = to;
    }

    fn count(&self, state: Stands) -> usize {
        self.items.iter().filter(|item| item.state == state).count()
    }

    fn sum(&self) -> String {
        let mut parts = vec![format!(
            "{} of {} verified working after the repair",
            self.count(Stands::Verified),
            self.items.len()
        )];
        for (state, said) in [
            (Stands::Failing, "still failing"),
            (Stands::Blocked, "blocked"),
            (Stands::NotVerified, "waiting for a real outcome"),
            (Stands::Skipped, "skipped"),
        ] {
            match self.count(state) {
                0 => {}
                n => parts.push(format!("{n} {said}")),
            }
        }
        format!("{}. Model tokens used: {}.", parts.join(", "), self.budget.tokens_used)
    }

    /// What JARVIS says at the end: what was looked at, and never "all is well".
    pub fn spoken(&self) -> String {
        let items = self.items.iter().map(|item| {
            let state = match item.state {
                Stands::Verified => "checked, it works",
                Stands::NotVerified => "restarted; it is confirmed when you next use it",
                Stands::Skipped => "skipped",
                Stands::Blocked => "needs you",
                Stands::Failing => "still failing",
            };
            format!(" {}: {state}.", item.name)
        });
        let items: String = items.collect();
        let head = match self.status {
            Status::Succeeded => "Repair finished, sir.",
            Status::WaitingForEvidence => "Repair done as far as I can check, sir.",
            Status::Cancelled => "Repair stopped, sir.",
            Status::NothingToRepair => "Nothing to repair, sir.",
            Status::Blocked => "I could not repair everything, sir.",
            _ => "The repair did not work, sir.",
        };
        let again: Vec<&str> = self.recurring.iter().flatten().map(|one| said(&one.label)).collect();
        let again = if again.is_empty() {
            String::new()
        } else {
            format!(
                " {} keeps coming back after restarts, so a deeper cause is likely; say \"why can't you fix it\" for \
                 details.",
                again.join(" and ")
            )
        };
        format!("{head}{items}{again}")
    }

    pub fn as_tried(&self) -> Tried {
        Tried {
            run_id: self.run_id.clone(),
            at: self.started_at.clone(),
            result: self.status.name().into(),
            detail: self.summary.clone(),
        }
    }
}

/// How long is waited; a test makes it short.
#[derive(Clone, Copy, Debug)]
pub struct Waits {
    pub look: Duration,
    pub back: Duration,
    pub sound: Duration,
}

impl Default for Waits {
    fn default() -> Self {
        Self {
            look: Duration::from_millis(250),
            back: Duration::from_secs(60),
            sound: Duration::from_secs(30),
        }
    }
}

/// What came of a wish to repair.
pub struct Begun {
    pub run: Run,
    /// What is said at once; empty when there was nothing.
    pub reply: String,
    /// It ends with the repair. `None`: it is over, or another one works.
    pub end: Option<tokio::task::JoinHandle<Run>>,
}

enum Checked {
    Passed(String),
    Failed(String),
    Waits(String),
    Stopped(String),
}

pub struct Runs {
    pub problems: std::sync::Arc<Problems>,
    pub ledger: std::sync::Arc<Ledger>,
    pub voices: std::sync::Arc<dyn Voices>,
    limits: Limits,
    /// So often solved and back again is no chance.
    pub often: u64,
    waits: Waits,
    folder: std::path::PathBuf,
    all: Mutex<Vec<Run>>,
    /// The repair that is to stop.
    stops: Mutex<Option<String>>,
    counted: std::sync::atomic::AtomicU64,
}

fn free<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Runs {
    pub fn open(
        problems: std::sync::Arc<Problems>,
        ledger: std::sync::Arc<Ledger>,
        voices: std::sync::Arc<dyn Voices>,
        settings: &Settings,
        waits: Waits,
    ) -> std::sync::Arc<Self> {
        let folder = problems.folder().join("runs");
        let me = Self {
            limits: Limits {
                max_attempts: settings.whole("JARVIS_REPAIR_MAX_ATTEMPTS", 2, 1, 5),
                max_minutes: settings.whole("JARVIS_REPAIR_MAX_MINUTES", 20, 1, 120),
                token_cap: settings.whole("JARVIS_REPAIR_TOKEN_CAP", 20_000, 0, 1_000_000),
                tokens_used: 0,
            },
            often: settings.whole("JARVIS_REPAIR_RECURRENCE_LIMIT", 3, 1, 100),
            problems,
            ledger,
            voices,
            waits,
            folder,
            all: Mutex::default(),
            stops: Mutex::default(),
            counted: std::sync::atomic::AtomicU64::new(0),
        };
        me.read();
        std::sync::Arc::new(me)
    }

    fn at(&self) -> String {
        iso(self.problems.now())
    }

    /// Reads the repairs of before. One that was cut off waits for the owner.
    fn read(&self) {
        let names = std::fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let mut names: Vec<_> = names.filter_map(|entry| entry.file_name().into_string().ok()).collect();
        names.retain(|name| hits!(r"^run-[\w-]+\.json$", name));
        names.sort_unstable();
        let mut cut_off = Vec::new();
        for name in names {
            let text = std::fs::read_to_string(self.folder.join(&name)).map_err(|e| e.to_string());
            let run = text.and_then(|text| serde_json::from_str::<Run>(&text).map_err(|e| e.to_string()));
            match run {
                Ok(mut run) => {
                    if run.status.is_active() && run.status != Status::AwaitingApproval {
                        let why = "JARVIS restarted while this repair was in progress; it continues only when you say \
                                   \"continue the repair\"";
                        run.turn(Status::AwaitingApproval, why, self.at());
                        run.summary =
                            "Interrupted by a restart of JARVIS; waiting for you to continue or stop it.".into();
                        cut_off.push(run.clone());
                    }
                    free(&self.all).push(run);
                }
                Err(why) => tracing::warn!("the repair {name} could not be read: {why}"),
            }
        }
        for run in cut_off {
            self.write(&run);
        }
    }

    fn write(&self, run: &Run) {
        let file = self.folder.join(format!("{}.json", run.run_id));
        let text = serde_json::to_string_pretty(run).unwrap_or_default();
        if let Err(why) = files::replace(&file, &text) {
            tracing::warn!("the repair {} could not be saved: {why}", run.run_id);
        }
        self.problems.save();
    }

    /// Changes a repair and writes it.
    fn change<T>(&self, id: &str, how: impl FnOnce(&mut Run) -> T) -> Option<T> {
        let mut all = free(&self.all);
        let run = all.iter_mut().find(|run| run.run_id == id)?;
        let done = how(run);
        let run = run.clone();
        drop(all);
        self.write(&run);
        Some(done)
    }

    fn turn(&self, id: &str, to: Status, reason: &str) {
        let at = self.at();
        self.change(id, |run| run.turn(to, reason, at));
    }

    fn finish(&self, id: &str, to: Status, summary: &str) -> Option<Run> {
        let at = self.at();
        self.change(id, |run| {
            run.turn(to, summary, at.clone());
            run.summary = clip(&redact(summary), 600);
            run.finished_at = Some(at);
            run.clone()
        })
    }

    pub fn active(&self) -> Option<Run> {
        free(&self.all).iter().find(|run| run.status.is_active()).cloned()
    }

    pub fn latest(&self) -> Option<Run> {
        let all = free(&self.all);
        // Of two that began at the same time, the first.
        let newest = |a: &&Run, b: &&Run| a.started_at.cmp(&b.started_at);
        all.iter().rev().max_by(newest).cloned()
    }

    pub fn get(&self, id: &str) -> Option<Run> {
        free(&self.all).iter().find(|run| run.run_id == id).cloned()
    }

    pub fn tries_of(&self, issue: &Problem) -> Vec<Tried> {
        let runs = issue.run_ids.iter().filter_map(|id| self.get(id));
        runs.map(|run| run.as_tried()).collect()
    }

    /// What may be behind the problems that are open.
    pub fn causes(&self) -> Vec<crate::problems::Cause> {
        let restarted = |id: &str| {
            let run = self.get(id)?;
            let did = run.attempts.iter().any(|one| one.action.contains("restart"));
            did.then(|| (run.run_id, run.started_at, run.status.name().to_owned()))
        };
        crate::relations::causes(&self.problems.active(), self.often, &restarted)
    }

    /// What may be done about a problem: one thing that is allowed, or why not.
    pub fn plan(&self, issue: &Problem) -> Plan {
        let part = issue.component.to_lowercase();
        let line = issue.pipeline.as_deref().unwrap_or_default();
        let summary = clip(&issue.summary, 120);
        match issue.category {
            Kind::Permission => {
                return Plan::Skip("a refusal or a denied approval is the safety system working, not a fault".into());
            }
            Kind::Code => {
                let place = &issue.source_location;
                let at = place.line_of().filter(|_| place.status == Where::Known);
                let at = at.map(|at| format!(" at {at}")).unwrap_or_default();
                return Plan::Blocked(format!(
                    "it looks like a fault in JARVIS's code{at}; a code change is needed, which a restart cannot make. \
                     Say or type \"propose a code repair\" for a patch on a separate branch (it needs your typed \
                     approval and is never merged by JARVIS)"
                ));
            }
            Kind::Environment => {
                return Plan::Blocked(format!(
                    "something is missing on this machine ({summary}); it needs installing or connecting by you"
                ));
            }
            _ => {}
        }
        let which = match (line, part.as_str()) {
            ("brain_to_tts", _) | (_, "service:tts") => Some(Voice::Speaking),
            ("stt_to_brain", _) | (_, "service:stt") => Some(Voice::Hearing),
            ("wake_to_stt", _) | (_, "service:wakeword") => Some(Voice::WakeWord),
            _ => None,
        };
        if let Some(which) = which {
            let again = (issue.recurrence_count >= self.often).then(|| Again {
                label: which.label().into(),
                count: issue.recurrence_count,
                last_error: clip(
                    &redact(issue.last_message().split('\n').next().unwrap_or_default()),
                    120,
                ),
            });
            return Plan::Restart { which, again };
        }
        Plan::Blocked(if line == "brain_to_llm" || issue.category == Kind::External {
            format!(
                "the language model or another outside service failed ({summary}); check the API key, quota and \
                 network — JARVIS cannot repair that itself"
            )
        } else if let Some(tool) = part.strip_prefix("tool:") {
            format!(
                "no safe runtime action exists for a failed tool ({}); it is tried again on the next request",
                issue.tool.as_deref().unwrap_or(tool)
            )
        } else {
            "no known safe repair for this failure".into()
        })
    }

    // ── What the owner says ──────────────────────────────────────────────────

    /// Begins a repair of all that is open, or of the latest problem only.
    pub fn start(self: &std::sync::Arc<Self>, only_last: bool, source: Option<&str>) -> Begun {
        if let Some(run) = self.active() {
            let reply = if run.status == Status::AwaitingApproval {
                format!(
                    "A repair was interrupted and is waiting for you, sir: {} Say \"continue the repair\" or \"stop \
                     healing\".",
                    run.summary
                )
            } else {
                format!(
                    "A repair is already running, sir ({}). Say \"stop healing\" to stop it.",
                    run.run_id
                )
            };
            return Begun { run, reply, end: None };
        }
        let mut issues = self.problems.active();
        if only_last {
            issues.truncate(1);
        }
        let run = self.new_run(only_last, source, &issues);
        let id = run.run_id.clone();
        free(&self.all).push(run.clone());
        let over = |run: Option<Run>, reply: String, before: Run| Begun {
            run: run.unwrap_or(before),
            reply,
            end: None,
        };
        if issues.is_empty() {
            let why = "No open issue is recorded, so there was nothing to repair.";
            return over(self.finish(&id, Status::NothingToRepair, why), String::new(), run);
        }

        let mut work = Vec::new();
        let mut blocked: Vec<(String, String)> = Vec::new();
        let mut items = Vec::new();
        for issue in &issues {
            let (state, detail) = match self.plan(issue) {
                Plan::Restart { which, again } => {
                    work.push((issue.issue_id.clone(), which, again));
                    continue;
                }
                Plan::Skip(why) => (Stands::Skipped, why),
                Plan::Blocked(why) => {
                    self.block(&issue.issue_id, &why, &id);
                    blocked.push((issue.component.clone(), why.clone()));
                    (Stands::Blocked, why)
                }
            };
            items.push(Item {
                name: issue.component.clone(),
                state,
                detail,
            });
        }
        let reply = self.said_first(&id, &work, &blocked);
        self.change(&id, |run| run.items = items);
        if work.is_empty() {
            let why = blocked.first().map(|(_, why)| why.clone());
            let all: Vec<String> = blocked.iter().map(|(part, why)| format!("{part} ({why})")).collect();
            let (to, sum) = if all.is_empty() {
                let why = "Only refusals were recorded; nothing to repair.";
                (Status::NothingToRepair, why.to_owned())
            } else {
                (Status::Blocked, format!("Blocked: {}", all.join("; ")))
            };
            self.change(&id, |run| run.blocked_reason = why);
            return over(self.finish(&id, to, &sum), reply, run);
        }
        let end = self.work_on(id.clone(), work);
        Begun {
            run: self.get(&id).unwrap_or(run),
            reply,
            end: Some(end),
        }
    }

    fn new_run(&self, only_last: bool, source: Option<&str>, issues: &[Problem]) -> Run {
        let at = self.at();
        let digits: String = at.chars().filter(char::is_ascii_digit).take(14).collect();
        let n = self.counted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let what = if only_last { "repair the latest issue" } else { "heal" };
        Run {
            run_id: format!("run-{digits}-{}", in_36(n)),
            status: Status::Planned,
            scope: if only_last { "last" } else { "all" }.into(),
            issue_ids: issues.iter().map(|issue| issue.issue_id.clone()).collect(),
            started_at: at.clone(),
            finished_at: None,
            source: source.map(str::to_owned),
            budget: self.limits,
            attempts: Vec::new(),
            items: Vec::new(),
            summary: String::new(),
            blocked_reason: None,
            recurring: None,
            history: vec![Turn {
                at,
                from: None,
                to: Status::Planned,
                reason: format!("{what}: {} active issue(s)", issues.len()),
            }],
            other: Map::new(),
        }
    }

    /// What is said before anything is done.
    fn said_first(&self, id: &str, work: &[Work], blocked: &[(String, String)]) -> String {
        let mut names: Vec<&str> = Vec::new();
        let mut often: Vec<Again> = Vec::new();
        for (_, which, again) in work {
            if !names.contains(&which.said()) {
                names.push(which.said());
            }
            let Some(again) = again else { continue };
            match often.iter_mut().find(|known| known.label == again.label) {
                Some(known) if known.count >= again.count => {}
                Some(known) => *known = again.clone(),
                None => often.push(again.clone()),
            }
        }
        let mut parts = vec![if names.is_empty() {
            "Nothing here can be repaired at runtime, sir.".to_owned()
        } else {
            let works = if names.len() == 1 { "it works" } else { "they work" };
            format!(
                "Healing, sir: restarting {}, then checking that {works}.",
                names.join(" and ")
            )
        }];
        if !often.is_empty() {
            let told: Vec<String> = often.iter().map(Again::told).collect();
            parts.push(format!("Note: {}. {ADVICE}.", told.join("; ")));
            self.change(id, |run| run.recurring = Some(often));
        }
        if !blocked.is_empty() {
            let needs = if blocked.len() == 1 { " needs" } else { "s need" };
            let names: Vec<&str> = blocked.iter().map(|(part, _)| part.as_str()).collect();
            parts.push(format!(
                "{} issue{needs} you: {}. Say \"why can't you fix it\" for the reasons.",
                blocked.len(),
                names.join(", ")
            ));
        }
        parts.join(" ")
    }

    /// Goes on with a repair that was cut off.
    pub fn resume(self: &std::sync::Arc<Self>) -> (String, Option<tokio::task::JoinHandle<Run>>) {
        let Some(run) = self.active().filter(|run| run.status == Status::AwaitingApproval) else {
            return ("No repair is waiting to be continued, sir.".into(), None);
        };
        let issues = run.issue_ids.iter().filter_map(|id| self.problems.get(id));
        let work: Vec<Work> = issues
            .filter(Problem::is_active)
            .filter_map(|issue| match self.plan(&issue) {
                Plan::Restart { which, again } => Some((issue.issue_id, which, again)),
                _ => None,
            })
            .collect();
        self.turn(&run.run_id, Status::Repairing, "continued by you");
        if work.is_empty() {
            let why = "Continued: none of its issues is still open.";
            self.finish(&run.run_id, Status::Succeeded, why);
            let said = "Continued, sir: none of the issues of that repair is still open.";
            return (said.into(), None);
        }
        let mut names: Vec<&str> = Vec::new();
        for (_, which, _) in &work {
            if !names.contains(&which.said()) {
                names.push(which.said());
            }
        }
        let said = format!("Continuing the repair, sir: {}.", names.join(" and "));
        (said, Some(self.work_on(run.run_id, work)))
    }

    /// "Stop healing": nothing new begins.
    pub fn stop(&self) -> String {
        let Some(run) = self.active() else {
            return "No repair is running, sir.".into();
        };
        if run.status == Status::AwaitingApproval {
            self.finish(&run.run_id, Status::Cancelled, "Stopped by you before it continued.");
            return "Stopped, sir. The repair will not continue; its record is kept.".into();
        }
        *free(&self.stops) = Some(run.run_id);
        "Stopping the repair, sir. A restart already under way finishes; nothing new starts.".into()
    }

    fn is_stopped(&self, id: &str) -> bool {
        free(&self.stops).as_deref() == Some(id)
    }

    /// "Why can't you fix it?"
    pub fn why_not(&self) -> String {
        let run = self.latest();
        let items = run.iter().flat_map(|run| &run.items);
        let items = items.filter(|item| matches!(item.state, Stands::Blocked | Stands::Failing));
        let items: Vec<String> = items.map(|item| format!("{}: {}", item.name, item.detail)).collect();
        if !items.is_empty() {
            return format!("From the last repair, sir: {}.", items.join(". "));
        }
        let again: Vec<String> = run
            .iter()
            .flat_map(|run| run.recurring.iter().flatten())
            .map(Again::told)
            .collect();
        if !again.is_empty() {
            return format!("Sir, {}. {ADVICE}.", again.join("; "));
        }
        let open: Vec<String> = self
            .problems
            .active()
            .iter()
            .filter_map(|issue| match self.plan(issue) {
                Plan::Restart { .. } => None,
                Plan::Blocked(why) | Plan::Skip(why) => Some(format!("{}: {why}", issue.component)),
            })
            .collect();
        if !open.is_empty() {
            return format!("Sir, {}.", open.join(". "));
        }
        match run {
            Some(run) => format!(
                "The last repair ({}) is {}: {}",
                run.run_id,
                run.status.name().to_lowercase(),
                run.summary
            ),
            None => "Nothing is blocked, sir: no repair has run and no open issue needs you.".into(),
        }
    }

    // ── The repair ───────────────────────────────────────────────────────────

    fn work_on(self: &std::sync::Arc<Self>, id: String, work: Vec<Work>) -> tokio::task::JoinHandle<Run> {
        let me = self.clone();
        self.turn(&id, Status::Repairing, "starting");
        // Whoever looks now sees that somebody works on them.
        if let Some((_, first, _)) = work.first() {
            for (issue, _, again) in work.iter().filter(|(_, which, _)| which == first) {
                self.begin(issue, &id, again.as_ref());
            }
        }
        tokio::spawn(async move {
            let end = me.repair(&id, work).await;
            {
                let mut stops = free(&me.stops);
                if stops.as_deref() == Some(&id) {
                    *stops = None;
                }
            }
            let sum = me.get(&id).map(|run| run.sum()).unwrap_or_default();
            let run = me.finish(&id, end, &sum);
            let run = run.unwrap_or_else(|| unreachable!("a repair is never forgotten"));
            me.voices.tell(&run.spoken());
            run
        })
    }

    async fn repair(&self, id: &str, work: Vec<Work>) -> Status {
        let started = self.get(id).and_then(|run| moment(&run.started_at)).unwrap_or_default();
        #[allow(clippy::cast_possible_wrap, reason = "at most two hours")]
        let until = started + self.limits.max_minutes as i64 * 60_000;
        let mut groups: Vec<Group> = Vec::new();
        for (issue, which, again) in work {
            let n = groups.iter().position(|group| group.which == which).unwrap_or_else(|| {
                groups.push(Group {
                    which,
                    again: None,
                    issues: Vec::new(),
                });
                groups.len() - 1
            });
            let group = &mut groups[n];
            let most = group.again.as_ref().map(|known| known.count);
            if let Some(more) = again.as_ref().filter(|more| most.is_none_or(|most| most < more.count)) {
                group.again = Some(more.clone());
            }
            group.issues.push((issue, again));
        }
        let mut ends = Vec::new();
        for group in &groups {
            let end = self.restart(id, group, until).await;
            ends.push(end);
            if end == Status::Cancelled {
                break;
            }
        }
        let worst = [
            Status::Cancelled,
            Status::Failed,
            Status::Blocked,
            Status::WaitingForEvidence,
        ];
        let end = worst.into_iter().find(|status| ends.contains(status));
        // What nobody could do anything about from the start.
        let is_blocked = || self.get(id).is_some_and(|run| run.count(Stands::Blocked) > 0);
        end.unwrap_or_else(|| {
            if is_blocked() {
                Status::Blocked
            } else {
                Status::Succeeded
            }
        })
    }

    /// One program: started again, and looked at.
    async fn restart(&self, id: &str, group: &Group, until: i64) -> Status {
        let label = group.which.label();
        for (issue, again) in &group.issues {
            self.begin(issue, id, again.as_ref());
        }
        let most = self.limits.max_attempts;
        let done = self.get(id).map_or(0, |run| {
            run.attempts.iter().filter(|one| one.label == label).count() as u64
        });
        let mut last: Option<String> = None;
        let mut end = Status::Failed;
        for n in done + 1..=most {
            if self.is_stopped(id) {
                end = Status::Cancelled;
                break;
            }
            if self.problems.now() > until {
                let why = format!("the {}-minute budget was used up", self.limits.max_minutes);
                self.item(id, group, Stands::Failing, &why);
                break;
            }
            self.turn(id, Status::Repairing, &format!("attempt {n} for {label}"));
            let started_at = self.at();
            self.change(id, |run| {
                run.attempts.push(Attempt {
                    n,
                    label: label.into(),
                    started_at,
                    action: format!("restart {label}"),
                    result: "failed".into(),
                    evidence: String::new(),
                });
            });
            let note = |result: &str, evidence: &str| {
                self.change(id, |run| {
                    if let Some(one) = run.attempts.last_mut() {
                        (one.result, one.evidence) = (result.into(), evidence.into());
                    }
                });
            };
            if let Err(why) = self.voices.restart(group.which).await {
                note("blocked", &why);
                self.item(id, group, Stands::Blocked, &why);
                for (issue, _) in &group.issues {
                    self.block(issue, &why, id);
                }
                return Status::Blocked;
            }
            let reason = format!("{label} restarted; checking the effect");
            self.turn(id, Status::Verifying, &reason);
            match self.check(id, group.which).await {
                Checked::Stopped(why) => {
                    note("cancelled", &why);
                    end = Status::Cancelled;
                    break;
                }
                Checked::Passed(proof) => {
                    note("passed", &proof);
                    for (issue, _) in &group.issues {
                        if self.problems.get(issue).is_some_and(|issue| issue.is_active()) {
                            self.said(self.problems.solve(issue, true, &proof, None));
                        }
                    }
                    self.item(id, group, Stands::Verified, &proof);
                    return Status::Succeeded;
                }
                Checked::Waits(why) => {
                    note("waiting", &why);
                    self.wait_for_the_owner(group);
                    self.item(id, group, Stands::NotVerified, &why);
                    return Status::WaitingForEvidence;
                }
                Checked::Failed(why) => {
                    note("failed", &why);
                    let name = signature(label, "", &why);
                    if last.as_ref() == Some(&name) {
                        let why = format!("no progress: the same failure twice ({why})");
                        self.item(id, group, Stands::Failing, &why);
                        break;
                    }
                    last = Some(name);
                    if n == most {
                        self.item(
                            id,
                            group,
                            Stands::Failing,
                            &format!("{most} attempts, still failing: {why}"),
                        );
                    }
                }
            }
        }
        if end == Status::Cancelled {
            self.item(id, group, Stands::Skipped, "stopped by you");
        }
        self.leave_open(id, group, end);
        end
    }

    /// It did not work, or was stopped: the problems are open again.
    fn leave_open(&self, id: &str, group: &Group, end: Status) {
        let last = self
            .get(id)
            .and_then(|run| run.items.last().map(|item| item.detail.clone()));
        let why = last.unwrap_or_else(|| "the check failed".into());
        for (issue, _) in &group.issues {
            let state = || self.problems.get(issue).map(|issue| issue.status);
            if state() == Some(State::Repairing) {
                let why = "the repair attempts ended";
                self.said(self.problems.turn(issue, State::Verifying, why, &With::default()));
            }
            if state() != Some(State::Verifying) {
                continue;
            }
            // A stop says nothing about whether it works.
            self.said(if end == Status::Cancelled {
                let why = "the repair was stopped by you";
                self.problems.turn(issue, State::Open, why, &With::default())
            } else {
                self.problems.solve(issue, false, &why, None)
            });
        }
    }

    fn wait_for_the_owner(&self, group: &Group) {
        for (issue, again) in &group.issues {
            if self.problems.get(issue).map(|issue| issue.status) != Some(State::Repairing) {
                continue;
            }
            let again = again.as_ref().map(|again| format!(". {}. {ADVICE}", again.told()));
            let next = format!(
                "speak to JARVIS: the issue closes when {} works again{}",
                group.which.part().label(),
                again.unwrap_or_default()
            );
            let with = With {
                next: Some(next),
                ..With::default()
            };
            let why = "restarted and reconnected; waiting for a real outcome";
            self.said(self.problems.turn(issue, State::Verifying, why, &with));
        }
    }

    /// Waits until the program is back, and then for what it is there for.
    async fn check(&self, id: &str, which: Voice) -> Checked {
        let label = which.label();
        let millis = |time: Duration| i64::try_from(time.as_millis()).unwrap_or(i64::MAX);
        let until = self.problems.now() + millis(self.waits.back);
        while !self.voices.is_connected(which) {
            if self.is_stopped(id) {
                return Checked::Stopped("stopped by you while waiting for the service".into());
            }
            if self.problems.now() > until {
                let seconds = self.waits.back.as_secs();
                return Checked::Failed(format!("{label} did not reconnect within {seconds} s"));
            }
            tokio::time::sleep(self.waits.look).await;
        }
        if which != Voice::Speaking {
            let proof = if which == Voice::WakeWord {
                "wake-word detection"
            } else {
                "transcript"
            };
            return Checked::Waits(format!(
                "{label} reconnected; {} is proven only by a real {proof}, which needs you to speak",
                which.part().label()
            ));
        }
        let since = self.problems.now();
        let mut did = self.ledger.listen();
        self.voices.check(CHECK_PHRASE);
        let heard = async {
            loop {
                match did.recv().await {
                    Ok(did) if did.pipeline == which.part() && did.at >= since => return Some(did),
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return None,
                }
            }
        };
        match tokio::time::timeout(self.waits.sound, heard).await.ok().flatten() {
            None => Checked::Failed(format!(
                "no report from speech output within {} s of the check phrase",
                self.waits.sound.as_secs()
            )),
            Some(Did { ok: true, cause, .. }) => Checked::Passed(format!("the check phrase played ({cause})")),
            Some(Did { cause, .. }) => Checked::Failed(format!("the check phrase did not play ({cause})")),
        }
    }

    // ── What is written down ─────────────────────────────────────────────────

    fn item(&self, id: &str, group: &Group, state: Stands, detail: &str) {
        let ids: Vec<&str> = group.issues.iter().map(|(issue, _)| issue.as_str()).collect();
        let name = format!("{} ({})", group.which.said(), ids.join(", "));
        // What comes back says so first, so that no limit cuts it off.
        let detail = match &group.again {
            Some(again) => format!(
                "came back {} times after being fixed; restarts are not holding, a deeper cause is likely (last \
                 error: {}). {detail}",
                again.count, again.last_error
            ),
            None => detail.to_owned(),
        };
        self.change(id, |run| {
            run.items.retain(|item| item.name != name);
            run.items.push(Item {
                name,
                state,
                detail: clip(&redact(&detail), 300),
            });
        });
    }

    fn begin(&self, issue: &str, run: &str, again: Option<&Again>) {
        let state = || self.problems.get(issue).map(|issue| issue.status);
        let turn = |to: State, why: &str, with: &With<'_>| self.said(self.problems.turn(issue, to, why, with));
        if state() == Some(State::Verifying) {
            turn(State::Open, "a new repair run starts", &With::default());
        }
        let with = With {
            run: Some(run),
            next: again.map(|again| format!("{}. {ADVICE}", again.told())),
            ..With::default()
        };
        if state().is_some_and(|state| state.may_become(State::RepairPlanned)) {
            let why = match again {
                Some(again) => format!("restart planned; {}", again.told()),
                None => "restart planned".into(),
            };
            turn(State::RepairPlanned, &why, &with);
        }
        if state() == Some(State::RepairPlanned) {
            let with = With {
                run: Some(run),
                ..With::default()
            };
            turn(State::Repairing, "restarting the service", &with);
        }
    }

    fn block(&self, issue: &str, why: &str, run: &str) {
        let state = self.problems.get(issue).map(|issue| issue.status);
        if state.is_some_and(|state| state.may_become(State::Blocked)) {
            let with = With {
                blocked: Some(why),
                run: Some(run),
                ..With::default()
            };
            self.said(self.problems.turn(issue, State::Blocked, why, &with));
        }
    }

    fn said(&self, done: Result<Problem, String>) {
        if let Err(why) = done {
            tracing::warn!("a problem kept its state: {why}");
        }
    }
}

/// A problem, the program behind it, and whether it comes back again and again.
type Work = (String, Voice, Option<Again>);

struct Group {
    which: Voice,
    /// The one of its problems that came back most.
    again: Option<Again>,
    issues: Vec<(String, Option<Again>)>,
}

/// "REPAIRING" as it is said.
pub fn in_words(status: Status) -> String {
    replaced!(&status.name().to_lowercase(), "_", "g", " ")
}
