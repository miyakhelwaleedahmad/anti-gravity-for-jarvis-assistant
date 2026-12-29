//! `action_history`: what JARVIS did just now, or the tasks of a day
//! (`core/tools/historyTool.ts`), so that "what did you do?" is answered from
//! what was written down.

use std::sync::Arc;

use jarvis_base::numbers::trim;
use jarvis_base::secrets::redact_value;
use jarvis_base::text::first;
use jarvis_base::time::iso;
use jarvis_core::request::around::World;
use jarvis_guard::gate::Decided;
use jarvis_guard::risk::Args;
use jarvis_memory::diary::{Diary, day};
use jarvis_models::talk::Later;
use jarvis_tools::registry::{Books, Tried};
use jarvis_tools::{Tool, Work};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use crate::report::{Report, as_number, round, said};

pub struct History {
    /// Of the registry.
    pub books: Arc<Books>,
    pub diary: Arc<Diary>,
    /// For the clock and the owner's time zone.
    pub world: Arc<dyn World>,
}

impl Tool for History {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let text = |name: &str| trim(&work.args.get(name).map(|v| said(Some(v))).unwrap_or_default()).to_owned();
            let (asked, about, most) = (text("day"), text("about"), most(&work.args));
            if asked.is_empty() && about.is_empty() {
                return Ok(just_now(&self.books.latest(most), &work.guard().gate.decisions(most)));
            }
            tokio::task::spawn_blocking(move || self.tasks(&asked, &about, most))
                .await
                .map_err(|_| "the log of tasks could not be read".into())
        })
    }
}

fn most(args: &Args) -> usize {
    let asked = args.get("limit").map_or(10.0, |limit| as_number(Some(limit)));
    if asked.is_finite() {
        round(asked).clamp(1.0, 50.0) as usize
    } else {
        10
    }
}

fn just_now(tried: &[Tried], decided: &[Decided]) -> String {
    let calls = tried.iter().map(|call| {
        let mut line = json!({
            "tool": call.tool, "args": call.args, "success": call.success, "at": iso(call.timestamp),
            "durationMs": call.duration_ms,
        });
        if let Some(why) = &call.error {
            line["error"] = first(why, 200).into();
        }
        line
    });
    let approvals = decided.iter().map(|d| {
        json!({
            "action": d.action, "target": d.target, "risk": d.risk, "approved": d.approved, "by": d.by.word(),
            "at": iso(d.at),
        })
    });
    let report = Report::default()
        .with("calls", redact_value(calls.collect()))
        .with("approvals", redact_value(approvals.collect()));
    report.pretty()
}

impl History {
    fn tasks(&self, asked: &str, about: &str, most: usize) -> String {
        let clock = self.world.clock();
        let zone = TimeZone::get(&clock.zone).unwrap_or(TimeZone::UTC);
        let on = if asked.is_empty() {
            None
        } else {
            match day(asked, clock.now_ms, &zone) {
                Some(on) => Some(on),
                None => return "Error: action_history needs day as \"today\", \"yesterday\" or YYYY-MM-DD.".into(),
            }
        };
        let about = Some(about).filter(|about| !about.is_empty());
        let tasks = self.diary.tasks(on.as_deref(), about, most, &zone);
        if tasks.is_empty() {
            let what: Vec<String> = [
                on.map(|on| format!("on {on}")),
                about.map(|about| format!("about \"{about}\"")),
            ]
            .into_iter()
            .flatten()
            .collect();
            let what = what.join(" ");
            return format!("No task {what} is in the log. Say that you have no record of it; do not guess.");
        }
        let tasks = tasks.into_iter().map(|task| {
            let at = Timestamp::from_millisecond(task.at).unwrap_or_default();
            let at = at
                .to_zoned_datetime(zone.clone())
                .strftime("%Y-%m-%d %H:%M")
                .to_string();
            json!({"at": at, "asked": task.asked, "ended": task.ended})
        });
        let tasks: Value = tasks.collect();
        Report::default().with("tasks", redact_value(tasks)).pretty()
    }
}
