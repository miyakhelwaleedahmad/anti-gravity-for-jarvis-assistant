//! Handing a task over, asking about it and stopping it: the three tools for the
//! owner's words, and what happens when a task is over (`core/agents/jarvisAgents.ts`).

use std::sync::Arc;
use std::time::Duration;

use jarvis_base::time::iso;
use jarvis_core::words::delegation::specialist;
use jarvis_guard::question::{Caller, Source};
use jarvis_models::talk::Later;
use jarvis_tools::{Tool, Work};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::crew::{Answer, Crew, Order, State, StoppedBy};
use crate::roles::{CHECKING, CODING, DATA, RESEARCH, SPECIALISTS};
use crate::told::{report, report_of_check, sentences, speech};
use crate::work::spoken;
use crate::work::verify::{Verdict, Verification, to_check};

/// Where a result goes when nobody waits for it any more.
pub trait Home: Send + Sync {
    /// Said when JARVIS is not talking; until then it waits.
    fn say(&self, text: &str);
    /// The whole of it, for the eyes.
    fn show(&self, text: &str);
    /// Both, for the phone it was asked from.
    fn tell(&self, _to: &Caller, _text: &str) {}
    /// A fact that was checked. `weight`: 1 to 10.
    fn remember(&self, fact: &str, weight: f64) -> Result<(), String>;
}

impl Crew {
    /// Whether another agent has to look at this before it counts.
    pub fn needs_check(&self, answer: &Answer) -> bool {
        self.settings.raw("JARVIS_AGENT_VERIFY") != Some("0")
            && answer.status == State::Completed
            && answer.specialist.role != CHECKING
            && ([RESEARCH, DATA, CODING].contains(&answer.specialist.role) || !answer.conflicts.is_empty())
    }

    /// The Verification Agent's look at a result. `None`: it did not come to an end.
    pub async fn check(&self, answer: &Answer, request: &str) -> Option<Verification> {
        let role = answer.specialist.role;
        let limit = self.settings.text("JARVIS_AGENT_VERIFY_TIMEOUT_MS");
        let limit = limit.map(jarvis_base::numbers::number);
        let limit = limit.filter(|ms| (500.0..=300_000.0).contains(ms)).unwrap_or(20_000.0);
        let order = Order {
            request: format!("Verify: {}", jarvis_base::text::first(request, 200)),
            specialist: CHECKING.into(),
            task: Some(format!("Verify the {}'s result", spoken(role).unwrap_or(role))),
            input: Map::from_iter([("verify".to_owned(), to_check(answer))]),
            within: Some(Duration::from_secs_f64(limit / 1_000.0)),
            ..Order::default()
        };
        let begun = match self.begin(order) {
            Ok(begun) => begun,
            Err(refused) => {
                tracing::warn!("the check did not run: {refused}");
                return None;
            }
        };
        let checked = begun.answer().await;
        let data = checked.specialist.data.get("verification")?;
        Verification::deserialize(data)
            .ok()
            .filter(|_| checked.status == State::Completed)
    }

    /// Keeps an answer and up to three strong findings. Only what was verified
    /// becomes a memory; everything else stays in the archive. Gives how many.
    pub fn keep_known(&self, answer: &Answer, request: &str, checked: Option<&Verification>, home: &dyn Home) -> usize {
        if answer.status != State::Completed || self.settings.raw("JARVIS_AGENT_MEMORY") == Some("0") {
            return 0;
        }
        if checked.map(|checked| checked.verdict) != Some(Verdict::Verified) {
            let root = &answer.root_task_id;
            tracing::info!("not remembered, because it was not verified. All of it is in data/agents/{root}.json");
            return 0;
        }
        let day = iso(u64::try_from((self.now)()).unwrap_or_default());
        let fact = format!(
            "Research ({}) \"{}\": {}",
            jarvis_base::text::first(&day, 10),
            jarvis_base::text::first(request, 120),
            sentences(&answer.answer, 300)
        );
        let mut strong: Vec<_> = answer
            .findings
            .iter()
            .filter(|one| one.confidence >= 0.75 && !one.is("tool-result"))
            .collect();
        strong.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
        let few = strong
            .iter()
            .take(3)
            .map(|one| (jarvis_base::text::first(&one.text, 300).to_owned(), 4.0));
        let mut kept = 0;
        for (fact, weight) in std::iter::once((fact, 6.0)).chain(few) {
            match home.remember(&fact, weight) {
                Ok(()) => kept += 1,
                Err(why) => {
                    tracing::warn!("a result could not be remembered: {why}");
                    break;
                }
            }
        }
        kept
    }

    /// Waits for a task of the owner, has it checked, shows it, keeps it and says it.
    async fn see_through(
        self: Arc<Self>,
        begun: crate::crew::Begun,
        request: String,
        caller: Option<Caller>,
        home: Arc<dyn Home>,
    ) {
        let answer = begun.answer().await;
        let needs = self.needs_check(&answer);
        let checked = if needs {
            self.check(&answer, &request).await
        } else {
            None
        };
        let mut shown = report(&answer);
        if needs {
            shown.push('\n');
            shown += &report_of_check(checked.as_ref());
        }
        home.show(&shown);
        self.keep_known(&answer, &request, checked.as_ref(), &*home);
        let said = speech(&answer, checked.as_ref());
        match &caller {
            Some(caller) => home.tell(caller, &shown),
            None if !said.is_empty() => home.say(&said),
            None => {}
        }
    }
}

fn no(why: impl std::fmt::Display) -> String {
    json!({"success": false, "error": why.to_string()}).to_string()
}

/// `delegate_task`
pub struct HandOver {
    pub crew: Arc<Crew>,
    pub home: Arc<dyn Home>,
}

impl Tool for HandOver {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let task = work.word("task").trim().to_owned();
            if task.is_empty() {
                return Ok(no("delegate_task needs a task"));
            }
            let named = work.word("specialist");
            let known = SPECIALISTS.iter().find(|role| role.role == named);
            let who = known.map_or_else(|| specialist(&task), |role| role.role);
            let order = Order {
                request: task.clone(),
                source: work.who.source.unwrap_or(Source::Cli),
                caller: work.who.caller.clone(),
                specialist: who.into(),
                ..Order::default()
            };
            let begun = match self.crew.begin(order) {
                Ok(begun) => begun,
                Err(refused) => return Ok(no(refused)),
            };
            let said = json!({
                "success": true,
                "message": format!(
                    "The {} is working on it in the background. I will report when it is done; ask \"what are your \
                     agents doing\" to follow it.",
                    spoken(who).unwrap_or(who)
                ),
                "rootTaskId": begun.root, "taskId": begun.task, "specialist": who,
            });
            let caller = work.who.caller.clone();
            tokio::spawn(self.crew.clone().see_through(begun, task, caller, self.home.clone()));
            Ok(said.to_string())
        })
    }
}

/// `agent_status`
pub struct Ask(pub Arc<Crew>);

impl Tool for Ask {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let agent = work.args.get("agent").and_then(Value::as_str);
            Ok(self.0.answer_about(work.word("question"), agent))
        })
    }
}

/// `cancel_agent_task`
pub struct StopWork(pub Arc<Crew>);

impl Tool for StopWork {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let crew = &self.0;
            let mut open: Vec<(String, String)> = crew.look_at_all(|runs| {
                let open = runs.iter().rev().filter(|run| run.ended.is_none());
                open.map(|run| (run.id.clone(), run.request.clone())).collect()
            });
            if open.is_empty() {
                let said = json!({"success": true, "message": "No agents are working, sir.", "stopped": 0});
                return Ok(said.to_string());
            }
            if work.word("which") != "all" {
                open.truncate(1);
            }
            for (root, _) in &open {
                crew.stop(root, "stopped by the user", StoppedBy::User);
            }
            // A moment, so that it can be said that they have stopped.
            let is_over = || {
                open.iter()
                    .all(|(root, _)| crew.look(root, |run| run.ended.is_some()).unwrap_or(true))
            };
            for _ in 0..60 {
                if is_over() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let what = match open.as_slice() {
                [(_, request)] => format!("\"{}\"", jarvis_base::text::first(request, 60)),
                all => format!("{} tasks", all.len()),
            };
            let roots: Vec<&String> = open.iter().map(|(root, _)| root).collect();
            let said = json!({
                "success": true, "message": format!("Stopped {what} and all its agents, sir."), "stopped": roots.len(),
                "rootTaskIds": roots,
            });
            Ok(said.to_string())
        })
    }
}
