//! What has gone wrong (`core/issueStore.ts`). In `data/repairs`, the same files
//! as today's brain:
//!
//! - `occurrences.jsonl`: every failure as it was seen, one line each, never
//!   changed; put aside at 2 MB, the last ten are kept.
//! - `issues.json`: one problem for each failure that is the same
//!   (`jarvis_base::signature`). What happens again makes its problem larger and
//!   no second one.
//!
//! A problem is solved only with a proof: what had failed was seen to work
//! again, or a check passed. A mistake in the code is never solved because it
//! "worked once since". A solved problem stays, so that it is known when it
//! comes back.

use std::collections::{BTreeSet, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_base::chance::in_36;
use jarvis_base::secrets::redact;
use jarvis_base::signature::{self, Kind, headline};
use jarvis_base::stop::Stop;
use jarvis_base::{files, found, replaced};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::sync::{Notify, broadcast};

use crate::ledger::{Did, Part};
use crate::mirror::{Mirror, Mirrored};
use crate::place::{Code, Place};
use crate::{Time, clip, iso, moment};

const VERSION: u64 = 1;
const RECENT: usize = 20;
const REQUESTS: usize = 50;
const CLOSED: usize = 1_000;
const HISTORY: usize = 100;
const LARGE: u64 = 2 * 1024 * 1024;
const PUT_ASIDE: usize = 10;
const WORDS: usize = 500;
/// So many relations, causes, notes and tries are kept of one problem.
const FOUND: usize = 10;
const QUIET: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum State {
    Open,
    Diagnosing,
    RepairPlanned,
    AwaitingApproval,
    Repairing,
    Verifying,
    Resolved,
    Blocked,
    Cancelled,
    Reopened,
    Duplicate,
}

impl State {
    pub const ALL: [Self; 11] = [
        Self::Open,
        Self::Diagnosing,
        Self::RepairPlanned,
        Self::AwaitingApproval,
        Self::Repairing,
        Self::Verifying,
        Self::Resolved,
        Self::Blocked,
        Self::Cancelled,
        Self::Reopened,
        Self::Duplicate,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Open => "OPEN",
            Self::Diagnosing => "DIAGNOSING",
            Self::RepairPlanned => "REPAIR_PLANNED",
            Self::AwaitingApproval => "AWAITING_APPROVAL",
            Self::Repairing => "REPAIRING",
            Self::Verifying => "VERIFYING",
            Self::Resolved => "RESOLVED",
            Self::Blocked => "BLOCKED",
            Self::Cancelled => "CANCELLED",
            Self::Reopened => "REOPENED",
            Self::Duplicate => "DUPLICATE",
        }
    }

    pub fn may_become(self, to: Self) -> bool {
        use State::{
            AwaitingApproval, Blocked, Cancelled, Diagnosing, Duplicate, Open, Reopened, RepairPlanned, Repairing,
            Resolved, Verifying,
        };
        let next: &[Self] = match self {
            Open | Reopened => &[Diagnosing, RepairPlanned, Verifying, Blocked, Cancelled, Duplicate],
            Diagnosing => &[Open, RepairPlanned, Verifying, Blocked, Cancelled],
            RepairPlanned => &[AwaitingApproval, Repairing, Blocked, Cancelled],
            AwaitingApproval => &[Repairing, Blocked, Cancelled],
            Repairing => &[Verifying, AwaitingApproval, Blocked, Cancelled],
            Verifying => &[Resolved, Open, Blocked, Cancelled],
            Blocked => &[Open, Diagnosing, RepairPlanned, Verifying, Cancelled],
            Resolved | Cancelled => &[Reopened],
            Duplicate => &[],
        };
        next.contains(&to)
    }

    pub fn is_active(self) -> bool {
        !matches!(self, Self::Resolved | Self::Cancelled | Self::Duplicate)
    }

    /// What was seen to work again may solve it. Not while a repair has it.
    fn is_free(self) -> bool {
        matches!(
            self,
            Self::Open | Self::Reopened | Self::Diagnosing | Self::Blocked | Self::Verifying
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Low,
    Medium,
    High,
}

impl Severity {
    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    fn of(kind: Kind) -> Self {
        match kind {
            Kind::Code => Self::High,
            Kind::Permission => Self::Low,
            _ => Self::Medium,
        }
    }

    fn raised(self) -> Self {
        if self == Self::Low { Self::Medium } else { Self::High }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sure {
    #[default]
    None,
    Low,
    Medium,
    High,
}

impl Sure {
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// A failure, as somebody saw it.
#[derive(Clone, Debug, Default)]
pub struct Failure {
    /// "tool:open_app", "service:tts", "brain_to_llm", "orchestrator".
    pub part: String,
    pub message: String,
    pub tool: Option<String>,
    /// A word for machines, when there is one.
    pub code: String,
    pub pipeline: Option<String>,
    pub request: Option<String>,
    pub task: Option<String>,
    pub goal: Option<String>,
    pub severity: Option<Severity>,
    /// When it was, if not just now.
    pub at: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Occurrence {
    pub occurrence_id: String,
    pub issue_id: String,
    pub signature: String,
    pub at: String,
    pub correlation_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_id: Option<String>,
    pub component: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pipeline: Option<String>,
    pub category: Kind,
    pub message: String,
    pub source: Place,
}

/// Another problem that may belong to it, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Related {
    pub issue_id: String,
    pub reasons: Vec<String>,
    /// It happened before, and was solved.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resolved: bool,
}

/// What may be behind several problems. Never a fact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cause {
    pub cause: String,
    pub confidence: Sure,
    pub evidence: Vec<String>,
    pub issue_ids: Vec<String>,
}

/// A note of the owner that may help.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hint {
    pub path: String,
    pub title: String,
}

/// An earlier try to repair it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tried {
    pub run_id: String,
    pub at: String,
    pub result: String,
    pub detail: String,
}

#[derive(Clone, Debug, Default)]
pub struct Analysis {
    pub related: Vec<Related>,
    pub causes: Vec<Cause>,
    pub notes: Vec<Hint>,
    pub attempts: Vec<Tried>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Diagnosis {
    pub facts: Vec<String>,
    pub hypotheses: Vec<String>,
    pub confidence: Sure,
    pub reproduced: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub related: Option<Vec<Related>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub causes: Option<Vec<Cause>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<Vec<Hint>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attempts: Option<Vec<Tried>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub analyzed_at: Option<String>,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Default for Diagnosis {
    fn default() -> Self {
        Self {
            facts: Vec::new(),
            hypotheses: Vec::new(),
            confidence: Sure::None,
            reproduced: "not_tried".into(),
            related: None,
            causes: None,
            notes: None,
            attempts: None,
            analyzed_at: None,
            other: Map::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proof {
    pub passed: bool,
    pub evidence: String,
    pub at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Turn {
    pub at: String,
    pub from: Option<State>,
    pub to: State,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub issue_id: String,
    pub signature: String,
    pub normalized: String,
    pub status: State,
    pub severity: Severity,
    pub category: Kind,
    pub component: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pipeline: Option<String>,
    pub summary: String,
    pub first_seen: String,
    pub last_seen: String,
    pub occurrence_count: u64,
    /// How often it came back after it was solved.
    pub recurrence_count: u64,
    pub correlation_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    pub source_location: Place,
    pub recent: Vec<Occurrence>,
    #[serde(default)]
    pub diagnosis: Diagnosis,
    #[serde(default)]
    pub run_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<Proof>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duplicate_of: Option<String>,
    pub history: Vec<Turn>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub obsidian: Option<Mirrored>,
    /// What today's brain writes and this one does not know.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Problem {
    pub fn is_active(&self) -> bool {
        self.status.is_active()
    }

    pub fn last_seen(&self) -> i64 {
        moment(&self.last_seen).unwrap_or_default()
    }

    /// What it said the last time.
    pub fn last_message(&self) -> &str {
        self.recent.last().map_or(&self.summary, |last| &last.message)
    }

    fn turn(&mut self, to: State, reason: &str, at: String) -> Result<(), String> {
        let from = self.status;
        if !from.may_become(to) {
            return Err(format!(
                "issue {}: {} → {} is not allowed",
                self.issue_id,
                from.name(),
                to.name()
            ));
        }
        self.status = to;
        self.history.push(Turn {
            at,
            from: Some(from),
            to,
            reason: clip(&redact(reason), WORDS),
        });
        let many = self.history.len().saturating_sub(HISTORY);
        self.history.drain(..many);
        Ok(())
    }

    /// Seen to work again: enough for everything but a mistake in the code or a no.
    fn is_solved_by_working(&self, at: i64) -> bool {
        let is_kind = matches!(
            self.category,
            Kind::Runtime | Kind::External | Kind::Environment | Kind::Unknown
        );
        self.status.is_free() && is_kind && self.last_seen() <= at
    }
}

/// What else changes with a new state.
#[derive(Clone, Debug, Default)]
pub struct With<'a> {
    pub blocked: Option<&'a str>,
    pub next: Option<String>,
    pub run: Option<&'a str>,
    pub same_as: Option<&'a str>,
}

/// What came of a failure that was written down.
#[derive(Clone, Debug)]
pub struct Noted {
    pub issue: Problem,
    pub is_new: bool,
    pub came_back: bool,
}

#[derive(Default)]
struct All {
    /// In the order they came.
    issues: Vec<Problem>,
    changed: BTreeSet<String>,
}

impl All {
    fn get(&mut self, id: &str) -> Result<&mut Problem, String> {
        let known = self.issues.iter_mut().find(|issue| issue.issue_id == id);
        known.ok_or_else(|| format!("no issue {id}"))
    }
}

pub struct Problems {
    folder: PathBuf,
    now: Time,
    code: Code,
    mirror: Arc<dyn Mirror>,
    all: Mutex<All>,
    writing: Mutex<()>,
    news: Notify,
    solved: broadcast::Sender<Problem>,
    counted: AtomicU64,
    /// The file is of another time: it is left as it is.
    read_only: bool,
    /// What was wrong with the file.
    trouble: Option<String>,
}

impl Problems {
    /// `folder`: `data/repairs`. `code`: JARVIS's own folder.
    pub fn open(folder: PathBuf, code: &Path, mirror: Arc<dyn Mirror>, now: Time) -> Arc<Self> {
        let file = folder.join("issues.json");
        let mut all = All::default();
        let (mut read_only, mut trouble) = (false, None);
        if let Ok(text) = std::fs::read_to_string(&file) {
            match read(&text) {
                Ok(issues) => all.issues = issues,
                Err(Unread::Other(version)) => {
                    read_only = true;
                    trouble = Some(format!(
                        "issues.json has schema version {version}, this JARVIS reads {VERSION}: the file is left \
                         untouched and new issues are kept in memory only"
                    ));
                }
                Err(Unread::Broken(why)) => {
                    let aside = format!("issues.json.corrupt-{}", now());
                    // When it cannot be moved it must not be written over.
                    read_only = std::fs::rename(&file, folder.join(&aside)).is_err();
                    trouble = Some(format!(
                        "issues.json could not be read ({why}); it was moved to {aside} and the store started empty"
                    ));
                }
            }
        }
        if let Some(trouble) = &trouble {
            tracing::warn!("{trouble}");
        }
        Arc::new(Self {
            folder,
            now,
            code: Code::at(code),
            mirror,
            all: Mutex::new(all),
            writing: Mutex::default(),
            news: Notify::new(),
            solved: broadcast::channel(64).0,
            counted: AtomicU64::new(0),
            read_only,
            trouble,
        })
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }

    pub fn now(&self) -> i64 {
        (self.now)()
    }

    fn all_now(&self) -> MutexGuard<'_, All> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every problem that is solved with a proof, as it happens.
    pub fn listen(&self) -> broadcast::Receiver<Problem> {
        self.solved.subscribe()
    }

    fn change<T>(&self, id: &str, how: impl FnOnce(&mut Problem) -> Result<T, String>) -> Result<T, String> {
        let mut all = self.all_now();
        let done = how(all.get(id)?)?;
        all.changed.insert(id.to_owned());
        drop(all);
        self.news.notify_one();
        Ok(done)
    }

    // ── Failures ─────────────────────────────────────────────────────────────

    /// Writes a failure down.
    pub fn note(&self, failure: &Failure) -> Noted {
        let at = iso(failure.at.unwrap_or_else(|| self.now()));
        let message = clip(&redact(&failure.message), WORDS);
        let tool = failure.tool.as_deref().unwrap_or_default();
        let signature = signature::signature(&failure.part, tool, &message);
        let kind = Kind::of(headline(&message), &failure.code);
        let id = format!("iss-{}", signature.trim_start_matches("sig-"));
        let place = self.code.place(&message);
        let request = failure.request.clone().unwrap_or_else(|| "UNKNOWN".into());
        let n = self.counted.fetch_add(1, Ordering::Relaxed);
        let one = Occurrence {
            occurrence_id: format!("occ-{}-{}", in_36(self.now().unsigned_abs()), in_36(n)),
            issue_id: id.clone(),
            signature: signature.clone(),
            at: at.clone(),
            correlation_id: request.clone(),
            task_id: failure.task.clone(),
            goal_id: failure.goal.clone(),
            component: failure.part.clone(),
            tool: failure.tool.clone(),
            pipeline: failure.pipeline.clone(),
            category: kind,
            message: message.clone(),
            source: place.clone(),
        };
        self.write_down(&one);

        let mut all = self.all_now();
        let known = all.issues.iter().position(|issue| issue.issue_id == id);
        let issue = if let Some(n) = known {
            &mut all.issues[n]
        } else {
            all.issues.push(Problem {
                issue_id: id.clone(),
                signature,
                normalized: signature::plain(headline(&message)),
                status: State::Open,
                severity: failure.severity.unwrap_or_else(|| Severity::of(kind)),
                category: kind,
                component: failure.part.clone(),
                tool: failure.tool.clone(),
                pipeline: failure.pipeline.clone(),
                summary: clip(headline(&message), 240),
                first_seen: at.clone(),
                last_seen: at.clone(),
                occurrence_count: 0,
                recurrence_count: 0,
                correlation_ids: Vec::new(),
                goal_id: None,
                task_id: None,
                source_location: place.clone(),
                recent: Vec::new(),
                diagnosis: Diagnosis::default(),
                run_ids: Vec::new(),
                next_action: None,
                blocked_reason: None,
                verification: None,
                resolved_at: None,
                duplicate_of: None,
                history: vec![Turn {
                    at: at.clone(),
                    from: None,
                    to: State::Open,
                    reason: "first occurrence".into(),
                }],
                obsidian: None,
                other: [(
                    "environment".to_owned(),
                    json!({
                        "platform": std::env::consts::OS,
                        "jarvis": env!("CARGO_PKG_VERSION"),
                        "commit": self.code.commit(),
                    }),
                )]
                .into_iter()
                .collect(),
            });
            all.issues
                .last_mut()
                .unwrap_or_else(|| unreachable!("it was just put in"))
        };
        let came_back = matches!(issue.status, State::Resolved | State::Cancelled);
        if came_back {
            issue.recurrence_count += 1;
            let since = issue.resolved_at.as_ref().unwrap_or(&issue.last_seen);
            let reason = format!(
                "the failure returned after being {} ({since})",
                issue.status.name().to_lowercase()
            );
            let _ = issue.turn(State::Reopened, &reason, at.clone());
            (issue.verification, issue.resolved_at, issue.blocked_reason) = (None, None, None);
        }
        issue.last_seen = at;
        issue.occurrence_count += 1;
        issue.source_location = place;
        issue.task_id = failure.task.clone().or_else(|| issue.task_id.take());
        issue.goal_id = failure.goal.clone().or_else(|| issue.goal_id.take());
        if request != "UNKNOWN" && !issue.correlation_ids.contains(&request) {
            issue.correlation_ids.push(request);
            let many = issue.correlation_ids.len().saturating_sub(REQUESTS);
            issue.correlation_ids.drain(..many);
        }
        issue.recent.push(one);
        let many = issue.recent.len().saturating_sub(RECENT);
        issue.recent.drain(..many);
        if issue.occurrence_count == 3 && failure.severity.is_none() {
            issue.severity = issue.severity.raised();
        }
        let issue = issue.clone();
        all.changed.insert(id);
        drop(all);
        self.news.notify_one();
        Noted {
            issue,
            is_new: known.is_none(),
            came_back,
        }
    }

    /// What a part did. A failure is written down, and what works again solves its problems.
    pub fn follow(&self, did: &Did) {
        // The backup that answers does not repair the main one.
        if did.backup {
            return;
        }
        let part = did.pipeline.name();
        match (did.ok, did.pipeline) {
            (true, Part::ToolExecution) => {
                if let Some(hit) = found!(r"^([\w.-]+) ran$", &did.cause) {
                    self.tool_worked(hit.text(1), did.at);
                }
            }
            (true, _) => self.worked(
                |issue| issue.pipeline.as_deref() == Some(part),
                &format!("{part} worked again: {}", did.cause),
                did.at,
            ),
            // The registry writes down a tool's failure itself, with more about it.
            (false, Part::ToolExecution) => {}
            (false, _) => {
                self.note(&Failure {
                    part: part.into(),
                    pipeline: Some(part.into()),
                    message: did.cause.clone(),
                    request: did.correlation_id.clone(),
                    at: Some(did.at),
                    ..Failure::default()
                });
            }
        }
    }

    /// A tool worked again. That says nothing about another one.
    pub fn tool_worked(&self, tool: &str, at: i64) {
        self.worked(
            |issue| issue.tool.as_deref() == Some(tool),
            &format!("{tool} ran successfully again"),
            at,
        );
    }

    fn worked(&self, is_it: impl Fn(&Problem) -> bool, evidence: &str, at: i64) {
        let all = self.all_now();
        let solved = all
            .issues
            .iter()
            .filter(|issue| is_it(issue) && issue.is_solved_by_working(at));
        let solved: Vec<String> = solved.map(|issue| issue.issue_id.clone()).collect();
        drop(all);
        for id in solved {
            if let Err(why) = self.solve(&id, true, evidence, Some(at)) {
                tracing::warn!("{why}");
            }
        }
    }

    // ── One problem ──────────────────────────────────────────────────────────

    /// Gives a problem another state.
    ///
    /// # Errors
    /// It is not known, or may not become that.
    pub fn turn(&self, id: &str, to: State, reason: &str, with: &With<'_>) -> Result<Problem, String> {
        if to == State::Resolved {
            return Err("use resolve(): an issue is resolved only with verification evidence".into());
        }
        self.all_now().get(id)?;
        if to == State::Duplicate {
            let Some(other) = with.same_as else {
                return Err("DUPLICATE needs duplicateOf".into());
            };
            self.all_now().get(other)?;
        }
        let at = iso(self.now());
        self.change(id, |issue| {
            issue.turn(to, reason, at)?;
            issue.blocked_reason = (to == State::Blocked).then(|| redact(with.blocked.unwrap_or(reason)));
            if let Some(next) = &with.next {
                issue.next_action = Some(redact(next));
            }
            if let Some(run) = with.run.filter(|run| !issue.run_ids.iter().any(|known| known == run)) {
                issue.run_ids.push(run.to_owned());
            }
            issue.duplicate_of = with.same_as.map(str::to_owned).or_else(|| issue.duplicate_of.take());
            Ok(issue.clone())
        })
    }

    /// Solves a problem with a proof. One that failed leaves it open.
    ///
    /// # Errors
    /// There is no proof, or it is not at the point to be solved.
    pub fn solve(&self, id: &str, passed: bool, evidence: &str, at: Option<i64>) -> Result<Problem, String> {
        let evidence = clip(redact(evidence).trim(), WORDS);
        self.all_now().get(id)?;
        if evidence.is_empty() {
            return Err("resolve() needs evidence: what was checked and what was seen".into());
        }
        let at = iso(at.unwrap_or_else(|| self.now()));
        let issue = self.change(id, |issue| {
            if issue.status != State::Verifying {
                issue.turn(State::Verifying, "verification started", at.clone())?;
            }
            issue.verification = Some(Proof {
                passed,
                evidence: evidence.clone(),
                at: at.clone(),
            });
            if passed {
                issue.turn(State::Resolved, &format!("verified: {evidence}"), at.clone())?;
                issue.resolved_at = Some(at);
                (issue.blocked_reason, issue.next_action) = (None, None);
            } else {
                issue.turn(State::Open, &format!("verification failed: {evidence}"), at)?;
            }
            Ok(issue.clone())
        })?;
        if passed {
            let _ = self.solved.send(issue.clone());
        }
        Ok(issue)
    }

    /// Adds what is known, or only thought.
    ///
    /// # Errors
    /// The problem is not known.
    pub fn say(&self, id: &str, is_fact: bool, text: &str) -> Result<Problem, String> {
        let text = clip(&redact(text), WORDS);
        self.change(id, |issue| {
            let known = &mut issue.diagnosis;
            let list = if is_fact {
                &mut known.facts
            } else {
                &mut known.hypotheses
            };
            list.push(text);
            Ok(issue.clone())
        })
    }

    /// Keeps what was found about a problem, in the place of what was found before.
    ///
    /// # Errors
    /// The problem is not known.
    pub fn analysed(&self, id: &str, found: Analysis) -> Result<(), String> {
        let short = |text: &str, most: usize| clip(&redact(text), most);
        let shorts = |all: Vec<String>, most: usize| all.iter().take(most).map(|text| short(text, 300)).collect();
        let related = found.related.into_iter().take(FOUND).map(|one| Related {
            reasons: shorts(one.reasons, 6),
            ..one
        });
        let causes = found.causes.into_iter().take(FOUND).map(|one| Cause {
            cause: short(&one.cause, 300),
            confidence: one.confidence,
            evidence: shorts(one.evidence, 8),
            issue_ids: one.issue_ids.into_iter().take(20).collect(),
        });
        let notes = found.notes.iter().take(FOUND).map(|one| Hint {
            path: short(&one.path, 240),
            title: short(&one.title, 120),
        });
        let attempts = found.attempts.iter().take(FOUND).map(|one| Tried {
            run_id: short(&one.run_id, 60),
            at: short(&one.at, 40),
            result: short(&one.result, 40),
            detail: short(&one.detail, 300),
        });
        let (related, causes): (Vec<_>, Vec<Cause>) = (related.collect(), causes.collect());
        let (notes, attempts) = (notes.collect(), attempts.collect());
        let at = iso(self.now());
        self.change(id, |issue| {
            let known = &mut issue.diagnosis;
            known.confidence = causes.iter().map(|cause| cause.confidence).max().unwrap_or_default();
            known.related = Some(related);
            known.causes = Some(causes);
            known.notes = Some(notes);
            known.attempts = Some(attempts);
            known.analyzed_at = Some(at);
            Ok(())
        })
    }

    // ── Looking ──────────────────────────────────────────────────────────────

    pub fn get(&self, id: &str) -> Option<Problem> {
        self.all_now().get(id).ok().cloned()
    }

    /// Every problem, the latest first.
    pub fn all(&self) -> Vec<Problem> {
        let mut all = self.all_now().issues.clone();
        all.sort_by(|a, b| b.last_seen.cmp(&a.last_seen));
        all
    }

    /// Those that are not over, the latest first.
    pub fn active(&self) -> Vec<Problem> {
        let mut all = self.all();
        all.retain(Problem::is_active);
        all
    }

    /// Every time it happened that is still in the file, the oldest first.
    pub fn times(&self, id: &str) -> Vec<i64> {
        let text = std::fs::read_to_string(self.log()).unwrap_or_default();
        // A line that was cut off by a crash is left out.
        let lines = text.lines().filter(|line| line.contains(id));
        lines
            .filter_map(|line| serde_json::from_str::<Occurrence>(line).ok())
            .filter(|one| one.issue_id == id)
            .filter_map(|one| moment(&one.at))
            .collect()
    }

    // ── The files ────────────────────────────────────────────────────────────

    fn log(&self) -> PathBuf {
        self.folder.join("occurrences.jsonl")
    }

    fn write_down(&self, one: &Occurrence) {
        let _one_at_a_time = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let write = || {
            std::fs::create_dir_all(&self.folder)?;
            let file = self.log();
            if std::fs::metadata(&file).is_ok_and(|about| about.len() > LARGE) {
                self.put_aside(&file)?;
            }
            let mut file = std::fs::OpenOptions::new().append(true).create(true).open(file)?;
            file.write_all(format!("{}\n", serde_json::to_string(one)?).as_bytes())
        };
        if let Err(why) = write() {
            tracing::warn!("a failure could not be written down: {why}");
        }
    }

    fn put_aside(&self, file: &Path) -> std::io::Result<()> {
        std::fs::rename(file, self.folder.join(format!("occurrences-{}.jsonl", self.now())))?;
        let names = std::fs::read_dir(&self.folder)?.flatten();
        let names = names.filter_map(|entry| entry.file_name().into_string().ok());
        let mut old: Vec<String> = names
            .filter(|name| jarvis_base::hits!(r"^occurrences-\d+\.jsonl$", name))
            .collect();
        old.sort_unstable();
        for name in &old[..old.len().saturating_sub(PUT_ASIDE)] {
            let _ = std::fs::remove_file(self.folder.join(name));
        }
        Ok(())
    }

    /// Writes what changed, and its notes in the vault. This waits for the disk.
    pub fn save(&self) {
        let changed: Vec<Problem> = {
            let mut all = self.all_now();
            let changed = std::mem::take(&mut all.changed);
            let issues = all.issues.iter().filter(|issue| changed.contains(&issue.issue_id));
            issues.cloned().collect()
        };
        if changed.is_empty() {
            return;
        }
        self.write();
        for issue in &changed {
            let written = self.mirror.write(issue, &iso(self.now()));
            if let Ok(issue) = self.all_now().get(&issue.issue_id) {
                issue.obsidian = Some(written);
            }
        }
        self.write();
    }

    fn write(&self) {
        if self.read_only {
            return;
        }
        let _one_at_a_time = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let data = {
            let mut all = self.all_now();
            let mut closed: Vec<(String, String)> = all
                .issues
                .iter()
                .filter(|issue| !issue.is_active())
                .map(|issue| (issue.last_seen.clone(), issue.issue_id.clone()))
                .collect();
            closed.sort_unstable();
            closed.truncate(closed.len().saturating_sub(CLOSED));
            let old: HashSet<String> = closed.into_iter().map(|(_, id)| id).collect();
            all.issues.retain(|issue| !old.contains(&issue.issue_id));
            json!({ "schemaVersion": VERSION, "issues": all.issues })
        };
        let text = serde_json::to_string_pretty(&data).unwrap_or_default();
        if let Err(why) = files::replace(&self.folder.join("issues.json"), &text) {
            tracing::warn!("the problems could not be written: {why}");
        }
    }

    /// Follows what the parts do and writes soon after a change, until `stop`.
    pub async fn keep(self: Arc<Self>, ledger: &crate::ledger::Ledger, stop: &Stop) {
        let mut did = ledger.listen();
        let me = self.clone();
        let follow = async move {
            loop {
                match did.recv().await {
                    Ok(did) => me.follow(&did),
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        tracing::warn!("{n} results of JARVIS's parts were not looked at");
                    }
                    Err(broadcast::error::RecvError::Closed) => std::future::pending().await,
                }
            }
        };
        let me = self.clone();
        let write = async move {
            loop {
                me.news.notified().await;
                tokio::time::sleep(QUIET).await;
                let me = me.clone();
                let _ = tokio::task::spawn_blocking(move || me.save()).await;
            }
        };
        let _ = stop
            .unless(async {
                tokio::join!(follow, write);
            })
            .await;
        let _ = tokio::task::spawn_blocking(move || self.save()).await;
    }
}

enum Unread {
    Broken(String),
    Other(String),
}

fn read(text: &str) -> Result<Vec<Problem>, Unread> {
    let file: Value = serde_json::from_str(text).map_err(|e| Unread::Broken(e.to_string()))?;
    let Some(issues) = file["issues"].as_array() else {
        return Err(Unread::Broken("no issues list".into()));
    };
    if file["schemaVersion"] != VERSION {
        return Err(Unread::Other(file["schemaVersion"].to_string()));
    }
    let read = |issue: &Value| serde_json::from_value(issue.clone()).map_err(|e| Unread::Broken(e.to_string()));
    issues.iter().map(read).collect()
}

/// "tool:open_app" as it is said: "open app".
pub fn plain_name(issue: &Problem) -> String {
    let key = format!("{} {}", issue.component, issue.pipeline.as_deref().unwrap_or_default());
    for (rule, name) in [
        (r"(?:^|:|_)stt\b|stt_to_brain", "speech recognition"),
        (r"(?:^|:)tts\b|brain_to_tts", "speech output voice"),
        ("wakeword|wake_to_stt", "wake word"),
        ("brain_to_llm", "language model"),
    ] {
        if jarvis_base::pattern::Pattern::fixed(rule, "").hits(&key) {
            return name.into();
        }
    }
    let name = issue.component.strip_prefix("tool:").unwrap_or(&issue.component);
    replaced!(name, "[:_]", "g", " ")
}
