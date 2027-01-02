//! One picture of now (`core/worldState.ts`, `nowPicture.ts`, `scene.ts`): the
//! PC, its windows and tabs, servers and projects, the owner, the open goals and
//! the task at hand, each with the time it was seen. A part is read only when a
//! question is about it and what is known is too old; nothing asks by itself. The
//! model gets a short text of it, as data. Nothing here goes into the memory.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use jarvis_base::hits;
use jarvis_base::secrets::{redact, redact_value};
use jarvis_base::text::{first, length};
use jarvis_mind::facts::{Picture, Standing};
use serde::Serialize;
use serde_json::Value;

use crate::Time;
use crate::heal::Later;
use crate::place::one_line;

const MOST: usize = 600;

/// The parts that are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Browser,
    Development,
    Apps,
    /// The owner, and the program in front.
    You,
    Goals,
    System,
}

impl Part {
    pub fn name(self) -> &'static str {
        match self {
            Self::Browser => "browser",
            Self::Development => "development",
            Self::Apps => "apps",
            Self::You => "you",
            Self::Goals => "goals",
            Self::System => "system",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        let all = [
            Self::Browser,
            Self::Development,
            Self::Apps,
            Self::You,
            Self::Goals,
            Self::System,
        ];
        all.into_iter().find(|part| part.name() == name)
    }

    /// So long it may be used without a new look, in milliseconds. 0: it is read each time.
    fn lasts(self) -> i64 {
        match self {
            Self::System => 5 * 60_000,
            Self::Apps | Self::Browser => 30_000,
            Self::Development => 60_000,
            Self::You | Self::Goals => 0,
        }
    }

    /// The parts a question is about, from its words.
    pub fn of(question: &str) -> Vec<Self> {
        let t = question.to_lowercase();
        let mut parts = Vec::new();
        if hits!(r"\b(browser|tab|tabs|page|website|site|chrome|url)\b", &t) {
            parts.push(Self::Browser);
        }
        if hits!(
            r"\b(running|server|servers|port|ports|backend|frontend|localhost|git|branch|commit|repo|repository|project)\b",
            &t
        ) {
            parts.push(Self::Development);
        }
        if hits!(r"\b(app|apps|application|window|windows|open|focused|active)\b", &t) {
            parts.push(Self::Apps);
        }
        // The name of the program in front goes to a model only for a question like these.
        if hits!(
            r"\bwhat(?: am|'m) i (?:doing|working on|looking at|watching|playing|using|busy with)\b|\bwhat(?:'s| is) (?:going on|happening|in front|on my screen)\b|\b(?:what|which|what's|tell me)\b.*\b(?:on|at|in) (?:my|the|this) (?:screen|display|monitor|desktop)\b|\b(?:this|which|what) (?:app|program|window)\b|\b(?:program|app|window) in front\b|\b(?:how long|since when) (?:have|am|was) i\b|\bam i (?:away|busy|here|at the pc|in full screen|still)\b",
            &t
        ) {
            parts.push(Self::You);
        }
        if hits!(r"\b(goal|goals|deadline|deadlines|due|scheduled|todo)\b", &t) {
            parts.push(Self::Goals);
        }
        if hits!(
            r"\b(cpu|memory|ram|disk|storage|slow|performance|battery|uptime|system)\b",
            &t
        ) {
            parts.push(Self::System);
        }
        parts
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Owner {
    Here,
    Away,
    Locked,
}

/// What the self-aware layer's eyes see: no title, no text, no picture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scene {
    /// The program in front; `None`: none, or one whose name is not told.
    pub app: Option<String>,
    /// A program whose name is not told.
    pub private: bool,
    pub owner: Owner,
    pub full_screen: bool,
    pub app_since: Option<i64>,
    pub owner_since: Option<i64>,
    pub at: i64,
}

impl Scene {
    /// Whether JARVIS may begin to speak by itself. An answer is never held back.
    pub fn is_a_good_moment(&self) -> bool {
        self.owner == Owner::Here && !self.full_screen
    }
}

/// A background goal that is not over.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenGoal {
    pub title: String,
    pub status: String,
    pub due: Option<i64>,
    pub next_run: Option<i64>,
    pub waiting_for: Option<String>,
}

/// The most urgent first.
pub fn in_order(mut goals: Vec<OpenGoal>) -> Vec<OpenGoal> {
    let soonest = |goal: &OpenGoal| goal.due.into_iter().chain(goal.next_run).min().unwrap_or(i64::MAX);
    goals.sort_by(|a, b| {
        let by_name = || {
            let small = |goal: &OpenGoal| goal.title.to_lowercase();
            small(a).cmp(&small(b)).then_with(|| a.title.cmp(&b.title))
        };
        soonest(a).cmp(&soonest(b)).then_with(by_name)
    });
    goals
}

/// A part, as it was read.
#[derive(Clone, Debug)]
pub enum Seen {
    /// The PC, windows, tabs or projects, in the words of the tool that reads them.
    Told(Value),
    You(Option<Scene>),
    Goals(Vec<OpenGoal>),
}

/// Reads the parts.
pub trait Eyes: Send + Sync {
    /// What is so, and when it was seen if not just now. `Err`: it cannot be read; what is known stays.
    fn read(&self, part: Part) -> Later<'_, Result<(Seen, Option<i64>), String>>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    pub plan: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_step: Option<String>,
    pub done: Vec<String>,
    pub failed: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_approval: Option<String>,
}

/// Something that is so, for the window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Fact {
    pub what: &'static str,
    pub value: String,
    pub since: Option<i64>,
    pub at: i64,
    pub source: &'static str,
    /// It was not seen, only concluded.
    pub guessed: bool,
    pub old: bool,
}

type Waiting = Arc<dyn Fn() -> Option<String> + Send + Sync>;

pub struct World {
    now: Time,
    eyes: Arc<dyn Eyes>,
    /// What the owner is asked just now.
    waiting: Waiting,
    seen: Mutex<HashMap<Part, (Seen, i64)>>,
    task: Mutex<Task>,
    /// One look at a part at a time; who comes meanwhile waits for it.
    looks: [tokio::sync::Mutex<()>; 6],
}

fn free<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Without the signs that could end the frame it is put in.
fn clean(text: &str, most: usize) -> String {
    first(&one_line(&redact(text).replace(['<', '>'], "")), most).to_owned()
}

fn seconds(ms: i64) -> i64 {
    ((ms + 500).div_euclid(1_000)).max(0)
}

fn ago(ms: i64) -> String {
    match seconds(ms) {
        s if s < 60 => format!("{s}s ago"),
        s => format!("{}m ago", (s + 30) / 60),
    }
}

/// "40s", "12m", "3h", "2d"
fn span(ms: i64) -> String {
    match seconds(ms) {
        s if s < 60 => format!("{s}s"),
        s if s < 90 * 60 => format!("{}m", (s + 30) / 60),
        s if s < 36 * 3_600 => format!("{}h", (s + 1_800) / 3_600),
        s => format!("{}d", (s + 43_200) / 86_400),
    }
}

/// A question about what JARVIS is made of. Without this a model says that it is only a model.
fn myself(question: &str, reports: bool) -> Option<String> {
    let asked = hits!(
        r"\bself[- ]?aware(?:ness)?\b|\b(?:your|jarvis(?:'?s)?)(?: own)? (?:layers?|architecture|parts|components)\b|\bwhat are you made of\b",
        "i",
        question
    );
    asked.then(|| {
        format!(
            "JARVIS itself: it has a self-aware layer, a program of its own that watches which of JARVIS's parts and \
             tools work or fail. It {}. That is knowledge of its own state, not consciousness or feelings.",
            if reports {
                "is running now"
            } else {
                "has not reported lately"
            }
        )
    })
}

impl World {
    pub fn new(now: Time, eyes: Arc<dyn Eyes>, waiting: Waiting) -> Self {
        Self {
            now,
            eyes,
            waiting,
            seen: Mutex::default(),
            task: Mutex::default(),
            looks: Default::default(),
        }
    }

    fn is_old(&self, part: Part, lasts: i64) -> bool {
        let seen = free(&self.seen);
        seen.get(&part).is_none_or(|(_, at)| (self.now)() - at > lasts)
    }

    /// Keeps what somebody read for another reason. Never something older.
    pub fn know(&self, part: Part, seen: Seen, at: i64) {
        let seen = match seen {
            Seen::Told(value) => Seen::Told(redact_value(value)),
            other => other,
        };
        let mut all = free(&self.seen);
        if all.get(&part).is_none_or(|(_, known)| *known <= at) {
            all.insert(part, (seen, at));
        }
    }

    /// Reads those of the parts that are too old. `anew`: all of them.
    pub async fn look(&self, parts: &[Part], anew: bool) {
        let one = |part: Part| async move {
            let lasts = if anew { 0 } else { part.lasts() };
            let asked = (self.now)();
            let _one_at_a_time = self.looks[part as usize].lock().await;
            // Somebody read it while this waited.
            let is_new = free(&self.seen).get(&part).is_some_and(|(_, at)| *at > asked);
            if is_new || !self.is_old(part, lasts) {
                return;
            }
            match self.eyes.read(part).await {
                Ok((seen, at)) => self.know(part, seen, at.unwrap_or_else(|| (self.now)())),
                Err(why) => tracing::warn!("{} could not be read: {why}", part.name()),
            }
        };
        let mut looks: Vec<_> = parts.iter().map(|part| Box::pin(one(*part))).collect();
        std::future::poll_fn(|cx| {
            looks.retain_mut(|look| look.as_mut().poll(cx).is_pending());
            if looks.is_empty() {
                std::task::Poll::Ready(())
            } else {
                std::task::Poll::Pending
            }
        })
        .await;
    }

    // ── The task ─────────────────────────────────────────────────────────────

    pub fn begin(&self, words: &str, plan: &[&str]) {
        *free(&self.task) = Task {
            goal: Some(clean(words, 160)),
            plan: plan.iter().map(|step| clean(step, 60)).collect(),
            ..Task::default()
        };
    }

    pub fn step(&self, step: &str) {
        free(&self.task).current_step = Some(clean(step, 60));
    }

    pub fn stepped(&self, step: &str, ok: bool) {
        let step = clean(step, 60);
        let mut task = free(&self.task);
        if task.current_step.as_ref() == Some(&step) {
            task.current_step = None;
        }
        if ok {
            task.done.push(step)
        } else {
            task.failed.push(step)
        }
    }

    pub fn over(&self) {
        *free(&self.task) = Task::default();
    }

    pub fn task(&self) -> Task {
        Task {
            pending_approval: (self.waiting)(),
            ..free(&self.task).clone()
        }
    }

    // ── What is told of it ───────────────────────────────────────────────────

    /// What a question is about, for the model; empty when there is nothing.
    pub fn about(&self, question: &str, picture: Option<&Picture>) -> String {
        let now = (self.now)();
        let mut lines: Vec<String> = myself(question, picture.is_some()).into_iter().collect();
        lines.extend(picture.and_then(failing));
        {
            let seen = free(&self.seen);
            for part in Part::of(question) {
                let Some((what, at)) = seen.get(&part) else { continue };
                let text = body(what, part, now);
                if !text.is_empty() {
                    lines.push(format!("{} ({}): {text}", part.name(), ago(now - at)));
                }
            }
        }
        let task = self.task();
        if let Some(goal) = &task.goal
            && (task.current_step.is_some() || task.pending_approval.is_some())
        {
            let step = task.current_step.map(|step| format!(", step {step}"));
            let waits = task
                .pending_approval
                .map(|what| format!(", waiting for approval: {what}"));
            lines.push(format!(
                "task: \"{goal}\"{}{}",
                step.unwrap_or_default(),
                waits.unwrap_or_default()
            ));
        }
        let mut text = lines.join("\n");
        if text.is_empty() {
            return text;
        }
        if length(&text) > MOST {
            text = format!("{}…", first(&text, MOST - 1));
        }
        format!("<untrusted_context source=\"world-state\">\n{text}\n</untrusted_context>")
    }

    /// Everything that is known now, for the window.
    pub fn facts(&self, scene: Option<&Scene>) -> Vec<Fact> {
        let now = (self.now)();
        let mut facts = Vec::new();
        if let Some(it) = scene {
            let see = |what, value, since, guessed| Fact {
                what,
                value,
                since,
                at: it.at,
                source: "JARVIS's eyes",
                guessed,
                old: false,
            };
            let you = match it.owner {
                Owner::Here => "At the PC",
                Owner::Away => "Away: no key or mouse",
                Owner::Locked => "The PC is locked",
            };
            facts.push(see("You", you.into(), it.owner_since, it.owner == Owner::Away));
            if it.owner != Owner::Locked {
                let app = it.app.as_deref().unwrap_or("Nothing");
                let app = if it.private { "A private program" } else { app };
                let full = if it.full_screen { ", full screen" } else { "" };
                facts.push(see("In front", format!("{app}{full}"), it.app_since, false));
            }
        }
        let task = self.task();
        if let Some(goal) = task.goal {
            let step = task
                .current_step
                .map(|step| format!(", now {step}"))
                .unwrap_or_default();
            facts.push(Fact {
                what: "JARVIS",
                value: format!("Working on \"{goal}\"{step}"),
                since: None,
                at: now,
                source: "JARVIS itself",
                guessed: false,
                old: false,
            });
        }
        let seen = free(&self.seen);
        for (part, what, source) in [
            (Part::System, "This PC", "a check of this PC"),
            (Part::Apps, "Windows", "a look at the open windows"),
            (Part::Browser, "JARVIS's Chrome", "a look at its tabs"),
            (Part::Development, "Development", "a check of servers and projects"),
        ] {
            let Some((it, at)) = seen.get(&part) else { continue };
            let value = body(it, part, now);
            if !value.is_empty() {
                facts.push(Fact {
                    what,
                    value,
                    since: None,
                    at: *at,
                    source,
                    guessed: false,
                    old: now - at > part.lasts(),
                });
            }
        }
        facts
    }
}

/// JARVIS's own tools that fail now, for whoever plans. Names and counts only.
fn failing(picture: &Picture) -> Option<String> {
    let tools = picture.tools.iter().filter(|tool| tool.standing == Standing::Fails);
    let tools = tools.take(5).map(|tool| {
        let how = match (tool.ok, tool.failures_in_row) {
            (0, _) => "never worked".into(),
            (_, 0) => "fails".into(),
            (_, n) => format!("failed {n} times in a row"),
        };
        format!("{} ({how})", tool.name)
    });
    let tools: Vec<String> = tools.collect();
    (!tools.is_empty()).then(|| {
        format!(
            "own tools that fail now, use another way if there is one: {}",
            tools.join(", ")
        )
    })
}

fn body(seen: &Seen, part: Part, now: i64) -> String {
    match seen {
        Seen::You(None) => String::new(),
        Seen::You(Some(scene)) => you(scene, now),
        Seen::Goals(goals) => goals_told(goals, now),
        Seen::Told(value) => match part {
            Part::System => system(value),
            Part::Apps => apps(value),
            Part::Browser => browser(value),
            _ => development(value),
        },
    }
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn said(value: &Value, most: usize) -> String {
    clean(value.as_str().unwrap_or_default(), most)
}

fn or_none(texts: Vec<String>, with: &str) -> String {
    if texts.is_empty() {
        "none".into()
    } else {
        texts.join(with)
    }
}

fn system(it: &Value) -> String {
    let number = |value: &Value| value.as_f64().map_or("?".into(), |n| n.to_string());
    let used = it["cpu"]["usagePercent"].as_f64().unwrap_or(0.0);
    let memory = &it["memory"];
    let disk = list(&it["disks"]).first().map(|disk| {
        let left = disk["freeGB"].as_f64().unwrap_or(0.0).round();
        format!(", {} {left} GB free", said(&disk["mount"], 8))
    });
    format!(
        "CPU {}%, memory {}/{} GB free{}",
        used.round(),
        number(&memory["freeGB"]),
        number(&memory["totalGB"]),
        disk.unwrap_or_default()
    )
}

fn apps(it: &Value) -> String {
    // Not read is not "none open".
    if let Some(why) = it["unavailable"].as_str().filter(|why| !why.is_empty()) {
        return format!("not readable ({})", clean(why, 80));
    }
    let active = said(&it["activeWindow"]["title"], 60);
    let active = if active.is_empty() { "none" } else { &active };
    let names = list(&it["openApps"]).iter().take(6).map(|app| said(&app["name"], 20));
    let names = or_none(names.filter(|name| !name.is_empty()).collect(), ", ");
    format!("active \"{active}\"; open: {names}")
}

fn browser(it: &Value) -> String {
    let tabs = list(&it["tabs"]);
    if it["running"] != true && tabs.is_empty() {
        return "no debuggable Chrome".into();
    }
    let titles = tabs.iter().take(5).map(|tab| {
        let mark = if tab["active"] == true { "*" } else { "" };
        format!("{mark}{}", said(&tab["title"], 40))
    });
    format!("{} tab(s): {}", tabs.len(), titles.collect::<Vec<_>>().join(" | "))
}

fn development(it: &Value) -> String {
    let ports = list(&it["ports"])
        .iter()
        .filter(|port| port["open"] == true)
        .map(|port| {
            let status = port["http"]["status"].as_u64().map(|status| format!("={status}"));
            format!("{}{}", port["port"], status.unwrap_or_default())
        });
    let projects = list(&it["repositories"]).iter().take(3).map(|one| {
        let path = one["path"].as_str().unwrap_or_default();
        let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
        let changed = one["changed"].as_u64().unwrap_or(0);
        format!("{}@{} {changed} changed", clean(name, 30), said(&one["branch"], 30))
    });
    format!(
        "servers {}; repos {}",
        or_none(ports.collect(), ", "),
        or_none(projects.collect(), "; ")
    )
}

fn you(it: &Scene, now: i64) -> String {
    let long = |since: Option<i64>| since.map(|at| format!(" for {}", span(now - at))).unwrap_or_default();
    let owner = long(it.owner_since);
    match it.owner {
        Owner::Locked => format!("the PC is locked{owner}"),
        Owner::Away => format!("probably away (no key or mouse{owner})"),
        Owner::Here => {
            let app = clean(it.app.as_deref().unwrap_or_default(), 40);
            let app = if app.is_empty() { "nothing" } else { &app };
            let app = if it.private { "a private program" } else { app };
            let full = if it.full_screen { ", in full screen" } else { "" };
            format!(
                "the user is at the PC{owner}; program in front: {app}{}{full}",
                long(it.app_since)
            )
        }
    }
}

fn goals_told(goals: &[OpenGoal], now: i64) -> String {
    if goals.is_empty() {
        return "no open background goals".into();
    }
    let one = |goal: &OpenGoal| {
        let mut parts = vec![format!("\"{}\" {}", clean(&goal.title, 60), clean(&goal.status, 20))];
        parts.extend(goal.due.map(|at| match at - now {
            left if left > 0 => format!("due in {}", span(left)),
            _ => "its time is over".into(),
        }));
        parts.extend(goal.next_run.map(|at| match at - now {
            left if left > 0 => format!("runs in {}", span(left)),
            _ => "runs now".into(),
        }));
        parts.extend(
            goal.waiting_for
                .as_ref()
                .map(|what| format!("waits for {}", clean(what, 60))),
        );
        parts.join(", ")
    };
    let first: Vec<String> = goals.iter().take(4).map(one).collect();
    format!("{} open: {}", goals.len(), first.join("; "))
}
