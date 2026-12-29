//! What whole goals seldom show: who judges and how sure one must be, what is
//! learnt and forgotten again, and plans with too much in them.

use std::path::Path;
use std::sync::{Arc, Mutex};

use futures_util::stream::{self, StreamExt};
use jarvis_agents::Models;
use jarvis_base::settings::Settings;
use jarvis_goals::book::{All, New, new_task};
use jarvis_goals::check::{Judge, Judged, Judges, Question, check};
use jarvis_goals::learn::{End, From, Lesson};
use jarvis_goals::life::{Class, Criterion, Goal, Plans, TaskFailure, TaskResult, TaskStatus, Verified};
use jarvis_goals::plan::{Input, next_step, plan};
use jarvis_goals::recover::{Again, Failure, Then, decide};
use jarvis_goals::when::DAY;
use jarvis_models::fault::{ModelFault, Why};
use jarvis_models::jev::Jev;
use jarvis_models::talk::{Later, Reply, Request};
use jarvis_models::usage::Usage;
use jarvis_models::wire::{Answer, Ask, Wire, WireFault};
use serde_json::{Value, json};

const NOON: i64 = 1_798_459_200_000;

/// A model that says one thing, and remembers what it was asked.
struct Says(Result<String, String>, Mutex<Vec<Request>>);

impl Says {
    fn new(text: &str) -> Arc<Self> {
        Arc::new(Self(Ok(text.into()), Mutex::default()))
    }
    fn asked(&self) -> usize {
        self.1.lock().unwrap().len()
    }
}

impl Models for Says {
    fn ask(&self, request: Request) -> Later<'_, Result<Reply, ModelFault>> {
        self.1.lock().unwrap().push(request);
        let reply = match &self.0 {
            Ok(text) => Ok(Reply {
                content: text.clone(),
                ..Reply::default()
            }),
            Err(why) => Err(ModelFault::of(Why::Server, why)),
        };
        Box::pin(async move { reply })
    }
}

struct Line(f64);

impl Wire for Line {
    fn send(&self, _: Ask) -> Later<'_, Result<Answer, WireFault>> {
        let body = json!({"model": "jev", "answers": {"met": {"type": "noul", "noul": self.0}},
            "usage": {"input_tokens": 1, "output_tokens": 1}});
        Box::pin(async move {
            Ok(Answer {
                status: 200,
                wait: None,
                try_again: None,
                head: Vec::new(),
                body: stream::iter([Ok(body.to_string().into_bytes())]).boxed(),
            })
        })
    }
}

fn jev(yes: f64) -> Option<Jev> {
    let settings = Settings::of([("JARVIS_JEV_ENABLED", "true"), ("JARVIS_JEV_API_KEY", "k")]);
    let place = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("goals-jev-{}", std::process::id()));
    let usage = Arc::new(Usage::new(&place, &settings));
    Jev::of(&settings, Arc::new(Line(yes)), usage)
}

fn goal(objective: &str) -> Goal {
    let new: New = serde_json::from_value(json!({"kind": "temporary", "objective": objective})).unwrap();
    new.goal(NOON)
}

#[tokio::test]
async fn jev_decides_only_when_it_is_sure() {
    let question = Question {
        objective: "o",
        criterion: "c",
        evidence: "",
    };
    for (yes, says, asked) in [
        (0.8, (true, "Jev judged it met, 80% sure"), 0),
        (0.79, (false, "by the model"), 1),
        (0.21, (false, "by the model"), 1),
        (0.1, (false, "Jev judged it not met, 90% sure"), 0),
    ] {
        let model = Says::new(r#"{"met": false, "reason": "by the model"}"#);
        let judges = Judges {
            models: model.clone(),
            jev: jev(yes),
        };
        let (met, why) = judges.judge(&question).await.unwrap();
        assert!(met == says.0 && why.starts_with(says.1), "{yes}: {met} {why}");
        assert_eq!(model.asked(), asked, "{yes}");
    }
    // An answer that is none is no yes.
    for text in ["maybe", "{\"reason\": \"x\"}", "{\"met\": \"true\"}", "{\"met\": tru}"] {
        let judges = Judges {
            models: Says::new(text),
            jev: None,
        };
        assert!(judges.judge(&question).await.is_err(), "{text}");
    }
}

fn done(title: &str, summary: &str) -> jarvis_goals::life::Task {
    let mut task = new_task(title.into(), title, title, "research_agent", NOON);
    task.status = TaskStatus::Completed;
    task.result = Some(TaskResult {
        summary: summary.into(),
        confidence: 0.8,
        verification: Some(Verified {
            verdict: "inconclusive".into(),
            note: String::new(),
        }),
        ..TaskResult::default()
    });
    task
}

fn criteria(all: Value) -> Vec<Criterion> {
    serde_json::from_value(all).unwrap()
}

#[tokio::test]
async fn what_the_owner_reads_of_a_check() {
    // A task without a result is not done, whatever it says of itself.
    let verdict = check("o", &[done("a", "x"), done("b", " ")], &[], None).await;
    assert_eq!(verdict.met, Some(false));
    assert_eq!(verdict.checks[0].evidence, "1 task(s) completed without a result");

    // Why nobody could judge it, without a key in it, and no more than the judge can read.
    let key = "gsk_abcdefghijklmnopqrstuvwxyz0123";
    let model = Arc::new(Says(Err(format!("refused {key}")), Mutex::default()));
    let judges = Judges {
        models: model.clone(),
        jev: None,
    };
    let one = criteria(json!([{"kind": "judge", "description": "good"}]));
    let long = "word ".repeat(2_000);
    let verdict = check("o", &[done("a", &long)], &one, Some(&judges)).await;
    let told = &verdict.checks[1].evidence;
    assert!(
        verdict.met.is_none() && told.contains("the check could not run (") && !told.contains(key),
        "{told}"
    );
    let sent = model.1.lock().unwrap()[0].messages[1].content.text();
    assert!(sent.chars().count() < 4_400, "{}", sent.chars().count());
    // Something that could not be checked waits for the owner.
    let verified = criteria(json!([{"kind": "verified", "description": "checked"}]));
    assert_eq!(check("o", &[done("a", "x")], &verified, None).await.met, None);
}

/// A judge that says why it could not, with a key in it.
struct Talks(String);

impl Judge for Talks {
    fn judge<'a>(&'a self, _: &'a Question<'a>) -> Later<'a, Judged> {
        Box::pin(async { Err(self.0.clone()) })
    }
}

#[tokio::test]
async fn no_judge_brings_a_key_into_the_goals() {
    let key = "gsk_abcdefghijklmnopqrstuvwxyz0123";
    let judge = Talks(format!("refused {key}"));
    let one = criteria(json!([{"kind": "judge", "description": "good"}]));
    let verdict = check("o", &[done("a", "x")], &one, Some(&judge)).await;
    let told = &verdict.checks[1].evidence;
    assert!(told.contains("refused") && !told.contains(key), "{told}");
}

fn input(goal: Goal) -> Input {
    Input {
        goal,
        step: None,
        lessons: Vec::new(),
        advice: Vec::new(),
        done: Vec::new(),
    }
}

#[tokio::test]
async fn plans_and_next_steps() {
    let text = r#"Sure: [{"title":"a","description":"a","specialist":"research_agent"}] Good luck!"#;
    let model = Says::new(text);
    let made = plan(&*model, &input(goal("Know the prices"))).await;
    assert_eq!((made.via, made.tasks.len()), ("model", 1), "words around it do no harm");
    // The owner's own talk goes before it.
    assert!(model.1.lock().unwrap()[0].background);

    let mut single = goal("Know the prices");
    single.policy.planner = Some(Plans::Single);
    let made = plan(&*model, &input(single)).await;
    assert_eq!(
        (made.via, made.note.as_str()),
        ("fallback", "the goal asks for a single task")
    );
    assert_eq!(model.asked(), 1, "nobody is asked for it");

    // Work for the screen goes to nobody who may use it, unless the owner allows it.
    let silent = Says(Err("no".into()), Mutex::default());
    let mut screen = goal("close the notepad window");
    let made = plan(&silent, &input(screen.clone())).await;
    assert_eq!(made.tasks[0].specialist, "research_agent");
    screen.policy.allow_desktop = true;
    let made = plan(&silent, &input(screen)).await;
    assert_eq!(made.tasks[0].specialist, "pc_agent");

    let model = Says::new(r#"{"title": " Next ", "successCriteria": ["a", "", "b", "c", "d", "e"]}"#);
    let (title, criteria) = next_step(&*model, &goal("x"), &[]).await.unwrap();
    assert_eq!((title.as_str(), criteria.join("")), ("Next", "abcd".into()));
}

#[test]
fn failures_that_look_alike() {
    // It may have happened, whatever class somebody gave it.
    let task = new_task("t".into(), "t", "t", "research_agent", NOON);
    let failure = Failure::of(Class::Transient, "TIMEOUT (outcome unknown): click");
    let next = decide(&task, &failure, Class::Transient, None, NOON, &Again::default());
    assert_eq!((next.task, next.then), (TaskStatus::NeedsReview, Then::Block));
    // The order in which the parts failed makes no other failure.
    let of = |causes: [&str; 3]| Failure {
        causes: causes.map(str::to_owned).to_vec(),
        ..Failure::new("x").coded("MODEL_UNAVAILABLE")
    };
    let one = of(["MODEL_UNAVAILABLE", "BUDGET_EXCEEDED", "AGENT_ERROR"]);
    let other = of(["AGENT_ERROR", "MODEL_UNAVAILABLE", "BUDGET_EXCEEDED"]);
    assert_eq!(one.signature(), other.signature());
    assert_ne!(one.signature(), of(["MODEL_UNAVAILABLE"; 3]).signature());
}

fn lesson(text: &str, source: From, of: &str) -> Lesson {
    serde_json::from_value(json!({"id": text, "text": text, "source": source, "goalId": of, "createdAt": NOON}))
        .unwrap()
}

#[test]
fn which_lessons_are_offered() {
    let mine = goal("Compare laptops for programming");
    let mut all = All::default();
    all.lessons = vec![
        lesson("Compare laptops for programming at home: good", From::Retry, "g1"),
        lesson(
            "Compare laptops for programming at home: better",
            From::UserFeedback,
            "g2",
        ),
        lesson("Compare laptops for programming myself", From::Retry, &mine.id),
        lesson(
            "Compare laptops for programming, the owner says",
            From::UserFeedback,
            &mine.id,
        ),
        lesson("Bake bread", From::Retry, "g3"),
    ];
    let offered = |all: &All| -> Vec<String> {
        let all = all.lessons_for(&mine, None);
        all.into_iter().map(|one| one.text).collect()
    };
    let now = offered(&all);
    assert_eq!(now.len(), 3, "{now:?}");
    assert!(
        now[0].contains("owner says") || now[0].contains("better"),
        "the owner's word first: {now:?}"
    );
    assert!(!now.iter().any(|one| one.contains("myself")), "not its own");
    // What did not help three times is offered no more.
    all.lessons[0].failures_after = 2;
    assert_eq!(offered(&all).len(), 3);
    all.lessons[0].failures_after = 3;
    assert_eq!(offered(&all).len(), 2);

    // A goal that used one tells whether it helped.
    let mut used = goal("x");
    used.lessons_used = vec![all.lessons[1].id.clone()];
    all.learn_from_goal(NOON, &used, End::Good);
    all.learn_from_goal(NOON, &used, End::Stuck);
    let one = &all.lessons[1];
    assert_eq!((one.applied, one.successes_after, one.failures_after), (2, 1, 1));
}

#[test]
fn old_troubles_and_old_lessons_go() {
    let mut all = All::default();
    let mut bad = goal("x");
    let failed = |at: i64| TaskFailure {
        at,
        attempt_id: "a".into(),
        class: Class::Permission,
        message: "m".into(),
        action: "blocked".into(),
        advice: None,
        signature: None,
        issue_id: None,
    };
    let mut task = new_task("t".into(), "t", "t", "pc_agent", NOON);
    task.failures = vec![failed(NOON), failed(NOON), failed(NOON - 7 * DAY)];
    bad.tasks = vec![task];
    all.goals = vec![bad];
    assert_eq!(all.patterns(NOON)[0].times, 3);
    assert!(all.patterns(NOON + 1).is_empty(), "only the last week counts");

    // At most 500 lessons, and the ones that were used stay longest.
    for n in 0..501 {
        let mut one = lesson(&format!("zq{n} kx{n} wv{n}"), From::Retry, "g");
        (one.applied, one.created_at) = (u32::from(n == 0), i64::from(n));
        all.lessons.push(one);
    }
    let words = all.learn_from_owner(NOON, &goal("y"), "a new word");
    assert!(words.is_some());
    assert_eq!(all.lessons.len(), 500);
    let has = |text: &str| all.lessons.iter().any(|one| one.text == text);
    assert!(has("zq0 kx0 wv0") && !has("zq1 kx1 wv1") && !has("zq2 kx2 wv2") && has("zq3 kx3 wv3"));
}
