//! Works on the goals (`core/goalRuntime.ts`): plans them, gives their tasks to
//! the specialists, holds the results against the criteria, and begins again
//! what is due. A task belongs to one try only; what may have done something
//! outside JARVIS is never done again without the owner.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_agents::Models;
use jarvis_agents::limits::Spent;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_models::talk::Later;
use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::book::{All, Book, New, NewTask, criterion, minute, new_id, new_task, step};
use crate::check::{Judge, check};
use crate::learn::{End, Fact};
use crate::life::{
    CatchUp, Checkpoint, Class, Criterion, Goal, Kind, Lease, Milestone, Period, Policy, Progress, Status, Step, Task,
    TaskFailure, TaskResult, TaskStatus, Usage, Waits,
};
use crate::plan::{self, Input, effects};
use crate::recover::{Again, Failure, Then, decide};
use crate::when::DAY;
use crate::{clip, iso};

/// Rounds of a permanent goal in one day, and bad ones in a row.
const ROUNDS_A_DAY: u64 = 4;
const BAD_ROUNDS: u32 = 3;
const TASKS_KEPT: usize = 40;
const FAILURES_KEPT: usize = 20;
/// It looks at the goals at least this often.
const LOOKS: i64 = 5 * 60_000;
const TIDIES: Duration = Duration::from_secs(3_600);
const TO_STOP: Duration = Duration::from_secs(5);
/// Whoever begins so much in a minute gets nowhere.
const TOO_BUSY: usize = 60;
const LEASE: i64 = 10 * 60_000;

/// A task for the specialists.
pub struct Order {
    pub goal: Goal,
    pub task: Task,
    /// What it should know of the goal.
    pub context: String,
    pub budget: Option<Spent>,
    pub stop: Stop,
    /// Told as soon as the agents have a name for it.
    pub begun: Box<dyn Fn(&str) + Send + Sync>,
}

#[derive(Clone, Debug, Default)]
pub struct Came {
    pub result: Option<TaskResult>,
    pub failure: Option<Failure>,
    /// `None`: nobody knows.
    pub spent: Option<Spent>,
}

/// What the agents' own file says of a task that was cut off.
#[derive(Clone, Debug, Default)]
pub struct Before {
    /// When it had come to an end.
    pub result: Option<TaskResult>,
    pub findings: Vec<String>,
}

pub trait Workers: Send + Sync {
    fn work(&self, order: Order) -> Later<'_, Came>;
    fn before(&self, _root: &str) -> Option<Before> {
        None
    }
}

/// Where a goal reaches the rest of JARVIS.
pub trait Home: Send + Sync {
    /// Said at a good moment.
    fn say(&self, _text: &str) {}
    fn remember(&self, _fact: &Fact) {}
    /// Something broke: it is written down with the other troubles. Gives its number.
    fn broke(&self, _failure: &Failure, _goal: &str, _task: &str) -> Option<String> {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub kind: &'static str,
    pub goal: String,
    pub task: Option<String>,
    pub text: String,
    pub at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Plan,
    Task,
    Check,
    /// The next one of a recurring goal.
    Instance,
}

impl Does {
    pub fn name(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::Task => "task",
            Self::Check => "eval",
            Self::Instance => "instance",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Job {
    pub does: Does,
    pub goal: String,
    pub task: Option<String>,
    pub title: String,
    pub since: i64,
    stop: Stop,
}

/// What a restart found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Restarted {
    pub again: usize,
    pub for_the_owner: usize,
    /// Done before; the result was still there.
    pub done: usize,
}

pub struct Runner {
    pub book: Arc<Book>,
    workers: Arc<dyn Workers>,
    models: Arc<dyn Models>,
    judge: Option<Arc<dyn Judge>>,
    home: Arc<dyn Home>,
    again: Again,
    /// Tasks at once, of all goals.
    pub places: usize,
    owner: String,
    jobs: Mutex<HashMap<String, Job>>,
    begun: Mutex<HashMap<String, Vec<i64>>>,
    events: broadcast::Sender<Event>,
    stop: Stop,
}

/// Takes the job off the list, also when it breaks.
struct Finished(Arc<Runner>, String);

impl Drop for Finished {
    fn drop(&mut self) {
        self.0.jobs().remove(&self.1);
        self.0.book.news.notify_one();
    }
}

impl Runner {
    /// Stops with `stop`.
    pub fn new(
        book: Arc<Book>,
        workers: Arc<dyn Workers>,
        models: Arc<dyn Models>,
        judge: Option<Arc<dyn Judge>>,
        home: Arc<dyn Home>,
        settings: &Settings,
        stop: &Stop,
    ) -> Arc<Self> {
        let owner = format!(
            "{}:{}:{}",
            settings
                .raw("COMPUTERNAME")
                .or_else(|| settings.raw("HOSTNAME"))
                .unwrap_or("jarvis"),
            std::process::id(),
            new_id("run", book.now())
        );
        Arc::new(Self {
            workers,
            models,
            judge,
            home,
            again: Again::of(settings),
            places: usize::try_from(settings.whole("JARVIS_GOAL_MAX_CONCURRENT", 2, 1, 1_000)).unwrap_or(2),
            owner,
            jobs: Mutex::default(),
            begun: Mutex::default(),
            events: broadcast::channel(256).0,
            stop: stop.child(),
            book,
        })
    }

    pub fn listen(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    fn jobs(&self) -> MutexGuard<'_, HashMap<String, Job>> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn at_work(&self) -> Vec<Job> {
        self.jobs().values().cloned().collect()
    }

    fn tell(&self, kind: &'static str, goal: &Goal, task: Option<&str>, text: &str) {
        let event = Event {
            kind,
            goal: goal.id.clone(),
            task: task.map(str::to_owned),
            text: format!("{}: {text}", clip(&goal.description, 80)),
            at: self.book.now(),
        };
        tracing::info!("goal, {kind}: {}", event.text);
        if let Some(said) = spoken(kind, &event.text) {
            self.home.say(&said);
        }
        let _ = self.events.send(event);
    }

    // ── From the start to the end ────────────────────────────────────────────

    /// Works on the goals until it is stopped. `begin` comes first.
    pub async fn run(self: Arc<Self>) {
        let mut tidy = tokio::time::Instant::now() + TIDIES;
        while !self.stop.is_stopped() {
            self.look();
            let wait = Duration::from_millis(u64::try_from(self.next_look()).unwrap_or(50));
            tokio::select! {
                biased;
                () = self.stop.stopped() => break,
                () = self.book.news.notified() => {}
                () = tokio::time::sleep(wait) => {}
            }
            if tokio::time::Instant::now() >= tidy {
                tidy = tokio::time::Instant::now() + TIDIES;
                self.book.put_away().await;
            }
        }
        self.end().await;
    }

    /// Stops all work, and writes down what was cut off.
    async fn end(&self) {
        let why = "JARVIS is shutting down";
        for job in self.jobs().values() {
            job.stop.stop(format!("INTERRUPTED: {why}"));
        }
        let all_over = async {
            while !self.jobs().is_empty() {
                self.book.news.notified().await;
            }
        };
        let _ = tokio::time::timeout(TO_STOP, all_over).await;
        let left: Vec<Job> = self.jobs().drain().map(|(_, job)| job).collect();
        for job in left {
            if let Some(task) = &job.task {
                self.change(&job.goal, |goal, now| cut_off(goal, task, now, why, None, &self.again));
            }
        }
        self.book.save().await;
    }

    /// The time until the next look when nothing happens.
    pub fn next_look(&self) -> i64 {
        let now = self.book.now();
        let mut next = now + LOOKS;
        let all = self.book.all();
        for goal in all.managed().filter(|goal| goal.status.is_live()) {
            let waits_for_time = matches!(goal.status, Status::Waiting | Status::Retry) || goal.kind == Kind::Recurring;
            if waits_for_time && !goal.waiting_for.is_some_and(Waits::is_for_the_owner) {
                next = next.min(goal.next_run_at.unwrap_or(i64::MAX));
            }
            if let Some(last) = goal.policy.deadline {
                next = next.min(last + 1);
            }
            let again = |task: &&Task| task.status == TaskStatus::Retry;
            for at in goal.tasks.iter().filter(again).filter_map(|task| task.next_attempt_at) {
                next = next.min(at);
            }
        }
        (next - now).max(50)
    }

    /// At the start: what was cut off goes on, or waits for the owner.
    pub async fn begin(&self) -> Restarted {
        let mut found = Restarted::default();
        let mut told = Vec::new();
        {
            let now = self.book.now();
            let mut all = self.book.all();
            for goal in all
                .goals
                .iter_mut()
                .filter(|goal| goal.is_managed() && !goal.status.is_over())
            {
                let mut touched = false;
                let running: Vec<String> = goal
                    .tasks
                    .iter()
                    .filter(|task| task.status == TaskStatus::Running)
                    .map(|task| task.id.clone())
                    .collect();
                for id in running {
                    touched = true;
                    let root = goal.task(&id).and_then(|task| task.root_task_id.clone());
                    let before = root.and_then(|root| self.workers.before(&root)).unwrap_or_default();
                    if let Some(result) = before.result {
                        let Some(task) = goal.task_mut(&id) else { continue };
                        task.status = TaskStatus::Completed;
                        task.result = Some(TaskResult {
                            origin: "archive".into(),
                            ..result
                        });
                        (task.finished_at, task.lease) = (Some(now), None);
                        let reason = format!(
                            "\"{}\" finished before the restart; its result was read from the agent archive",
                            task.title
                        );
                        goal.note(now, "recovered", reason, Some(&id));
                        found.done += 1;
                        continue;
                    }
                    let why = "JARVIS stopped while this task was running";
                    cut_off(goal, &id, now, why, Some(before.findings), &self.again);
                    match goal.task(&id).map(|task| task.status) {
                        Some(TaskStatus::NeedsReview) => found.for_the_owner += 1,
                        _ => found.again += 1,
                    }
                }
                if matches!(goal.status, Status::Executing | Status::Planning | Status::InProgress) {
                    touched = true;
                    let to = if goal.tasks.is_empty() {
                        Status::Pending
                    } else {
                        Status::Ready
                    };
                    goal.turn(now, to, "JARVIS restarted");
                }
                if touched {
                    told.push(goal.clone());
                }
            }
        }
        for goal in &told {
            self.tell("recovered", goal, None, "continued after a restart");
        }
        self.book.save().await;
        found
    }

    // ── One look at all goals ────────────────────────────────────────────────

    fn change<T>(&self, id: &str, how: impl FnOnce(&mut Goal, i64) -> T) -> Option<T> {
        self.book.change(id, how)
    }

    /// Begins what can be begun now.
    pub fn look(self: &Arc<Self>) {
        if self.stop.is_stopped() {
            return;
        }
        self.stop_what_was_stopped();
        let now = self.book.now();
        let mut wanted: Vec<(Does, Goal, Option<Task>)> = Vec::new();
        let mut late = Vec::new();
        {
            let mut all = self.book.all();
            let jobs = self.jobs();
            for goal in all
                .goals
                .iter_mut()
                .filter(|goal| goal.is_managed() && !goal.status.is_over())
            {
                if goal.kind != Kind::Recurring && goal.policy.deadline.is_some_and(|last| now > last) {
                    late.push(goal.id.clone());
                    continue;
                }
                if !goal.status.is_live() {
                    continue;
                }
                give_a_new_day(goal, now);
                let id = goal.id.clone();
                let has = |does: Does| jobs.values().any(|job| job.goal == id && job.does == does);
                if goal.kind == Kind::Recurring {
                    if goal.next_run_at.is_some_and(|next| next <= now) && !has(Does::Instance) {
                        wanted.push((Does::Instance, goal.clone(), None));
                    }
                    continue;
                }
                if matches!(goal.status, Status::Waiting | Status::Retry) {
                    if goal.waiting_for.is_some_and(Waits::is_for_the_owner) || goal.next_run_at.unwrap_or(0) > now {
                        continue;
                    }
                    let to = if goal.needs_a_plan() {
                        Status::Pending
                    } else {
                        Status::Ready
                    };
                    let why = match (goal.status, goal.waiting_for) {
                        (Status::Retry, _) => "retry time reached".into(),
                        (_, Some(what)) => format!("{} wait is over", what.name()),
                        _ => "due".into(),
                    };
                    goal.turn(now, to, why);
                }
                if has(Does::Plan) || has(Does::Check) {
                    continue;
                }
                if goal.needs_a_plan() {
                    wanted.push((Does::Plan, goal.clone(), None));
                    continue;
                }
                give_up_on_what_waits_for_nothing(goal, now);
                let is_busy = |task: &Task| jobs.contains_key(&task.id);
                let ready: Vec<Task> = goal
                    .scope()
                    .filter(|task| !is_busy(task) && goal.may_begin(task, now))
                    .cloned()
                    .collect();
                let runs = goal.scope().any(|task| task.status == TaskStatus::Running);
                if ready.is_empty() && !runs && !jobs.values().any(|job| job.goal == goal.id) {
                    if goal.is_worked_out() {
                        wanted.push((Does::Check, goal.clone(), None));
                    } else {
                        wait_for_the_next_try(goal, now);
                    }
                }
                wanted.extend(ready.into_iter().map(|task| (Does::Task, goal.clone(), Some(task))));
            }
        }
        for id in late {
            self.expire(&id);
        }
        wanted.sort_by_key(|(_, goal, task)| {
            (
                std::cmp::Reverse(goal.priority),
                goal.policy.deadline.unwrap_or(i64::MAX),
                goal.created_at,
                task.as_ref().map_or(0, |task| task.created_at),
            )
        });
        for (does, goal, task) in wanted {
            let (all, of_goal) = {
                let jobs = self.jobs();
                (jobs.len(), jobs.values().filter(|job| job.goal == goal.id).count())
            };
            if all >= self.places {
                break;
            }
            if does == Does::Task {
                if of_goal >= goal.policy.max_parallel_tasks.unwrap_or(2) {
                    continue;
                }
                let used = goal.usage.clone().unwrap_or_default();
                if let Some(spent) = goal.budget.as_ref().and_then(|budget| budget.problem(&used)) {
                    self.is_spent(&goal.id, &spent);
                    continue;
                }
            }
            self.start(does, &goal, task);
        }
    }

    /// The owner stopped a goal: its work ends.
    fn stop_what_was_stopped(&self) {
        let all = self.book.all();
        for job in self.jobs().values().filter(|job| !job.stop.is_stopped()) {
            let status = all.goal(&job.goal).map(|goal| goal.status);
            if matches!(
                status,
                Some(Status::Paused | Status::Cancelled | Status::Expired) | None
            ) {
                let how = status.map_or("gone", Status::name);
                job.stop.stop(format!("{how} by the user"));
            }
        }
    }

    fn start(self: &Arc<Self>, does: Does, goal: &Goal, task: Option<Task>) {
        let now = self.book.now();
        let recent = {
            let mut begun = self.begun.lock().unwrap_or_else(PoisonError::into_inner);
            let recent = begun.entry(goal.id.clone()).or_default();
            recent.retain(|at| now - at < 60_000);
            recent.push(now);
            let many = recent.len();
            if many > TOO_BUSY {
                begun.remove(&goal.id);
            }
            many
        };
        if recent > TOO_BUSY {
            tracing::error!("the goal {} began {recent} things in a minute; it is paused", goal.id);
            let why = "paused by the runtime: it kept starting work without progress";
            self.change(&goal.id, |goal, now| {
                goal.turn_by(now, Status::Paused, "paused", why, None)
            });
            return;
        }
        let key = match &task {
            Some(task) => task.id.clone(),
            None => format!("{}:{}", does.name(), goal.id),
        };
        let job = Job {
            does,
            goal: goal.id.clone(),
            task: task.as_ref().map(|task| task.id.clone()),
            title: match &task {
                Some(task) => task.title.clone(),
                None => format!("{} {}", does.name(), clip(&goal.description, 60)),
            },
            since: now,
            stop: self.stop.child(),
        };
        self.jobs().insert(key.clone(), job.clone());
        let me = self.clone();
        let id = goal.id.clone();
        tokio::spawn(async move {
            let _finished = Finished(me.clone(), key);
            match (does, job.task) {
                (Does::Task, Some(task)) => me.do_task(&id, &task, &job.stop).await,
                (Does::Plan, _) => me.plan(&id).await,
                (Does::Instance, _) => me.next_instance(&id).await,
                _ => me.look_at_results(&id).await,
            }
        });
    }

    // ── What it may spend ────────────────────────────────────────────────────

    fn is_spent(&self, id: &str, what: &str) {
        let told = self.change(id, |goal, now| {
            let by_day = goal
                .budget
                .as_ref()
                .is_some_and(|budget| budget.period == Some(Period::Day));
            if let Some(usage) = goal.usage.as_ref().filter(|_| by_day) {
                let next = usage.period_start + DAY;
                goal.next_run_at = Some(next);
                let why = format!("budget used up ({what}); continues when the daily budget renews");
                if goal.turn_by(now, Status::Waiting, "budget", why, None) {
                    goal.waiting_for = Some(Waits::Budget);
                    return Some((
                        goal.clone(),
                        "goal_waiting",
                        format!("waits for its daily budget ({what})"),
                    ));
                }
            } else if goal.turn_by(now, Status::Blocked, "budget", format!("budget used up ({what})"), None) {
                let why = format!("its budget is used up ({what}); raise the budget or say \"resume goal\"");
                goal.blocked_reason = Some(why.clone());
                return Some((goal.clone(), "goal_blocked", why));
            }
            None
        });
        if let Some((goal, kind, text)) = told.flatten() {
            self.tell(kind, &goal, None, &text);
        }
    }

    // ── A plan ───────────────────────────────────────────────────────────────

    async fn plan(&self, id: &str) {
        let is_on = self.change(id, |goal, now| goal.turn(now, Status::Planning, "planning"));
        if is_on != Some(true) {
            return;
        }
        let Some(goal) = self.book.look(id, Goal::clone) else {
            return;
        };
        let mut milestone = None;
        if goal.kind == Kind::Permanent {
            milestone = self.next_milestone(&goal).await;
            if milestone.is_none() {
                self.book.save().await;
                return;
            }
        }
        let Some(goal) = self.book.look(id, Goal::clone) else {
            return;
        };
        let is_in =
            |task: &&Task| milestone.is_none() || task.milestone_id == milestone.as_ref().map(|step| step.id.clone());
        let done = goal
            .tasks
            .iter()
            .filter(|task| task.status == TaskStatus::Completed)
            .filter(is_in);
        let done = done.filter_map(|task| Some((task.title.clone(), task.result.as_ref()?.summary.clone())));
        let mut advice: Vec<String> = Vec::new();
        for one in goal.tasks.iter().flat_map(|task| &task.failures) {
            if let Some(one) = one.advice.as_ref().filter(|one| !advice.contains(one)) {
                advice.push(one.clone());
            }
        }
        let input = Input {
            lessons: self.book.all().lessons_for(&goal, milestone.as_ref()),
            done: done.collect(),
            advice,
            step: milestone.clone(),
            goal,
        };
        let plan = plan::plan(&*self.models, &input).await;
        let planned = self.change(id, |goal, now| {
            // The owner stopped it meanwhile.
            if goal.status != Status::Planning {
                return None;
            }
            let step = milestone.as_ref().map(|step| step.id.clone());
            retire(goal, step.as_deref(), now, "re-planned");
            let ids: Vec<String> = plan.tasks.iter().map(|_| new_id("task", now)).collect();
            let id_of = |title: &String| {
                let at = plan.tasks.iter().position(|task| task.title == *title)?;
                Some(ids[at].clone())
            };
            for (task, id) in plan.tasks.iter().zip(&ids) {
                goal.tasks.push(Task {
                    depends_on: task.depends_on.iter().filter_map(id_of).collect(),
                    side_effects: effects(&task.specialist),
                    milestone_id: step.clone(),
                    ..new_task(id.clone(), &task.title, &task.description, &task.specialist, now)
                });
            }
            let mut too_many = goal.tasks.len().saturating_sub(TASKS_KEPT);
            goal.tasks.retain(|task| {
                let goes = too_many > 0 && task.status == TaskStatus::Cancelled;
                too_many -= usize::from(goes);
                !goes
            });
            let names: Vec<String> = plan
                .tasks
                .iter()
                .map(|task| format!("{} → {}", task.title, task.specialist))
                .collect();
            let names = names.join("; ");
            goal.plan_summary = Some(names.clone());
            goal.lessons_used = input.lessons.iter().map(|lesson| lesson.id.clone()).collect();
            goal.metadata.remove("replan");
            let many = plan.tasks.len();
            let note = if plan.note.is_empty() {
                String::new()
            } else {
                format!(": {}", plan.note)
            };
            let why = format!("planned {many} task(s) ({}{note})", plan.via);
            goal.turn_by(now, Status::Ready, "planned", why, None);
            Some((
                goal.clone(),
                format!("planned {many} task(s) via {}: {names}", plan.via),
            ))
        });
        if let Some((goal, text)) = planned.flatten() {
            self.tell("planned", &goal, None, &text);
        }
        self.book.save().await;
    }

    /// The step of a permanent goal that comes now. When none is left, JARVIS
    /// thinks of one; `None`: there is nothing to do before the next look.
    async fn next_milestone(&self, goal: &Goal) -> Option<Milestone> {
        let open = |step: &Milestone| step.status == Step::Active;
        let left = |step: &Milestone| step.status == Step::Pending;
        let id = goal.id.as_str();
        if !goal.milestones.iter().any(|step| open(step) || left(step)) {
            let lessons = self.book.all().lessons_for(goal, None);
            let proposed = plan::next_step(&*self.models, goal, &lessons).await;
            let Some((title, criteria)) = proposed else {
                let told = self.change(id, |goal, now| {
                    goal.next_run_at = Some(now + goal.policy.review_interval_ms.unwrap_or(DAY));
                    let why = "no milestone left: add one, or the next review will try to propose one";
                    let is_on = goal.turn(now, Status::Waiting, why);
                    if is_on {
                        goal.waiting_for = Some(Waits::Schedule);
                    }
                    is_on.then(|| goal.clone())
                });
                if let Some(goal) = told.flatten() {
                    let why = "has no milestone to work on; add one, or it will try to propose one at the next review";
                    self.tell("goal_waiting", &goal, None, why);
                }
                return None;
            };
            self.change(id, |goal, now| {
                let one = |words: &String| Criterion {
                    id: new_id("crit", now),
                    ..criterion(words)
                };
                goal.milestones.push(Milestone {
                    success_criteria: criteria.iter().map(one).collect(),
                    proposed: true,
                    ..step(&title, now)
                });
            });
            let text = format!("proposed the next milestone: \"{title}\"");
            self.tell("milestone_proposed", goal, None, &text);
        }
        self.change(id, |goal, now| {
            let at = goal
                .milestones
                .iter()
                .position(open)
                .or_else(|| goal.milestones.iter().position(left))?;
            let step = &mut goal.milestones[at];
            step.status = Step::Active;
            step.started_at.get_or_insert(now);
            Some(step.clone())
        })
        .flatten()
    }

    // ── A task ───────────────────────────────────────────────────────────────

    async fn do_task(self: &Arc<Self>, id: &str, task_id: &str, stop: &Stop) {
        let attempt = new_id("att", self.book.now());
        let begun = self.change(id, |goal, now| {
            let owner = self.owner.clone();
            let task = goal.task_mut(task_id)?;
            task.status = TaskStatus::Running;
            task.attempts += 1;
            task.attempt_id = Some(attempt.clone());
            task.lease = Some(Lease {
                owner,
                claimed_at: now,
                expires_at: now + LEASE,
            });
            task.started_at = Some(now);
            (task.waiting_for, task.next_attempt_at) = (None, None);
            let task = task.clone();
            goal.usage.get_or_insert_with(|| Usage::since(now)).tasks += 1;
            if goal.status != Status::Executing {
                goal.turn(now, Status::Executing, format!("running \"{}\"", task.title));
            }
            let why = format!(
                "\"{}\" → {} (attempt {}/{})",
                task.title, task.specialist, task.attempts, task.max_attempts
            );
            goal.note(now, "task_started", why, Some(task_id));
            Some((goal.clone(), task))
        });
        let Some((goal, task)) = begun.flatten() else { return };
        // It is on the disk that it was begun, before anything is done.
        self.book.save().await;
        let text = format!(
            "started \"{}\" with {} (attempt {})",
            task.title, task.specialist, task.attempts
        );
        self.tell("task_started", &goal, Some(task_id), &text);
        // It was stopped while this was written.
        let mut came = if stop.is_stopped() {
            Came::default()
        } else {
            let context = context(&goal, &task, &self.book.all());
            let used = goal.usage.clone().unwrap_or_default();
            let me = self.clone();
            let (of, which, tried) = (id.to_owned(), task_id.to_owned(), attempt.clone());
            let order = Order {
                budget: goal.budget.as_ref().map(|budget| budget.left(&used)),
                goal,
                task,
                context,
                stop: stop.clone(),
                begun: Box::new(move |root| {
                    me.change(&of, |goal, _| {
                        let task = goal.task_mut(&which)?;
                        if task.attempt_id.as_ref() == Some(&tried) {
                            task.root_task_id = Some(root.to_owned());
                        }
                        Some(())
                    });
                }),
            };
            self.workers.work(order).await
        };
        if stop.is_stopped() && (came.failure.is_some() || came.result.is_none()) {
            came.failure = Some(Failure::of(Class::Interrupted, stop.why()));
        }
        self.settle(id, task_id, &attempt, came);
        self.book.save().await;
    }

    /// What a try came to. `class`: when a failure says what comes next.
    fn settle(&self, id: &str, task_id: &str, attempt: &str, came: Came) {
        let failure = match (&came.failure, &came.result) {
            (Some(failure), _) => Some(failure.clone()),
            (None, Some(_)) => None,
            (None, None) => Some(Failure::of(Class::Evidence, "the result was empty")),
        };
        let class = failure.as_ref().map(Failure::classify);
        // Something broke: not a no of the owner, not a wait, and not a weak result.
        let issue = match (&failure, class) {
            (Some(failure), Some(Class::Transient | Class::Unrecoverable)) => self.home.broke(failure, id, task_id),
            _ => None,
        };
        let mut events: Vec<(&'static str, String)> = Vec::new();
        let mut spent = None;
        let mut ends = false;
        let now = self.book.now();
        let mut all = self.book.all();
        let Some(goal) = all.goal_mut(id) else { return };
        let Some(task) = goal.tasks.iter_mut().find(|task| task.id == task_id) else {
            return;
        };
        if task.attempt_id.as_deref() != Some(attempt) {
            tracing::warn!("a result came for an old try of \"{}\"; it is ignored", task.title);
            return;
        }
        task.lease = None;
        if let (Some(cost), Some(usage)) = (came.spent, goal.usage.as_mut()) {
            usage.spent.llm_calls += cost.llm_calls;
            usage.spent.tool_calls += cost.tool_calls;
            usage.spent.tokens += cost.tokens;
        }
        if matches!(goal.status, Status::Cancelled | Status::Expired) {
            task.finished_at = Some(now);
            task.status = TaskStatus::Cancelled;
            if failure.is_none() {
                (task.status, task.result) = (TaskStatus::Completed, came.result);
            }
            return;
        }
        match (failure, class) {
            (Some(mut failure), Some(class)) => {
                if class == Class::Interrupted && goal.status == Status::Paused {
                    failure.message = format!("paused: {}", failure.message);
                }
                let tools = came.spent.map(|spent| spent.tool_calls);
                let next = decide(task, &failure, class, tools, now, &self.again);
                if !next.counts {
                    task.attempts = task.attempts.saturating_sub(1);
                }
                (task.status, task.next_attempt_at, task.waiting_for) = (next.task, next.again_at, next.waits);
                let found = came.result.map(|result| result.findings).unwrap_or_default();
                if !found.is_empty() {
                    task.checkpoint = Some(partial(now, format!("partial findings of attempt {attempt}"), &found));
                }
                task.failures.push(TaskFailure {
                    at: now,
                    attempt_id: attempt.to_owned(),
                    class,
                    message: clip(&failure.message, 300),
                    action: next.action.clone(),
                    advice: next.advice,
                    signature: Some(failure.signature()),
                    issue_id: issue,
                });
                let many = task.failures.len().saturating_sub(FAILURES_KEPT);
                task.failures.drain(..many);
                if task.status.is_over() {
                    task.finished_at = Some(now);
                }
                let title = task.title.clone();
                let text = format!("\"{title}\" {}: {}", class.name(), next.action);
                goal.note(now, "task_failed", text.clone(), Some(task_id));
                events.push(("task_failed", text));
                if goal.status != Status::Paused {
                    match next.then {
                        Then::GoOn => {}
                        Then::PlanAnew => {
                            goal.metadata.insert("replan".into(), Value::Bool(true));
                        }
                        Then::Wait(Waits::Budget) => spent = Some(clip(&failure.message, 120)),
                        Then::Wait(what) => {
                            let action = next.action;
                            if goal.turn_by(now, Status::Waiting, "status", action.as_str(), Some(task_id)) {
                                goal.waiting_for = Some(what);
                                events.push(("goal_waiting", action));
                            }
                        }
                        Then::Block => {
                            let why = format!("\"{title}\": {}", next.action);
                            if goal.turn_by(now, Status::Blocked, "status", why.as_str(), Some(task_id)) {
                                goal.blocked_reason = Some(why.clone());
                                events.push(("goal_blocked", why));
                                ends = true;
                            }
                        }
                    }
                }
            }
            _ => {
                let Some(result) = came.result else { return };
                task.status = TaskStatus::Completed;
                task.finished_at = Some(now);
                task.checkpoint = Some(partial(now, "completed".into(), &result.findings));
                let why = format!(
                    "\"{}\" completed by {} (confidence {})",
                    task.title,
                    result.agent,
                    jarvis_base::numbers::fixed(result.confidence, 2)
                );
                task.result = Some(TaskResult {
                    origin: if result.origin.is_empty() {
                        "run".into()
                    } else {
                        result.origin.clone()
                    },
                    ..result
                });
                let task = task.clone();
                goal.note(now, "task_completed", why, Some(task_id));
                events.push(("task_finished", format!("\"{}\" completed", task.title)));
                if goal.status == Status::Paused {
                    let why = "finished while the goal was paused; kept";
                    goal.note(now, "task_completed", why, Some(task_id));
                }
                let goal = goal.clone();
                all.learn_from_task(now, &goal, &task);
            }
        }
        let goal = all.goal(id).cloned();
        drop(all);
        let Some(goal) = goal else { return };
        for (kind, text) in events {
            self.tell(kind, &goal, Some(task_id), &text);
        }
        if let Some(what) = spent {
            self.is_spent(id, &what);
        }
        if ends {
            self.learn(id, End::Stuck);
        }
    }

    /// A goal, or a step of it, came to an end.
    fn learn(&self, id: &str, end: End) {
        let facts = {
            let now = self.book.now();
            let mut all = self.book.all();
            let Some(goal) = all.goal_mut(id) else { return };
            goal.updated_at = now;
            let goal = goal.clone();
            all.learn_from_goal(now, &goal, end)
        };
        for fact in &facts {
            self.home.remember(fact);
        }
    }

    // ── What it came to ──────────────────────────────────────────────────────

    async fn look_at_results(&self, id: &str) {
        let Some(goal) = self.book.look(id, Goal::clone) else {
            return;
        };
        if !goal.is_worked_out() {
            return;
        }
        self.judge(id, &goal).await;
        self.book.save().await;
    }

    async fn judge(&self, id: &str, goal: &Goal) {
        let scope: Vec<Task> = goal.scope().cloned().collect();
        let is_stuck = |task: &&Task| matches!(task.status, TaskStatus::Blocked | TaskStatus::NeedsReview);
        if let Some(stuck) = scope.iter().find(is_stuck) {
            let action = stuck.failures.last().map(|one| one.action.as_str());
            let why = format!("\"{}\": {}", stuck.title, action.unwrap_or_else(|| stuck.status.name()));
            let told = self.change(id, |goal, now| {
                let is_on = goal.turn(now, Status::Blocked, why.as_str());
                if is_on {
                    goal.blocked_reason = Some(why.clone());
                }
                is_on.then(|| goal.clone())
            });
            if let Some(goal) = told.flatten() {
                self.tell("goal_blocked", &goal, None, &why);
            }
            return;
        }
        if let Some(waits) = scope.iter().find(|task| task.status == TaskStatus::Waiting) {
            let what = waits.waiting_for;
            self.change(id, |goal, now| {
                let why = format!(
                    "\"{}\" waits for {}",
                    waits.title,
                    what.map_or("something", Waits::name)
                );
                if goal.turn(now, Status::Waiting, why) {
                    goal.waiting_for = Some(if what == Some(Waits::Approval) {
                        Waits::Approval
                    } else {
                        Waits::Review
                    });
                }
            });
            return;
        }
        let failed: Vec<String> = scope
            .iter()
            .filter(|task| task.status == TaskStatus::Failed)
            .map(|task| {
                let why = task.failures.last().map_or("failed", |one| one.message.as_str());
                format!("\"{}\" ({why})", task.title)
            })
            .collect();
        if !failed.is_empty() {
            self.bad_round(id, &format!("{} task(s) failed: {}", failed.len(), failed.join("; ")));
            return;
        }
        let step = goal.step().filter(|_| goal.kind == Kind::Permanent);
        let criteria = step.map_or(&goal.success_criteria, |step| &step.success_criteria);
        let objective = match step {
            Some(step) => format!("{} (for: {})", step.title, goal.aim()),
            None => goal.aim().to_owned(),
        };
        let verdict = check(&objective, &scope, criteria, self.judge.as_deref()).await;
        let step_id = step.map(|step| step.id.clone());
        let is_on = self.change(id, |goal, now| {
            // The owner stopped it meanwhile.
            if goal.status.is_over() || goal.status == Status::Paused {
                return false;
            }
            for one in criteria_of(goal, step_id.as_deref()) {
                if let Some(looked) = verdict.checks.iter().find(|looked| looked.id == one.id) {
                    (one.met, one.checked_at) = (looked.met, Some(now));
                    one.evidence.clone_from(&looked.evidence);
                }
            }
            true
        });
        if is_on != Some(true) {
            return;
        }
        let told = |met: Option<bool>| {
            let those = verdict.checks.iter().filter(|one| one.met == met);
            let those: Vec<String> = those
                .map(|one| format!("{}: {}", one.description, one.evidence))
                .collect();
            those.join("; ")
        };
        match verdict.met {
            None => {
                let open = verdict.checks.iter().filter(|one| one.met.is_none());
                let open: Vec<&str> = open.map(|one| one.description.as_str()).collect();
                let why = format!("success criteria need your review: {}", open.join("; "));
                let told = self.change(id, |goal, now| {
                    let is_on = goal.turn(now, Status::Waiting, why);
                    if is_on {
                        goal.waiting_for = Some(Waits::Review);
                        goal.outcome = Some(clip(&verdict.summary, 300));
                    }
                    is_on.then(|| goal.clone())
                });
                if let Some(goal) = told.flatten() {
                    let text = "finished its work; the success criteria need your review (say \"confirm goal\" or \
                                \"resume goal\")";
                    self.tell("goal_waiting", &goal, None, text);
                }
            }
            Some(false) => {
                let unmet = told(Some(false));
                self.change(id, |goal, now| {
                    let scope: Vec<String> = goal.scope().map(|task| task.id.clone()).collect();
                    for task in goal.tasks.iter_mut().filter(|task| scope.contains(&task.id)) {
                        task.failures.push(TaskFailure {
                            at: now,
                            attempt_id: task.attempt_id.clone().unwrap_or_else(|| "none".into()),
                            class: Class::Evidence,
                            message: clip(&unmet, 300),
                            action: "criteria not met".into(),
                            advice: Some(format!(
                                "the success criteria were not met ({}); address them directly",
                                clip(&unmet, 200)
                            )),
                            signature: None,
                            issue_id: None,
                        });
                    }
                });
                self.bad_round(id, &format!("success criteria not met: {unmet}"));
            }
            Some(true) => self.reached(id, &verdict.summary, &told(Some(true))),
        }
    }

    /// It did not work: another plan, or the end.
    fn bad_round(&self, id: &str, why: &str) {
        let told = self.change(id, |goal, now| {
            if goal.retries + 1 < goal.max_retries {
                goal.retries += 1;
                goal.metadata.insert("replan".into(), Value::Bool(true));
                let why = format!(
                    "re-planning (round {} of {}): {why}",
                    goal.retries + 1,
                    goal.max_retries
                );
                goal.turn_by(now, Status::Pending, "replan", why, None);
                return None;
            }
            let step = goal
                .step()
                .map(|step| step.id.clone())
                .filter(|_| goal.kind == Kind::Permanent);
            let Some(step) = step else {
                let outcome = format!("failed: {}", clip(why, 280));
                goal.outcome = Some(outcome.clone());
                let is_on = goal.turn(now, Status::Failed, why);
                return is_on.then(|| (goal.clone(), "goal_failed", outcome, Some(End::Failed)));
            };
            goal.consecutive_failures += 1;
            goal.retries = 0;
            // The next round plans this step anew.
            retire(goal, Some(&step), now, "milestone failed");
            let bad = goal.consecutive_failures;
            let gives_up = bad >= goal.policy.max_consecutive_failures.unwrap_or(BAD_ROUNDS);
            let step = goal.milestones.iter_mut().find(|one| one.id == step)?;
            step.evidence = Some(clip(why, 300));
            step.status = if gives_up { Step::Failed } else { Step::Pending };
            let title = step.title.clone();
            if gives_up {
                let is_on = goal.turn(
                    now,
                    Status::Blocked,
                    format!("{bad} cycles in a row failed; last: {why}"),
                );
                let why = format!("{bad} cycles in a row failed. Last: {}", clip(why, 200));
                goal.blocked_reason = Some(why.clone());
                return is_on.then(|| (goal.clone(), "goal_blocked", why, Some(End::Stuck)));
            }
            goal.next_run_at = Some(now + goal.policy.review_interval_ms.unwrap_or(DAY));
            let why = format!(
                "milestone \"{title}\" failed ({}); next try at the next review",
                clip(why, 160)
            );
            if goal.turn(now, Status::Waiting, why) {
                goal.waiting_for = Some(Waits::Schedule);
            }
            let text = format!("milestone \"{title}\" failed; it will be tried again at the next review");
            Some((goal.clone(), "goal_waiting", text, None))
        });
        self.is_over(id, told.flatten());
    }

    /// Tells of an end, learns from it, and lets the recurring goal know.
    fn is_over(&self, id: &str, told: Option<(Goal, &'static str, String, Option<End>)>) {
        let Some((goal, kind, text, end)) = told else { return };
        self.tell(kind, &goal, None, &text);
        if let Some(end) = end {
            self.learn(id, end);
        }
        let Some(parent) = goal.parent_goal_id.as_ref().filter(|_| goal.status.is_over()) else {
            return;
        };
        let outcome = clip(goal.outcome.as_deref().unwrap_or_default(), 200);
        let which = goal.instance_key.as_deref().and_then(|key| key.split('@').nth(1));
        self.change(parent, |parent, now| {
            let how = goal.status.name();
            parent.outcome = Some(format!("{how}: {outcome}"));
            parent.progress = Some(Progress {
                percent: 0,
                note: format!("last run {} {how}", which.unwrap_or_default()),
                updated_at: now,
            });
            parent.note(now, "instance_finished", format!("{} {how}", goal.id), None);
            parent.updated_at = now;
        });
    }

    /// The criteria are met.
    fn reached(&self, id: &str, summary: &str, evidence: &str) {
        let told = self.change(id, |goal, now| {
            let step = goal
                .step()
                .map(|step| step.id.clone())
                .filter(|_| goal.kind == Kind::Permanent);
            let Some(step) = step else {
                let outcome = Some(clip(summary, 600)).filter(|text| !text.is_empty());
                let outcome = outcome.unwrap_or_else(|| "completed".into());
                goal.outcome = Some(outcome.clone());
                let why = format!("success criteria met: {}", clip(evidence, 200));
                let is_on = goal.turn(now, Status::Completed, why);
                return is_on.then(|| (goal.clone(), "goal_completed", outcome, Some(End::Good)));
            };
            let one = goal.milestones.iter_mut().find(|one| one.id == step)?;
            (one.status, one.completed_at) = (Step::Completed, Some(now));
            one.evidence = Some(format!("{} [{}]", clip(summary, 200), clip(evidence, 200)));
            let title = one.title.clone();
            goal.cycles += 1;
            (goal.consecutive_failures, goal.retries) = (0, 0);
            let all = goal.milestones.len();
            let done = goal
                .milestones
                .iter()
                .filter(|one| one.status == Step::Completed)
                .count();
            let note = format!("{done} of {all} milestone(s) done; latest: {title}");
            goal.progress = Some(Progress {
                percent: u32::try_from((done * 200 + all) / (all * 2)).unwrap_or(100),
                note: note.clone(),
                updated_at: now,
            });
            let day = clip(&iso(now), 10);
            let known = goal.metadata.get("cycleDay");
            let today = known
                .filter(|known| known["day"] == day.as_str())
                .and_then(|known| known["count"].as_u64());
            let rounds = today.unwrap_or(0) + 1;
            goal.metadata
                .insert("cycleDay".into(), json!({"day": day, "count": rounds}));
            let more = goal.milestones.iter().any(|one| one.status == Step::Pending);
            let next = if !more {
                now + goal.policy.review_interval_ms.unwrap_or(DAY)
            } else if rounds < goal.policy.max_cycles_per_day.unwrap_or(ROUNDS_A_DAY) {
                now
            } else {
                // Tomorrow, as the clock in Greenwich counts days.
                (now.div_euclid(DAY) + 1) * DAY
            };
            goal.next_run_at = Some(next);
            let when = if next <= now {
                "now".into()
            } else {
                format!("at {}", iso(next))
            };
            let why = format!("milestone \"{title}\" verified; next cycle {when}");
            if goal.turn_by(now, Status::Waiting, "milestone", why, None) {
                goal.waiting_for = Some(Waits::Schedule);
            }
            goal.outcome = Some(format!("milestone \"{title}\" done"));
            let text = format!("milestone \"{title}\" done ({note})");
            Some((goal.clone(), "milestone_completed", text, Some(End::Good)))
        });
        self.is_over(id, told.flatten());
    }

    /// The owner says that a result that waits for a look is good.
    pub async fn confirm(&self, id: &str) -> bool {
        let summary = self.change(id, |goal, now| {
            if goal.status != Status::Waiting || goal.waiting_for != Some(Waits::Review) {
                return None;
            }
            let step = goal
                .step()
                .filter(|_| goal.kind == Kind::Permanent)
                .map(|step| step.id.clone());
            for one in criteria_of(goal, step.as_deref()).filter(|one| one.met.is_none()) {
                (one.met, one.checked_at) = (Some(true), Some(now));
                one.evidence = "confirmed by the user".into();
            }
            Some(goal.outcome.clone().unwrap_or_default())
        });
        let Some(summary) = summary.flatten() else {
            return false;
        };
        self.reached(id, &summary, "confirmed by the user");
        self.book.save().await;
        self.book.news.notify_one();
        true
    }

    /// The owner's word about a goal: kept for the next ones like it. Gives the answer.
    pub async fn learn_from_owner(&self, id: &str, text: &str) -> String {
        let fact = {
            let now = self.book.now();
            let mut all = self.book.all();
            let Some(goal) = all.goal_mut(id) else {
                return String::new();
            };
            goal.note(now, "feedback", clip(text, 200), None);
            goal.updated_at = now;
            let goal = goal.clone();
            all.learn_from_owner(now, &goal, text)
        };
        self.book.save().await;
        match fact {
            Some(fact) => {
                self.home.remember(&fact);
                "Noted, sir. I will use that when I plan similar goals.".into()
            }
            None => "I already have that lesson, sir.".into(),
        }
    }

    fn expire(&self, id: &str) {
        let why = "its deadline passed";
        let told = self.change(id, |goal, now| {
            for task in &mut goal.tasks {
                if !task.status.is_over() && task.status != TaskStatus::Running {
                    task.status = TaskStatus::Cancelled;
                }
            }
            let outcome = format!("expired: {why}");
            goal.outcome = Some(outcome.clone());
            let is_on = goal.turn(now, Status::Expired, why);
            is_on.then(|| (goal.clone(), "goal_expired", outcome, Some(End::Stuck)))
        });
        self.is_over(id, told.flatten());
        self.stop_what_was_stopped();
    }

    // ── Again and again ──────────────────────────────────────────────────────

    async fn next_instance(&self, id: &str) {
        self.make_instance(id).await;
        self.book.save().await;
    }

    async fn make_instance(&self, id: &str) {
        let now = self.book.now();
        let Some(goal) = self.book.look(id, Goal::clone) else {
            return;
        };
        let Some(schedule) = &goal.schedule else { return };
        let mut times = schedule.between(
            goal.last_run_at.unwrap_or(goal.created_at),
            now,
            goal.created_at,
            10_000,
        );
        if times.is_empty() {
            times.extend(goal.next_run_at.filter(|next| *next <= now));
        }
        let next = schedule.next(now, goal.created_at);
        let Some(&last) = times.last() else {
            self.change(id, |goal, _| goal.next_run_at = next);
            return;
        };
        let missed = times.len() - 1;
        self.change(id, |goal, _| {
            (goal.last_run_at, goal.next_run_at) = (Some(last), next);
        });
        let skip = |why: &str, text: &str| {
            self.change(id, |goal, now| goal.note(now, "instance_skipped", why, None));
            self.tell("instance_skipped", &goal, None, text);
        };
        let when = iso(last);
        if now - last > 2 * LOOKS && goal.policy.catch_up == Some(CatchUp::None) {
            return skip(
                &format!("run for {when} skipped: JARVIS was not running then (catch-up is off)"),
                &format!("skipped the missed run for {when} (catch-up is off)"),
            );
        }
        let is_open = |one: &&Goal| one.parent_goal_id.as_ref() == Some(&goal.id) && !one.status.is_over();
        let open = self
            .book
            .all()
            .goals
            .iter()
            .find(is_open)
            .map(|one| (one.id.clone(), one.status.name()));
        if let Some((open, how)) = open {
            return skip(
                &format!("run for {when} skipped: the previous run ({open}) is still {how}"),
                &format!("skipped a run: the previous one is still {how}"),
            );
        }
        let tasks = goal.metadata.get("instanceTasks").cloned().unwrap_or_default();
        let tasks: Vec<NewTask> = serde_json::from_value(tasks).unwrap_or_default();
        let as_new = |one: &Criterion| Criterion {
            description: one.description.clone(),
            kind: one.kind,
            value: one.value,
            ..Criterion::default()
        };
        let made = self
            .book
            .create(New {
                kind: Kind::Temporary,
                objective: goal.aim().to_owned(),
                title: format!("{} ({})", goal.description, minute(last)),
                source: goal.source.clone(),
                priority: Some(f64::from(goal.priority)),
                success_criteria: goal.success_criteria.iter().map(as_new).collect(),
                constraints: goal.constraints.clone(),
                policy: Policy {
                    deadline: Some(last + schedule.period()),
                    ..goal.policy.clone()
                },
                budget: goal.budget.clone().map(|budget| crate::life::Budget {
                    period: Some(Period::Goal),
                    ..budget
                }),
                tasks,
                parent_goal_id: Some(goal.id.clone()),
                instance_key: Some(format!("{}@{when}", goal.id)),
                ..New::default()
            })
            .await;
        let (one, is_new) = match made {
            Ok(made) => made,
            Err(why) => {
                tracing::error!("the run of the goal {} could not be made: {why}", goal.id);
                return;
            }
        };
        let earlier = |words: &str| {
            if missed == 0 {
                String::new()
            } else {
                format!("{words}{missed}")
            }
        };
        self.change(id, |goal, now| {
            goal.cycles += u32::from(is_new);
            let how = if is_new { "created" } else { "already had" };
            let mut why = format!("{how} run {} for {when}", one.id);
            if missed > 0 {
                why += &format!("{} earlier missed run(s) not repeated", earlier("; "));
            }
            goal.note(now, "instance", why, None);
        });
        if is_new {
            let mut text = format!("started the run for {when}");
            if missed > 0 {
                text += &format!("{} missed run(s) not repeated)", earlier(" ("));
            }
            self.tell("instance_created", &goal, None, &text);
        }
    }
}

/// What the owner hears of it, when it is worth a word.
fn spoken(kind: &str, text: &str) -> Option<String> {
    let after = text.split_once(": ").map_or(text, |(_, after)| after);
    let said = match kind {
        "goal_completed" => format!("Sir, a background goal is done. {after}"),
        "goal_failed" => format!("Sir, a background goal could not be finished. {after}"),
        "goal_blocked" => format!("Sir, a background goal needs you. {after}"),
        "milestone_completed" => format!("Sir, a milestone is done. {after}"),
        "goal_waiting" if text.contains("approval") || text.contains("review") => {
            format!("Sir, a background goal is waiting for you: {text}")
        }
        _ => return None,
    };
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(if jarvis_base::text::length(&said) > 220 {
        format!("{}…", clip(&said, 219))
    } else {
        said
    })
}

fn partial(at: i64, note: String, findings: &[String]) -> Checkpoint {
    Checkpoint {
        at,
        note,
        partial: findings.iter().take(5).cloned().collect(),
    }
}

/// The criteria that count now: of the step, or of the goal.
fn criteria_of<'a>(goal: &'a mut Goal, step: Option<&str>) -> std::slice::IterMut<'a, Criterion> {
    if let Some(at) = step.and_then(|step| goal.milestones.iter().position(|one| one.id == step)) {
        return goal.milestones[at].success_criteria.iter_mut();
    }
    goal.success_criteria.iter_mut()
}

/// A task was cut off, by the end of JARVIS or before it. What still comes for it is ignored.
fn cut_off(goal: &mut Goal, id: &str, now: i64, why: &str, found: Option<Vec<String>>, again: &Again) {
    let Some(task) = goal.task_mut(id).filter(|task| task.status == TaskStatus::Running) else {
        return;
    };
    task.lease = None;
    if let Some(found) = found.filter(|found| !found.is_empty()) {
        task.checkpoint = Some(partial(now, format!("partial findings before: {why}"), &found));
    }
    let failure = Failure::of(Class::Interrupted, why);
    let next = decide(task, &failure, Class::Interrupted, None, now, again);
    task.attempts = task.attempts.saturating_sub(1);
    task.status = next.task;
    task.failures.push(TaskFailure {
        at: now,
        attempt_id: task.attempt_id.take().unwrap_or_else(|| "none".into()),
        class: Class::Interrupted,
        message: why.to_owned(),
        action: next.action.clone(),
        advice: None,
        signature: None,
        issue_id: None,
    });
    let title = task.title.clone();
    let reason = format!("\"{title}\": {}", next.action);
    goal.note(now, "task_interrupted", reason.clone(), Some(id));
    if next.then == Then::Block
        && !matches!(goal.status, Status::Paused | Status::Cancelled)
        && goal.turn(now, Status::Blocked, format!("\"{title}\" {}", next.action))
    {
        goal.blocked_reason = Some(reason);
    }
}

/// A newer plan takes their place. They stay, so that it is known what failed.
fn retire(goal: &mut Goal, step: Option<&str>, now: i64, why: &str) {
    let is_in = |task: &&mut Task| step.is_none() || task.milestone_id.as_deref() == step;
    for task in goal.tasks.iter_mut().filter(is_in) {
        if matches!(task.status, TaskStatus::Completed | TaskStatus::Running) || task.is_replaced() {
            continue;
        }
        task.status = TaskStatus::Cancelled;
        task.failures.push(TaskFailure {
            at: now,
            attempt_id: "none".into(),
            class: Class::InvalidPlan,
            message: why.to_owned(),
            action: "replaced by a new plan".into(),
            advice: None,
            signature: None,
            issue_id: None,
        });
    }
}

fn give_a_new_day(goal: &mut Goal, now: i64) {
    let by_day = goal
        .budget
        .as_ref()
        .is_some_and(|budget| budget.period == Some(Period::Day));
    if by_day && goal.usage.as_ref().is_some_and(|usage| now - usage.period_start >= DAY) {
        goal.usage = Some(Usage::since(now));
        goal.note(now, "budget", "daily budget renewed", None);
        goal.updated_at = now;
    }
}

/// A task whose task before it failed never begins.
fn give_up_on_what_waits_for_nothing(goal: &mut Goal, now: i64) {
    let scope: Vec<String> = goal.scope().map(|task| task.id.clone()).collect();
    for id in scope {
        let Some(task) = goal
            .task(&id)
            .filter(|task| matches!(task.status, TaskStatus::Pending | TaskStatus::Ready))
        else {
            continue;
        };
        let broken = task.depends_on.iter().filter_map(|before| goal.task(before));
        let broken = broken
            .filter(|before| matches!(before.status, TaskStatus::Failed | TaskStatus::Cancelled))
            .map(|before| format!("\"{}\" {}", before.title, before.status.name()))
            .next();
        let Some(broken) = broken else { continue };
        let Some(task) = goal.task_mut(&id) else { continue };
        task.status = TaskStatus::Failed;
        task.failures.push(TaskFailure {
            at: now,
            attempt_id: "none".into(),
            class: Class::Dependency,
            message: broken.clone(),
            action: "not run: a task it needs did not finish".into(),
            advice: None,
            signature: None,
            issue_id: None,
        });
        let why = format!("\"{}\" not run: {broken}", task.title);
        goal.note(now, "task_failed", why, Some(&id));
        goal.updated_at = now;
    }
}

/// Nothing is left but tries later: the goal shows it.
fn wait_for_the_next_try(goal: &mut Goal, now: i64) {
    let next = goal
        .scope()
        .filter(|task| task.status == TaskStatus::Retry)
        .filter_map(|task| task.next_attempt_at)
        .min();
    if let Some(next) = next.filter(|next| *next > now && goal.status != Status::Retry) {
        goal.next_run_at = Some(next);
        goal.turn(now, Status::Retry, format!("waiting to retry until {}", iso(next)));
    }
}

/// What a specialist should know of the goal its task belongs to.
fn context(goal: &Goal, task: &Task, all: &All) -> String {
    let before = task.depends_on.iter().filter_map(|id| goal.task(id));
    let before: Vec<String> = before
        .filter_map(|before| {
            let result = before.result.as_ref()?;
            let is_checked = result
                .verification
                .as_ref()
                .is_some_and(|checked| checked.verdict == "verified");
            // The mark comes first, so that cutting the text never cuts it.
            let mark = if is_checked {
                ""
            } else {
                " (not verified; do not store it as a fact)"
            };
            Some(format!("- {}{mark}: {}", before.title, clip(&result.summary, 400)))
        })
        .collect();
    let found = task
        .checkpoint
        .iter()
        .flat_map(|checkpoint| checkpoint.partial.iter().take(5));
    let found: Vec<String> = found.map(|one| format!("- {one}")).collect();
    let advice: Vec<&str> = task.failures.iter().filter_map(|one| one.advice.as_deref()).collect();
    let advice = &advice[advice.len().saturating_sub(3)..];
    let lessons = all.lessons_for(goal, None);
    let lessons: Vec<&str> = lessons.iter().take(3).map(|one| one.text.as_str()).collect();
    let parts = [
        ("Goal: ", goal.aim().to_owned()),
        ("Constraints: ", goal.constraints.join("; ")),
        ("Results it builds on:\n", before.join("\n")),
        (
            "An earlier attempt found (not verified; check before relying on it):\n",
            found.join("\n"),
        ),
        ("Change from the last attempt: ", advice.join("; ")),
        ("Lessons from earlier goals: ", lessons.join("; ")),
    ];
    let parts = parts.iter().filter(|(_, text)| !text.is_empty());
    let parts: Vec<String> = parts.map(|(title, text)| format!("{title}{text}")).collect();
    parts.join("\n\n")
}
