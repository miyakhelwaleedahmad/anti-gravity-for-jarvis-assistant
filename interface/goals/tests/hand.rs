//! The owner's three tools: what they read in the owner's words, and that they
//! say only what is so.

mod bench;

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use bench::Place;
use jarvis_agents::Models;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_goals::book::{New, new_task};
use jarvis_goals::hand::{Ask, Control, Create};
use jarvis_goals::life::{Goal, Status, TaskStatus};
use jarvis_goals::run::{Came, Home, Order, Workers};
use jarvis_goals::told::when;
use jarvis_goals::when::DAY;
use jarvis_goals::{Book, Runner};
use jarvis_models::fault::{ModelFault, Why};
use jarvis_models::talk::{Later, Reply, Request};
use jarvis_tools::{Look, Registry, Tool};
use serde_json::{Value, json};

const NOON: i64 = 1_798_459_200_000;

/// Nobody works, and no model answers.
struct Nobody;

impl Workers for Nobody {
    fn work(&self, _: Order) -> Later<'_, Came> {
        Box::pin(async { Came::default() })
    }
}

impl Models for Nobody {
    fn ask(&self, _: Request) -> Later<'_, Result<Reply, ModelFault>> {
        Box::pin(async { Err(ModelFault::of(Why::Server, "no")) })
    }
}

impl Home for Nobody {}

struct Bench {
    #[allow(dead_code, reason = "it is there until the end")]
    place: Place,
    book: Arc<Book>,
    control: Arc<Control>,
    registry: Registry,
}

fn bench(name: &str, clock: &Arc<AtomicI64>) -> Bench {
    let place = Place::new(&format!("hand-{name}"));
    let at = clock.clone();
    let settings = Settings::default();
    let book = Book::open(&place.0, Arc::new(move || at.load(Ordering::SeqCst)), &settings).unwrap();
    let nobody = Arc::new(Nobody);
    let runner = Runner::new(
        book.clone(),
        nobody.clone(),
        nobody.clone(),
        None,
        nobody,
        &settings,
        &Stop::new(),
    );
    let control = Arc::new(Control(runner));
    let mut registry = place.registry();
    bench::add(&mut registry, "goal_create", Arc::new(Create(book.clone())));
    bench::add(&mut registry, "goal_status", Arc::new(Ask(book.clone())));
    bench::add(&mut registry, "goal_control", control.clone());
    Bench {
        place,
        book,
        control,
        registry,
    }
}

impl Bench {
    async fn says(&self, tool: &str, args: Value) -> String {
        let args = args.as_object().unwrap();
        self.registry
            .execute(tool, args, &bench::owner(), &Stop::new())
            .await
            .output
    }

    async fn makes(&self, args: Value) -> Goal {
        let said: Value = serde_json::from_str(&self.says("goal_create", args).await).unwrap();
        let id = said["goalId"].as_str().unwrap_or_else(|| panic!("{said}"));
        self.book.look(id, Clone::clone).unwrap()
    }
}

#[tokio::test]
async fn what_is_read_in_the_owners_words() {
    let clock = Arc::new(AtomicI64::new(NOON));
    let bench = bench("words", &clock);
    let words = "Compare A and B. Success criteria: it names one";
    let goal = bench.makes(json!({ "objective": words })).await;
    assert_eq!(goal.aim(), "Compare A and B");
    assert_eq!(goal.success_criteria[0].description, "it names one");
    // When the criteria are given apart, the words stay as they are.
    let goal = bench
        .makes(json!({"objective": words, "success_criteria": "cheap; good"}))
        .await;
    assert_eq!(goal.aim(), words);
    assert_eq!(goal.success_criteria.len(), 2);

    // The screen only on a clear yes.
    for (said, may) in [(json!(true), true), (json!(false), false)] {
        let goal = bench.makes(json!({"objective": "x", "allow_desktop": said})).await;
        assert_eq!(goal.policy.allow_desktop, may);
    }
    assert!(!bench.makes(json!({"objective": "x"})).await.policy.allow_desktop);

    let late = |days: i64| Some(NOON / DAY * DAY + days * DAY);
    for (said, last) in [
        ("tomorrow", Some(NOON + DAY)),
        ("in 3 hours", Some(NOON + 3 * 3_600_000)),
        ("2026-12-30", late(2)),
        ("2026-12-30T09:00Z", late(2).map(|at| at + 9 * 3_600_000)),
    ] {
        let goal = bench.makes(json!({"objective": "x", "deadline": said})).await;
        assert_eq!(goal.policy.deadline, last, "{said}");
    }
    let no = bench
        .says("goal_create", json!({"objective": "x", "deadline": "every 2 hours"}))
        .await;
    assert!(no.contains("is not a time I can read"), "{no}");
}

#[tokio::test]
async fn a_change_is_told_only_when_it_is_so() {
    let clock = Arc::new(AtomicI64::new(NOON));
    let bench = bench("so", &clock);
    let goal = bench.makes(json!({"objective": "x"})).await;
    let said = json!({"success": true, "goalId": goal.id, "message": "\"x\" now has priority 5, sir."}).to_string();
    let look = async |action: &str, output: &str| {
        let args = json!({ "action": action });
        bench
            .control
            .look(args.as_object().unwrap(), output)
            .await
            .unwrap()
            .unwrap()
    };
    let is_so = |look: &Look| matches!(look, Look::Verified(_));
    for (status, so) in [
        (Status::Pending, ["resume", "priority"]),
        (Status::Paused, ["pause", "priority"]),
        (Status::Cancelled, ["cancel", "priority"]),
        (Status::Completed, ["confirm", "priority"]),
    ] {
        bench.book.change(&goal.id, |goal, _| goal.status = status);
        for action in ["pause", "cancel", "confirm", "priority", "feedback"] {
            let seen = look(action, &said).await;
            assert_eq!(
                is_so(&seen),
                so.contains(&action),
                "{} {action}: {seen:?}",
                status.name()
            );
        }
        let resumed = is_so(&look("resume", &said).await);
        assert_eq!(resumed, matches!(status, Status::Pending | Status::Completed));
    }
    bench.book.change(&goal.id, |goal, now| {
        goal.priority = 6;
        goal.note(now, "feedback", "good", None);
    });
    assert!(!is_so(&look("priority", &said).await) && is_so(&look("feedback", &said).await));
    let gone = said.replace(&goal.id, "tgoal_x");
    assert_eq!(
        look("pause", &gone).await,
        Look::Failed("the goal is no longer in the store".into())
    );
    assert!(matches!(look("pause", "{}").await, Look::Unverifiable(_)));
    let made = Create(bench.book.clone());
    let args = serde_json::Map::new();
    assert!(is_so(&made.look(&args, &said).await.unwrap().unwrap()));
    assert!(!is_so(&made.look(&args, &gone).await.unwrap().unwrap()));
    assert!(!is_so(&made.look(&args, "{}").await.unwrap().unwrap()));
}

#[tokio::test]
async fn a_long_list_is_told_in_short() {
    let clock = Arc::new(AtomicI64::new(NOON));
    let bench = bench("long", &clock);
    for n in 0..7 {
        let new = json!({"kind": "temporary", "objective": format!("goal {n}")});
        let (goal, _) = bench
            .book
            .create(serde_json::from_value::<New>(new).unwrap())
            .await
            .unwrap();
        bench.book.change(&goal.id, |goal, now| {
            for k in 0..12 {
                let title = format!("task {k}");
                goal.tasks.push(new_task(title.clone(), &title, &title, "x", now));
                goal.note(now, "x", format!("note {k}"), None);
            }
            goal.tasks[0].status = TaskStatus::Cancelled;
            goal.status = Status::Completed;
            goal.completed_at = Some(now + n);
        });
    }
    let all = bench.says("goal_status", json!({})).await;
    let (_, recent) = all.split_once("Recently finished:\n").unwrap();
    assert_eq!(recent.lines().count(), 5);
    assert!(
        recent.lines().next().unwrap().contains("goal 6"),
        "the last one first: {recent}"
    );
    let one = bench.says("goal_status", json!({"goal": "goal 3"})).await;
    let shown = |what: &str| one.lines().filter(|line| line.contains(what)).count();
    // Eleven tasks count, the last ten are shown, and the last six notes.
    assert!(
        !one.contains("task 1 ") && one.contains("task 2 ") && one.contains("task 11 "),
        "{one}"
    );
    assert_eq!((shown("] task "), shown("x: note ")), (10, 6));

    for (minutes, told) in [(0, "now"), (1, "in 1 min"), (119, "in 119 min")] {
        assert_eq!(when(NOON + minutes * 60_000, NOON), told);
    }
    assert!(
        when(NOON + 120 * 60_000, NOON).contains("2026, "),
        "the day and the time"
    );

    // One line for the list of what JARVIS does.
    let line = |at_work: usize| bench.book.all().in_a_line(NOON, at_work);
    assert_eq!(
        (line(0).as_str(), line(2).as_str()),
        ("0 active", "0 active · 2 task(s) running")
    );
    bench
        .makes(json!({"objective": "later", "schedule": "in 30 minutes"}))
        .await;
    assert!(line(0).starts_with("1 active · next "), "{}", line(0));
}

#[tokio::test]
async fn a_time_that_makes_no_sense_makes_no_goal() {
    let bench = bench("no-sense", &Arc::new(AtomicI64::new(NOON)));
    for (args, why) in [
        (json!({"schedule": "every 0 minutes"}), "at least one minute"),
        (
            json!({"schedule": "daily at 9:00", "timezone": "Mars/Olympus"}),
            "is not a time zone",
        ),
        (json!({"deadline": "one day"}), "is not a time I can read"),
    ] {
        let mut args = args;
        args["objective"] = json!("x");
        let said = bench.says("goal_create", args).await;
        assert!(said.contains(why), "{said}");
    }
    assert!(bench.book.all().goals.is_empty());
}
