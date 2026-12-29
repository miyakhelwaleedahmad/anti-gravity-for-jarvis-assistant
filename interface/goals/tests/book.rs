//! The list of goals on the disk: what must never be lost, and what both brains
//! must be able to read.

mod bench;

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use bench::Place;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_core::request::around::{End, Goals};
use jarvis_goals::Book;
use jarvis_goals::book::New;
use jarvis_goals::life::{Kind, Status, TaskStatus, Waits};
use jarvis_goals::when::DAY;
use serde_json::{Value, json};

const NOON: i64 = 1_798_459_200_000;

fn open_at(place: &Place, clock: &Arc<AtomicI64>, settings: &[(&str, &str)]) -> std::io::Result<Arc<Book>> {
    let at = clock.clone();
    Book::open(
        &place.0,
        Arc::new(move || at.load(Ordering::SeqCst)),
        &Settings::of(settings.iter().copied()),
    )
}

fn open(place: &Place) -> Arc<Book> {
    open_at(place, &Arc::new(AtomicI64::new(NOON)), &[]).unwrap()
}

fn new(goal: Value) -> New {
    serde_json::from_value(goal).unwrap()
}

fn on_disk(place: &Place) -> Value {
    serde_json::from_str(&std::fs::read_to_string(place.0.join("data/runtime/goals.json")).unwrap()).unwrap()
}

#[tokio::test]
async fn the_file_of_today_is_read_and_nothing_in_it_is_lost() {
    let place = Place::new("today");
    let folder = place.0.join("data/runtime");
    std::fs::create_dir_all(&folder).unwrap();
    let today: Value = serde_json::from_str(r#"{
        "goals": [
            {"id": "goal_1", "description": "open notepad", "status": "completed", "source": "voice", "retries": 0,
             "maxRetries": 3, "createdAt": 5, "updatedAt": 6, "metadata": {"approvals": [1]}, "priority": 5,
             "taskGraphId": "g7", "history": [{"at": 5, "event": "status", "reason": "x", "from": "pending", "to": "in_progress"}]},
            {"id": "goal_2", "description": "close it", "status": "executing", "source": "cli", "retries": 1,
             "maxRetries": 3, "createdAt": 7, "updatedAt": 8, "metadata": {}, "priority": 5, "kind": "request"},
            {"id": "pgoal_1", "description": "Garden", "status": "waiting", "waitingFor": "trigger", "source": "cli",
             "retries": 0, "maxRetries": 3, "createdAt": 5, "updatedAt": 6, "metadata": {}, "priority": 5,
             "kind": "permanent", "objective": "Garden", "triggers": ["rain"], "usage": {"llmCalls": 1, "toolCalls": 2,
             "tokens": 3, "tasks": 4, "periodStart": 5}, "progress": {"percent": 50, "note": "half", "updatedAt": 6},
             "tasks": [{"id": "t1", "title": "a", "description": "a", "specialist": "research_agent", "dependsOn": [],
             "status": "completed", "sideEffects": "none", "attempts": 1, "maxAttempts": 3, "failures": [],
             "createdAt": 5, "result": {"status": "COMPLETED", "summary": "ok", "confidence": 1, "findings": [],
             "sources": [{"title": "s"}], "agent": "research_agent", "finishedAt": 6}}]},
            {"id": "odd", "status": "from the future"}
        ],
        "activeGoalId": "goal_2", "archive": [], "lessons": [{"what": "is this"}], "new": {"part": 1}
    }"#).unwrap();
    std::fs::write(folder.join("goals.json"), today.to_string()).unwrap();
    let book = open(&place);
    {
        let all = book.all();
        assert_eq!(all.goals.len(), 3);
        assert_eq!(all.goals[0].kind, Kind::Request);
        // It must not close something a second time by itself.
        assert_eq!(all.goals[1].status, Status::Pending);
        assert_eq!(all.goals[2].waiting_for, Some(Waits::Trigger));
    }
    book.save().await;
    let now = on_disk(&place);
    assert_eq!(now["new"], today["new"]);
    assert_eq!(now["lessons"], today["lessons"]);
    assert_eq!(now["goals"][3], today["goals"][3], "what cannot be read stays");
    for (i, name) in [
        (0, "taskGraphId"),
        (0, "metadata"),
        (0, "history"),
        (2, "triggers"),
        (2, "usage"),
        (2, "progress"),
    ] {
        assert_eq!(now["goals"][i][name], today["goals"][i][name], "{name}");
    }
    // As it was before the Rust brain wrote it.
    let before = std::fs::read_to_string(folder.join("goals.json.before-rust")).unwrap();
    assert_eq!(before, today.to_string());
}

#[tokio::test]
async fn a_damaged_file_is_left_alone_and_the_first_place_is_only_read() {
    let place = Place::new("damaged");
    let folder = place.0.join("data/runtime");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("goals.json"), "{\"goals\": [").unwrap();
    assert!(open_at(&place, &Arc::default(), &[]).is_err());
    assert_eq!(
        std::fs::read_to_string(folder.join("goals.json")).unwrap(),
        "{\"goals\": ["
    );

    let place = Place::new("first");
    std::fs::create_dir_all(place.0.join("data")).unwrap();
    let old = json!({"goals": [{"id": "goal_1", "description": "x", "status": "failed", "source": "cli",
        "createdAt": 1, "updatedAt": 1}], "activeGoalId": null})
    .to_string();
    std::fs::write(place.0.join("data/goals.json"), &old).unwrap();
    let book = open(&place);
    book.save().await;
    assert_eq!(on_disk(&place)["goals"][0]["id"], "goal_1");
    assert_eq!(std::fs::read_to_string(place.0.join("data/goals.json")).unwrap(), old);
}

#[tokio::test]
async fn what_is_no_goal_is_not_made() {
    let place = Place::new("none");
    let book = open(&place);
    let task = |title: &str, before: &[&str]| json!({"title": title, "specialist": "x", "dependsOn": before});
    for (goal, why) in [
        (json!({"objective": "x"}), "kind must be"),
        (json!({"kind": "temporary", "objective": " "}), "needs an objective"),
        (
            json!({"kind": "temporary", "objective": "x".repeat(2_001)}),
            "longer than 2000",
        ),
        (json!({"kind": "recurring", "objective": "x"}), "needs a schedule"),
        (
            json!({"kind": "recurring", "objective": "x", "schedule": {"type": "daily", "time": "25:00"}}),
            "not a time of day",
        ),
        (
            json!({"kind": "temporary", "objective": "x", "tasks": [task("a", &[]), task("a", &[])]}),
            "titles must be different",
        ),
        (
            json!({"kind": "temporary", "objective": "x", "tasks": [task(" ", &[])]}),
            "every task needs a title",
        ),
        (
            json!({"kind": "temporary", "objective": "x", "tasks": [task("a", &["b"])]}),
            "\"a\" depends on unknown task \"b\"",
        ),
    ] {
        let no = book.create(new(goal)).await.unwrap_err();
        assert!(no.starts_with("Goal not created: ") && no.contains(why), "{no}");
    }
    assert!(book.all().goals.is_empty());
    // It is on the disk when it is told that it is there.
    let (goal, _) = book
        .create(new(
            json!({"kind": "temporary", "objective": "Compare\nall of them", "priority": 0,
            "constraints": [" free ", ""], "tasks": [task("a", &[]), task("b", &["a"])]}),
        ))
        .await
        .unwrap();
    assert_eq!(on_disk(&place)["goals"][0]["id"], goal.id.as_str());
    assert_eq!((goal.description.as_str(), goal.priority), ("Compare", 1));
    assert_eq!(goal.constraints, ["free"]);
    assert_eq!(goal.tasks[1].depends_on, [goal.tasks[0].id.clone()]);
}

#[tokio::test]
async fn a_time_makes_one_goal_only_also_when_it_was_put_away() {
    let (place, clock) = (Place::new("once"), Arc::new(AtomicI64::new(NOON)));
    let book = open_at(&place, &clock, &[("JARVIS_GOAL_RETENTION_DAYS", "2")]).unwrap();
    let one = || new(json!({"kind": "temporary", "objective": "x", "instanceKey": "g@1"}));
    let (first, is_new) = book.create(one()).await.unwrap();
    assert!(is_new);
    let (second, is_new) = book.create(one()).await.unwrap();
    assert!(!is_new && second.id == first.id);
    assert_eq!(book.put_away().await, 0, "it is not over");
    assert!(book.cancel(&first.id, "enough").await);
    clock.fetch_add(2 * DAY - 1, Ordering::SeqCst);
    assert_eq!(book.put_away().await, 0, "it is not old enough");
    clock.fetch_add(1, Ordering::SeqCst);
    assert_eq!(book.put_away().await, 1);
    assert!(book.all().goals.is_empty());
    let kept = on_disk(&place);
    assert_eq!(kept["archive"][0]["id"], first.id.as_str());
    let (third, is_new) = book.create(one()).await.unwrap();
    assert!(!is_new && third.id == first.id && third.status == Status::Cancelled);
}

#[tokio::test]
async fn the_owners_requests_are_kept_for_going_on() {
    let place = Place::new("requests");
    let book = open(&place);
    assert_eq!(book.latest().map(|last| last.words), None);
    assert_eq!(book.in_short(), "");
    let (kept, _) = book
        .create(new(json!({"kind": "permanent", "objective": "Garden"})))
        .await
        .unwrap();
    let first = book.begin("open notepad", true).unwrap();
    book.planned(&first, "open_app");
    book.end(&first, &End::Done);
    for (how, status) in [
        (End::Failed("no net".into()), "retry"),
        (End::Blocked("not allowed".into()), "retry"),
        (End::NotApproved("no".into()), "cancelled"),
        (End::AskedBack, "cancelled"),
    ] {
        let id = book.begin("close it", false).unwrap();
        book.end(&id, &how);
        let last = book.latest().unwrap();
        assert_eq!((last.words.as_str(), last.status.as_str()), ("close it", status));
        // An end is an end.
        book.end(&id, &End::Done);
        if status == "cancelled" {
            assert_eq!(book.latest().unwrap().status, "cancelled");
        }
    }
    let goal = book.look(&first, Clone::clone).unwrap();
    assert_eq!((goal.status, goal.source.as_str()), (Status::Completed, "voice"));
    let how: Vec<&str> = goal.history.iter().map(|one| one.reason.as_str()).collect();
    assert_eq!(how, ["request started", "status update", "request finished"]);
    let short = book.in_short();
    assert!(short.starts_with("Recent Goals:\n  ["), "{short}");
    assert_eq!(short.lines().count(), 5, "the last four");

    // Only so many are kept, and never one of the others is lost for them.
    for _ in 0..120 {
        book.begin("again", false);
    }
    assert_eq!(book.all().goals.iter().filter(|goal| !goal.is_managed()).count(), 100);
    assert!(book.look(&kept.id, |_| ()).is_some() && book.look(&first, |_| ()).is_none());
    // At the end what is open can be gone on with.
    book.pause_requests();
    let open = |goal: &jarvis_goals::life::Goal| goal.is_managed() || goal.status == Status::Paused;
    assert!(book.all().goals.iter().all(open));
    assert_eq!(book.look(&kept.id, |goal| goal.status), Some(Status::Pending));
}

#[tokio::test(start_paused = true)]
async fn small_changes_are_written_soon_and_all_of_it_at_the_end() {
    let place = Place::new("soon");
    let book = open(&place);
    let stop = Stop::new();
    let keeping = tokio::spawn({
        let (book, stop) = (book.clone(), stop.clone());
        async move { book.keep(&stop).await }
    });
    let id = book
        .begin("my key is gsk_abcdefghijklmnopqrstuvwxyz0123", false)
        .unwrap();
    let file = place.0.join("data/runtime/goals.json");
    for _ in 0..2_000 {
        if file.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let written = on_disk(&place).to_string();
    assert!(written.contains(&id) && !written.contains("gsk_abc"), "{written}");
    // In the memory the owner's words are whole, for another try.
    assert!(book.latest().unwrap().words.contains("gsk_abc"));
    book.end(&id, &End::Done);
    stop.stop("the end");
    keeping.await.unwrap();
    assert_eq!(on_disk(&place)["goals"][0]["status"], "completed");
}

#[tokio::test]
async fn going_on_gives_each_stopped_task_one_more_try() {
    let place = Place::new("again");
    let book = open(&place);
    let task = json!({"title": "a", "specialist": "x"});
    let (goal, _) = book
        .create(new(
            json!({"kind": "temporary", "objective": "x", "tasks": [task], "maxRetries": 1}),
        ))
        .await
        .unwrap();
    book.change(&goal.id, |goal, now| {
        goal.turn(now, Status::Blocked, "stuck");
        goal.usage.as_mut().unwrap().tasks = 9;
        let task = &mut goal.tasks[0];
        (task.status, task.attempts) = (TaskStatus::NeedsReview, 3);
    });
    assert!(book.resume(&goal.id).await);
    let now = book.look(&goal.id, Clone::clone).unwrap();
    assert_eq!((now.status, now.usage.unwrap().tasks), (Status::Pending, 0));
    assert_eq!((now.tasks[0].status, now.tasks[0].max_attempts), (TaskStatus::Ready, 4));
    // One that failed for good stays so, and one that is over too.
    book.change(&goal.id, |goal, now| {
        goal.retries = 1;
        goal.turn(now, Status::Failed, "no")
    });
    assert!(!book.resume(&goal.id).await);
    assert!(book.cancel(&goal.id, "x").await == Status::Failed.may_become(Status::Cancelled));
    assert!(!book.pause("nobody", "x").await);
}

#[tokio::test]
async fn small_rules_of_the_list() {
    let (place, clock) = (Place::new("small"), Arc::new(AtomicI64::new(NOON)));
    // Less than no time to keep them is no time at all: the usual week holds.
    let book = open_at(&place, &clock, &[("JARVIS_GOAL_RETENTION_DAYS", "-1")]).unwrap();
    let tasks = json!([{"title": "a", "specialist": "x"}, {"title": "b", "specialist": "x"}]);
    let once = json!({"kind": "temporary", "objective": "once", "tasks": tasks,
        "budget": {"llmCalls": 5, "toolCalls": 2}});
    let (once, _) = book.create(new(once)).await.unwrap();
    let often =
        json!({"kind": "recurring", "objective": "often", "schedule": {"type": "interval", "everyMs": 3_600_000}});
    let (often, _) = book.create(new(often)).await.unwrap();

    // Of two that fit as well it is the first, and words decide before the time.
    let meant = |words: &str| book.all().meant(words).map(|goal| goal.id.clone());
    assert_eq!(meant("latest"), Some(once.id.clone()));
    assert_eq!(meant("the often one"), Some(often.id.clone()));
    assert_eq!((meant("on it"), meant("nothing")), (None, None));

    // What is left to spend, and never less than nothing.
    let mut used = once.usage.clone().unwrap();
    (used.spent.llm_calls, used.spent.tool_calls) = (3, 9);
    let left = once.budget.as_ref().unwrap().left(&used);
    assert_eq!((left.llm_calls, left.tool_calls, left.tokens), (2, 0, u64::MAX));

    // What was done stays done when the rest is cancelled.
    book.change(&once.id, |goal, _| goal.tasks[0].status = TaskStatus::Completed);
    assert!(book.cancel(&once.id, "enough").await && book.cancel(&often.id, "enough").await);
    let states = book.look(&once.id, |goal| [goal.tasks[0].status, goal.tasks[1].status]);
    assert_eq!(states, Some([TaskStatus::Completed, TaskStatus::Cancelled]));

    clock.fetch_add(6 * DAY, Ordering::SeqCst);
    assert_eq!(book.put_away().await, 0, "a week is not over");
    clock.fetch_add(DAY, Ordering::SeqCst);
    assert_eq!(book.put_away().await, 1);
    assert!(
        book.look(&often.id, |_| ()).is_some(),
        "a recurring one stays in the list"
    );

    // The history does not grow for ever: 200 for a goal, 20 for a request.
    let request = book.begin("open it", false).unwrap();
    for (id, most) in [(&often.id, 200), (&request, 20)] {
        for n in 0..250 {
            book.change(id, |goal, now| goal.note(now, "x", n.to_string(), None));
        }
        let kept = book.look(id, |goal| {
            (goal.history.len(), goal.history.last().unwrap().reason.clone())
        });
        assert_eq!(kept, Some((most, "249".into())));
    }
    // A request that is over does not fail afterwards.
    book.end(&request, &End::Done);
    book.end(&request, &End::Failed("late".into()));
    let goal = book.look(&request, Clone::clone).unwrap();
    assert_eq!(
        (goal.status, goal.retries, goal.last_error),
        (Status::Completed, 0, None)
    );
}
