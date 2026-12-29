//! The owner's tools for JARVIS itself (`core/tools/selfCheckTool.ts`,
//! `selfRepairTool.ts`, `improvementsTool.ts`, `speakFirstTool.ts`).

use std::sync::Arc;

use jarvis_guard::question::Source;
use jarvis_guard::risk::Args;
use jarvis_mind::facts::Picture;
use jarvis_tools::{Look, Tool, Work};
use serde_json::{Value, json};

use crate::check::{Agents, Before, Look as Mirror, Mode as Check, Report, Waiting, Whole};
use crate::heal::Later;
use crate::ledger::Ledger;
use crate::own::Own;

use crate::first::{FirstWords, Mode, Verdict};
use crate::improve::{Improvements, told};

fn no(why: &str) -> Value {
    json!({"success": false, "error": why})
}

/// `improvements`. `is_owner`: an agent may read, and nothing more.
pub fn improve(it: &Improvements, action: &str, id: &str, is_owner: bool) -> Value {
    let list = it.view();
    if action == "list" {
        let items = list.iter().take(10).map(|one| {
            json!({
                "id": one.id, "part": one.part, "why": one.why, "times": one.times,
                "repair": one.repair.as_ref().map(|repair| repair.result),
            })
        });
        let items: Vec<Value> = items.collect();
        return json!({"success": true, "message": told(&list), "items": items});
    }
    if !is_owner {
        return no("Only the owner can change this.");
    }
    let first = list.first().map(|one| one.id.as_str()).unwrap_or_default();
    let id = if id.trim().is_empty() { first } else { id.trim() };
    if !list.iter().any(|one| one.id == id) {
        return no("There is no such proposal.");
    }
    match action {
        "write" => match it.write(id) {
            Ok(path) => {
                tracing::info!("the proposal for {id} is in {}", path.display());
                let said = "The proposal is written down, sir. The path is in the console.";
                json!({"success": true, "id": id, "path": path, "message": said})
            }
            Err(why) => no(&why),
        },
        "not_now" => {
            it.not_now(id);
            json!({"success": true, "id": id, "message": "I will leave that for 30 days, sir."})
        }
        "done" => {
            it.done(id);
            json!({"success": true, "id": id, "message": "Good, sir. I will count whether it still happens."})
        }
        _ => no(&format!("Unknown action \"{}\"", crate::clip(action, 20))),
    }
}

/// `speak_first`. `is_owner`: only the owner decides it, and no agent.
pub fn speak_first(it: &FirstWords, action: &str, id: &str, is_owner: bool) -> Value {
    if action == "status" {
        let mode = it.mode();
        return json!({"success": true, "mode": mode, "message": mode.told()});
    }
    if !is_owner {
        return no("Only the owner can change this.");
    }
    let verdict = match action {
        "useful" => Some(Verdict::Useful),
        "unwanted" => Some(Verdict::Unwanted),
        _ => None,
    };
    if let Some(verdict) = verdict {
        return if it.judge(id, verdict) {
            json!({"success": true, "message": "Noted, sir."})
        } else {
            no("There is no such message.")
        };
    }
    let Some(mode) = Mode::named(action) else {
        return no(&format!("Unknown action \"{}\"", crate::clip(action, 20)));
    };
    it.set(mode);
    json!({"success": true, "mode": mode, "message": mode.told()})
}

/// What the self-check needs from the rest of JARVIS.
pub trait Myself: Send + Sync {
    /// The voice programs that are connected; `None`: not known yet.
    fn connected(&self) -> Option<Vec<String>>;
    /// What the owner allows now (`check::permission`).
    fn permission(&self) -> String;
    fn picture(&self) -> Option<Picture> {
        None
    }
    /// Asks the services, Chrome and Windows. It starts nothing.
    fn whole(&self) -> Later<'_, Whole>;
    /// What was going on when the owner asked.
    fn before(&self) -> Option<Before>;
    fn goals(&self) -> Vec<Waiting>;
    fn agents(&self) -> Agents;
}

/// JARVIS looks at itself.
pub struct Checks {
    pub own: Arc<Own>,
    pub ledger: Arc<Ledger>,
    pub me: Arc<dyn Myself>,
}

impl Checks {
    /// Looks with everything that is known now.
    fn with<T>(&self, look: impl FnOnce(&Mirror<'_>) -> T) -> T {
        let (connected, picture) = (self.me.connected(), self.me.picture());
        look(&Mirror {
            runs: &self.own.runs,
            ledger: &self.ledger,
            connected: connected.as_deref(),
            permission: self.me.permission(),
            picture: picture.as_ref(),
        })
    }

    pub async fn check(&self, mode: Check) -> Report {
        match mode {
            Check::Quick => self.with(|look| look.health(None)),
            Check::Full => {
                let whole = self.me.whole().await;
                self.with(|look| look.health(Some(&whole)))
            }
            Check::Report => self.with(|look| look.repairs()),
            Check::Stuck => {
                let before = self.me.before();
                let (goals, agents) = (self.me.goals(), self.me.agents());
                self.with(|look| look.stuck(before.as_ref(), &goals, &agents))
            }
        }
    }

    /// "How are you?"
    pub fn how(&self) -> String {
        self.with(|look| look.how())
    }
}

/// `self_check`
pub struct SelfCheck(pub Arc<Checks>);

impl Tool for SelfCheck {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let mode = Check::named(work.word("mode")).unwrap_or(Check::Quick);
            let report = self.0.check(mode).await;
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())
        })
    }
}

/// `self_repair`
pub struct SelfRepair(pub Arc<Checks>);

impl Tool for SelfRepair {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let source = match work.who.source {
                Some(Source::Voice) => Some("voice"),
                Some(_) => Some("cli"),
                None => None,
            };
            let check = || self.0.with(|look| look.health(None).spoken);
            // It goes on by itself, and tells the owner at the end.
            let done = self.0.own.act(work.word("action"), source, check);
            let mut told = json!({ "spoken": done.spoken });
            if let Some((run, status)) = done.run {
                (told["runId"], told["status"]) = (json!(run), json!(status));
            }
            Ok(told.to_string())
        })
    }
}

/// `improvements`
pub struct Improve(pub Arc<Improvements>);

impl Tool for Improve {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let action = match work.word("action") {
                "" => "list",
                action => action,
            };
            Ok(improve(&self.0, action, work.word("id"), work.who.agent.is_none()).to_string())
        })
    }

    fn look<'a>(&'a self, args: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            let action = args.get("action").and_then(Value::as_str).unwrap_or("list");
            if action == "list" {
                return Some(Ok(Look::Verified("it was only read".into())));
            }
            let told: Value = serde_json::from_str(output).unwrap_or_default();
            let id = told["id"].as_str().unwrap_or_default();
            let now = self.0.now();
            let is_so = match (action, self.0.on_disk(id)) {
                ("write", _) => {
                    let text = told["path"].as_str().map(std::fs::read_to_string);
                    text.is_some_and(|text| text.is_ok_and(|text| text.contains(id)))
                }
                ("not_now", Some((until, _))) => until.is_some_and(|until| until > now),
                (_, Some((_, at))) => at.is_some_and(|at| now - at < 60_000),
                _ => false,
            };
            Some(Ok(kept(is_so)))
        })
    }
}

/// `speak_first`
pub struct SpeakFirst(pub Arc<FirstWords>);

impl Tool for SpeakFirst {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let action = match work.word("action") {
                "" => "status",
                action => action,
            };
            Ok(speak_first(&self.0, action, work.word("id"), work.who.agent.is_none()).to_string())
        })
    }

    /// It must still be so after a new start.
    fn look<'a>(&'a self, args: &'a Args, _: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            let text = |name: &str| args.get(name).and_then(Value::as_str).unwrap_or_default();
            let action = text("action");
            if matches!(action, "" | "status") {
                return Some(Ok(Look::Verified("it was only read".into())));
            }
            let on_disk = self.0.on_disk(text("id"));
            let is_so = on_disk.is_some_and(|(mode, verdict)| match action {
                "useful" => verdict == Some(Verdict::Useful),
                "unwanted" => verdict == Some(Verdict::Unwanted),
                _ => Mode::named(action) == Some(mode),
            });
            Some(Ok(kept(is_so)))
        })
    }
}

fn kept(is_so: bool) -> Look {
    if is_so {
        Look::Verified("it is on disk".into())
    } else {
        Look::Failed("it is not on disk".into())
    }
}
