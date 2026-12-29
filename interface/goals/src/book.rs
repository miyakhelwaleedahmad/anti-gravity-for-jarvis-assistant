//! Where the goals are kept (`core/goalManager.ts`): `data/runtime/goals.json`,
//! the file of today's brain. What must not be lost, a task that begins or a
//! result, is on the disk before anything else happens.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_agents::crew::Time;
use jarvis_base::chance::{in_36, letters};
use jarvis_base::files;
use jarvis_base::secrets::redact_value;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_core::request::around::{Earlier, End, Goals};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::sync::Notify;

use crate::learn::Lesson;
use crate::life::{
    Budget, Criterion, Effects, Goal, Kind, Measure, Milestone, Policy, Status, Step, Task, TaskStatus, Usage, Waits,
};
use crate::when::{DAY, Schedule};
use crate::{clip, iso};

pub const TRIES: u32 = 3;
const LONGEST: usize = 2_000;
/// Requests of the owner that are kept.
const REQUESTS: usize = 100;
/// Many small changes are written once.
const QUIET: Duration = Duration::from_millis(300);

/// "tgoal_mxzmrz0g_x7k2p4"
pub fn new_id(prefix: &str, now: i64) -> String {
    let now = in_36(u64::try_from(now).unwrap_or_default());
    format!("{prefix}_{now}_{}", letters(b"0123456789abcdefghijklmnopqrstuv", 6))
}

/// One that is over and put away in a file of its own.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Archived {
    pub id: String,
    pub kind: Kind,
    pub description: String,
    pub status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<i64>,
    pub archived_at: i64,
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_key: Option<String>,
}

#[derive(Clone, Default)]
pub struct All {
    pub goals: Vec<Goal>,
    /// The request of the owner that is worked on.
    active: Option<String>,
    pub archive: Vec<Archived>,
    pub lessons: Vec<Lesson>,
    /// What cannot be read stays in the file as it is.
    strange: [Vec<Value>; 3],
    other: Map<String, Value>,
    /// Troubles the long memory was told of since the start.
    pub(crate) announced: HashSet<(String, &'static str)>,
}

fn read<T: for<'a> Deserialize<'a>>(list: Option<Value>, strange: &mut Vec<Value>) -> Vec<T> {
    let Some(Value::Array(list)) = list else {
        return Vec::new();
    };
    let mut known = Vec::new();
    for one in list {
        match T::deserialize(&one) {
            Ok(one) => known.push(one),
            Err(why) => {
                tracing::warn!("something in the list of goals cannot be read ({why}); it is kept as it is");
                strange.push(one);
            }
        }
    }
    known
}

fn write<T: Serialize>(list: &[T], strange: &[Value]) -> Value {
    let known = list.iter().filter_map(|one| serde_json::to_value(one).ok());
    known.chain(strange.iter().cloned()).collect()
}

impl All {
    fn read(text: &str) -> serde_json::Result<Self> {
        let mut data: Map<String, Value> = serde_json::from_str(text)?;
        let mut all = Self::default();
        let [goals, archive, lessons] = &mut all.strange;
        all.goals = read(data.remove("goals"), goals);
        all.archive = read(data.remove("archive"), archive);
        all.lessons = read(data.remove("lessons"), lessons);
        all.active = data
            .remove("activeGoalId")
            .and_then(|id| id.as_str().map(str::to_owned));
        all.other = data;
        Ok(all)
    }

    fn written(&self) -> Value {
        let [goals, archive, lessons] = &self.strange;
        let mut data = self.other.clone();
        data.insert("goals".into(), write(&self.goals, goals));
        data.insert("activeGoalId".into(), json!(self.active));
        data.insert("archive".into(), write(&self.archive, archive));
        data.insert("lessons".into(), write(&self.lessons, lessons));
        Value::Object(data)
    }

    pub fn goal(&self, id: &str) -> Option<&Goal> {
        self.goals.iter().find(|goal| goal.id == id)
    }

    pub fn goal_mut(&mut self, id: &str) -> Option<&mut Goal> {
        self.goals.iter_mut().find(|goal| goal.id == id)
    }

    /// The goals that are worked on here, also those that are over.
    pub fn managed(&self) -> impl Iterator<Item = &Goal> {
        self.goals.iter().filter(|goal| goal.is_managed())
    }

    /// The goal somebody means: by its number, by its words, or the last one.
    pub fn meant(&self, words: &str) -> Option<&Goal> {
        let words = words.trim();
        // The first one of those that are as good.
        let best = |a: &(usize, &Goal), b: &(usize, &Goal)| {
            (a.0, a.1.updated_at)
                .cmp(&(b.0, b.1.updated_at))
                .then(std::cmp::Ordering::Greater)
        };
        if words.is_empty() || words == "latest" || words == "last" {
            return self.managed().map(|goal| (0, goal)).max_by(best).map(|(_, goal)| goal);
        }
        if let Some(goal) = self.managed().find(|goal| goal.id == words) {
            return Some(goal);
        }
        let words = words.to_lowercase();
        let words: Vec<&str> = words.split_whitespace().filter(|word| word.len() > 2).collect();
        let score = |goal: &Goal| {
            let text = format!("{} {}", goal.description, goal.objective.as_deref().unwrap_or_default());
            let text = text.to_lowercase();
            words.iter().filter(|word| text.contains(**word)).count()
        };
        let scored = self.managed().map(|goal| (score(goal), goal));
        scored
            .filter(|(score, _)| *score > 0)
            .max_by(best)
            .map(|(_, goal)| goal)
    }
}

/// A task that is known when the goal is made.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewTask {
    pub title: String,
    pub description: Option<String>,
    pub specialist: String,
    /// By title.
    pub depends_on: Vec<String>,
    pub side_effects: Effects,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct New {
    pub kind: Kind,
    pub objective: String,
    pub title: String,
    pub source: String,
    pub priority: Option<f64>,
    pub success_criteria: Vec<Criterion>,
    pub constraints: Vec<String>,
    /// Their titles.
    pub milestones: Vec<String>,
    pub schedule: Option<Schedule>,
    pub policy: Policy,
    pub budget: Option<Budget>,
    /// When there are none, a plan is made.
    pub tasks: Vec<NewTask>,
    pub max_retries: Option<u32>,
    pub parent_goal_id: Option<String>,
    /// A goal with the same one is not made twice.
    pub instance_key: Option<String>,
}

/// A criterion in the owner's words.
pub fn criterion(words: &str) -> Criterion {
    Criterion {
        description: words.trim().to_owned(),
        kind: Measure::Judge,
        ..Criterion::default()
    }
}

/// 1 to 10
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "between 1 and 10"
)]
fn priority(wanted: f64) -> u8 {
    // `Math.round`: a half goes up.
    (wanted + 0.5).floor().clamp(1.0, 10.0) as u8
}

impl New {
    /// Why it cannot be a goal.
    fn problem(&self) -> Option<String> {
        let objective = self.objective.trim();
        if self.kind == Kind::Request {
            return Some("kind must be temporary, permanent or recurring".into());
        }
        if objective.is_empty() {
            return Some("the goal needs an objective".into());
        }
        if jarvis_base::text::length(objective) > LONGEST {
            return Some(format!("the objective is longer than {LONGEST} characters"));
        }
        match (&self.schedule, self.kind) {
            (None, Kind::Recurring) => return Some("a recurring goal needs a schedule".into()),
            (Some(Schedule::Once { .. }), Kind::Recurring) => {
                return Some("a recurring goal needs a repeating schedule (interval or daily)".into());
            }
            _ => {}
        }
        if let Some(problem) = self.schedule.as_ref().and_then(Schedule::problem) {
            return Some(problem);
        }
        let titles: HashSet<&str> = self.tasks.iter().map(|task| task.title.as_str()).collect();
        if titles.len() != self.tasks.len() {
            return Some("task titles must be different".into());
        }
        for task in &self.tasks {
            if task.title.trim().is_empty() || task.specialist.trim().is_empty() {
                return Some("every task needs a title and a specialist".into());
            }
            if let Some(unknown) = task.depends_on.iter().find(|one| !titles.contains(one.as_str())) {
                return Some(format!("task \"{}\" depends on unknown task \"{unknown}\"", task.title));
            }
        }
        None
    }

    /// The goal, without looking whether it is one.
    pub fn goal(self, now: i64) -> Goal {
        let prefix = match self.kind {
            Kind::Recurring => "rgoal",
            Kind::Permanent => "pgoal",
            _ => "tgoal",
        };
        let objective = self.objective.trim().to_owned();
        let title = Some(self.title.trim()).filter(|title| !title.is_empty());
        let title = title.unwrap_or_else(|| objective.split('\n').next().unwrap_or_default());
        let ids: Vec<(String, String)> = self
            .tasks
            .iter()
            .map(|task| (task.title.clone(), new_id("task", now)))
            .collect();
        let id_of = |title: &String| ids.iter().find(|(known, _)| known == title).map(|(_, id)| id.clone());
        let tasks = self.tasks.iter().map(|task| Task {
            depends_on: task.depends_on.iter().filter_map(id_of).collect(),
            side_effects: task.side_effects,
            ..new_task(
                id_of(&task.title).unwrap_or_default(),
                task.title.trim(),
                task.description.as_deref().unwrap_or(&task.title).trim(),
                &task.specialist,
                now,
            )
        });
        let next = match (&self.schedule, self.policy.start_after) {
            (Some(Schedule::Once { at }), _) => Some(*at),
            (Some(schedule), _) => schedule.next(now, now),
            (None, after) => after.filter(|after| *after > now),
        };
        let waits = self.kind == Kind::Recurring || next.is_some_and(|next| next > now);
        let mut goal = Goal {
            id: new_id(prefix, now),
            description: clip(title, 200),
            status: if waits { Status::Waiting } else { Status::Pending },
            source: if self.source.is_empty() {
                "cli".into()
            } else {
                self.source
            },
            max_retries: self.max_retries.unwrap_or(3),
            priority: priority(self.priority.unwrap_or(5.0)),
            kind: self.kind,
            tasks: tasks.collect(),
            success_criteria: self
                .success_criteria
                .into_iter()
                .filter_map(|one| kept(one, now))
                .collect(),
            constraints: self
                .constraints
                .iter()
                .map(|one| one.trim().to_owned())
                .filter(|one| !one.is_empty())
                .collect(),
            milestones: self.milestones.iter().map(|title| step(title.trim(), now)).collect(),
            schedule: self.schedule,
            next_run_at: next,
            policy: self.policy,
            budget: self.budget,
            usage: Some(Usage::since(now)),
            parent_goal_id: self.parent_goal_id,
            instance_key: self.instance_key,
            waiting_for: waits.then_some(Waits::Schedule),
            objective: Some(objective),
            ..blank(now)
        };
        let kind = goal.kind.name();
        goal.note(now, "created", format!("{kind} goal created"), None);
        goal
    }
}

/// A criterion with a number of its own; one without words is none.
fn kept(one: Criterion, now: i64) -> Option<Criterion> {
    let is_one = !one.description.trim().is_empty();
    is_one.then(|| Criterion {
        id: new_id("crit", now),
        ..one
    })
}

pub fn step(title: &str, now: i64) -> Milestone {
    Milestone {
        id: new_id("ms", now),
        title: title.to_owned(),
        success_criteria: Vec::new(),
        status: Step::Pending,
        started_at: None,
        completed_at: None,
        evidence: None,
        proposed: false,
    }
}

pub fn new_task(id: String, title: &str, description: &str, specialist: &str, now: i64) -> Task {
    Task {
        id,
        title: title.to_owned(),
        description: description.to_owned(),
        specialist: specialist.to_owned(),
        depends_on: Vec::new(),
        status: TaskStatus::Pending,
        side_effects: Effects::None,
        attempts: 0,
        max_attempts: TRIES,
        attempt_id: None,
        next_attempt_at: None,
        lease: None,
        root_task_id: None,
        result: None,
        failures: Vec::new(),
        checkpoint: None,
        waiting_for: None,
        milestone_id: None,
        created_at: now,
        started_at: None,
        finished_at: None,
    }
}

fn blank(now: i64) -> Goal {
    Goal {
        id: String::new(),
        description: String::new(),
        status: Status::Pending,
        source: "cli".into(),
        retries: 0,
        max_retries: 3,
        last_error: None,
        plan_summary: None,
        created_at: now,
        started_at: None,
        completed_at: None,
        updated_at: now,
        metadata: Map::new(),
        priority: 5,
        cancel_reason: None,
        kind: Kind::Request,
        objective: None,
        success_criteria: Vec::new(),
        constraints: Vec::new(),
        tasks: Vec::new(),
        milestones: Vec::new(),
        schedule: None,
        next_run_at: None,
        last_run_at: None,
        policy: Policy::default(),
        budget: None,
        usage: None,
        history: Vec::new(),
        parent_goal_id: None,
        instance_key: None,
        progress: None,
        waiting_for: None,
        blocked_reason: None,
        cycles: 0,
        consecutive_failures: 0,
        lessons_used: Vec::new(),
        outcome: None,
        other: Map::new(),
    }
}

pub struct Book {
    file: PathBuf,
    archive: PathBuf,
    now: Time,
    keep_for: i64,
    all: Mutex<All>,
    changed: Notify,
    /// Somebody made, changed or stopped a goal: whoever works on them looks at once.
    pub(crate) news: Notify,
    writing: tokio::sync::Mutex<()>,
}

impl Book {
    /// `jarvis`: the folder that holds `data`.
    ///
    /// # Errors
    /// The file is there and cannot be read. It is not touched then.
    pub fn open(jarvis: &Path, now: Time, settings: &Settings) -> std::io::Result<Arc<Self>> {
        let data = jarvis.join("data");
        let file = data.join("runtime").join("goals.json");
        // Where they were kept once. That file is only read.
        let earlier = data.join("goals.json");
        let from = if file.exists() { &file } else { &earlier };
        let all = match std::fs::read_to_string(from) {
            Ok(text) => All::read(&text).map_err(|e| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{}: {e}", from.display()))
            })?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => All::default(),
            Err(e) => return Err(e),
        };
        files::keep_the_old(&file)?;
        let days = settings
            .raw("JARVIS_GOAL_RETENTION_DAYS")
            .map(jarvis_base::numbers::number);
        let days = days.filter(|days| days.is_finite() && *days >= 0.0).unwrap_or(7.0);
        #[allow(clippy::cast_possible_truncation, reason = "a number of days")]
        let keep_for = (days * DAY as f64) as i64;
        let book = Self {
            file,
            archive: data.join("runtime").join("goal-archive"),
            now,
            keep_for,
            all: Mutex::new(all),
            changed: Notify::new(),
            news: Notify::new(),
            writing: tokio::sync::Mutex::default(),
        };
        // A request that was cut off is not begun again by itself: "close it"
        // must not happen a second time. "Continue what I was doing" offers it.
        let at = book.now();
        for goal in book.all().goals.iter_mut().filter(|goal| !goal.is_managed()) {
            if matches!(
                goal.status,
                Status::InProgress | Status::Planning | Status::Executing | Status::Waiting
            ) {
                (goal.status, goal.updated_at) = (Status::Pending, at);
            }
        }
        Ok(Arc::new(book))
    }

    pub fn now(&self) -> i64 {
        (self.now)()
    }

    /// Everything, for a moment. Nothing may be waited for meanwhile.
    pub fn all(&self) -> MutexGuard<'_, All> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Looks at one goal.
    pub fn look<T>(&self, id: &str, at: impl FnOnce(&Goal) -> T) -> Option<T> {
        self.all().goal(id).map(at)
    }

    /// Changes one goal. It is written soon.
    pub fn change<T>(&self, id: &str, how: impl FnOnce(&mut Goal, i64) -> T) -> Option<T> {
        let now = self.now();
        let done = self.all().goal_mut(id).map(|goal| how(goal, now));
        self.changed.notify_one();
        done
    }

    // ── The file ─────────────────────────────────────────────────────────────

    /// Writes what changed when it is quiet, until `stop`, and at the end all of it.
    pub async fn keep(&self, stop: &Stop) {
        let write = async {
            loop {
                self.changed.notified().await;
                tokio::time::sleep(QUIET).await;
                self.save().await;
            }
        };
        let _ = stop.unless(write).await;
        self.save().await;
    }

    /// Now. When it comes back, all that was changed before is on the disk.
    pub async fn save(&self) {
        let _one_at_a_time = self.writing.lock().await;
        let data = self.all().written();
        let file = self.file.clone();
        let written = tokio::task::spawn_blocking(move || {
            // On the disk nothing holds a key, not even the owner's own words.
            let text = serde_json::to_string_pretty(&redact_value(data))?;
            files::replace(&file, &text)
        });
        match written.await {
            Ok(Ok(())) => {}
            Ok(Err(why)) => {
                tracing::error!("the goals cannot be written: {why}");
                self.changed.notify_one();
            }
            Err(_) => tracing::error!("the goals were not written"),
        }
    }

    /// Puts away what has been over for long, each in a file of its own. Gives how many.
    pub async fn put_away(&self) -> usize {
        let now = self.now();
        let is_due = |goal: &&Goal| {
            goal.is_managed()
                && goal.kind != Kind::Recurring
                && goal.status.is_over()
                && goal.completed_at.unwrap_or(goal.updated_at) <= now - self.keep_for
        };
        let due: Vec<Goal> = self.all().goals.iter().filter(is_due).cloned().collect();
        let mut done = 0;
        for goal in due {
            let file = self.archive.join(format!("{}.json", goal.id));
            let mut whole = serde_json::to_value(&goal).unwrap_or_default();
            whole["archivedAt"] = now.into();
            let to = file.clone();
            let written = tokio::task::spawn_blocking(move || {
                files::replace(&to, &serde_json::to_string_pretty(&redact_value(whole))?)
            });
            if !matches!(written.await, Ok(Ok(()))) {
                tracing::warn!("the goal {} could not be put away; it stays in the list", goal.id);
                continue;
            }
            let mut all = self.all();
            all.goals.retain(|one| one.id != goal.id);
            all.archive.push(Archived {
                kind: goal.kind,
                description: goal.description,
                status: goal.status,
                outcome: goal.outcome,
                finished_at: goal.completed_at,
                archived_at: now,
                file: file.to_string_lossy().into_owned(),
                instance_key: goal.instance_key,
                id: goal.id,
            });
            done += 1;
        }
        if done > 0 {
            self.save().await;
        }
        done
    }

    // ── New ones, and what the owner does with them ──────────────────────────

    /// Makes a goal, or gives the one there is for the same time already.
    ///
    /// # Errors
    /// Why it cannot be one.
    pub async fn create(&self, new: New) -> Result<(Goal, bool), String> {
        if let Some(problem) = new.problem() {
            return Err(format!("Goal not created: {problem}."));
        }
        let goal = {
            let mut all = self.all();
            if let Some(key) = &new.instance_key {
                let is_it = |known: &Option<String>| known.as_ref() == Some(key);
                if let Some(goal) = all.goals.iter().find(|goal| is_it(&goal.instance_key)) {
                    return Ok((goal.clone(), false));
                }
                if let Some(old) = all.archive.iter().find(|old| is_it(&old.instance_key)) {
                    let text = std::fs::read_to_string(&old.file).unwrap_or_default();
                    if let Ok(goal) = serde_json::from_str(&text) {
                        return Ok((goal, false));
                    }
                }
            }
            let goal = new.goal(self.now());
            all.goals.push(goal.clone());
            goal
        };
        self.save().await;
        tracing::info!("a new {} goal: \"{}\"", goal.kind.name(), clip(&goal.description, 80));
        self.news.notify_one();
        Ok((goal, true))
    }

    /// Goes on with a goal that was stopped, that waits or that failed.
    pub async fn resume(&self, id: &str) -> bool {
        let done = self.change(id, |goal, now| {
            if goal.status == Status::Failed && goal.retries >= goal.max_retries {
                return false;
            }
            let recurs = goal.kind == Kind::Recurring;
            let to = if recurs { Status::Waiting } else { Status::Pending };
            // Everything was done, and it did not reach what was asked: the same work
            // would be judged the same. It is planned anew, once.
            let is_all_done = goal.status == Status::Failed
                && goal.scope().count() > 0
                && goal.scope().all(|task| task.status == TaskStatus::Completed);
            if is_all_done && !recurs {
                goal.metadata.insert("replan".into(), Value::Bool(true));
            }
            if !goal.turn_by(now, to, "resumed", "resumed by the user", None) {
                return false;
            }
            for task in &mut goal.tasks {
                if matches!(
                    task.status,
                    TaskStatus::Blocked
                        | TaskStatus::NeedsReview
                        | TaskStatus::Waiting
                        | TaskStatus::Failed
                        | TaskStatus::Retry
                ) {
                    task.status = TaskStatus::Ready;
                    (task.waiting_for, task.next_attempt_at) = (None, None);
                    task.max_attempts = task.max_attempts.max(task.attempts + 1);
                }
            }
            goal.consecutive_failures = 0;
            // Whoever goes on with it gives it as much again.
            goal.usage = Some(Usage::since(now));
            if recurs {
                goal.waiting_for = Some(Waits::Schedule);
            } else {
                goal.next_run_at = Some(now);
            }
            true
        });
        self.after(done == Some(true)).await
    }

    /// Nothing new begins until the owner goes on with it.
    pub async fn pause(&self, id: &str, why: &str) -> bool {
        let done = self.change(id, |goal, now| goal.turn_by(now, Status::Paused, "paused", why, None));
        self.after(done == Some(true)).await
    }

    pub async fn cancel(&self, id: &str, why: &str) -> bool {
        let done = self.change(id, |goal, now| {
            if matches!(goal.status, Status::Completed | Status::Cancelled)
                || !goal.turn_by(now, Status::Cancelled, "cancelled", why, None)
            {
                return false;
            }
            goal.cancel_reason = Some(why.to_owned());
            for task in goal.tasks.iter_mut().filter(|task| !task.status.is_over()) {
                task.status = TaskStatus::Cancelled;
            }
            true
        });
        self.after(done == Some(true)).await
    }

    /// Gives what it is now, 1 to 10.
    pub async fn prefer(&self, id: &str, wanted: f64) -> Option<u8> {
        let now = self.change(id, |goal, now| {
            goal.priority = priority(wanted);
            goal.updated_at = now;
            let reason = format!("priority set to {}", goal.priority);
            goal.note(now, "priority", reason, None);
            goal.priority
        });
        self.after(now.is_some()).await;
        now
    }

    async fn after(&self, done: bool) -> bool {
        if done {
            self.save().await;
            self.news.notify_one();
        }
        done
    }

    /// The end of JARVIS: what the owner asked for and is not done can be gone on with.
    pub fn pause_requests(&self) {
        let now = self.now();
        for goal in &mut self.all().goals {
            if !goal.is_managed() && goal.status.is_live() {
                goal.turn(now, Status::Paused, "JARVIS shut down");
            }
        }
        self.changed.notify_one();
    }
}

/// The requests of the owner, for "continue what I was doing" and for the model.
impl Goals for Book {
    fn begin(&self, words: &str, by_voice: bool) -> Option<String> {
        let now = self.now();
        let id = format!("goal_{now}_{}", letters(b"0123456789abcdefghijklmnopqrstuv", 5));
        let mut goal = Goal {
            id: id.clone(),
            description: words.to_owned(),
            source: if by_voice { "voice" } else { "cli" }.into(),
            ..blank(now)
        };
        goal.turn(now, Status::InProgress, "request started");
        let mut all = self.all();
        all.goals.push(goal);
        all.active = Some(id.clone());
        let requests = all.goals.iter().filter(|goal| !goal.is_managed()).count();
        let mut too_many = requests.saturating_sub(REQUESTS);
        all.goals.retain(|goal| {
            let goes = too_many > 0 && !goal.is_managed();
            too_many -= usize::from(goes);
            !goes
        });
        drop(all);
        self.changed.notify_one();
        Some(id)
    }

    fn planned(&self, goal: &str, summary: &str) {
        self.change(goal, |goal, now| {
            goal.turn(now, Status::Executing, "status update");
            goal.plan_summary = Some(summary.to_owned());
        });
    }

    fn end(&self, id: &str, end: &End) {
        self.change(id, |goal, now| {
            if goal.status.is_over() {
                return;
            }
            match end {
                End::Done => {
                    goal.turn(now, Status::Completed, "request finished");
                }
                End::AskedBack => {
                    let why = "asked the owner a question; the answer starts a new request";
                    goal.turn_by(now, Status::Cancelled, "cancelled", why, None);
                    goal.cancel_reason = Some(why.to_owned());
                }
                End::NotApproved(why) => {
                    goal.last_error = Some(why.clone());
                    goal.turn_by(
                        now,
                        Status::Cancelled,
                        "cancelled",
                        "the owner did not approve it",
                        None,
                    );
                    goal.cancel_reason = Some("the owner did not approve it".into());
                }
                End::Failed(why) | End::Blocked(why) => {
                    goal.retries += 1;
                    goal.last_error = Some(why.clone());
                    let may_again = goal.retries < goal.max_retries;
                    let to = if may_again { Status::Retry } else { Status::Failed };
                    goal.turn(now, to, why.as_str());
                }
            }
        });
        let mut all = self.all();
        if all.active.as_deref() == Some(id) && all.goal(id).is_none_or(|goal| goal.status.is_over()) {
            all.active = None;
        }
    }

    fn latest(&self) -> Option<Earlier> {
        let all = self.all();
        let requests = all.goals.iter().filter(|goal| !goal.is_managed());
        let last = requests.max_by_key(|goal| goal.created_at)?;
        Some(Earlier {
            words: last.description.clone(),
            status: last.status.name().to_owned(),
            error: last.last_error.clone().unwrap_or_default(),
            at: last.created_at,
        })
    }

    fn in_short(&self) -> String {
        let all = self.all();
        let mut recent: Vec<&Goal> = all.goals.iter().collect();
        if recent.is_empty() {
            return String::new();
        }
        recent.sort_by_key(|goal| std::cmp::Reverse(goal.updated_at));
        let now = self.now();
        let one = |goal: &&Goal| {
            let kind = if goal.is_managed() {
                format!(" ({} goal)", goal.kind.name())
            } else {
                String::new()
            };
            format!(
                "  [{}] [P{}] \"{}\"{kind} ({}s ago, {} retries)",
                goal.status.name().to_uppercase(),
                goal.priority,
                clip(&goal.description, 80),
                (now - goal.created_at + 500).div_euclid(1_000),
                goal.retries
            )
        };
        let lines: Vec<String> = recent.iter().take(4).map(one).collect();
        format!("Recent Goals:\n{}", lines.join("\n"))
    }
}

/// "2026-12-28 13:00"
pub(crate) fn minute(at: i64) -> String {
    clip(&iso(at), 16).replace('T', " ")
}
