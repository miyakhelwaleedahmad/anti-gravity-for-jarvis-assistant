//! The owner's three tools for goals: make one, ask about them, change one
//! (`core/goalTools.ts`).

use std::sync::Arc;

use jarvis_base::numbers::{number, trim};
use jarvis_base::{found, replaced};
use jarvis_core::tool::Look;
use jarvis_core::words::delegation::{self, Clock};
use jarvis_guard::risk::Args;
use jarvis_models::talk::Later;
use jarvis_tools::{Tool, Work};
use serde_json::{Map, Value, json};

use crate::book::{Book, New, criterion};
use crate::clip;
use crate::life::{Budget, Goal, Kind, Policy, Status};
use crate::plan::needs_screen;
use crate::run::Runner;
use crate::told::when;
use crate::when::{Schedule, zone_here};

fn no(why: impl std::fmt::Display) -> String {
    json!({"success": false, "error": why.to_string()}).to_string()
}

/// The goal a tool made or changed.
fn goal_in(output: &str) -> Option<String> {
    let said: Value = serde_json::from_str(output).ok()?;
    said["goalId"].as_str().map(str::to_owned)
}

/// Sentences with ";" or a new line between them.
fn sentences(text: &str) -> Vec<String> {
    let parts = text.split([';', '\n']).map(str::trim);
    parts.filter(|part| !part.is_empty()).map(str::to_owned).collect()
}

fn list(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(all)) => all
            .iter()
            .map(|one| one.as_str().map_or_else(|| one.to_string(), str::to_owned))
            .map(|one| one.trim().to_owned())
            .filter(|one| !one.is_empty())
            .collect(),
        Some(Value::String(text)) => sentences(text),
        _ => Vec::new(),
    }
}

/// "Compare … . Success criteria: a; b": the goal, and when it is reached.
fn criteria_in(objective: &str) -> Option<(String, Vec<String>)> {
    let hit = found!(
        r"^([\s\S]*?(?:[.!?;—–-]|\n))\s*success criteri(?:a|on)\s*(?:[:\-–—]|\b(?:are|is)\b)\s*([\s\S]*)$",
        "i",
        objective
    )?;
    let before = replaced!(hit.text(1), r"[\s.,;:—–-]+$", "", "").trim().to_owned();
    let criteria: Vec<String> = sentences(hit.text(2))
        .iter()
        .map(|one| replaced!(one, r"[\s.]+$", "", ""))
        .filter(|one| !one.is_empty())
        .collect();
    (!before.is_empty() && !criteria.is_empty()).then_some((before, criteria))
}

/// What the owner calls it, or what the time says.
pub fn kind(args: &Map<String, Value>) -> Kind {
    let text = |name: &str| args.get(name).and_then(Value::as_str).unwrap_or_default();
    Kind::named(text("kind")).unwrap_or_else(|| {
        let recurs = jarvis_base::hits!(
            "every|daily|weekday|hourly|monday|tuesday|wednesday|thursday|friday|saturday|sunday",
            "i",
            text("schedule")
        );
        if recurs { Kind::Recurring } else { Kind::Temporary }
    })
}

/// "in 3 hours", "tomorrow", or a date.
fn moment(text: &str, clock: &Clock) -> Option<i64> {
    let small = trim(text).to_lowercase();
    if small == "tomorrow" {
        return Some(clock.now_ms + crate::when::DAY);
    }
    let once = |text: &str| match delegation::schedule(text, clock) {
        Ok(delegation::Schedule::Once { at }) => Some(at),
        _ => None,
    };
    // A day without a time is the beginning of that day in Greenwich, as JavaScript reads it.
    let is_day = found!(r"^\d{4}-\d{2}-\d{2}$", &small).is_some();
    once(&small).or_else(|| once(&format!("{small}t00:00z")).filter(|_| is_day))
}

/// `goal_create`
pub struct Create(pub Arc<Book>);

impl Create {
    async fn create(&self, args: &Map<String, Value>) -> Result<String, String> {
        let text = |name: &str| args.get(name).and_then(Value::as_str).filter(|text| !text.is_empty());
        let now = self.0.now();
        let mut clock = Clock {
            now_ms: now,
            zone: zone_here(),
        };
        let kind = kind(args);
        let mut schedule = None;
        if let Some(said) = text("schedule") {
            let there = Clock {
                zone: text("timezone").map_or(clock.zone.clone(), |zone| zone.trim().to_owned()),
                ..clock.clone()
            };
            let read = Schedule::from(delegation::schedule(said, &there)?);
            if let Some(problem) = read.problem() {
                return Err(problem);
            }
            schedule = Some(read);
        }
        let mut deadline = None;
        if let Some(said) = text("deadline") {
            clock.now_ms = now;
            deadline = Some(moment(said, &clock).ok_or_else(|| format!("\"{said}\" is not a time I can read"))?);
        }
        let mut objective = text("objective").unwrap_or_default().to_owned();
        let mut criteria = list(args.get("success_criteria"));
        if criteria.is_empty()
            && let Some(both) = criteria_in(&objective)
        {
            (objective, criteria) = both;
        }
        let screen = args
            .get("allow_desktop")
            .is_some_and(|value| *value == true || *value == "true");
        if !screen && needs_screen(&objective) {
            // The old brain gave it to the research specialist, who has no hands.
            return Err(format!(
                "Goal not created: \"{}\" needs the screen. Ask me to do it now, or allow the goal to use the desktop.",
                clip(&objective, 60)
            ));
        }
        let most = args.get("max_tasks").and_then(Value::as_f64);
        if most.is_some_and(|most| most < 0.0) {
            return Err("Goal not created: budget maxTasks must be a positive number.".into());
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "not below 0")]
        let most = most.map(|most| most.ceil() as u64);
        let new = New {
            kind,
            objective,
            title: text("title").unwrap_or_default().to_owned(),
            priority: args.get("priority").and_then(Value::as_f64),
            success_criteria: criteria.iter().map(|one| criterion(one)).collect(),
            milestones: list(args.get("milestones")),
            schedule,
            policy: Policy {
                allow_desktop: screen,
                deadline,
                ..Policy::default()
            },
            budget: most.map(|most| Budget {
                max_tasks: Some(most),
                ..Budget::default()
            }),
            ..New::default()
        };
        let (goal, _) = self.0.create(new).await?;
        let next = goal.next_run_at.filter(|next| *next > now);
        let next = next.map_or_else(
            || " I am starting on it now in the background.".to_owned(),
            |next| format!(" It first runs {}.", when(next, now)),
        );
        let title = clip(&goal.description, 80);
        let mut said = json!({
            "success": true, "goalId": goal.id, "kind": kind.name(),
            "message": format!(
                "Goal recorded, sir: \"{title}\" ({}).{next} Ask \"goal status\" to follow it.", kind.name()
            ),
        });
        if let Some(schedule) = &goal.schedule {
            said["schedule"] = schedule.told().into();
        }
        Ok(said.to_string())
    }
}

impl Tool for Create {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move { Ok(self.create(&work.args).await.unwrap_or_else(no)) })
    }

    fn look<'a>(&'a self, _: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            let Some(id) = goal_in(output) else {
                return Some(Ok(Look::Failed("no goal was recorded".into())));
            };
            let told = self.0.look(&id, |goal| (goal.kind.name(), goal.status.name()));
            Some(Ok(match told {
                Some((kind, status)) => Look::Verified(format!("the goal store holds {id} ({kind}, {status})")),
                None => Look::Failed(format!("goal {id} is not in the goal store")),
            }))
        })
    }
}

/// `goal_status`
pub struct Ask(pub Arc<Book>);

impl Tool for Ask {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move { Ok(self.0.all().told(work.word("goal"), self.0.now())) })
    }
}

/// `goal_control`
pub struct Control(pub Arc<Runner>);

impl Control {
    async fn control(&self, action: &str, which: &str, value: &Value) -> Result<(String, String), String> {
        let runner = &self.0;
        let book = &runner.book;
        let goal = book.all().meant(which).cloned();
        let Some(goal) = goal else {
            let which = if which.is_empty() { "latest" } else { which };
            return Err(format!("No goal matches \"{which}\"."));
        };
        let name = format!("\"{}\"", clip(&goal.description, 60));
        let how = |id: &str| book.look(id, |goal| goal.status).unwrap_or(goal.status).name();
        let id = goal.id.as_str();
        let told = |done: bool, said: &str, not: String| {
            if done {
                Ok((id.to_owned(), format!("{said} {name}, sir.")))
            } else {
                Err(format!("{name} is {not}."))
            }
        };
        let text = match value {
            Value::String(text) => trim(text).to_owned(),
            Value::Null => String::new(),
            other => other.to_string(),
        };
        match action {
            "pause" => {
                let done = book.pause(id, "paused by the user").await;
                told(done, "Paused", format!("{} and cannot be paused", how(id)))
            }
            "resume" => {
                let done = book.resume(id).await;
                told(done, "Resumed", format!("{} and cannot be resumed", how(id)))
            }
            "cancel" => {
                let done = book.cancel(id, "cancelled by the user").await;
                told(done, "Cancelled", format!("already {}", how(id)))
            }
            "confirm" => {
                let done = runner.confirm(id).await;
                if done {
                    Ok((id.to_owned(), format!("Marked {name} as done, sir.")))
                } else {
                    let how = how(id);
                    Err(format!("{name} is not waiting for your review (it is {how})."))
                }
            }
            "priority" => {
                let wanted = Some(number(&text)).filter(|wanted| wanted.is_finite() && !value.is_null());
                let wanted = wanted.ok_or("Give a priority from 1 to 10.")?;
                let now = book.prefer(id, wanted).await.unwrap_or(goal.priority);
                Ok((id.to_owned(), format!("{name} now has priority {now}, sir.")))
            }
            "feedback" => {
                if text.is_empty() {
                    return Err("What should I learn from it?".into());
                }
                Ok((id.to_owned(), runner.learn_from_owner(id, &text).await))
            }
            _ => Err("action must be pause, resume, cancel, confirm, priority or feedback".into()),
        }
    }
}

impl Tool for Control {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let value = work.args.get("value").cloned().unwrap_or_default();
            let done = self.control(work.word("action"), work.word("goal"), &value).await;
            Ok(match done {
                Ok((goal, message)) => json!({"success": true, "goalId": goal, "message": message}).to_string(),
                Err(why) => no(why),
            })
        })
    }

    /// Whether the goal is now what the owner wanted.
    fn look<'a>(&'a self, args: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            let Some(id) = goal_in(output) else {
                return Some(Ok(Look::Unverifiable("nothing was changed".into())));
            };
            let Some(goal) = self.0.book.look(&id, Goal::clone) else {
                return Some(Ok(Look::Failed("the goal is no longer in the store".into())));
            };
            use Status::{Blocked, Cancelled, Completed, Failed, Paused, Waiting};
            let action = args.get("action").and_then(Value::as_str).unwrap_or_default();
            let is_so = match action {
                "pause" => goal.status == Paused,
                "resume" => !matches!(goal.status, Paused | Blocked | Failed | Cancelled),
                "cancel" => goal.status == Cancelled,
                "confirm" => goal.status == Completed || (goal.kind == Kind::Permanent && goal.status == Waiting),
                // `create` and `prefer` say themselves what it became.
                "priority" => output.contains(&format!("priority {},", goal.priority)),
                _ => goal.history.iter().any(|one| one.event == "feedback"),
            };
            let now = goal.status.name();
            Some(Ok(if !is_so {
                Look::Failed(format!("the goal is {now}"))
            } else if action == "priority" {
                Look::Verified(format!("the goal is now {now}, priority {}", goal.priority))
            } else {
                Look::Verified(format!("the goal is now {now}"))
            }))
        })
    }
}
