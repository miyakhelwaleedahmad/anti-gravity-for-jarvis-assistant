//! What a story with one thing after the other does not show: many at once, who
//! comes first, and an owner who stops a goal just then.

mod bench;

use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bench::Place;
use jarvis_agents::Models;
use jarvis_agents::limits::Spent;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_goals::check::{Judge, Judged, Question};
use jarvis_goals::life::{Class, Goal, Status, TaskResult, TaskStatus};
use jarvis_goals::recover::Failure;
use jarvis_goals::run::{Came, Home, Order, Workers};
use jarvis_goals::when::DAY;
use jarvis_goals::{Book, Runner};
use jarvis_models::fault::{ModelFault, Why};
use jarvis_models::talk::{Later, Reply, Request};
use serde_json::{Value, json};

const NOON: i64 = 1_798_459_200_000;

/// Works for a second, unless the script says otherwise.
struct Hall {
    takes: Duration,
    fails: Option<Failure>,
    began: Mutex<Vec<String>>,
    now: AtomicUsize,
    most: AtomicUsize,
    broke: Mutex<Vec<String>>,
}

fn hall(takes: Duration, fails: Option<Failure>) -> Arc<Hall> {
    Arc::new(Hall {
        takes,
        fails,
        began: Mutex::default(),
        now: AtomicUsize::new(0),
        most: AtomicUsize::new(0),
        broke: Mutex::default(),
    })
}

impl Workers for Hall {
    fn work(&self, order: Order) -> Later<'_, Came> {
        Box::pin(async move {
            self.began.lock().unwrap().push(order.task.title.clone());
            let n = self.now.fetch_add(1, Ordering::SeqCst) + 1;
            self.most.fetch_max(n, Ordering::SeqCst);
            // One that does not hear a stop, like a program that is just ending.
            tokio::time::sleep(self.takes).await;
            self.now.fetch_sub(1, Ordering::SeqCst);
            let result = TaskResult {
                summary: format!("{} is done", order.task.title),
                confidence: 0.8,
                ..TaskResult::default()
            };
            Came {
                result: self.fails.is_none().then_some(result),
                failure: self.fails.clone(),
                spent: Some(Spent::default()),
            }
        })
    }
}

impl Models for Hall {
    fn ask(&self, _: Request) -> Later<'_, Result<Reply, ModelFault>> {
        Box::pin(async {
            tokio::time::sleep(self.takes).await;
            Err(ModelFault::of(Why::Server, "no"))
        })
    }
}

impl Judge for Hall {
    fn judge<'a>(&'a self, _: &'a Question<'a>) -> Later<'a, Judged> {
        Box::pin(async {
            tokio::time::sleep(self.takes).await;
            Ok((true, "good".into()))
        })
    }
}

impl Home for Hall {
    fn broke(&self, failure: &Failure, _: &str, _: &str) -> Option<String> {
        self.broke.lock().unwrap().push(failure.message.clone());
        Some("iss-1".into())
    }
}

struct Bench {
    #[allow(dead_code, reason = "it is there until the end")]
    place: Place,
    clock: Arc<AtomicI64>,
    hall: Arc<Hall>,
    book: Arc<Book>,
    runner: Arc<Runner>,
    stop: Stop,
}

fn bench(name: &str, places: &str, hall: Arc<Hall>) -> Bench {
    let place = Place::new(&format!("run-{name}"));
    let clock = Arc::new(AtomicI64::new(NOON));
    let at = clock.clone();
    let settings = Settings::of([("JARVIS_GOAL_MAX_CONCURRENT", places)]);
    let book = Book::open(&place.0, Arc::new(move || at.load(Ordering::SeqCst)), &settings).unwrap();
    let stop = Stop::new();
    let judge: Arc<dyn Judge> = hall.clone();
    let runner = Runner::new(
        book.clone(),
        hall.clone(),
        hall.clone(),
        Some(judge),
        hall.clone(),
        &settings,
        &stop,
    );
    Bench {
        place,
        clock,
        hall,
        book,
        runner,
        stop,
    }
}

fn tasks(names: &[&str]) -> Value {
    let one = |name: &&str| json!({"title": name, "specialist": "research_agent"});
    names.iter().map(one).collect()
}

impl Bench {
    async fn goal(&self, more: Value) -> String {
        let mut new = json!({"kind": "temporary", "objective": "x"});
        new.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        self.book
            .create(serde_json::from_value(new).unwrap())
            .await
            .unwrap()
            .0
            .id
    }

    fn now(&self, id: &str) -> Goal {
        self.book.look(id, Clone::clone).unwrap()
    }

    /// Until it is so. The time in the test goes by itself.
    async fn until(&self, what: &str, is_so: impl Fn(&Self) -> bool) {
        for _ in 0..4_000 {
            if is_so(self) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("it never came: {what}");
    }

    fn begin(&self) {
        tokio::spawn(self.runner.clone().run());
    }
}

const SECOND: Duration = Duration::from_secs(1);

#[tokio::test(start_paused = true)]
async fn only_so_many_at_once() {
    // Two of one goal, when nobody says otherwise, however many places there are.
    let one = bench("two", "9", hall(SECOND, None));
    let id = one.goal(json!({"tasks": tasks(&["a", "b", "c", "d", "e"])})).await;
    one.begin();
    one.until("the end", |bench| bench.now(&id).status == Status::Completed)
        .await;
    assert_eq!(one.hall.most.load(Ordering::SeqCst), 2);
    // And three of all goals, when there are three places.
    let all = bench("three", "3", hall(SECOND, None));
    let mut goals = Vec::new();
    for _ in 0..4 {
        goals.push(all.goal(json!({"tasks": tasks(&["a", "b"])})).await);
    }
    all.begin();
    all.until("the end", |bench| {
        goals.iter().all(|id| bench.now(id).status == Status::Completed)
    })
    .await;
    assert_eq!(all.hall.most.load(Ordering::SeqCst), 3);
}

#[tokio::test(start_paused = true)]
async fn who_matters_more_comes_first_and_then_who_has_less_time() {
    let bench = bench("order", "1", hall(SECOND, None));
    let mut goals = Vec::new();
    for (name, more) in [
        ("usual", json!({})),
        ("late", json!({"policy": {"deadline": NOON + DAY}})),
        ("soon", json!({"policy": {"deadline": NOON + DAY / 2}})),
        ("important", json!({"priority": 8})),
    ] {
        let mut more = more;
        more["tasks"] = tasks(&[name]);
        goals.push(bench.goal(more).await);
    }
    bench.begin();
    bench
        .until("the end", |bench| bench.hall.began.lock().unwrap().len() == 4)
        .await;
    assert_eq!(
        *bench.hall.began.lock().unwrap(),
        ["important", "soon", "late", "usual"]
    );
}

#[tokio::test(start_paused = true)]
async fn one_that_gets_nowhere_is_paused() {
    let nothing = Failure::of(Class::Interrupted, "again");
    let bench = bench("nowhere", "2", hall(Duration::from_millis(1), Some(nothing)));
    let id = bench.goal(json!({"tasks": tasks(&["a"])})).await;
    bench.begin();
    bench
        .until("a pause", |bench| bench.now(&id).status == Status::Paused)
        .await;
    assert_eq!(bench.hall.began.lock().unwrap().len(), 60);
    let goal = bench.now(&id);
    assert!(goal.history.last().unwrap().reason.contains("without progress"));
    assert_eq!(goal.tasks[0].failures.len(), 20, "the last ones are kept");
    assert!(bench.hall.broke.lock().unwrap().is_empty(), "nothing broke");
}

#[tokio::test(start_paused = true)]
async fn only_what_broke_is_written_down_as_trouble() {
    for (failure, is_one) in [
        (Failure::new("it broke"), true),
        (Failure::new("fetch failed"), true),
        (Failure::new("no sources"), false),
        (Failure::new("needs full control mode"), false),
    ] {
        let bench = bench("broke", "2", hall(SECOND, Some(failure)));
        let id = bench.goal(json!({"tasks": tasks(&["a"]), "maxRetries": 1})).await;
        bench.begin();
        bench
            .until("a failure", |bench| !bench.now(&id).tasks[0].failures.is_empty())
            .await;
        assert_eq!(!bench.hall.broke.lock().unwrap().is_empty(), is_one);
        let kept = bench.now(&id).tasks[0].failures[0].issue_id.clone();
        assert_eq!(kept.is_some(), is_one);
    }
}

#[tokio::test(start_paused = true)]
async fn the_owner_stops_a_goal_just_then() {
    let is_at =
        |what: &'static str| move |bench: &Bench| bench.runner.at_work().iter().any(|job| job.does.name() == what);
    // While its plan is made: the plan comes too late.
    let one = bench("planning", "2", hall(SECOND, None));
    let id = one.goal(json!({})).await;
    one.begin();
    one.until("a plan", is_at("plan")).await;
    assert!(one.book.pause(&id, "x").await);
    one.until("quiet", |bench| bench.runner.at_work().is_empty()).await;
    let goal = one.now(&id);
    assert_eq!((goal.status, goal.tasks.len()), (Status::Paused, 0));

    // While the results are judged: a pause stays a pause.
    let two = bench("judging", "2", hall(SECOND, None));
    let judged = json!([{"kind": "judge", "description": "good"}]);
    let id = two
        .goal(json!({"tasks": tasks(&["a"]), "successCriteria": judged}))
        .await;
    two.begin();
    two.until("a judge", is_at("eval")).await;
    assert!(two.book.pause(&id, "x").await);
    two.until("quiet", |bench| bench.runner.at_work().is_empty()).await;
    let goal = two.now(&id);
    assert_eq!((goal.status, goal.success_criteria[0].met), (Status::Paused, None));

    // While a task is done that ends well all the same: the work is not lost.
    let three = bench("working", "2", hall(SECOND, None));
    let id = three.goal(json!({"tasks": tasks(&["a", "b", "c"])})).await;
    three.begin();
    three.until("work", is_at("task")).await;
    assert!(three.book.pause(&id, "x").await);
    three.until("quiet", |bench| bench.runner.at_work().is_empty()).await;
    tokio::time::sleep(SECOND * 10).await;
    let goal = three.now(&id);
    let states: Vec<TaskStatus> = goal.tasks.iter().map(|task| task.status).collect();
    assert_eq!(goal.status, Status::Paused);
    assert_eq!(
        states,
        [TaskStatus::Completed, TaskStatus::Completed, TaskStatus::Pending]
    );
    // Gone on with, only the rest is done.
    assert!(three.book.resume(&id).await);
    three
        .until("the end", |bench| bench.now(&id).status == Status::Completed)
        .await;
    assert_eq!(three.hall.began.lock().unwrap().len(), 3);

    // Cancelled in the middle: what comes is kept, and nothing else begins.
    let four = bench("cancelled", "2", hall(SECOND, None));
    let id = four.goal(json!({"tasks": tasks(&["a", "b", "c"])})).await;
    four.begin();
    four.until("work", is_at("task")).await;
    assert!(four.book.cancel(&id, "x").await);
    four.until("quiet", |bench| bench.runner.at_work().is_empty()).await;
    let goal = four.now(&id);
    assert_eq!(
        (goal.status, goal.tasks[2].status),
        (Status::Cancelled, TaskStatus::Cancelled)
    );
    assert!(goal.tasks[0].result.is_some());
}

#[tokio::test(start_paused = true)]
async fn the_last_moment_and_the_end_of_jarvis() {
    let bench = bench("last", "2", hall(SECOND * 60, None));
    let id = bench
        .goal(json!({"tasks": tasks(&["a"]), "policy": {"deadline": NOON + 5_000}}))
        .await;
    let other = bench.goal(json!({"tasks": tasks(&["b"])})).await;
    bench.begin();
    bench
        .until("work", |bench| bench.hall.began.lock().unwrap().len() == 2)
        .await;
    assert!(bench.runner.next_look() <= 5_001);
    bench.clock.fetch_add(5_001, Ordering::SeqCst);
    bench.runner.look();
    assert_eq!(bench.now(&id).status, Status::Expired);
    // The end waits a few seconds and no longer; what was cut off is written down.
    bench.stop.stop("the end");
    bench.until("the end", |bench| bench.runner.at_work().is_empty()).await;
    bench
        .until("it is written", |bench| {
            bench.now(&other).tasks[0].status == TaskStatus::Ready
        })
        .await;
    let task = bench.now(&other).tasks[0].clone();
    assert_eq!((task.attempts, task.attempt_id, task.lease), (0, None, None));
    assert_eq!(task.failures[0].class, Class::Interrupted);
    // What still comes for it belongs to nobody.
    tokio::time::sleep(SECOND * 120).await;
    assert_eq!(bench.now(&other).tasks[0].status, TaskStatus::Ready);
}

#[tokio::test(start_paused = true)]
async fn a_failure_does_not_wake_a_goal_that_is_paused() {
    for class in [Class::InvalidPlan, Class::Permission, Class::Inconclusive] {
        let bench = bench("asleep", "2", hall(SECOND, Some(Failure::of(class, "no"))));
        let id = bench.goal(json!({"tasks": tasks(&["a"])})).await;
        bench.begin();
        bench
            .until("work", |bench| !bench.hall.began.lock().unwrap().is_empty())
            .await;
        assert!(bench.book.pause(&id, "x").await);
        bench
            .until("quiet", |bench| !bench.now(&id).tasks[0].failures.is_empty())
            .await;
        let goal = bench.now(&id);
        assert_eq!(
            (goal.status, goal.waiting_for, goal.metadata.get("replan")),
            (Status::Paused, None, None),
            "{class:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn what_was_missed_is_left_out_and_what_is_on_time_is_not() {
    let bench = bench("missed", "2", hall(SECOND, None));
    let every = json!({
        "kind": "recurring", "policy": {"catchUp": "none"},
        "schedule": {"type": "interval", "everyMs": 3_600_000},
    });
    let id = bench.goal(every).await;
    let runs = |bench: &Bench| {
        let all = bench.book.all();
        let mine = all.goals.iter().filter(|one| one.parent_goal_id.as_ref() == Some(&id));
        mine.count()
    };
    bench.begin();
    bench.clock.fetch_add(3_600_001, Ordering::SeqCst);
    bench.until("a run", |bench| runs(bench) == 1).await;
    // JARVIS was off for some hours.
    bench.clock.fetch_add(5 * 3_600_000 + 1_800_000, Ordering::SeqCst);
    bench
        .until("a note", |bench| {
            bench.now(&id).history.iter().any(|one| one.event == "instance_skipped")
        })
        .await;
    assert_eq!(runs(&bench), 1);
}

#[tokio::test(start_paused = true)]
async fn a_new_plan_leaves_the_old_steps_in_the_book() {
    let bench = bench("again", "2", hall(SECOND, None));
    let id = bench.goal(json!({"tasks": tasks(&["a", "b", "c"])})).await;
    bench.book.change(&id, |goal, _| {
        goal.metadata.insert("replan".into(), json!(true));
    });
    bench.begin();
    bench
        .until("the end", |bench| bench.now(&id).status == Status::Completed)
        .await;
    let goal = bench.now(&id);
    let old = goal.tasks.iter().filter(|task| task.status == TaskStatus::Cancelled);
    assert_eq!(old.count(), 3);

    // Of very many only what was given up goes, never what was done.
    let bench = self::bench("many", "2", hall(SECOND, None));
    let names: Vec<String> = (0..50).map(|n| format!("t{n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let id = bench.goal(json!({"tasks": tasks(&names)})).await;
    bench.book.change(&id, |goal, _| {
        for task in &mut goal.tasks[..45] {
            task.status = TaskStatus::Completed;
            task.result = Some(TaskResult {
                summary: "done".into(),
                confidence: 0.8,
                ..TaskResult::default()
            });
        }
        goal.metadata.insert("replan".into(), json!(true));
    });
    bench.begin();
    bench
        .until("the end", |bench| bench.now(&id).status == Status::Completed)
        .await;
    let of = |what: TaskStatus| bench.now(&id).tasks.iter().filter(|task| task.status == what).count();
    assert_eq!(of(TaskStatus::Cancelled), 0);
    assert!(of(TaskStatus::Completed) > 45);
}

#[tokio::test(start_paused = true)]
async fn once_an_hour_it_tidies_up() {
    let bench = bench("tidy", "2", hall(SECOND, None));
    let id = bench.goal(json!({"tasks": tasks(&["a"])})).await;
    bench.begin();
    bench
        .until("the end", |bench| bench.now(&id).status == Status::Completed)
        .await;
    bench.clock.fetch_add(8 * DAY, Ordering::SeqCst);
    tokio::time::sleep(SECOND * 3_600).await;
    bench
        .until("it is put away", |bench| bench.book.look(&id, |_| ()).is_none())
        .await;
}
