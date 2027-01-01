//! What JARVIS knows of itself and of the PC, for whoever asks.

use std::sync::Arc;
use std::time::Duration;

use jarvis_agents::told::AtWork;
use jarvis_core::request::around::{self, Screen};
use jarvis_core::request::states::State;
use jarvis_core::words::browser::Browser;
use jarvis_core::words::delegation::Clock;
use jarvis_core::words::route;
use jarvis_door::layer::{GoalFacts, Known, Tool as ToolIs};
use jarvis_door::live::{Asked, Now};
use jarvis_goals::life::{Goal, Waits};
use jarvis_hands::own::Parts;
use jarvis_health::check::{self, Agents, Before, Chrome, Service, Waiting, Whole};
use jarvis_health::first::{Answer, Goal as Told, Kind};
use jarvis_health::hand::Myself;
use jarvis_health::heal::Later;
use jarvis_health::improve::{ChangeFacts, IssueFacts};
use jarvis_health::ledger::{Did, Part as Line, Status, is_fault};
use jarvis_health::now::{Eyes, OpenGoal, Part, Seen, in_order};
use jarvis_health::picture::{failing, say};
use jarvis_health::problems::Failure;
use jarvis_mind::facts::{Picture, Standing};
use jarvis_models::status::State as Model;
use jarvis_tools::about::Category;
use jarvis_voice::line::Role;
use serde_json::{Value, json};

use super::House;
use super::tells::Of;

const DAY: i64 = 24 * 3_600_000;

pub(super) fn waits_for(goal: &Goal) -> Option<String> {
    let word = serde_json::to_value(goal.waiting_for?).ok()?;
    word.as_str().map(str::to_owned)
}

/// A goal, as JARVIS speaks of it first.
pub(super) fn told(goal: &Goal) -> Told {
    Told {
        id: goal.id.clone(),
        title: goal.description.clone(),
        status: goal.status.name().to_owned(),
        due: goal.policy.deadline,
        blocked: goal.blocked_reason.clone(),
        waiting_for: waits_for(goal),
        ended: goal.completed_at.unwrap_or(goal.updated_at),
    }
}

impl House {
    pub(super) fn picture(&self) -> Option<Picture> {
        self.rest()?.layer.picture().map(|(picture, _)| picture)
    }

    /// The voice programs that are connected.
    pub(super) fn connected(&self) -> Vec<String> {
        let here = self.line.here();
        here.into_iter().filter(|role| role != Role::Eyes.name()).collect()
    }

    /// What came of a tool. A no or a wrong wish says nothing about it.
    pub(super) fn note_tool(&self, tool: &str, error: Option<&str>, at: i64) {
        let note = |ok, cause| {
            self.ledger.note(Did {
                pipeline: Line::ToolExecution,
                ok,
                cause,
                correlation_id: None,
                at,
                backup: false,
            });
        };
        match error {
            None => note(true, format!("{tool} ran")),
            Some(why) if is_fault(why) => {
                note(false, format!("{tool}: {}", jarvis_base::text::first(why, 160)));
                self.problems.note(&Failure {
                    part: format!("tool:{tool}"),
                    message: why.to_owned(),
                    tool: Some(tool.to_owned()),
                    pipeline: Some(Line::ToolExecution.name().to_owned()),
                    at: Some(at),
                    ..Failure::default()
                });
            }
            Some(_) => {}
        }
    }

    pub(super) fn open_goals(&self) -> Vec<OpenGoal> {
        let Some(rest) = self.rest() else { return Vec::new() };
        let all = rest.book.all();
        let open = all
            .managed()
            .filter(|goal| !goal.status.is_over())
            .map(|goal| OpenGoal {
                title: goal.description.clone(),
                status: goal.status.name().to_owned(),
                due: goal.policy.deadline,
                next_run: goal.next_run_at,
                // That it waits for its time stands in `next_run`.
                waiting_for: goal
                    .blocked_reason
                    .clone()
                    .or_else(|| waits_for(goal).filter(|_| goal.waiting_for != Some(Waits::Schedule))),
            });
        in_order(open.collect())
    }

    pub(super) fn at_work(&self) -> Vec<AtWork> {
        self.rest().map(|rest| rest.crew.at_work()).unwrap_or_default()
    }

    /// Whether the search by meaning is there.
    async fn meaning(&self) -> (&'static str, String) {
        let own = self.rest().map(|rest| (rest.meaning.told(), rest.meaning.is_off()));
        match own {
            Some((Ok(count), _)) => return ("online", format!("embedding model ready, {count} texts")),
            Some((Err(_), false)) => return ("loading", "embedding model loading".into()),
            // Perhaps the owner runs the old program for another model.
            Some((Err(_), true)) | None => {}
        }
        let asked = tokio::task::spawn_blocking(|| {
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_millis(800)))
                .build()
                .into();
            let text = agent
                .get("http://127.0.0.1:8000/liveness")
                .call()
                .ok()?
                .body_mut()
                .read_to_string()
                .ok()?;
            serde_json::from_str::<Value>(&text).ok()
        });
        let told = asked.await.ok().flatten().unwrap_or_default();
        if told["model_ready"] == true || told["model_state"] == "ready" {
            ("online", "embedding model ready".into())
        } else if told["model_state"] == "loading" {
            ("loading", "embedding model loading".into())
        } else {
            let why = self.rest().and_then(|rest| rest.meaning.told().err());
            ("offline", why.unwrap_or_else(|| "no answer on port 8000".into()))
        }
    }
}

impl around::World for Of {
    fn clock(&self) -> Clock {
        Clock {
            now_ms: (self.0.now)(),
            zone: self.0.zone.iana_name().unwrap_or("UTC").to_owned(),
        }
    }

    fn about<'a>(&'a self, input: &'a str) -> Later<'a, String> {
        Box::pin(async move {
            let Some(rest) = self.0.rest() else {
                return String::new();
            };
            rest.world.look(&Part::of(input), false).await;
            rest.world.about(input, self.0.picture().as_ref())
        })
    }

    fn screen(&self) -> Option<Screen> {
        self.0.rest()?.way.screen()
    }

    fn look_again<'a>(&'a self, parts: &'static [&'static str]) -> Later<'a, ()> {
        Box::pin(async move {
            let parts: Vec<Part> = parts.iter().filter_map(|name| Part::named(name)).collect();
            if let Some(rest) = self.0.rest() {
                rest.world.look(&parts, true).await;
            }
        })
    }

    fn server(&self, port: u16) -> Option<jarvis_core::plan::recover::Server> {
        self.0.rest()?.hands.servers.on_port(port)
    }

    fn knows_the_owners_face(&self) -> bool {
        self.0.rest().is_some_and(|rest| rest.hands.eyes.knows_a_face())
    }

    fn browser_in_use(&self) -> Option<Browser> {
        self.0.rest()?.hands.choice.task()
    }

    fn usual_browser(&self) -> Browser {
        self.0.rest().map(|rest| rest.hands.choice.usual()).unwrap_or_default()
    }

    fn now(&self) -> (Option<String>, Option<String>) {
        let app = self.0.rest().and_then(|rest| rest.layer.scene());
        let app = app.and_then(|scene| scene.app);
        let goal = self.0.open_goals().into_iter().next();
        (app, goal.map(|goal| goal.title))
    }
}

impl Eyes for Of {
    fn read(&self, part: Part) -> Later<'_, Result<(Seen, Option<i64>), String>> {
        Box::pin(async move {
            let rest = self.0.rest().ok_or("JARVIS is still starting")?;
            let glance = &rest.hands.glance;
            let seen = match part {
                Part::System => Seen::Told(glance.system().await?),
                Part::Apps => Seen::Told(glance.apps().await),
                Part::Browser => Seen::Told(glance.browser().await),
                Part::Development => Seen::Told(glance.development(&self.0.stop).await),
                Part::You => {
                    let scene = rest.layer.scene();
                    let at = scene.as_ref().map(|scene| scene.at);
                    return Ok((Seen::You(scene), at));
                }
                Part::Goals => Seen::Goals(self.0.open_goals()),
            };
            Ok((seen, None))
        })
    }
}

impl Parts for Of {
    fn now(&self) -> Later<'_, Value> {
        Box::pin(async move {
            let (meaning, _) = self.0.meaning().await;
            let is = |role: Role| {
                if self.0.line.is_here(role) {
                    "connected"
                } else {
                    "disconnected"
                }
            };
            json!({
                // The Rust brain needs none.
                "redis": "offline", "vectorMemory": meaning, "nodeBridge": "online",
                "stt": is(Role::Hearing), "tts": is(Role::Speaking), "wakeword": is(Role::WakeWord),
                "vision": is(Role::Eyes),
            })
        })
    }
}

fn phrase(group: Category) -> &'static str {
    match group {
        Category::Observation => "check the state of your PC",
        Category::Browser => "work with browser tabs",
        Category::Computer => "control your apps and windows",
        Category::Filesystem => "read and write files",
        Category::Terminal => "run approved terminal commands",
        Category::Development => "read code for you",
        Category::Network => "look things up online",
        Category::Memory => "remember facts and search documents",
        Category::System => "manage processes and services",
    }
}

fn with_and(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first @ .., last] => format!("{}, and {last}", first.join(", ")),
    }
}

impl House {
    /// The tools that fail now: to have a tool is no proof that it works.
    fn what_fails(&self) -> String {
        if let Some(picture) = self.picture() {
            let bad = failing(&picture);
            let never = picture.tools.iter();
            let never = never.filter(|tool| tool.standing == Standing::NeverTried).count();
            let mut text = String::new();
            if !bad.is_empty() {
                let verb = if bad.len() == 1 { "fails" } else { "fail" };
                text += &format!(" But {} {verb} at the moment.", say(&bad));
            }
            if never > 0 {
                text += &format!(" I have not tried {never} of them yet.");
            }
            return text;
        }
        let Some(rest) = self.rest() else { return String::new() };
        let books = rest.registry.books();
        let past = rest.registry.names().map(|name| (name, books.past(name)));
        let bad: Vec<_> = past.filter(|(_, past)| past.failed_in_a_row >= 3).collect();
        match &bad[..] {
            [] => String::new(),
            [(name, past)] => format!(
                " But {} failed the last {} times I used it.",
                name.replace('_', " "),
                past.failed_in_a_row
            ),
            all => {
                let names: Vec<&str> = all.iter().map(|(name, _)| *name).collect();
                format!(" But {} failed the last times I used them.", say(&names))
            }
        }
    }
}

impl route::Myself for Of {
    fn how_i_am(&self) -> String {
        self.0
            .rest()
            .map_or_else(|| "I am still starting, sir.".into(), |rest| rest.checks.how())
    }

    fn what_i_can_do(&self, named: bool) -> String {
        let lead = if named {
            "I am JARVIS, your assistant, sir. "
        } else {
            ""
        };
        let Some(rest) = self.0.rest() else {
            return format!("{lead}My tools are still loading, sir.");
        };
        let groups = rest.registry.groups();
        let count: usize = groups.iter().map(|(_, tools)| tools.len()).sum();
        let things: Vec<&str> = groups.iter().map(|(group, _)| phrase(*group)).collect();
        format!(
            "{lead}I have {count} tools: I can {}.{} Say \"list your tools\" for each tool and its risk.",
            with_and(&things),
            self.0.what_fails()
        )
    }

    fn my_tools(&self) -> String {
        let Some(rest) = self.0.rest() else {
            return "My tools are still loading, sir.".into();
        };
        let groups = rest.registry.groups();
        let tools = || groups.iter().flat_map(|(_, tools)| tools);
        let asks = tools().filter(|tool| tool.highest_risk() >= 3).count();
        format!(
            "I have {} tools in {} groups, sir; {asks} of them include high-risk actions. The full list with the risk \
             of each is in the console.",
            tools().count(),
            groups.len()
        )
    }
}

impl Myself for Of {
    fn connected(&self) -> Option<Vec<String>> {
        Some(self.0.connected())
    }

    fn permission(&self) -> String {
        self.0.rest().map_or_else(String::new, |rest| {
            let session = &rest.guard.session;
            check::permission(session.level(), session.left())
        })
    }

    fn picture(&self) -> Option<Picture> {
        self.0.picture()
    }

    fn whole(&self) -> Later<'_, Whole> {
        Box::pin(async move {
            let Some(rest) = self.0.rest() else {
                return Whole::default();
            };
            let (meaning, apps, running) = tokio::join!(
                self.0.meaning(),
                rest.hands.glance.apps(),
                rest.hands.browser.chrome.running()
            );
            let model = self.0.router.status.health();
            let model_is = match model.state {
                Model::Online => "online",
                Model::Degraded => "degraded",
                Model::Offline => "offline",
                Model::Unknown => "unknown",
            };
            let service = |name: &str, status: &str, detail: String| Service {
                name: name.into(),
                status: status.into(),
                detail: Some(detail).filter(|detail| !detail.is_empty()),
                // Only the old brain has one: its own list instead of Redis.
                fallback: false,
            };
            let count = rest.registry.names().count();
            let settings = &self.0.settings;
            let desktop = match apps["unavailable"].as_str() {
                Some(why) => Err(why.to_owned()),
                None => Ok(()),
            };
            Whole {
                services: vec![
                    service("vector_memory", meaning.0, meaning.1),
                    service("llm", model_is, model.detail),
                    service("tool_registry", "online", format!("{count} tools registered")),
                ],
                chrome: Chrome {
                    running: running.ok().flatten().map(|chrome| chrome.at.port),
                    fixed: settings.text("JARVIS_CHROME_PORT").and_then(|port| port.parse().ok()),
                    installed: jarvis_hands::browser::chrome::program(settings).map(|file| file.display().to_string()),
                    is_off: !settings.not_off("JARVIS_CHROME_AUTOSTART"),
                },
                desktop: cfg!(windows).then_some(desktop),
            }
        })
    }

    fn before(&self) -> Option<Before> {
        let rest = self.0.rest()?;
        let before = rest.requests.before()?;
        let time = |at: u64| i64::try_from(at).unwrap_or_default();
        let plan = before.plan.as_ref().map(|plan| {
            let plan = plan.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let runs = plan
                .steps
                .iter()
                .filter(|step| step.state == jarvis_core::plan::State::Running);
            let failed = plan
                .steps
                .iter()
                .filter(|step| step.state == jarvis_core::plan::State::Failed);
            (
                runs.map(|step| (step.tool.clone(), step.started.map(time))).collect(),
                failed.map(|step| step.tool.clone()).collect(),
            )
        });
        let (plan, failed) = plan.unzip();
        Some(Before {
            at: time(before.at),
            state: before.state.name().to_owned(),
            since: before.since.map(time),
            request: before.words,
            trace: None,
            plan,
            failed: failed.unwrap_or_default(),
            approval: rest.guard.gate.waiting(),
        })
    }

    fn goals(&self) -> Vec<Waiting> {
        let Some(rest) = self.0.rest() else { return Vec::new() };
        let all = rest.book.all();
        let waits = all.managed().filter(|goal| {
            use jarvis_goals::life::Status;
            matches!(goal.status, Status::Blocked | Status::Waiting | Status::Retry)
        });
        waits
            .map(|goal| Waiting {
                title: goal.description.clone(),
                status: goal.status.name().to_owned(),
                why: goal.blocked_reason.clone().or_else(|| waits_for(goal)),
            })
            .collect()
    }

    fn agents(&self) -> Agents {
        let all = self.0.at_work();
        let places = self.0.rest().map_or((0, 0), |rest| {
            let [(taken, _, waiting), _] = rest.crew.places();
            (taken, waiting)
        });
        Agents {
            running: places.0,
            waiting: places.1,
            all: all
                .into_iter()
                .map(|one| check::AtWork {
                    name: one.name,
                    status: one.status.name().to_owned(),
                    task: Some(one.task),
                    progress: one.progress,
                })
                .collect(),
        }
    }
}

impl Known for Of {
    fn part(&self, part: Line) -> Status {
        self.0.ledger.status(part, Some(&self.0.connected()), (self.0.now)())
    }

    fn has_model_key(&self) -> bool {
        self.0.router.status.health().state != Model::Offline || self.0.router.status.has_key()
    }

    fn tools(&self) -> Vec<ToolIs> {
        let Some(rest) = self.0.rest() else { return Vec::new() };
        let names = rest.registry.names();
        names
            .map(|name| ToolIs {
                name: name.to_owned(),
                off: rest
                    .registry
                    .about(name)
                    .is_some_and(|about| about.missing(cfg!(windows)).is_some()),
            })
            .collect()
    }

    fn goals(&self) -> Vec<GoalFacts> {
        let Some(rest) = self.0.rest() else { return Vec::new() };
        let now = (self.0.now)();
        let all = rest.book.all();
        let facts = all.managed().filter_map(|goal| {
            let ended = goal.status.is_over();
            let at = goal.completed_at.filter(|_| ended).unwrap_or(goal.updated_at);
            (!ended || now - at < DAY).then(|| GoalFacts {
                id: goal.id.clone(),
                due_at: goal.policy.deadline,
                needs_you: goal.blocked_reason.is_some() || goal.waiting_for.is_some_and(Waits::is_for_the_owner),
                at,
                ended,
            })
        });
        facts.collect()
    }

    fn repairs(&self) -> (Vec<IssueFacts>, Vec<ChangeFacts>) {
        self.0.rest().map_or_else(Default::default, |rest| {
            let facts = rest.improve.facts();
            (facts.issues, facts.changes)
        })
    }

    fn improve<'a>(&'a self, propose: &'a Value, judged: &'a Value) -> Later<'a, Result<(), String>> {
        Box::pin(async move {
            let rest = self.0.rest().ok_or("JARVIS is still starting")?;
            let new = rest.improve.accept(propose, judged)?;
            if !new.is_empty() {
                let log = super::begin::log_of(&self.0.jarvis, &self.0.stop).await;
                rest.improve.repaired_by(&new, &jarvis_health::improve::named_in(&log));
            }
            Ok(())
        })
    }

    fn suggest<'a>(&'a self, kind: Kind, about: &'a str, since: Option<i64>) -> Later<'a, Answer> {
        Box::pin(async move {
            match self.0.rest() {
                Some(rest) => rest.first.offer(kind, about, since, self).await,
                None => Answer::Later("JARVIS is still starting"),
            }
        })
    }
}

/// What the window shows at once.
impl Now for Of {
    fn state(&self) -> String {
        let state = self.0.rest().map_or(State::Idle, |rest| rest.requests.states.now());
        state.name().to_owned()
    }

    fn is_speaking(&self) -> bool {
        self.0.mouth.is_heard()
    }

    fn asked(&self) -> Option<Asked> {
        let question = self.0.rest()?.guard.gate.asked()?;
        let age = jarvis_base::time::now_ms().saturating_sub(question.asked_at);
        let source = serde_json::to_value(question.source).unwrap_or_default();
        Some(Asked {
            needs_code: question.is_strong(),
            id: question.id,
            action: question.action,
            target: question.target,
            why: question.why,
            effect: question.effect,
            risk: question.risk,
            reversible: question.undo.word().to_owned(),
            source: source.as_str().unwrap_or_default().to_owned(),
            agent: question.agent,
            age_ms: age,
        })
    }

    fn camera(&self) -> bool {
        self.0.settings.not_off("JARVIS_CAMERA")
    }
}

/// The goals' own clock and the owner's zone are those of the house.
pub(super) fn world(house: &Arc<House>) -> Arc<dyn around::World> {
    Arc::new(Of(house.clone()))
}
