//! The rules of the goals, one by one: held against tests/recordings/goals.jsonl.

use std::path::Path;

use jarvis_base::signature::{Kind as Trouble, headline, plain};
use jarvis_base::time::iso;
use jarvis_goals::book::{New, new_task};
use jarvis_goals::hand::kind;
use jarvis_goals::life::{Class, Effects, Goal, Status, Waits};
use jarvis_goals::plan::{Input, Planned, allowed, effects, needs_screen, problem, single};
use jarvis_goals::recover::{Again, Asked, Failure, Then, decide};
use jarvis_goals::when::{DAY, Schedule, moment, zone_here};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const NOW: i64 = 1_798_459_200_000;

fn when(at: Option<i64>) -> Value {
    json!(at.map(|at| iso(u64::try_from(at).unwrap())))
}

fn failure(of: &Value) -> Failure {
    let text = |name: &str| of[name].as_str().unwrap_or_default().to_owned();
    let causes = of["causes"].as_array().into_iter().flatten();
    Failure {
        class: None,
        code: text("code"),
        message: text("message"),
        asked: match of["approval"].as_str() {
            Some("timeout") => Some(Asked::TimedOut),
            Some("unavailable") => Some(Asked::Unavailable),
            Some("denied") => Some(Asked::Denied),
            _ => None,
        },
        tool: String::new(),
        causes: causes.map(|one| one.as_str().unwrap().to_owned()).collect(),
    }
}

fn after(asked: &Value) -> Value {
    let failure = failure(&asked["failure"]);
    let mut task = new_task("t".into(), "look", "look", "research_agent", NOW);
    task.attempts = u32::try_from(asked["attempts"].as_u64().unwrap()).unwrap();
    task.side_effects = serde_json::from_value(asked["sideEffects"].clone()).unwrap();
    let class = failure.classify();
    let next = decide(
        &task,
        &failure,
        class,
        asked["toolCalls"].as_u64(),
        NOW,
        &Again::default(),
    );
    let mut told = json!({
        "class": class, "taskStatus": next.task, "countsAsAttempt": next.counts, "action": next.action,
        "goal": match next.then {
            Then::GoOn => "continue",
            Then::PlanAnew => "replan",
            Then::Wait(_) => "wait",
            Then::Block => "block",
        },
        "signature": {
            "id": failure.signature(), "component": failure.part(),
            "category": Trouble::of(headline(&failure.message), &failure.code).name(),
        },
    });
    if let Then::Wait(what) = next.then {
        told["goalWaitingFor"] = json!(what);
    }
    if class == Class::Inconclusive {
        // Nobody read it: a goal that is blocked waits for nothing.
        told["goalWaitingFor"] = json!(Waits::Review);
    }
    if let Some(at) = next.again_at {
        told["againAfterMs"] = json!(at - NOW);
    }
    for (name, one) in [("advice", json!(next.advice)), ("waitingFor", json!(next.waits))] {
        if !one.is_null() {
            told[name] = one;
        }
    }
    told
}

fn schedule(of: &Value) -> Value {
    let Ok(schedule) = serde_json::from_value::<Schedule>(of.clone()) else {
        // Rust cannot make such a one.
        return Value::Null;
    };
    let problem = schedule.problem();
    let mut told = json!({
        "problem": problem,
        // The recording was made in UTC.
        "said": schedule.told().replace(&format!("({})", zone_here()), "(UTC)"),
    });
    if problem.is_none() {
        told["next"] = when(schedule.next(NOW, NOW - 3_600_000));
        let missed = schedule.between(NOW - 3 * DAY, NOW, NOW - 10 * DAY, 5);
        told["missedInThreeDays"] = missed.into_iter().map(|at| when(Some(at))).collect();
    }
    told
}

fn goal(objective: &str, screen: bool) -> Goal {
    let new: New = serde_json::from_value(json!({
        "kind": "temporary", "objective": objective, "policy": {"allowDesktop": screen},
    }))
    .unwrap();
    new.goal(NOW)
}

fn planned(tasks: &Value) -> Vec<Planned> {
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    let one = |task: &Value| Planned {
        title: text(&task["title"]),
        description: text(&task["description"]),
        specialist: text(&task["specialist"]),
        depends_on: task["dependsOn"].as_array().unwrap().iter().map(text).collect(),
        side_effects: Effects::None,
    };
    tasks.as_array().unwrap().iter().map(one).collect()
}

/// `None`: the new one has no such question.
fn answer(asked: &Value) -> Option<Value> {
    if let Some(from) = asked["goalFrom"].as_str() {
        let status = |name: &str| serde_json::from_value::<Status>(json!(name)).ok();
        let from = status(from)?;
        let all = [
            "pending",
            "planning",
            "ready",
            "executing",
            "in_progress",
            "waiting",
            "retry",
            "paused",
            "blocked",
            "failed",
            "completed",
            "cancelled",
            "expired",
        ];
        let told = |to: &str| json!(from.problem(status(to).unwrap()).unwrap_or("may".into()));
        let mut told: Value = all.iter().map(|to| ((*to).to_owned(), told(to))).collect();
        // A state that does not exist cannot be written down in Rust.
        told["nonsense"] = "unknown status \"nonsense\"".into();
        return Some(told);
    }
    if let Some(args) = asked["kindFrom"].as_object() {
        return Some(json!(kind(args)));
    }
    if asked["failure"].is_object() {
        return Some(after(asked));
    }
    if let Some(tries) = asked["waitBeforeTry"].as_array() {
        let wait = |n: &Value| Again::default().after(u32::try_from(n.as_u64().unwrap()).unwrap());
        return Some(tries.iter().map(wait).collect());
    }
    if asked.get("schedule").is_some() {
        return Some(schedule(&asked["schedule"])).filter(|told| !told.is_null());
    }
    if let Some(at) = asked["localTime"].as_array() {
        let n = |i: usize| i16::try_from(at[i].as_i64().unwrap()).unwrap();
        let small = |i: usize| i8::try_from(n(i)).unwrap();
        let zone = TimeZone::get(at[0].as_str().unwrap()).unwrap();
        let day = Date::new(n(1), small(2), small(3)).unwrap();
        return Some(when(moment(day, small(4), small(5), &zone)));
    }
    if let Some(what) = asked["mayWorkOn"].as_str() {
        return Some(json!(allowed(&goal("x", what.ends_with("with the screen")))));
    }
    if asked["plan"].is_string() {
        let told = problem(&planned(&asked["tasks"]), &allowed(&goal("x", false)));
        return Some(json!(told.unwrap_or("good".into())));
    }
    if let Some(objective) = asked["withoutModel"].as_str() {
        let advice = asked["advice"].as_array().unwrap().iter();
        let plan = single(
            &Input {
                goal: goal(objective, false),
                step: None,
                lessons: Vec::new(),
                advice: advice.map(|one| one.as_str().unwrap().to_owned()).collect(),
                done: Vec::new(),
            },
            "no model",
        );
        return Some(json!({"via": plan.via, "note": plan.note, "tasks": plan.tasks}));
    }
    None
}

#[test]
fn what_needs_the_screen() {
    for screen in [
        "Open notepad and write a list",
        "please close the calculator",
        "start VS Code",
        "Minimize my Chrome",
        "click the blue button",
        "double-click the file",
    ] {
        assert!(needs_screen(screen), "{screen}");
    }
    for other in [
        "Open an issue about the crash",
        "Start a blog about tea",
        "Read about notepad",
        "Close the gap in the tests",
        "open source licences compared",
        "Word origins of tea",
    ] {
        assert!(!needs_screen(other), "{other}");
    }
}

#[test]
fn every_rule_is_the_same() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/recordings/goals.jsonl");
    let (mut same, mut left) = (0, Vec::new());
    for line in std::fs::read_to_string(file).unwrap().lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let mut old = case["out"].clone();
        // The words a name is made of are looked at in the next test.
        if let Some(signature) = old.get_mut("signature").and_then(Value::as_object_mut) {
            let words = signature.remove("normalized").unwrap();
            let message = case["in"]["failure"]["message"].as_str().unwrap();
            assert!(words.as_str().unwrap().ends_with(&plain(headline(message))), "{words}");
        }
        match answer(&case["in"]) {
            Some(new) => {
                assert_eq!(new, old, "{}", case["in"]);
                same += 1;
            }
            None => left.push(case["in"].to_string()),
        }
    }
    // Ten rules for changes of tasks that nobody asked, and three times what cannot be written in Rust.
    let tasks = left.iter().filter(|one| one.contains("taskFrom")).count();
    assert_eq!((same, tasks, left.len()), (131, 10, 13), "{left:?}");
}

#[test]
fn who_acts_outside() {
    let acts = ["pc_agent", "browser_agent", "coding_agent"];
    for who in acts {
        assert_eq!(effects(who), Effects::Possible);
    }
    assert_eq!(effects("research_agent"), Effects::None);
}
