//! The crew (`core/agents/agentManager.ts`, `taskManager.ts`, `events.ts`): the
//! only place where a helper is made and where a task's work runs. A wish that
//! may not be is refused with all its reasons, and then there is no helper.
//!
//! What a helper comes to always goes back to the one it helps, as a result and
//! never as a crash. When a task ends, whoever still works for it is stopped.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::Duration;

use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_core::tool::Outcome;
use jarvis_core::words::alike::alike;
use jarvis_guard::Who;
use jarvis_guard::question::{AgentIds, Caller, Goal, Source as Asked};
use jarvis_guard::risk::Args;
use jarvis_models::fault::ModelFault;
use jarvis_models::providers::Providers;
use jarvis_models::route::{Category, Routes};
use jarvis_models::router::Router;
use jarvis_models::talk::{Later, Reply, Request};
use jarvis_tools::Registry;
use serde::Serialize;
use serde_json::{Map, Value, json};
use tokio::sync::{broadcast, watch};
use tokio::time::Instant;

use crate::board::{Board, By, Finding, Settled, Source, held};
use crate::limits::{Limits, Purse, Spent};
use crate::places::{Place, Places};
use crate::random;
use crate::roles::{CHECKING, Role, role};
use crate::scope::{self, Known, Scope};
pub use crate::task::*;
use crate::work::Job;

pub const JARVIS: &str = "jarvis";
/// Tasks of the owner that can still be asked about when they are over.
const KEPT: usize = 10;
const RECENT: usize = 500;
/// Nobody hands on (nearly) their own whole task.
const WHOLE_TASK: f64 = 0.9;
/// Helpers that were stopped have so long to put away their things.
const TO_SETTLE: Duration = Duration::from_secs(5);

/// The clock, in milliseconds since 1970.
pub type Time = Arc<dyn Fn() -> i64 + Send + Sync>;

/// The tools, as the crew uses them.
pub trait Hands: Known + Send + Sync {
    /// The risk of a call, as the guard judges it.
    fn risk(&self, tool: &str, args: &Args, who: &Who) -> u8;
    /// As a model sees them.
    fn offered(&self, tools: &[&str]) -> Vec<Value>;
    /// A call that does not even come to the guard, for the record.
    fn refused(&self, tool: &str, risk: u8, why: &str);
    fn execute<'a>(&'a self, tool: &'a str, args: &'a Args, who: &'a Who, stop: &'a Stop) -> Later<'a, Outcome>;
}

impl Known for Registry {
    fn about(&self, tool: &str) -> Option<&jarvis_tools::About> {
        Self::about(self, tool)
    }
    fn names(&self) -> Vec<&str> {
        Self::names(self).collect()
    }
}

impl Hands for Registry {
    fn risk(&self, tool: &str, args: &Args, who: &Who) -> u8 {
        Self::risk(self, tool, args, who)
    }
    fn offered(&self, tools: &[&str]) -> Vec<Value> {
        Self::offered(self, tools)
    }
    fn refused(&self, tool: &str, risk: u8, why: &str) {
        Self::refused(self, tool, risk, why);
    }
    fn execute<'a>(&'a self, tool: &'a str, args: &'a Args, who: &'a Who, stop: &'a Stop) -> Later<'a, Outcome> {
        Box::pin(Self::execute(self, tool, args, who, stop))
    }
}

pub trait Models: Send + Sync {
    fn ask(&self, request: Request) -> Later<'_, Result<Reply, ModelFault>>;
}

impl Models for Router {
    fn ask(&self, request: Request) -> Later<'_, Result<Reply, ModelFault>> {
        Box::pin(Self::ask(self, request))
    }
}

/// What a task needs while it is worked on.
struct Live {
    stop: Stop,
    place: Option<Place>,
    done: watch::Sender<Option<Arc<Done>>>,
    begun: Instant,
    until: Instant,
    /// The last time it did something.
    seen: Instant,
    limit: Spent,
    used: Spent,
    wanted: Wanted,
}

/// One task of the owner with all that belongs to it.
pub struct Run {
    pub id: String,
    pub request: String,
    pub source: Asked,
    /// The phone it was asked from.
    pub caller: Option<Caller>,
    pub goal: Option<Goal>,
    pub started: i64,
    pub ended: Option<i64>,
    /// How it ended, or how it is.
    pub state: State,
    pub tasks: Vec<Task>,
    pub agents: Vec<Agent>,
    pub board: Board,
    pub answer: Option<Arc<Answer>>,
    /// Made to check another one, and not asked for by the owner.
    pub is_check: bool,
    live: Vec<Live>,
    seq: u64,
    /// Goes up with each finding and each result.
    news: watch::Sender<u64>,
}

impl Run {
    pub fn task(&self, id: &str) -> Option<&Task> {
        self.tasks.iter().find(|task| task.task_id == id)
    }

    fn at(&self, id: &str) -> Option<usize> {
        self.tasks.iter().position(|task| task.task_id == id)
    }

    pub fn agent(&self, id: &str) -> Option<&Agent> {
        self.agents.iter().find(|agent| agent.agent_id == id)
    }

    pub fn name(&self, agent: &str) -> String {
        self.agent(agent)
            .map_or_else(|| agent.to_owned(), |agent| agent.name.clone())
    }

    pub fn children<'a>(&'a self, task: &'a str) -> impl Iterator<Item = &'a Task> {
        self.tasks
            .iter()
            .filter(move |one| one.parent_task_id.as_deref() == Some(task))
    }

    /// The task and all below it.
    fn below(&self, task: &str) -> Vec<String> {
        let mut all = vec![task.to_owned()];
        let mut i = 0;
        while i < all.len() {
            let children: Vec<String> = self.children(&all[i]).map(|one| one.task_id.clone()).collect();
            all.extend(children);
            i += 1;
        }
        all
    }

    /// "JARVIS › Research & Intelligence Agent › GitHub Research Agent"
    fn path(&self, agent: &str) -> String {
        let mut names = Vec::new();
        let mut now = self.agent(agent);
        while let Some(agent) = now {
            names.insert(0, agent.name.as_str());
            now = agent.parent_agent_id.as_deref().and_then(|id| self.agent(id));
        }
        names.join(" › ")
    }

    /// The specialist who has it: the first one below JARVIS.
    pub fn specialist(&self) -> &'static str {
        self.tasks.get(1).map_or(JARVIS, |task| task.role)
    }

    /// The next free in all that is left to a task: its own purse and those above it.
    pub(crate) fn left(&self, task: &str) -> Spent {
        let mut left: Option<Spent> = None;
        let mut now = self.at(task);
        while let Some(i) = now {
            let live = &self.live[i];
            let mut own = live.limit;
            for purse in Purse::ALL {
                *own.of_mut(purse) = own.of(purse).saturating_sub(live.used.of(purse));
            }
            left = Some(left.map_or(own, |left| left.least(&own)));
            now = self.tasks[i].parent_task_id.as_deref().and_then(|id| self.at(id));
        }
        left.unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counters {
    pub created: u64,
    pub completed: u64,
    pub failed: u64,
    pub cancelled: u64,
    pub timed_out: u64,
    pub rejected: u64,
}

#[derive(Default)]
struct All {
    runs: Vec<Run>,
    helpers: u64,
    counters: Counters,
    recent: VecDeque<Event>,
}

pub struct Crew {
    pub limits: Limits,
    pub settings: Settings,
    providers: Providers,
    /// Given when all of them are there: three are the crew's own.
    tools: OnceLock<Arc<dyn Hands>>,
    models: Arc<dyn Models>,
    pub(crate) now: Time,
    /// `data/agents`. `None`: nothing is kept.
    folder: Option<PathBuf>,
    places: Arc<Places>,
    questions: Arc<Places>,
    all: Mutex<All>,
    events: broadcast::Sender<Event>,
    me: Weak<Crew>,
}

impl Crew {
    /// `data`: JARVIS's data folder.
    pub fn new(settings: Settings, models: Arc<dyn Models>, data: &Path, now: Time) -> Arc<Self> {
        let (limits, warnings) = Limits::of(&settings);
        for warning in warnings {
            tracing::warn!("the agents: {warning}");
        }
        let is_kept = settings.raw("JARVIS_AGENT_ARCHIVE") != Some("0");
        Arc::new_cyclic(|me| Self {
            places: Places::new(limits.max_concurrent_agents),
            questions: Places::new(limits.max_concurrent_llm_calls),
            limits,
            providers: Providers::of(&settings),
            settings,
            tools: OnceLock::new(),
            models,
            now,
            folder: is_kept.then(|| data.join("agents")),
            all: Mutex::default(),
            events: broadcast::channel(1_024).0,
            me: me.clone(),
        })
    }

    /// The tools it works with. Until they are there nobody can begin.
    pub fn equip(&self, tools: Arc<dyn Hands>) {
        let _ = self.tools.set(tools);
    }

    pub(crate) fn tools(&self) -> &Arc<dyn Hands> {
        let Some(tools) = self.tools.get() else {
            unreachable!("nobody begins without the tools")
        };
        tools
    }

    fn all(&self) -> MutexGuard<'_, All> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn listen(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    /// Looks at one of the owner's tasks.
    pub fn look<T>(&self, root: &str, at: impl FnOnce(&Run) -> T) -> Option<T> {
        self.all().runs.iter().find(|run| run.id == root).map(at)
    }

    /// Looks at all of them, the newest last.
    pub fn look_at_all<T>(&self, at: impl FnOnce(&[Run]) -> T) -> T {
        at(&self.all().runs)
    }

    pub fn counters(&self) -> Counters {
        self.all().counters
    }

    /// The last ones, the newest last.
    pub fn recent(&self, most: usize) -> Vec<Event> {
        let all = self.all();
        let skip = all.recent.len().saturating_sub(most);
        all.recent.iter().skip(skip).cloned().collect()
    }

    /// Places taken, places there are and who waits: at work, and at the models.
    pub fn places(&self) -> [(usize, usize, usize); 2] {
        [&self.places, &self.questions].map(|places| {
            let (taken, waiting) = places.now();
            (taken, places.all, waiting)
        })
    }

    pub(crate) fn routes(&self) -> Routes<'_> {
        Routes {
            settings: &self.settings,
            providers: &self.providers,
        }
    }

    /// The model agents ask when the owner chose none for them.
    pub(crate) fn usual_model(&self) -> &str {
        self.settings.text("JARVIS_AGENT_MODEL").unwrap_or(&self.providers.fast)
    }

    /// The specialist whose own model must answer for all below it. Who made
    /// whom decides this, and never what a task says.
    pub(crate) fn strict(&self, root: &str) -> Option<&'static str> {
        let specialist = self.look(root, Run::specialist)?;
        let route = self.routes().of(Category::Planning, Some(specialist));
        route.strict.then_some(specialist)
    }

    pub(crate) fn is_checking(&self, root: &str) -> bool {
        self.look(root, Run::specialist) == Some(CHECKING)
    }

    // ── What happens ─────────────────────────────────────────────────────────

    fn tell(&self, all: &mut All, root: &str, task: Option<&str>, kind: &'static str, data: Value) {
        let Some(run) = all.runs.iter_mut().find(|run| run.id == root) else {
            return;
        };
        run.seq += 1;
        let of = task.and_then(|task| run.task(task));
        let event = Event {
            id: random(16),
            seq: run.seq,
            kind,
            at: (self.now)(),
            root_task_id: root.to_owned(),
            task_id: task.map(str::to_owned),
            agent_id: of.map(|task| task.agent_id.clone()),
            parent_agent_id: of.and_then(|task| task.parent_agent_id.clone()),
            data,
        };
        if matches!(
            kind,
            "FINDING_DISCOVERED" | "RESULT_AVAILABLE" | "CONFLICT_DETECTED" | "CONFLICT_RESOLVED"
        ) {
            run.news.send_modify(|n| *n += 1);
        }
        all.recent.push_back(event.clone());
        if all.recent.len() > RECENT {
            all.recent.pop_front();
        }
        let _ = self.events.send(event);
    }

    pub(crate) fn say(&self, root: &str, task: &str, kind: &'static str, data: Value) {
        self.tell(&mut self.all(), root, Some(task), kind, data);
    }

    fn change(&self, all: &mut All, root: &str, task: &str, to: State) {
        let now = (self.now)();
        let Some(run) = all.runs.iter_mut().find(|run| run.id == root) else {
            return;
        };
        let Some(i) = run.at(task) else { return };
        let one = &mut run.tasks[i];
        let from = one.status;
        if from == to || from.is_over() {
            return;
        }
        one.status = to;
        run.live[i].seen = Instant::now();
        if to == State::Running && one.started_at.is_none() {
            one.started_at = Some(now);
        }
        if to.is_over() {
            one.completed_at = Some(now);
        }
        self.tell(
            all,
            root,
            Some(task),
            "AGENT_STATE_CHANGED",
            json!({"from": from, "to": to}),
        );
    }

    // ── The owner's tasks ────────────────────────────────────────────────────

    /// Gives a task to a specialist, and does not wait for it.
    ///
    /// # Errors
    /// There are too many already, or there is no such specialist.
    pub fn begin(&self, order: Order) -> Result<Begun, Refused> {
        let Some(tools) = self.tools.get() else {
            return Err(Refused {
                code: "NOT_READY",
                reasons: vec!["JARVIS is still starting".into()],
            });
        };
        let mut all = self.all();
        let active = all.runs.iter().filter(|run| run.ended.is_none()).count();
        if active >= self.limits.max_root_tasks {
            let most = self.limits.max_root_tasks;
            let why = format!("{active} delegated tasks are already running (JARVIS_AGENT_MAX_ROOT_TASKS={most})");
            return Err(Refused {
                code: "ROOT_LIMIT",
                reasons: vec![why],
            });
        }
        let specialist = role(&order.specialist).filter(|role| role.permanent);
        let Some(specialist) = specialist else {
            let why = format!("\"{}\" is not one of JARVIS's specialists", order.specialist);
            return Err(Refused {
                code: "NOT_A_SPECIALIST",
                reasons: vec![why],
            });
        };
        let id = task_name();
        let within = order
            .within
            .unwrap_or(self.limits.lifetime())
            .min(self.limits.lifetime());
        let at = (self.now)();
        let budget = order.budget.unwrap_or(self.limits.root_budget);
        let live = Live {
            stop: Stop::new(),
            place: None,
            done: watch::channel(None).0,
            begun: Instant::now(),
            until: Instant::now() + within,
            seen: Instant::now(),
            limit: budget.least(&self.limits.root_budget),
            used: Spent::default(),
            wanted: Wanted::default(),
        };
        let task = Task {
            task_id: id.clone(),
            parent_task_id: None,
            root_task_id: id.clone(),
            agent_id: JARVIS.into(),
            parent_agent_id: None,
            role: JARVIS,
            description: order.request.clone(),
            input: Map::new(),
            status: State::Created,
            created_at: at,
            started_at: None,
            completed_at: None,
            priority: order.priority.unwrap_or(5).clamp(1, 10),
            dependencies: Vec::new(),
            result: None,
            cancellation: Cancelled::default(),
            deadline: at + i64::try_from(within.as_millis()).unwrap_or(i64::MAX),
            depth: 0,
            retry_of: None,
            reason: "user request".into(),
            progress: None,
        };
        let jarvis = Agent {
            agent_id: JARVIS.into(),
            role: JARVIS,
            name: "JARVIS".into(),
            permissions: scope::of_jarvis(&**tools),
            parent_agent_id: None,
            depth: 0,
            permanent: true,
            created_at: at,
            ended_at: None,
            usage: Spent::default(),
        };
        all.runs.push(Run {
            id: id.clone(),
            request: order.request.clone(),
            source: order.source,
            caller: order.caller,
            goal: order.goal,
            started: at,
            ended: None,
            state: State::Running,
            tasks: vec![task],
            agents: vec![jarvis],
            board: Board::default(),
            answer: None,
            is_check: order.input.contains_key("verify"),
            live: vec![live],
            seq: 0,
            news: watch::channel(0).0,
        });
        let said = json!({"description": order.request, "role": JARVIS});
        self.tell(&mut all, &id, Some(&id), "TASK_CREATED", said);
        self.change(&mut all, &id, &id, State::Starting);
        self.change(&mut all, &id, &id, State::Running);
        self.tell(&mut all, &id, Some(&id), "TASK_STARTED", json!({}));

        let wanted = Wanted {
            role: specialist.role,
            description: order.task.unwrap_or(order.request),
            input: order.input,
            priority: order.priority,
            reason: format!("JARVIS delegated the request to the {}", specialist.name),
            ..Wanted::default()
        };
        let helper = match self.make(&mut all, &id, &id, wanted) {
            Ok(helper) => helper,
            Err(refused) => {
                self.change(&mut all, &id, &id, State::Failed);
                let why = json!({"error": refused.to_string()});
                self.tell(&mut all, &id, Some(&id), "TASK_FAILED", why);
                if let Some(run) = all.runs.last_mut() {
                    (run.state, run.ended) = (State::Failed, Some((self.now)()));
                }
                return Err(refused);
            }
        };
        self.change(&mut all, &id, &id, State::Waiting);
        drop(all);
        let (tell, answer) = watch::channel(None);
        let task = helper.task.clone();
        if let Some(me) = self.me.upgrade() {
            let root = id.clone();
            tokio::spawn(async move {
                me.keep(&root).await;
                let answer = me.end(&root, &helper).await;
                me.keep(&root).await;
                let _ = tell.send(Some(answer));
            });
        }
        Ok(Begun { root: id, task, answer })
    }

    /// Stops a task and all below it. `false`: it is over already.
    pub fn stop(&self, task: &str, why: &str, by: StoppedBy) -> bool {
        self.stop_in(&mut self.all(), task, why, by)
    }

    fn stop_in(&self, all: &mut All, task: &str, why: &str, by: StoppedBy) -> bool {
        for run in &mut all.runs {
            let Some(i) = run.at(task) else { continue };
            if run.tasks[i].status.is_over() {
                return false;
            }
            if !run.tasks[i].cancellation.requested {
                run.tasks[i].cancellation = Cancelled {
                    requested: true,
                    reason: why.to_owned(),
                    by: Some(by),
                    at: Some((self.now)()),
                };
            }
            run.live[i].stop.stop(why);
            return true;
        }
        false
    }

    /// The end of JARVIS.
    pub fn stop_all(&self) -> usize {
        let open = |run: &&Run| run.ended.is_none();
        let roots: Vec<String> = self.look_at_all(|runs| runs.iter().filter(open).map(|run| run.id.clone()).collect());
        let why = "JARVIS is shutting down";
        roots
            .iter()
            .filter(|root| self.stop(root, why, StoppedBy::Shutdown))
            .count()
    }

    /// Waits for the specialist, and makes the answer.
    async fn end(&self, root: &str, helper: &Helper) -> Arc<Answer> {
        let until = self
            .all()
            .runs
            .iter()
            .find(|run| run.id == root)
            .map(|run| run.live[0].until);
        let until = until.unwrap_or_else(Instant::now);
        let begun = Instant::now();
        let done = tokio::select! {
            biased;
            done = helper.done() => done,
            () = tokio::time::sleep_until(until) => {
                let why = format!("deadline passed after {} s", begun.elapsed().as_secs_f64().round());
                self.stop(root, &why, StoppedBy::Timeout);
                helper.done().await
            }
        };
        // Whoever still works for it is stopped and waited for.
        let mut others = Vec::new();
        {
            let mut all = self.all();
            let open: Vec<String> = all
                .runs
                .iter()
                .filter(|run| run.id == root)
                .flat_map(|run| &run.tasks)
                .filter(|task| task.task_id != root && !task.status.is_over())
                .map(|task| task.task_id.clone())
                .collect();
            for task in open {
                self.stop_in(&mut all, &task, "root task finished", StoppedBy::Parent);
            }
            if let Some(run) = all.runs.iter().find(|run| run.id == root) {
                others.extend(run.live.iter().skip(1).map(|live| live.done.subscribe()));
            }
        }
        let settle = async {
            for mut other in others {
                let _ = other.wait_for(Option::is_some).await;
            }
        };
        let _ = tokio::time::timeout(TO_SETTLE, settle).await;

        let mut all = self.all();
        let now = (self.now)();
        let answer = {
            let Some(run) = all.runs.iter_mut().find(|run| run.id == root) else {
                unreachable!("a task of the owner stays until it is over")
            };
            let stopped = &run.tasks[0].cancellation;
            let state = match stopped.by {
                Some(StoppedBy::Timeout | StoppedBy::Idle) => State::TimedOut,
                Some(_) => State::Cancelled,
                None => done.status,
            };
            let mut limitations = done.limitations.clone();
            if stopped.requested {
                limitations.push(format!("Stopped: {}", stopped.reason));
            }
            let board = &run.board;
            for one in board.conflicts.iter().filter(|one| one.status != Settled::Resolved) {
                limitations.push(format!(
                    "Unresolved: sources disagree on {} {}.",
                    one.subject, one.attribute
                ));
            }
            let findings = if done.findings.is_empty() {
                board.findings.clone()
            } else {
                done.findings.clone()
            };
            let sources = if done.sources.is_empty() {
                sources_of(board, &findings)
            } else {
                done.sources.clone()
            };
            let next = done.data.get("recommendedNextActions").and_then(Value::as_array);
            let next = next.into_iter().flatten().filter_map(Value::as_str);
            let answer = Arc::new(Answer {
                root_task_id: root.to_owned(),
                status: state,
                answer: board
                    .answer
                    .as_ref()
                    .map(|(text, _)| text.clone())
                    .filter(|text| !text.is_empty())
                    .unwrap_or_else(|| done.summary.clone()),
                findings,
                sources,
                confidence: if state == State::Completed {
                    done.confidence
                } else {
                    done.confidence.min(0.4)
                },
                conflicts: board.conflicts.clone(),
                limitations,
                recommended_next_actions: next.map(str::to_owned).collect(),
                duration_ms: millis(run.live[0].begun),
                specialist: done,
            });
            run.answer = Some(answer.clone());
            run.tasks[0].result = Some(Arc::new(Done {
                task_id: root.to_owned(),
                agent_id: JARVIS.into(),
                role: JARVIS,
                status: state,
                summary: answer.answer.clone(),
                usage: run.live[0].used,
                duration_ms: answer.duration_ms,
                ..Done::clone(&answer.specialist)
            }));
            run.state = state;
            run.ended = Some(now);
            answer
        };
        self.change(&mut all, root, root, answer.status);
        count(&mut all.counters, answer.status);
        let said = json!({
            "summary": jarvis_base::text::first(&answer.answer, 300), "confidence": answer.confidence,
        });
        self.tell(&mut all, root, Some(root), answer.status.event(), said);
        let over = all.runs.iter().filter(|run| run.ended.is_some()).count();
        for _ in KEPT..over {
            let oldest = all.runs.iter().filter_map(|run| run.ended).min();
            if let Some(i) = all.runs.iter().position(|run| run.ended == oldest) {
                all.runs.remove(i);
            }
        }
        answer
    }

    // ── A helper ─────────────────────────────────────────────────────────────

    /// Makes a helper for the one who has `task`, and starts it.
    ///
    /// # Errors
    /// It may not be, with every reason.
    pub(crate) fn help(&self, root: &str, task: &str, wanted: Wanted) -> Result<Helper, Refused> {
        self.make(&mut self.all(), root, task, wanted)
    }

    /// The wish a helper was made for.
    pub(crate) fn wanted(&self, root: &str, task: &str) -> Option<Wanted> {
        self.look(root, |run| Some(run.live[run.at(task)?].wanted.clone()))?
    }

    #[allow(clippy::too_many_lines, reason = "one check after the other, and then the helper")]
    fn make(&self, all: &mut All, root: &str, parent: &str, wanted: Wanted) -> Result<Helper, Refused> {
        let mut reasons: Vec<(&'static str, String)> = Vec::new();
        let role = role(wanted.role);
        let of_agent = |all: &All, id: &str| {
            let tasks = all.runs.iter().flat_map(|run| &run.tasks);
            tasks
                .filter(|task| task.parent_agent_id.as_deref() == Some(id) && !task.status.is_over())
                .count()
        };
        let at_work = |task: &&Task| task.depth > 1 && !task.status.is_over();
        let helpers = all.runs.iter().flat_map(|run| &run.tasks).filter(at_work).count();
        let Some(run) = all.runs.iter().find(|run| run.id == root) else {
            return Err(Refused {
                code: "INVALID_PARENT",
                reasons: vec!["the parent agent or task does not exist".into()],
            });
        };
        let (Some(at), Some(role)) = (run.at(parent), role) else {
            return Err(Refused {
                code: "UNKNOWN_ROLE",
                reasons: vec![format!("No agent role \"{}\".", wanted.role)],
            });
        };
        let task = &run.tasks[at];
        let Some(agent) = run.agent(&task.agent_id) else {
            unreachable!("each task has its agent")
        };
        let limits = &self.limits;
        let by_jarvis = agent.agent_id == JARVIS;
        if task.status.is_over() || task.cancellation.requested || run.live[at].stop.is_stopped() {
            let how = if task.status.is_over() {
                task.status.name()
            } else {
                "being cancelled"
            };
            reasons.push(("PARENT_STOPPED", format!("the parent task is {how}")));
        }
        if by_jarvis != role.permanent {
            let why = if by_jarvis {
                format!("JARVIS delegates only to specialists, not \"{}\"", role.role)
            } else {
                format!("\"{}\" is a specialist; only JARVIS delegates to it", role.role)
            };
            reasons.push(("ROLE_NOT_ALLOWED", why));
        }
        let allowed = crate::roles::role(agent.role).map_or(&[][..], |role| role.allowed_child_roles);
        if !by_jarvis && !allowed.contains(&role.role) {
            let all = if allowed.is_empty() {
                "none".into()
            } else {
                allowed.join(", ")
            };
            let why = format!("{} may not create \"{}\" (allowed: {all})", agent.name, role.role);
            reasons.push(("ROLE_NOT_ALLOWED", why));
        }
        let depth = agent.depth + 1;
        if !agent.permissions.can_spawn || depth > limits.max_depth {
            let why = format!(
                "{} is at depth {}; the limit is {} (JARVIS_AGENT_MAX_DEPTH), so it must do the work itself",
                agent.name, agent.depth, limits.max_depth
            );
            reasons.push(("DEPTH_LIMIT", why));
        }
        if task.depth + 1 > limits.max_task_depth {
            let why = format!(
                "task depth {} is above {} (JARVIS_AGENT_MAX_TASK_DEPTH)",
                task.depth + 1,
                limits.max_task_depth
            );
            reasons.push(("TASK_DEPTH_LIMIT", why));
        }
        let active = of_agent(all, &agent.agent_id);
        if active >= limits.max_children_per_agent {
            let why = format!(
                "{} already has {active} active children (JARVIS_AGENT_MAX_CHILDREN={})",
                agent.name, limits.max_children_per_agent
            );
            reasons.push(("CHILD_LIMIT", why));
        }
        if !role.permanent && helpers >= limits.max_active_agents {
            let why = format!(
                "{helpers} agents are active (JARVIS_AGENT_MAX_ACTIVE={})",
                limits.max_active_agents
            );
            reasons.push(("ACTIVE_LIMIT", why));
        }
        let wish = scope::Wish::default();
        let deeper = depth < limits.max_depth;
        let (permissions, _) =
            scope::for_helper(&agent.permissions, &role.scope(), None, &wish, deeper, &**self.tools());
        if !by_jarvis && alike(&wanted.description, &task.description) >= WHOLE_TASK {
            let why = "the child task is the parent's whole task; the parent must split it or do it";
            reasons.push(("DELEGATES_WHOLE_TASK", why.into()));
        }
        let mut attempts = 1;
        let mut before = wanted.retry_of.as_deref().and_then(|id| run.task(id));
        while let Some(one) = before {
            attempts += 1;
            before = one.retry_of.as_deref().and_then(|id| run.task(id));
        }
        if attempts - 1 > limits.max_retries {
            let why = format!(
                "this would be attempt {attempts}; JARVIS_AGENT_MAX_RETRIES={}",
                limits.max_retries
            );
            reasons.push(("RETRY_LIMIT", why));
        }
        let until = (Instant::now() + limits.for_a_task()).min(run.live[at].until);
        if until <= Instant::now() {
            reasons.push(("DEADLINE_PASSED", "the deadline has already passed".into()));
        }
        let left = run.left(parent);
        if left.llm_calls == 0 && left.tool_calls == 0 {
            let why = "the parent has no model or tool calls left";
            reasons.push(("BUDGET_EXHAUSTED", why.into()));
        }
        for one in wanted.dependencies.iter().filter(|id| run.task(id).is_none()) {
            let why = format!("dependency {one} is not a task of this root");
            reasons.push(("BAD_DEPENDENCY", why));
        }
        let (task_depth, stop) = (task.depth + 1, run.live[at].stop.child());
        let parent_agent = agent.agent_id.clone();
        if let Some((code, _)) = reasons.first() {
            let refused = Refused {
                code,
                reasons: reasons.iter().map(|(_, why)| why.clone()).collect(),
            };
            all.counters.rejected += 1;
            let said = json!({
                "code": refused.code, "reasons": refused.reasons, "childRole": role.role, "childTask": wanted.description,
            });
            self.decided(
                all,
                root,
                parent,
                &format!("REJECTED:{code}"),
                &refused.reasons,
                role.role,
            );
            self.tell(all, root, Some(parent), "SPAWN_REJECTED", said);
            return Err(refused);
        }

        // It may be.
        let now = (self.now)();
        let agent_id = if role.permanent {
            role.role.to_owned()
        } else {
            all.helpers += 1;
            format!("{}-{}", role.role, all.helpers)
        };
        let name = if wanted.name.is_empty() {
            role.name.to_owned()
        } else {
            wanted.name.clone()
        };
        let agent = Agent {
            agent_id: agent_id.clone(),
            role: role.role,
            name: name.clone(),
            permissions,
            parent_agent_id: Some(parent_agent.clone()),
            depth,
            permanent: role.permanent,
            created_at: now,
            ended_at: None,
            usage: Spent::default(),
        };
        let task_id = task_name();
        let to_go = until.saturating_duration_since(Instant::now()).as_millis();
        let task = Task {
            task_id: task_id.clone(),
            parent_task_id: Some(parent.to_owned()),
            root_task_id: root.to_owned(),
            agent_id: agent_id.clone(),
            parent_agent_id: Some(parent_agent.clone()),
            role: role.role,
            description: wanted.description.clone(),
            input: wanted.input.clone(),
            status: State::Created,
            created_at: now,
            started_at: None,
            completed_at: None,
            priority: wanted.priority.unwrap_or(5).clamp(1, 10),
            dependencies: wanted.dependencies.clone(),
            result: None,
            cancellation: Cancelled::default(),
            deadline: now + i64::try_from(to_go).unwrap_or(i64::MAX),
            depth: task_depth,
            retry_of: wanted.retry_of.clone(),
            reason: wanted.reason.clone(),
            progress: None,
        };
        let (tell, done) = watch::channel(None);
        let helper = Helper {
            task: task_id.clone(),
            agent: agent_id,
            role: role.role,
            name,
            done,
        };
        let made = json!({
            "role": role.role, "name": agent.name, "depth": agent.depth, "reason": task.reason,
            "tools": agent.permissions.tools, "maxRisk": agent.permissions.max_risk,
            "canSpawn": agent.permissions.can_spawn,
        });
        let created = json!({
            "description": task.description, "role": role.role, "dependencies": task.dependencies,
            "reason": task.reason, "priority": task.priority, "deadline": task.deadline,
        });
        let reason = task.reason.clone();
        let live = Live {
            stop,
            place: None,
            done: tell,
            begun: Instant::now(),
            until,
            seen: Instant::now(),
            limit: left,
            used: Spent::default(),
            wanted,
        };
        if let Some(run) = all.runs.iter_mut().find(|run| run.id == root) {
            run.agents.push(agent);
            run.tasks.push(task);
            run.live.push(live);
        }
        all.counters.created += 1;
        if !role.permanent {
            self.tell(all, root, Some(&task_id), "AGENT_CREATED", made);
        }
        self.tell(all, root, Some(&task_id), "TASK_CREATED", created);
        self.change(all, root, &task_id, State::Validating);
        let said = json!({"role": role.role, "agentName": helper.name});
        self.tell(all, root, Some(&task_id), "TASK_ASSIGNED", said);
        self.decided(all, root, parent, "SPAWN", &[reason], role.role);
        if let Some(me) = self.me.upgrade() {
            let root = root.to_owned();
            tokio::spawn(async move { me.work(root, task_id, role).await });
        }
        Ok(helper)
    }

    fn decided(&self, all: &mut All, root: &str, task: &str, what: &str, reasons: &[String], role: &str) {
        let at = (self.now)();
        if let Some(run) = all.runs.iter_mut().find(|run| run.id == root) {
            let said = json!({"at": at, "taskId": task, "decision": what, "reasons": reasons, "childRole": role});
            run.board.decisions.push(said);
        }
    }

    // ── The work of one task ─────────────────────────────────────────────────

    async fn work(self: Arc<Self>, root: String, task: String, role: &'static Role) {
        let job = Job {
            crew: self.clone(),
            root: root.clone(),
            task: task.clone(),
            role,
        };
        let mut work = tokio::spawn(async move {
            let before = job.crew.before(&job).await?;
            job.do_it(before).await
        });
        let ended = tokio::select! {
            biased;
            ended = &mut work => Ok(ended),
            by = self.stopped(&root, &task) => {
                work.abort();
                let _ = work.await;
                Err(by)
            }
        };
        let (state, made, failure, truncated) = match ended {
            Ok(Ok(Ok(made))) => (State::Completed, Some(made), None, false),
            Ok(Ok(Err(trouble))) => {
                let is_spent = matches!(trouble, Trouble::Spent { .. });
                (State::Failed, None, Some(trouble.failure()), is_spent)
            }
            Ok(Err(crash)) => {
                tracing::error!("the {} broke: {crash}", role.name);
                let trouble = Trouble::Other("a mistake in the program stopped it".into());
                (State::Failed, None, Some(trouble.failure()), false)
            }
            Err((by, why)) => {
                let (state, code) = match by {
                    StoppedBy::Timeout => (State::TimedOut, "TIMEOUT"),
                    StoppedBy::Idle => (State::TimedOut, "STALLED"),
                    _ => (State::Cancelled, "CANCELLED"),
                };
                let failure = Failure {
                    code: code.into(),
                    message: why,
                    budget: None,
                    causes: Vec::new(),
                };
                (state, None, Some(failure), true)
            }
        };
        self.finish(&root, &task, state, made, failure, truncated);
    }

    /// What has to be before the work: the tasks it needs, and a place.
    async fn before(&self, job: &Job) -> Result<Vec<Arc<Done>>, Trouble> {
        let (root, task) = (job.root.as_str(), job.task.as_str());
        self.change(&mut self.all(), root, task, State::Starting);
        let needs = self.look(root, |run| {
            let needs = run.task(task).map(|task| task.dependencies.clone()).unwrap_or_default();
            let waits: Vec<_> = needs
                .iter()
                .filter_map(|id| run.at(id))
                .map(|i| run.live[i].done.subscribe())
                .collect();
            (needs, waits)
        });
        let (needs, waits) = needs.unwrap_or_default();
        if !needs.is_empty() {
            self.say(root, task, "TASK_BLOCKED", json!({ "waitingFor": needs }));
        }
        let mut before = Vec::new();
        for wait in waits {
            let done = come(wait).await;
            if !done.is_good() {
                return Err(Trouble::Carried(Failure {
                    code: "DEPENDENCY_FAILED".into(),
                    message: format!("Task {} it depends on ended {}.", done.task_id, done.status.name()),
                    budget: None,
                    causes: Vec::new(),
                }));
            }
            before.push(done);
        }
        self.take_place(root, task).await;
        let mut all = self.all();
        self.change(&mut all, root, task, State::Running);
        let name = all.runs.iter().find(|run| run.id == root).and_then(|run| {
            let agent = &run.task(task)?.agent_id;
            Some(run.name(agent))
        });
        let said = json!({"role": job.role.role, "name": name});
        self.tell(&mut all, root, Some(task), "TASK_STARTED", said);
        Ok(before)
    }

    async fn take_place(&self, root: &str, task: &str) {
        let priority = self.look(root, |run| run.task(task).map(|task| task.priority));
        let place = self.places.take(priority.flatten().unwrap_or(5)).await;
        let mut all = self.all();
        if let Some(run) = all.runs.iter_mut().find(|run| run.id == root)
            && let Some(i) = run.at(task)
        {
            run.live[i].place = Some(place);
        }
    }

    /// Does `work` without a place, so that a helper can have it.
    pub(crate) async fn without_place<T>(&self, root: &str, task: &str, work: impl Future<Output = T>) -> T {
        let place = {
            let mut all = self.all();
            self.change(&mut all, root, task, State::Waiting);
            let run = all.runs.iter_mut().find(|run| run.id == root);
            run.and_then(|run| run.at(task).and_then(|i| run.live[i].place.take()))
        };
        drop(place);
        let done = work.await;
        self.take_place(root, task).await;
        self.change(&mut self.all(), root, task, State::Running);
        done
    }

    /// When the task is to end before it is done: by whom, and why.
    async fn stopped(&self, root: &str, task: &str) -> (StoppedBy, String) {
        let Some((stop, begun, until)) = self
            .look(root, |run| {
                let live = &run.live[run.at(task)?];
                Some((live.stop.clone(), live.begun, live.until))
            })
            .flatten()
        else {
            return std::future::pending().await;
        };
        let idle = self.limits.idle();
        loop {
            // Who waits for helpers is not idle.
            let seen = self.look(root, |run| {
                let i = run.at(task)?;
                (run.tasks[i].status == State::Running).then(|| run.live[i].seen)
            });
            let seen = seen.flatten().unwrap_or_else(Instant::now);
            tokio::select! {
                biased;
                () = stop.stopped() => {
                    let own = self.look(root, |run| run.task(task).map(|task| task.cancellation.clone())).flatten();
                    let own = own.unwrap_or_default();
                    return match own.by {
                        Some(by) => (by, own.reason),
                        None => (StoppedBy::Parent, "parent task stopped".into()),
                    };
                }
                () = tokio::time::sleep_until(until) => {
                    let why = format!("deadline passed after {} s", begun.elapsed().as_secs_f64().round());
                    self.say(root, task, "PROGRESS_UPDATE", json!({"note": "stopped: deadline passed"}));
                    self.stop(task, &why, StoppedBy::Timeout);
                    return (StoppedBy::Timeout, why);
                }
                () = tokio::time::sleep_until(seen + idle) => {
                    let is_idle = self.look(root, |run| {
                        let i = run.at(task)?;
                        Some(run.tasks[i].status == State::Running && run.live[i].seen.elapsed() >= idle)
                    });
                    if is_idle.flatten() == Some(true) {
                        let why = format!("no activity for {} s", idle.as_secs_f64().round());
                        self.say(root, task, "PROGRESS_UPDATE", json!({"note": "stopped: no progress"}));
                        self.stop(task, &why, StoppedBy::Idle);
                        return (StoppedBy::Idle, why);
                    }
                }
            }
        }
    }

    pub(crate) fn finish(
        &self,
        root: &str,
        task: &str,
        state: State,
        made: Option<Made>,
        failure: Option<Failure>,
        truncated: bool,
    ) {
        let mut all = self.all();
        let now = (self.now)();
        // Nobody works for one who is done.
        let children: Vec<String> = all
            .runs
            .iter()
            .filter(|run| run.id == root)
            .flat_map(|run| run.children(task))
            .filter(|child| !child.status.is_over())
            .map(|child| child.task_id.clone())
            .collect();
        for child in children {
            let (how, by) = match state {
                State::Completed => ("finished".into(), StoppedBy::Parent),
                State::Failed => ("failed".into(), StoppedBy::ParentFailed),
                other => (other.low(), StoppedBy::Parent),
            };
            self.stop_in(&mut all, &child, &format!("parent {how}"), by);
        }
        let Some(run) = all.runs.iter_mut().find(|run| run.id == root) else {
            return;
        };
        let Some(i) = run.at(task) else { return };
        let place = run.live[i].place.take();
        let is_good = made.is_some();
        let done = Arc::new(result(run, i, state, made, failure, truncated));
        run.tasks[i].result = Some(done.clone());
        let (permanent, name) = run
            .agent(&done.agent_id)
            .map_or((true, String::new()), |agent| (agent.permanent, agent.name.clone()));
        if let Some(agent) = run.agents.iter_mut().find(|agent| agent.agent_id == done.agent_id) {
            agent.ended_at = Some(now);
        }
        self.change(&mut all, root, task, state);
        count(&mut all.counters, state);
        if let Some(run) = all.runs.iter_mut().find(|run| run.id == root) {
            run.board.results.push(done.clone());
        }
        let said = json!({
            "status": state, "summary": done.summary, "confidence": done.confidence,
            "findings": done.findings.len(), "truncated": truncated,
        });
        self.tell(&mut all, root, Some(task), "RESULT_AVAILABLE", said);
        let mut said = json!({
            "summary": jarvis_base::text::first(&done.summary, 300), "confidence": done.confidence,
            "findings": done.findings.len(),
        });
        if !is_good {
            said["error"] = json!(done.error);
        }
        self.tell(&mut all, root, Some(task), state.event(), said);
        if !permanent {
            let said = json!({"status": state, "role": done.role, "name": name, "usage": done.usage});
            self.tell(&mut all, root, Some(task), "AGENT_STOPPED", said);
        }
        if let Some(run) = all.runs.iter().find(|run| run.id == root) {
            run.live[i].done.send_replace(Some(done));
        }
        drop(all);
        drop(place);
    }

    // ── What the work uses ───────────────────────────────────────────────────

    /// It is alive.
    pub(crate) fn touch(&self, root: &str, task: &str) {
        let mut all = self.all();
        if let Some(run) = all.runs.iter_mut().find(|run| run.id == root)
            && let Some(i) = run.at(task)
        {
            run.live[i].seen = Instant::now();
        }
    }

    /// Takes from the purse of a task and of all above it. `enforce`: not more than there is.
    fn charge(&self, root: &str, task: &str, purse: Purse, n: u64, enforce: bool) -> Result<(), Trouble> {
        let mut all = self.all();
        let Some(run) = all.runs.iter_mut().find(|run| run.id == root) else {
            return Ok(());
        };
        let mut chain = Vec::new();
        let mut now = run.at(task);
        while let Some(i) = now {
            let live = &run.live[i];
            if enforce && live.used.of(purse) + n > live.limit.of(purse) {
                let task = run.tasks[i].task_id.clone();
                return Err(Trouble::Spent { purse, task });
            }
            chain.push(i);
            now = run.tasks[i].parent_task_id.as_deref().and_then(|id| run.at(id));
        }
        for i in &chain {
            *run.live[*i].used.of_mut(purse) += n;
        }
        let agent = chain.first().map(|i| run.tasks[*i].agent_id.clone());
        if let Some(agent) = run.agents.iter_mut().find(|one| Some(&one.agent_id) == agent.as_ref()) {
            *agent.usage.of_mut(purse) += n;
        }
        run.live[chain.first().copied().unwrap_or_default()].seen = Instant::now();
        Ok(())
    }

    /// For whom a call is made.
    fn who(&self, root: &str, task: &str) -> Option<(Who, Scope, Stop, String)> {
        self.look(root, |run| {
            let i = run.at(task)?;
            let agent = run.agent(&run.tasks[i].agent_id)?;
            let who = Who {
                request: Some(run.request.clone()),
                source: Some(run.source),
                caller: run.caller.clone(),
                agent: Some(run.path(&agent.agent_id)),
                agent_ids: Some(AgentIds {
                    agent: agent.agent_id.clone(),
                    task: task.to_owned(),
                    root_task: root.to_owned(),
                }),
                goal: run.goal.clone(),
                ..Who::default()
            };
            let stop = run.live[i].stop.clone();
            Some((who, agent.permissions.clone(), stop, agent.agent_id.clone()))
        })?
    }

    pub(crate) fn scope(&self, root: &str, task: &str) -> Scope {
        self.who(root, task).map(|(_, scope, ..)| scope).unwrap_or_default()
    }

    /// A call through the registry, when it is in the agent's scope.
    pub(crate) async fn call(&self, root: &str, task: &str, tool: &str, args: Args) -> Result<Outcome, Trouble> {
        let Some((who, scope, stop, agent)) = self.who(root, task) else {
            return Err(Trouble::Other("the agent has no task".into()));
        };
        let judged = scope::may(&scope, tool, &args, || self.tools().risk(tool, &args, &who));
        if let Err((code, why)) = judged {
            let said = json!({"tool": tool, "action": args.get("action"), "code": code, "reason": why});
            self.say(root, task, "PERMISSION_DENIED", said);
            self.tools().refused(tool, 0, &format!("Agent {agent}: {why}"));
            return Ok(Outcome::no(tool, code, format!("Refused: {why}.")));
        }
        self.charge(root, task, Purse::ToolCalls, 1, true)?;
        // On its own, so that a call that is stopped can still put away its things.
        let (tools, name) = (self.tools().clone(), tool.to_owned());
        let call = tokio::spawn(async move { tools.execute(&name, &args, &who, &stop).await });
        let outcome = call.await.unwrap_or_else(|crash| {
            tracing::error!("the tool {tool} broke: {crash}");
            Outcome::no(tool, "TOOL_CRASHED", "The tool broke.")
        });
        self.touch(root, task);
        Ok(outcome)
    }

    /// A question to the model this agent uses.
    pub(crate) async fn ask(&self, root: &str, task: &str, role: &str, request: Request) -> Result<Reply, Trouble> {
        let (left, stop, priority) = self
            .look(root, |run| {
                let i = run.at(task)?;
                Some((run.left(task), run.live[i].stop.clone(), run.tasks[i].priority))
            })
            .flatten()
            .unwrap_or_default();
        if left.tokens == 0 {
            let task = task.to_owned();
            return Err(Trouble::Spent {
                purse: Purse::Tokens,
                task,
            });
        }
        self.charge(root, task, Purse::LlmCalls, 1, true)?;
        let request = Request {
            model: Some(self.usual_model().to_owned()),
            temperature: Some(0.2),
            category: Some(Category::Planning),
            agent: Some(role.to_owned()),
            route_as: self.strict(root).filter(|strict| *strict != role).map(str::to_owned),
            background: true,
            stop,
            ..request
        };
        let reply = {
            let _place = self.questions.take(priority).await;
            self.models.ask(request).await.map_err(Trouble::Model)?
        };
        // What is not counted is not known, and not nothing.
        if let Some(tokens) = reply.usage.and_then(|usage| usage.total_tokens) {
            self.charge(root, task, Purse::Tokens, tokens, false)?;
        }
        self.touch(root, task);
        Ok(reply)
    }

    /// Writes on the board, and tells what is new.
    pub(crate) fn write<T>(
        &self,
        root: &str,
        task: &str,
        write: impl FnOnce(&mut Board, &By) -> (T, Vec<(&'static str, Value)>),
    ) -> Option<T> {
        let mut all = self.all();
        let at = (self.now)();
        let run = all.runs.iter_mut().find(|run| run.id == root)?;
        let i = run.at(task)?;
        run.live[i].seen = Instant::now();
        let by = By {
            agent: run.tasks[i].agent_id.clone(),
            task: task.to_owned(),
            at,
        };
        let (written, told) = write(&mut run.board, &by);
        for (kind, data) in told {
            self.tell(&mut all, root, Some(task), kind, data);
        }
        Some(written)
    }

    pub(crate) fn progress(&self, root: &str, task: &str, note: &str) {
        let mut all = self.all();
        let at = (self.now)();
        if let Some(run) = all.runs.iter_mut().find(|run| run.id == root)
            && let Some(i) = run.at(task)
        {
            run.tasks[i].progress = Some(Progress { note: note.into(), at });
            run.live[i].seen = Instant::now();
        }
        self.tell(&mut all, root, Some(task), "PROGRESS_UPDATE", json!({ "note": note }));
    }

    /// Until something new stands on the board after `seen`.
    pub(crate) fn news(&self, root: &str) -> Option<watch::Receiver<u64>> {
        self.look(root, |run| run.news.subscribe())
    }

    pub(crate) fn left(&self, root: &str, task: &str) -> Spent {
        self.look(root, |run| run.left(task)).unwrap_or_default()
    }

    /// Helpers at work now, for everybody.
    pub(crate) fn helpers(&self) -> usize {
        self.look_at_all(|runs| {
            let tasks = runs.iter().flat_map(|run| &run.tasks);
            tasks.filter(|task| task.depth > 1 && !task.status.is_over()).count()
        })
    }

    // ── On the disk ──────────────────────────────────────────────────────────

    /// Writes down how a task of the owner is, for after a restart and for the goals.
    async fn keep(&self, root: &str) {
        let Some(folder) = self.folder.clone() else { return };
        let kept = self.look(root, |run| {
            let state = if run.ended.is_some() {
                run.state.name()
            } else {
                "RUNNING"
            };
            json!({
                "rootTaskId": run.id, "request": run.request, "source": run.source,
                "goal": run.goal.as_ref().map(|goal| json!({"goalId": goal.id, "goalTaskId": goal.task, "title": goal.title})),
                "status": state, "startedAt": run.started, "endedAt": run.ended, "tasks": run.tasks,
                "agents": run.agents, "workspace": run.board.kept(&run.id, &run.request, run.started),
                "result": run.answer,
            })
        });
        let Some(kept) = kept else { return };
        let file = folder.join(format!("{root}.json"));
        let written = tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&folder)?;
            write(&file, &serde_json::to_vec_pretty(&kept)?)
        });
        if let Ok(Err(why)) = written.await {
            tracing::warn!("what the agents did in {root} could not be kept: {why}");
        }
    }

    /// At the start: what was cut off by the end of JARVIS is marked and not begun again.
    pub fn mark_cut_off(&self) -> Vec<String> {
        let Some(folder) = &self.folder else {
            return Vec::new();
        };
        let mut marked = Vec::new();
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let file = entry.path();
            // A damaged one is left as it is.
            let Some(mut kept) = std::fs::read(&file)
                .ok()
                .and_then(|text| serde_json::from_slice::<Value>(&text).ok())
            else {
                continue;
            };
            let root = kept["rootTaskId"].as_str().unwrap_or_default().to_owned();
            if kept["status"] != "RUNNING" || self.look(&root, |_| ()).is_some() {
                continue;
            }
            kept["status"] = "INTERRUPTED".into();
            kept["interruptedNote"] =
                "JARVIS stopped while this task was running. It was not restarted; check partial work.".into();
            let text = serde_json::to_vec_pretty(&kept).unwrap_or_default();
            if write(&file, &text).is_ok() {
                marked.push(root);
            }
        }
        marked
    }

    /// What its clock says, in milliseconds since 1970.
    pub fn time(&self) -> i64 {
        (self.now)()
    }

    /// `data/agents`
    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }
}

/// All or nothing.
fn write(file: &Path, text: &[u8]) -> std::io::Result<()> {
    let new = file.with_extension("json.new");
    std::fs::write(&new, text)?;
    std::fs::rename(new, file)
}

fn count(counters: &mut Counters, state: State) {
    match state {
        State::Completed => counters.completed += 1,
        State::Cancelled => counters.cancelled += 1,
        State::TimedOut => counters.timed_out += 1,
        _ => counters.failed += 1,
    }
}

fn millis(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn task_name() -> String {
    let hex = random(32);
    format!(
        "task-{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

fn sources_of(board: &Board, findings: &[Finding]) -> Vec<Source> {
    let used = |source: &&Source| findings.iter().any(|finding| finding.source_ids.contains(&source.id));
    board.sources.iter().filter(used).cloned().collect()
}

/// What the task at `i` came to. Its findings are its own and those of all below it.
fn result(run: &Run, i: usize, state: State, made: Option<Made>, failure: Option<Failure>, truncated: bool) -> Done {
    let task = &run.tasks[i];
    let below = run.below(&task.task_id);
    let findings: Vec<Finding> = run
        .board
        .findings
        .iter()
        .filter(|one| below.contains(&one.task_id))
        .cloned()
        .collect();
    let sources = sources_of(&run.board, &findings);
    let mut limitations = made.as_ref().map(|made| made.limitations.clone()).unwrap_or_default();
    if let Some(failure) = failure.as_ref().filter(|_| truncated) {
        limitations.push(format!(
            "Stopped early ({}): {}. Findings so far are included.",
            failure.code,
            failure.message.trim_end_matches('.')
        ));
    }
    #[allow(clippy::cast_precision_loss)]
    let partly = findings.iter().fold(0.0, |sum, one| sum + one.confidence) / findings.len().max(1) as f64 * 0.5;
    let summary = match (&made, &failure) {
        (Some(made), _) => made.summary.clone(),
        (None, Some(failure)) => {
            let so_far = if findings.is_empty() {
                String::new()
            } else {
                format!(" ({} finding(s) so far)", findings.len())
            };
            let name = run.name(&task.agent_id);
            format!("{name} {}: {}{so_far}", state.low().replace('_', " "), failure.message)
        }
        _ => String::new(),
    };
    let mut data = made.as_ref().map(|made| made.data.clone()).unwrap_or_default();
    data.insert("taskDescription".into(), task.description.clone().into());
    Done {
        task_id: task.task_id.clone(),
        agent_id: task.agent_id.clone(),
        role: task.role,
        status: state,
        summary,
        confidence: made.map_or(partly, |made| held(made.confidence)),
        findings,
        sources,
        limitations,
        data,
        truncated,
        error: failure,
        usage: run.live[i].used,
        duration_ms: millis(run.live[i].begun),
    }
}
