//! One request of the owner, from the words to the answer
//! (`core/orchestrator.ts`): a fixed command, or a plan by a model, its steps,
//! what is done when one fails, and an honest answer. A newer request ends the
//! one before; what belongs to the older one is silent from then on.

mod answer;
pub mod around;
mod fixed;
mod planning;
pub mod states;
mod work;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_base::chance::{bits, in_36};
use jarvis_base::events::Events;
use jarvis_base::hits;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_base::time::now_ms;
use jarvis_guard::Who;
use jarvis_guard::question::{Caller, Source};
use tokio::time::Instant;

use crate::plan::judge::Thinks;
use crate::plan::run::{Runner, Shared};
use crate::say::spoken::{MOST_SENTENCES, spoken};
use crate::tool::Toolbox;
use crate::words::creative::{Creative, Line, creative};
use crate::words::route::{Myself, Route, route};
use around::{End, Goals, Memory, Voice, World};
pub use planning::SYSTEM_PROMPT;
use states::{State, States};

/// "Shall I try it again?" waits so long for its yes.
const OFFER_HOLDS: Duration = Duration::from_secs(60);
/// The same failing tools are not named again within this time.
const NAMED: Duration = Duration::from_secs(10 * 60);
/// Plans that are remembered.
const PLANS: usize = 6;
const TOO_LONG: &str = "That took too long, sir. Please ask me again.";

/// The parts a request works with.
#[derive(Clone)]
pub struct Parts {
    pub thinks: Arc<dyn Thinks>,
    pub tools: Arc<dyn Toolbox>,
    pub memory: Arc<dyn Memory>,
    pub world: Arc<dyn World>,
    pub voice: Arc<dyn Voice>,
    pub goals: Arc<dyn Goals>,
    pub me: Arc<dyn Myself + Send + Sync>,
}

/// What was going on when a new request came and took its place.
#[derive(Clone)]
pub struct Before {
    /// Milliseconds since 1970.
    pub at: u64,
    pub state: State,
    pub since: Option<u64>,
    pub words: Option<String>,
    pub plan: Option<Shared>,
}

/// The request that JARVIS works on.
#[derive(Default)]
struct Current {
    number: u64,
    words: String,
    stop: Stop,
    is_running: bool,
    plan: Option<Shared>,
}

pub struct Requests {
    parts: Parts,
    pub states: States,
    runner: Runner,
    current: Mutex<Current>,
    before: Mutex<Option<Before>>,
    /// The last plans and when they were made, for the window.
    plans: Mutex<VecDeque<(Shared, u64)>>,
    /// The request JARVIS offered to try again.
    offer: Mutex<Option<(String, Instant)>>,
    /// The failing tools that were named last.
    named: Mutex<Option<(String, Instant)>>,
    /// After this time without a plan JARVIS says that it is still at it. 0: never.
    still_working: Duration,
    longest_planning: Duration,
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Every try of one question to a model, and a little more. A shorter limit
/// would cut off an answer that is on its way.
fn longest_planning(settings: &Settings) -> Duration {
    const TRIES: f64 = 3.0;
    let one = settings.amount("JARVIS_LLM_TIMEOUT_MS", 0.0);
    let one = if one > 0.0 { one } else { 10_000.0 };
    let least = (one * TRIES + 2_000.0).max(15_000.0);
    let set = settings.amount("JARVIS_PLANNING_WATCHDOG_MS", 0.0);
    if set > 0.0 && set < least {
        tracing::warn!("JARVIS_PLANNING_WATCHDOG_MS={set} would cut slow answers off; {least} is used");
    }
    Duration::from_millis(set.max(least) as u64)
}

/// One request on its way.
struct Errand<'r> {
    all: &'r Requests,
    input: &'r str,
    who: Who,
    stop: Stop,
    creative: Option<Creative>,
    /// Its goal, from the moment there is work.
    goal: Option<String>,
    /// What the model was asked before, when this is a new plan.
    asked: Option<String>,
    /// The owner said yes to this earlier request.
    follow_up: Option<String>,
}

/// A request to do something, and not only to answer.
fn is_action(input: &str) -> bool {
    hits!(
        r"\b(open|launch|start|run|close|delete|search|find|read|write|set|get|create|exec|build)\b",
        "i",
        input
    )
}

/// Work in other words: a goal from the start.
fn is_task(input: &str) -> bool {
    is_action(input)
        || hits!(
            r"\b(plan|figure out|fix|debug|investigate|diagnose|research|analy[sz]e|install|update|download|send|schedule|remind)\b",
            "i",
            input
        )
}

impl Requests {
    pub fn new(parts: Parts, events: Events, settings: &Settings) -> Self {
        Self {
            parts,
            states: States::new(events),
            runner: Runner::new(settings),
            current: Mutex::default(),
            before: Mutex::default(),
            plans: Mutex::default(),
            offer: Mutex::default(),
            named: Mutex::default(),
            still_working: Duration::from_millis(settings.amount("JARVIS_PLANNING_STILL_WORKING_MS", 8_000.0) as u64),
            longest_planning: longest_planning(settings),
        }
    }

    /// The plan that runs now, to look at.
    pub fn plan(&self) -> Option<Shared> {
        lock(&self.current).plan.clone()
    }

    /// The last plans and when they were made, the newest at the end.
    pub fn plans(&self) -> Vec<(Shared, u64)> {
        lock(&self.plans).iter().cloned().collect()
    }

    /// What was going on when the request before this one was replaced.
    pub fn before(&self) -> Option<Before> {
        lock(&self.before).clone()
    }

    fn planned(&self, plan: &Shared) {
        lock(&self.current).plan = Some(plan.clone());
        let mut plans = lock(&self.plans);
        if plans.len() == PLANS {
            plans.pop_front();
        }
        plans.push_back((plan.clone(), now_ms()));
    }

    /// The fixed command in these words, as things are now.
    pub fn route(&self, input: &str) -> Option<Route> {
        let offered = lock(&self.offer)
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() < OFFER_HOLDS);
        route(input, offered, &self.parts.world.clock(), &*self.parts.me)
    }

    /// The owner said "stop", or JARVIS ends.
    pub fn interrupt(&self, why: &str) {
        lock(&self.current).stop.stop(why);
        self.parts.voice.hush();
        self.states.interrupt();
    }

    /// The last word of an answer was said.
    pub fn speech_ended(&self) {
        if self.states.now() == State::Speaking && !lock(&self.current).is_running {
            self.states.reset();
        }
    }

    /// Takes the place of whatever was going on.
    fn take_over(&self, input: &str, source: Source) -> (u64, Stop) {
        let state = self.states.now();
        {
            let current = lock(&self.current);
            let moves = self.states.moves();
            *lock(&self.before) = Some(Before {
                at: now_ms(),
                state,
                since: moves.last().map(|(_, at)| *at),
                words: current.is_running.then(|| current.words.clone()),
                plan: current.plan.clone(),
            });
        }
        if matches!(state, State::Speaking | State::Interrupted) {
            tracing::info!("a new request while JARVIS is {}", state.name());
            self.parts.voice.hush();
            if state == State::Speaking {
                self.states.interrupt();
            }
            self.states.go(State::ProcessingStt);
        }
        let mut current = lock(&self.current);
        current.stop.stop("a newer request came");
        let was_running = std::mem::replace(&mut current.is_running, true);
        current.number += 1;
        current.stop = Stop::new();
        current.plan = None;
        input.clone_into(&mut current.words);
        let state = self.states.now();
        if was_running || state == State::Listening {
            self.states.reset();
        } else if matches!(source, Source::Cli | Source::Phone) && !matches!(state, State::Idle | State::ProcessingStt)
        {
            tracing::warn!("{} was left over with no request", state.name());
            self.parts.voice.hush();
            self.states.reset();
        }
        (current.number, current.stop.clone())
    }

    /// Everything a request goes through. It returns when the answer is given,
    /// which may still be spoken then.
    pub async fn ask(&self, input: &str, source: Source) {
        self.ask_for(input, source, None).await;
    }

    /// The same for somebody on a phone: they alone are asked and answered, and
    /// nothing is said aloud at the PC.
    pub async fn ask_for(&self, input: &str, source: Source, caller: Option<Caller>) {
        let mut next = Some(input.to_owned());
        while let Some(input) = next {
            next = self.one(&input, source, caller.clone()).await;
        }
    }

    async fn one(&self, input: &str, source: Source, caller: Option<Caller>) -> Option<String> {
        let (number, stop) = self.take_over(input, source);
        let route = self.route(input);
        let is_talk = route.is_some();
        let mut errand = Errand {
            all: self,
            input,
            who: Who {
                request: Some(input.to_owned()),
                source: Some(source),
                trace: Some(format!("tr_{}_{:04x}", in_36(now_ms()), bits() >> 48)),
                caller,
                ..Who::default()
            },
            stop,
            creative: None,
            goal: None,
            asked: None,
            follow_up: None,
        };
        errand.creative = errand.creative();
        if !is_talk && is_task(input) {
            errand.begin_goal();
        }
        let end = match route {
            Some(route) => {
                errand.fixed(&route).await;
                End::Done
            }
            None => errand.planned().await,
        };
        if let Some(goal) = &errand.goal {
            self.parts.goals.end(goal, &end);
        }
        if !is_talk {
            self.parts.memory.ended(input, &end);
        }
        let follow_up = errand.follow_up.take();
        let mut current = lock(&self.current);
        if current.number != number {
            return None; // the newer request goes on alone
        }
        current.is_running = false;
        current.plan = None;
        // An answer that is being said ends the request when it was said.
        if self.states.now() != State::Speaking || !self.parts.voice.is_speaking() {
            self.states.reset();
        }
        follow_up
    }
}

impl Errand<'_> {
    fn parts(&self) -> &Parts {
        &self.all.parts
    }

    /// Stopped by the owner, or replaced by a newer request.
    fn is_over(&self) -> bool {
        self.stop.is_stopped()
    }

    /// A story, poem or joke, at the length that was asked for.
    fn creative(&self) -> Option<Creative> {
        let memory = &self.parts().memory;
        let lines = memory.lines(20).into_iter().map(|line| Line {
            by_owner: line.role == jarvis_models::talk::Role::User,
            text: line.text,
            at: line.at,
        });
        let now = self.parts().world.clock().now_ms;
        let mut creative = creative(self.input, &lines.collect::<Vec<_>>(), now)?;
        creative.follow(&memory.likings(creative.subject()));
        Some(creative)
    }

    fn begin_goal(&mut self) {
        if self.goal.is_none() {
            let by_voice = self.who.source == Some(Source::Voice);
            self.goal = self.parts().goals.begin(self.input, by_voice);
        }
    }

    fn go(&self, to: State) {
        // The state belongs to the newest request.
        if !self.is_over() {
            self.all.states.go(to);
        }
    }

    fn aloud(&self, text: &str) -> Option<String> {
        if self.is_over() {
            return None;
        }
        let most = self.creative.as_ref().map_or(MOST_SENTENCES, |c| c.most_spoken);
        Some(spoken(text, most)).filter(|text| !text.is_empty())
    }

    /// For who asked from a phone: the whole of it, written. True when there is such a one.
    fn tells(&self, text: &str) -> bool {
        let Some(caller) = &self.who.caller else { return false };
        if !self.is_over() && !text.trim().is_empty() {
            self.parts().voice.tell(caller, text);
        }
        true
    }

    /// The answer. The request ends with it.
    fn say(&self, text: &str) {
        if self.tells(text) {
            return;
        }
        if let Some(text) = self.aloud(text) {
            self.all.states.speak();
            self.parts().voice.say(&text);
        }
    }

    /// A word in between, while the work goes on.
    fn mention(&self, text: &str) {
        if self.tells(text) {
            return;
        }
        if let Some(text) = self.aloud(text) {
            self.parts().voice.say(&text);
        }
    }

    fn show(&self, text: &str) {
        self.tells(text);
        self.parts().voice.show(text);
    }
}
