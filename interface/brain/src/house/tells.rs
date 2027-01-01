//! What the parts tell the owner, the window and each other.

use std::sync::Arc;
use std::time::Duration;

use jarvis_agents::hand as agents;
use jarvis_base::text::first;
use jarvis_core::request::around;
use jarvis_goals as goals;
use jarvis_guard::gate::Front;
use jarvis_guard::question::Caller;
use jarvis_health::first::{Failing, Goal as Told, Kind, Moment, words};
use jarvis_health::heal::{Later, Voice, Voices};
use jarvis_health::own::Said;
use jarvis_health::problems::Failure;
use jarvis_memory::store::New;
use jarvis_tools::registry::{Tried, Watch};

use jarvis_voice::ear::Orders;
use jarvis_voice::line::Role;
use jarvis_voice::mouth::Mouth;
use jarvis_voice::programs::Reports;

use super::House;
use super::console::print;

/// The whole of JARVIS, for a part that asks something of it.
#[derive(Clone)]
pub struct Of(pub Arc<House>);

impl Front for Of {
    fn show(&self, text: &str) {
        print(text);
    }

    fn say(&self, text: &str) {
        self.0.mouth.speak(text, true);
    }

    /// The wake word goes on without "Jarvis" until the time to answer is over.
    fn listening(&self, how_long: Duration) {
        let seconds = how_long.as_secs_f64().ceil().max(1.0) as u64;
        self.0.line.order(Role::WakeWord, "context_active", Some(seconds));
    }
}

/// The answers of JARVIS: aloud at the PC, or written on the phone that asked.
pub struct Speaks {
    pub mouth: Arc<Mouth>,
    pub house: Of,
}

impl around::Voice for Speaks {
    fn say(&self, text: &str) {
        self.mouth.say(text);
    }

    fn show(&self, text: &str) {
        self.mouth.show(text);
    }

    fn tell(&self, to: &Caller, text: &str) {
        self.house.0.tell_phone(to, text);
    }

    fn hush(&self) {
        self.mouth.hush();
    }

    fn is_speaking(&self) -> bool {
        self.mouth.is_speaking()
    }
}

fn role(which: Voice) -> Role {
    match which {
        Voice::Speaking => Role::Speaking,
        Voice::Hearing => Role::Hearing,
        Voice::WakeWord => Role::WakeWord,
    }
}

impl Voices for Of {
    fn restart(&self, which: Voice) -> Later<'_, Result<(), String>> {
        Box::pin(async move {
            let programs = self.0.rest().and_then(|rest| rest.programs.get());
            match programs {
                Some(programs) => programs.restart(which.label()).await,
                None => Err(format!(
                    "{} is not started by JARVIS in this run, so it cannot be restarted from here",
                    which.label()
                )),
            }
        })
    }

    fn is_connected(&self, which: Voice) -> bool {
        self.0.line.is_here(role(which))
    }

    fn check(&self, text: &str) {
        self.0.mouth.speak(text, true);
    }

    fn tell(&self, text: &str) {
        self.0.aloud.say(text);
    }
}

impl Reports for Of {
    fn broke(&self, program: &str, why: &str) {
        let line = match program {
            "tts" => Some("brain_to_tts"),
            "stt" => Some("stt_to_brain"),
            "wakeword" => Some("wake_to_stt"),
            _ => None,
        };
        self.0.problems.note(&Failure {
            part: format!("service:{program}"),
            message: why.to_owned(),
            pipeline: line.map(str::to_owned),
            ..Failure::default()
        });
        let last = why.lines().last().unwrap_or(why);
        self.0.alert("warning", program, last, false);
    }

    fn tell(&self, text: &str) {
        self.0.aloud.say(text);
        self.0.alert("critical", "voice", text, false);
    }
}

impl House {
    /// Something the owner should know: in the window, in the log, and aloud when it is bad.
    pub(super) fn alert(&self, severity: &'static str, from: &str, message: &str, aloud: bool) {
        if self.aloud.raise(severity, from, message, aloud)
            && let Some(rest) = self.rest()
        {
            rest.live.alert(severity, message);
        }
    }
}

impl agents::Home for Of {
    fn say(&self, text: &str) {
        self.0.aloud.say(text);
    }

    fn show(&self, text: &str) {
        print(text);
    }

    fn tell(&self, to: &Caller, text: &str) {
        self.0.tell_phone(to, text);
    }

    fn remember(&self, fact: &str, weight: f64) -> Result<(), String> {
        let rest = self.0.rest().ok_or("the memory is not there yet")?;
        rest.keeper.remember(&New {
            importance: weight,
            source: "agent",
            ..New::said(fact)
        })
    }
}

impl goals::run::Home for Of {
    fn say(&self, text: &str) {
        self.0.aloud.say(text);
    }

    fn remember(&self, fact: &goals::learn::Fact) {
        let Some(rest) = self.0.rest() else { return };
        let new = New {
            importance: fact.weight,
            source: "goal_learning",
            ..New::said(&fact.text)
        };
        if let Err(why) = rest.keeper.remember(&new) {
            tracing::warn!("what was learnt from a goal is not kept: {why}");
        }
    }

    fn broke(&self, failure: &goals::recover::Failure, goal: &str, task: &str) -> Option<String> {
        let noted = self.0.problems.note(&Failure {
            part: "goal_runtime".into(),
            message: failure.message.clone(),
            code: failure.code.clone(),
            goal: Some(goal.to_owned()),
            task: Some(task.to_owned()),
            ..Failure::default()
        });
        Some(noted.issue.issue_id)
    }
}

/// The voice's own orders: everything about self-healing.
impl Orders for Of {
    fn heard(&self, text: &str, woken: bool) -> Option<String> {
        if let Some(reply) = self.0.phone_order(text, false) {
            print(&format!("[JARVIS] {}", reply.text));
            return Some(reply.spoken);
        }
        let reply = self.0.rest()?.own.answer(text, Said::Spoken { woken })?;
        print(&reply.text);
        if let Some(later) = reply.later {
            tokio::spawn(async move {
                if let Ok(report) = later.await {
                    print(&report);
                }
            });
        }
        Some(reply.spoken)
    }
}

/// Every call of a tool: for JARVIS's health, its problems, and the self-aware layer.
impl Watch for Of {
    fn tried(&self, tried: &Tried) {
        let at = i64::try_from(tried.timestamp).unwrap_or_default();
        let error = tried.error.as_deref();
        self.0.note_tool(&tried.tool, error, at);
        if let Some(rest) = self.0.rest() {
            rest.layer.called(&tried.tool, error, at);
            if tried.success {
                rest.improve.worked(&tried.tool);
            }
        }
    }

    fn looked(&self, tool: &str, good: bool, evidence: &str) {
        if let Some(rest) = self.0.rest() {
            rest.layer.checked(tool, good);
        }
        if !good {
            tracing::warn!("{tool} said it did it, and it did not: {}", first(evidence, 200));
        }
    }
}

/// JARVIS begins to speak: when, and about what.
impl Moment for Of {
    fn is_good(&self) -> bool {
        let scene = self.0.rest().and_then(|rest| rest.layer.scene());
        // Nobody sees the owner: that counts as no.
        scene.is_some_and(|scene| scene.is_a_good_moment())
    }

    fn is_asked(&self) -> bool {
        self.0.rest().is_some_and(|rest| rest.guard.gate.waiting().is_some())
    }

    fn words(&self, kind: Kind, about: &str, since: Option<i64>) -> Option<String> {
        let rest = self.0.rest()?;
        let goals: Vec<Told> = rest.book.all().managed().map(super::knows::told).collect();
        let past = rest.registry.books().past(about);
        let failing = Failing {
            name: about.to_owned(),
            in_a_row: past.failed_in_a_row.into(),
            why: past.last_failure.unwrap_or_default(),
        };
        let failing: Vec<Failing> = (failing.in_a_row > 0).then_some(failing).into_iter().collect();
        words(kind, about, since, &goals, &failing, (self.0.now)())
    }

    fn speak<'a>(&'a self, text: &'a str) -> Later<'a, bool> {
        Box::pin(async move {
            let is_quiet = self.0.is_quiet();
            if is_quiet {
                self.0.mouth.speak(text, false);
            }
            is_quiet
        })
    }
}
