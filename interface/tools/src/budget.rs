//! One run of a tool in the time it has (`core/toolExecutionSandbox.ts`). When
//! the time is up it is told to stop and gets a moment for that. One that does
//! not stop holds nobody up: JARVIS goes on, says that the outcome is unknown,
//! and writes down what became of it when it ends after all.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_base::broken;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_core::plan::run::OUTCOME_UNKNOWN;
use jarvis_guard::gate::Decided;
use jarvis_guard::permit::Running;
use jarvis_guard::question::Question;
use jarvis_guard::risk::Args;
use jarvis_guard::{Guard, Who};
use serde_json::Value;
use tokio::sync::{Notify, oneshot};
use tokio::time::Instant;

use crate::about::{About, Level};
use crate::lines::{Lines, Origin};
use crate::registry::Tool;

/// The most a tool may say that it needs.
const MOST: Duration = Duration::from_secs(300);
const TO_STOP_MS: f64 = 5_000.0;

/// The time a call has. It stands still while the owner answers a question.
struct Clock {
    state: Mutex<State>,
    changed: Notify,
}

struct State {
    left: Duration,
    /// Running since then.
    since: Option<Instant>,
    questions: u32,
}

impl Clock {
    fn new(budget: Duration) -> Self {
        Self {
            state: Mutex::new(State {
                left: budget,
                since: Some(Instant::now()),
                questions: 0,
            }),
            changed: Notify::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ends(&self) -> Option<Instant> {
        let state = self.state();
        state.since.map(|since| since + state.left)
    }

    /// Until the time is used up.
    async fn over(&self) {
        loop {
            match self.ends() {
                Some(end) => tokio::select! {
                    () = tokio::time::sleep_until(end) => return,
                    () = self.changed.notified() => {}
                },
                None => self.changed.notified().await,
            }
        }
    }

    /// `false`: there is no time left, so the owner is not asked any more.
    fn stand(&self) -> bool {
        let mut state = self.state();
        if let Some(since) = state.since {
            let left = state.left.saturating_sub(since.elapsed());
            if left.is_zero() {
                return false;
            }
            state.left = left;
            state.since = None;
        }
        state.questions += 1;
        self.changed.notify_one();
        true
    }

    fn go_on(&self) {
        let mut state = self.state();
        state.questions -= 1;
        if state.questions == 0 {
            state.since = Some(Instant::now());
            self.changed.notify_one();
        }
    }
}

/// Lets the clock go on, also when nobody waits for the answer any more.
struct Standing<'c>(&'c Clock);

impl Drop for Standing<'_> {
    fn drop(&mut self) {
        self.0.go_on();
    }
}

/// What a tool gets for one run. It can only be made from a permit.
pub struct Work {
    pub args: Args,
    pub stop: Stop,
    pub who: Arc<Who>,
    call: Arc<tokio::sync::Mutex<Running>>,
    guard: Arc<Guard>,
    /// A tool that only reads has no clock of its own.
    clock: Option<Arc<Clock>>,
}

impl Work {
    /// From a call that runs, and there is no other way to get one than a permit.
    /// The registry's way has more: a time limit, a second try, a look afterwards.
    pub fn of(running: Running, who: Who, stop: Stop, guard: Arc<Guard>) -> Self {
        let args = running.args().clone();
        let call = Arc::new(tokio::sync::Mutex::new(running));
        Self::new(args, stop, Arc::new(who), call, guard)
    }

    pub(crate) fn new(
        args: Args,
        stop: Stop,
        who: Arc<Who>,
        call: Arc<tokio::sync::Mutex<Running>>,
        guard: Arc<Guard>,
    ) -> Self {
        Self {
            args,
            stop,
            who,
            call,
            guard,
            clock: None,
        }
    }

    /// An argument that is a text, or nothing.
    pub fn word(&self, name: &str) -> &str {
        jarvis_guard::risk::word(&self.args, name)
    }

    pub fn guard(&self) -> &Guard {
        &self.guard
    }

    /// The call as the guard let it through.
    pub async fn call(&self) -> tokio::sync::MutexGuard<'_, Running> {
        self.call.lock().await
    }

    /// Waits for `other` while the time of this call stands still: another call
    /// asks the owner the same thing just now.
    pub async fn while_the_owner_answers<T>(&self, other: impl Future<Output = T>) -> T {
        let _standing = self
            .clock
            .as_ref()
            .filter(|clock| clock.stand())
            .map(|clock| Standing(clock));
        other.await
    }

    /// Asks the owner in the middle of the work. A yes to the whole call
    /// answers it once, when it is about the same thing.
    pub async fn ask(&self, question: Question) -> Decided {
        let _standing = match &self.clock {
            Some(clock) if clock.stand() => Some(Standing(clock)),
            Some(_) => {
                self.stop.stop("the time is up");
                None
            }
            None => None,
        };
        let mut call = self.call.lock().await;
        self.guard.ask_within(&mut call, question, &self.stop).await
    }
}

/// At most so many at once. A run that does not stop keeps its place until it ends.
struct Place(Arc<AtomicUsize>);

impl Place {
    fn take(of: &Arc<AtomicUsize>, most: usize) -> Option<Self> {
        of.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| (n < most).then_some(n + 1))
            .ok()?;
        Some(Self(Arc::clone(of)))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(crate) struct Sandbox {
    /// The owner's own limits, by level.
    set: [f64; 3],
    to_stop: Duration,
    places: [Arc<AtomicUsize>; 3],
    lines: Lines,
}

/// Usual time, and how many at once.
fn usual(level: Level) -> (Duration, usize) {
    match level {
        Level::Low => (Duration::from_secs(30), usize::MAX),
        Level::Medium => (Duration::from_secs(20), 4),
        Level::High => (Duration::from_secs(15), 2),
    }
}

/// A tool that breaks is a failure of this call, and of nothing else. Where it
/// broke is told, so that it can be repaired.
pub(crate) async fn apart(tool: Arc<dyn Tool>, work: Work) -> Result<String, String> {
    match broken::apart(tool.run(work)).await {
        Ok(result) => result,
        Err(why) if why == "stopped" => Err(why),
        Err(why) => Err(format!("the tool broke while it ran: {why}")),
    }
}

fn seconds(time: Duration) -> String {
    let n = time.as_secs_f64().round();
    format!("{n} second{}", if n == 1.0 { "" } else { "s" })
}

impl Sandbox {
    pub fn new(settings: &Settings, lines: Lines) -> Self {
        let set = |level: &str| settings.amount(&format!("JARVIS_TOOL_BUDGET_{level}_MS"), 0.0);
        Self {
            set: [set("LOW"), set("MEDIUM"), set("HIGH")],
            to_stop: Duration::from_millis(settings.amount("JARVIS_TOOL_STOP_GRACE_MS", TO_STOP_MS) as u64),
            places: Default::default(),
            lines,
        }
    }

    fn time(&self, about: &About, needs: Option<Duration>) -> Duration {
        let set = self.set[about.level as usize];
        if set > 0.0 {
            return Duration::from_millis(set as u64);
        }
        usual(about.level).0.max(needs.unwrap_or_default().min(MOST))
    }

    /// The words the tool gives back; a failure begins with `Error:`.
    pub async fn run(&self, about: &About, tool: Arc<dyn Tool>, mut work: Work, origin: Origin) -> String {
        let name = &about.name;
        let most = usual(about.level).1;
        let Some(place) = Place::take(&self.places[about.level as usize], most) else {
            return format!(
                "Error: Sandbox concurrency limit reached for \"{}\" tools (max {most}). Try again shortly.",
                about.level.name()
            );
        };
        let begun = Instant::now();
        let budget = self.time(about, tool.needs(&work.args));
        if work.stop.is_stopped() {
            return format!("Error: Tool \"{name}\" aborted before sandbox execution.");
        }
        let clock = Arc::new(Clock::new(budget));
        let stop = work.stop.child();
        work.stop = stop.clone();
        work.clock = Some(Arc::clone(&clock));

        let (tell, mut result) = oneshot::channel();
        let args = Value::Object(work.args.clone());
        tokio::spawn({
            let (lines, origin, name, level) = (self.lines.clone(), origin.clone(), name.clone(), about.level);
            async move {
                let output = apart(tool, work).await.unwrap_or_else(|e| format!("Error: {e}"));
                drop(place);
                if level == Level::High {
                    let good = !output.to_lowercase().starts_with("error:");
                    lines.dangerous(&name, &args, good, begun.elapsed());
                }
                // Nobody waits any more.
                if let Err(output) = tell.send(output) {
                    lines.late(&origin, &name, begun.elapsed(), &output);
                }
            }
        });
        let ended = |output: Result<String, oneshot::error::RecvError>| {
            output.unwrap_or_else(|_| "Error: the tool broke while it ran".into())
        };
        let mut too_slow = false;
        tokio::select! {
            output = &mut result => return ended(output),
            () = clock.over() => {
                too_slow = true;
                stop.stop("the time is up");
            }
            () = stop.stopped() => {}
        }
        if let Ok(output) = tokio::time::timeout(self.to_stop, &mut result).await {
            if too_slow {
                tracing::warn!("{name} ended after its {} ms", budget.as_millis());
            }
            return ended(output);
        }
        let waited = begun.elapsed();
        self.lines
            .outcome_unknown(&origin, name, waited, if too_slow { "budget" } else { "cancelled" })
            .await;
        // Written first, then said. One that ended meanwhile has its line after that.
        result.close();
        if let Ok(output) = result.try_recv() {
            self.lines.late(&origin, name, begun.elapsed(), &output);
        }
        tracing::warn!("{name} did not stop; its place stays taken until it ends");
        let why = if too_slow {
            format!("ran past its {} s budget", budget.as_secs_f64().round())
        } else {
            "was cancelled".into()
        };
        format!(
            "Error: {OUTCOME_UNKNOWN}: Tool \"{name}\" {why} and did not stop within {} s; JARVIS stopped waiting for it after {}. It may still finish.",
            self.to_stop.as_secs_f64().round(),
            seconds(waited)
        )
    }
}
