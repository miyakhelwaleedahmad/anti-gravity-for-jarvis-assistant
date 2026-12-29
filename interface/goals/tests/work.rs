//! A goal's task in the hands of the real specialists; their tools and models
//! follow a script. And what they left on the disk, after a restart.

#[path = "../../agents/tests/bench/mod.rs"]
mod bench;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bench::{NOON, Place, Script, noon};
use jarvis_agents::limits::Spent;
use jarvis_agents::{Crew, roles};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_goals::book::New;
use jarvis_goals::life::{Class, Goal, Status, TaskStatus};
use jarvis_goals::recover::Asked;
use jarvis_goals::run::{Came, Event, Home, Order, Workers};
use jarvis_goals::work::Specialists;
use jarvis_goals::{Book, Runner};
use jarvis_guard::Guard;
use jarvis_guard::question::{About, AgentIds, Question};
use serde_json::{Value, json};

struct Bench {
    place: Place,
    script: Arc<Script>,
    guard: Arc<Guard>,
    hands: Arc<Specialists>,
}

fn bench(name: &str, settings: &[(&str, &str)], step: Value, takes: u64) -> Bench {
    let place = Place::new(&format!("goal-{name}"));
    let script = Script::slow(place.registry(), step, Duration::from_millis(takes));
    let settings = Settings::of(settings.iter().copied());
    let crew = Crew::new(settings, script.clone(), &place.0, noon());
    crew.equip(script.clone());
    let guard = place.guard();
    let hands = Arc::new(Specialists {
        crew,
        guard: guard.clone(),
    });
    Bench {
        place,
        script,
        guard,
        hands,
    }
}

fn goal(who: &str, task: &str) -> Goal {
    let new: New = serde_json::from_value(json!({
        "kind": "temporary", "objective": "Know the prices", "source": "voice", "priority": 7,
        "tasks": [{"title": "one", "description": task, "specialist": who}],
    }))
    .unwrap();
    new.goal(NOON)
}

impl Bench {
    async fn does(&self, who: &str, task: &str, budget: Option<Spent>, stop: &Stop) -> (Came, Vec<String>) {
        let goal = goal(who, task);
        let roots = Arc::new(Mutex::new(Vec::new()));
        let told = roots.clone();
        let came = self.hands.work(Order {
            task: goal.tasks[0].clone(),
            goal,
            context: "Goal: Know the prices".into(),
            budget,
            stop: stop.clone(),
            begun: Box::new(move |root| told.lock().unwrap().push(root.to_owned())),
        });
        let came = came.await;
        let roots = roots.lock().unwrap().clone();
        (came, roots)
    }
}

fn numbers() -> Value {
    json!({"tools": {"data_tools": [{"gives": "{\"success\":true,\"result\":36}"}]}})
}

#[tokio::test]
async fn a_good_result_is_checked_and_kept_with_who_did_it() {
    let bench = bench("good", &[], numbers(), 0);
    let (came, roots) = bench
        .does(
            roles::DATA,
            "what is 15% of 240; what is 2 + 2; what is 3 * 3",
            None,
            &Stop::new(),
        )
        .await;
    assert_eq!(came.failure, None);
    let result = came.result.unwrap();
    assert_eq!(
        (result.agent.as_str(), result.agents[0].as_str()),
        ("data_agent", "data_agent")
    );
    assert_eq!(result.verification.unwrap().verdict, "verified");
    assert_eq!((result.status.as_str(), result.finished_at), ("COMPLETED", NOON));
    assert!(result.summary.contains("36") && !result.findings.is_empty());
    assert_eq!(came.spent.unwrap().tool_calls, 3);
    assert_eq!(roots.len(), 1);
    // A question to the owner would say for which goal it is.
    let who = bench.script.who.lock().unwrap()[0].clone();
    let of = who.goal.unwrap();
    assert_eq!(of.title, "Know the prices");
    assert!(of.id.starts_with("tgoal_") && of.task.starts_with("task_"));
    assert_eq!(who.source, Some(jarvis_guard::question::Source::Voice));

    // After a restart it is read from the agents' own file.
    let before = bench.hands.before(&roots[0]).unwrap();
    let old = before.result.unwrap();
    assert_eq!((old.summary, old.agent.as_str()), (result.summary, "archived"));
    assert!(!before.findings.is_empty());
    assert!(bench.hands.before("task-0").is_none());
    let file = bench.place.0.join("agents").join(format!("{}.json", roots[0]));
    let mut kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    // One that was still at work gives only what it found.
    kept["status"] = "RUNNING".into();
    std::fs::write(&file, kept.to_string()).unwrap();
    let before = bench.hands.before(&roots[0]).unwrap();
    assert!(before.result.is_none() && !before.findings.is_empty());
    // And a fact that was not kept is no work that was done.
    kept["status"] = "COMPLETED".into();
    kept["result"]["limitations"] = json!(["Tool refused or failed: save_relation: refused"]);
    std::fs::write(&file, kept.to_string()).unwrap();
    assert!(bench.hands.before(&roots[0]).unwrap().result.is_none());
}

#[tokio::test]
async fn each_way_not_to_be_good_has_its_name() {
    let strict = ("JARVIS_MODEL_AGENT_CODING_AGENT", "anthropic:claude-opus-5-5");
    let lost = json!({"model": [{"fails": "It did not answer", "named": "StrictRouteError"}]});
    let loops = json!({"tools": {"read_file": [{"gives": "text"}]}, "model": [
        {"calls": [["read_file", {"path": "a"}], ["read_file", {"path": "b"}]]}
    ]});
    let loops_too = loops.clone();
    let few = Spent {
        llm_calls: u64::MAX,
        tool_calls: 1,
        tokens: u64::MAX,
    };
    let remembers =
        json!({"tools": {"search_memory": [{"gives": "No relevant facts found."}]}, "model": [{"says": "I keep it."}]});
    for (name, settings, step, who, task, budget, class, code) in [
        (
            "nobody",
            vec![],
            json!({}),
            "cook",
            "soup",
            None,
            Class::InvalidPlan,
            "NOT_A_SPECIALIST",
        ),
        (
            "lost",
            vec![strict],
            lost,
            roles::CODING,
            "explain it",
            None,
            Class::Dependency,
            "MODEL_UNAVAILABLE",
        ),
        (
            "tools",
            vec![strict],
            loops,
            roles::CODING,
            "explain it",
            Some(few),
            Class::Budget,
            "TOOL_BUDGET_EXHAUSTED",
        ),
        // An empty purse for the models is another trouble than one for the tools.
        (
            "models",
            vec![strict],
            loops_too,
            roles::CODING,
            "explain it",
            Some(Spent {
                llm_calls: 1,
                tool_calls: u64::MAX,
                tokens: u64::MAX,
            }),
            Class::Budget,
            "BUDGET_EXCEEDED",
        ),
        (
            "fact",
            vec![],
            remembers,
            roles::MEMORY,
            "remember that I like tea",
            None,
            Class::Inconclusive,
            "MEMORY_NOT_STORED",
        ),
    ] {
        let bench = bench(name, &settings, step, 0);
        let (came, _) = bench.does(who, task, budget, &Stop::new()).await;
        let failure = came.failure.unwrap();
        assert_eq!(
            (failure.classify(), failure.code.as_str()),
            (class, code),
            "{name}: {failure:?}"
        );
        assert!(came.spent.is_some());
    }
    // The other agent found something, or could not look.
    let hub = |licence: &str| {
        json!({"tools": {
            "github_search": [{"gives": json!({"success": true, "items": [{"fullName": "acme/kit",
                "url": "https://github.com/acme/kit", "description": "CDP kit for browser awareness", "stars": 900,
                "language": "TypeScript", "license": "MIT", "topics": ["cdp"], "pushedAt": "2026-11-01T00:00:00Z"}]})
                .to_string()}],
            "github_repo": [{"gives": json!({"success": true, "url": "https://github.com/acme/kit", "license": "MIT",
                "language": "TypeScript", "description": "CDP kit", "readme": "CDP", "stars": 900}).to_string(),
                "times": 1}, {"gives": licence}],
        }, "model": [{"when": ["final answer"], "says": "{\"answer\":\"Take acme/kit, MIT.\"}"}]})
    };
    let ask = "find the best GitHub projects for giving JARVIS browser awareness";
    for (name, again, class, code, words) in [
        (
            "other",
            r#"{"success":true,"license":"GPL-3.0"}"#,
            Class::Evidence,
            "",
            "found issues: ",
        ),
        (
            "gone",
            r#"{"success":false,"error":"no net"}"#,
            Class::Inconclusive,
            "VERIFICATION_INCONCLUSIVE",
            "could not check everything: ",
        ),
    ] {
        let bench = bench(name, &[], hub(again), 0);
        let (came, _) = bench.does(roles::RESEARCH, ask, None, &Stop::new()).await;
        let Some(failure) = came.failure else {
            panic!("{name}: {:?}", came.result)
        };
        assert_eq!(
            (failure.classify(), failure.code.as_str()),
            (class, code),
            "{failure:?}"
        );
        assert!(failure.message.contains(words), "{failure:?}");
        assert!(came.result.unwrap().verification.is_some());
    }
}

/// It looks and looks, and never comes to an answer.
#[tokio::test]
async fn who_stops_at_the_limit_of_its_steps_has_not_done_it() {
    let step = json!({"tools": {"browser_state": [{"gives": "{\"tabs\":[]}"}]}, "model": [{"calls": [["browser_state", {}]]}]});
    let bench = bench("limit", &[], step, 0);
    let (came, roots) = bench
        .does(roles::BROWSER, "which tabs are open", None, &Stop::new())
        .await;
    let failure = came.failure.unwrap();
    assert_eq!(
        (failure.classify(), failure.code.as_str()),
        (Class::Inconclusive, "STEP_LIMIT"),
        "{failure:?}"
    );
    // Nor does a restart make it done.
    assert!(bench.hands.before(&roots[0]).unwrap().result.is_none());
}

#[tokio::test(start_paused = true)]
async fn a_stop_of_the_goal_stops_the_specialist() {
    let bench = bench("stop", &[], json!({"model": [{"says": "Fine."}]}), 60_000);
    let stop = Stop::new();
    let soon = stop.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(1)).await;
        soon.stop("paused by the user");
    });
    let begun = tokio::time::Instant::now();
    let (came, _) = bench.does(roles::BROWSER, "which tabs are open", None, &stop).await;
    assert!(begun.elapsed() < Duration::from_secs(10));
    let failure = came.failure.unwrap();
    assert_eq!(
        (failure.class, failure.code.as_str()),
        (Some(Class::Interrupted), "CANCELLED")
    );
    // Whoever stopped it knows why better than the agent.
    assert!(failure.message.starts_with("Stopped"), "{failure:?}");
}

/// What the owner said no to counts more than what the agent made of it.
#[tokio::test(start_paused = true)]
async fn a_no_of_the_owner_is_no_failure_and_silence_is_no_no() {
    // The agent works longer than the owner may think.
    let patient = [
        ("JARVIS_AGENT_IDLE_TIMEOUT_MS", "500000"),
        ("JARVIS_AGENT_TASK_TIMEOUT_MS", "900000"),
        ("JARVIS_AGENT_ROOT_TIMEOUT_MS", "900000"),
    ];
    let bench = bench(
        "no",
        &patient,
        json!({"model": [{"says": "I could not do it."}]}),
        200_000,
    );
    for (answers, asked, how) in [
        (&["no"][..], Asked::Denied, "not approved"),
        (&["", "no"][..], Asked::Denied, "not approved"),
        // A no stays a no when the next question is not answered.
        (&["no", ""][..], Asked::Denied, "not approved"),
        (&[""][..], Asked::TimedOut, "not answered"),
        (&["other"][..], Asked::TimedOut, ""),
    ] {
        let (guard, crew) = (bench.guard.clone(), bench.hands.crew.clone());
        guard.gate.has_console(true);
        let answers: Vec<String> = answers.iter().map(|one| (*one).to_owned()).collect();
        let asking = tokio::spawn(async move {
            let root = loop {
                let open = crew.look_at_all(|runs| {
                    let open = runs.iter().find(|run| run.ended.is_none());
                    open.map(|run| run.id.clone())
                });
                match open {
                    Some(root) => break root,
                    None => tokio::time::sleep(Duration::from_millis(1)).await,
                }
            };
            for answer in answers {
                // Another task was refused something: that is not this one's trouble.
                let is_other = answer == "other";
                let question = Question::new(About {
                    action: Some("send"),
                    target: "letter",
                    risk: 3,
                    agent_ids: Some(AgentIds {
                        agent: "a".into(),
                        task: "t".into(),
                        root_task: if is_other { "task-0".into() } else { root.clone() },
                    }),
                    ..About::default()
                });
                let stop = Stop::new();
                let typed = guard.clone();
                let types = answer.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    if types == "no" {
                        typed.gate.typed("no");
                    }
                });
                guard.gate.ask(question, &stop).await;
            }
        });
        let (came, _) = {
            let never = Stop::new();
            let work = bench.does(roles::BROWSER, "which tabs are open", None, &never);
            let (came, asked) = tokio::join!(work, asking);
            asked.unwrap();
            came
        };
        match (came.failure, how) {
            (None, "") => {}
            (Some(failure), how) if !how.is_empty() => {
                assert_eq!((failure.asked, failure.class), (Some(asked), Some(Class::Approval)));
                assert_eq!(failure.message, format!("Action on letter was {how}"));
            }
            other => panic!("{other:?}"),
        }
    }
}

#[derive(Default)]
struct Quiet(Mutex<Vec<String>>);

impl Home for Quiet {
    fn say(&self, text: &str) {
        self.0.lock().unwrap().push(text.into());
    }
}

/// From the goal to the owner's ears, with nothing of ours in the way but the script.
#[tokio::test]
async fn a_goal_from_its_beginning_to_the_words_for_the_owner() {
    let bench = bench("whole", &[], numbers(), 0);
    let settings = Settings::of([("JARVIS_MACHINE", "x")]);
    let book = Book::open(&bench.place.0, noon(), &settings).unwrap();
    let (home, stop) = (Arc::new(Quiet::default()), Stop::new());
    let runner = Runner::new(
        book.clone(),
        bench.hands.clone(),
        bench.script.clone(),
        None,
        home.clone(),
        &settings,
        &stop,
    );
    let mut events = runner.listen();
    runner.begin().await;
    let running = tokio::spawn(runner.run());
    let new = json!({"kind": "temporary", "objective": "what is 15% of 240", "title": "Percent"});
    let (goal, _) = book.create(serde_json::from_value(new).unwrap()).await.unwrap();
    let mut kinds = Vec::new();
    let limit = tokio::time::Instant::now() + Duration::from_secs(8);
    while kinds.last() != Some(&"goal_completed") {
        let event: Event = tokio::time::timeout_at(limit, events.recv())
            .await
            .expect("it takes too long")
            .unwrap();
        kinds.push(event.kind);
    }
    assert_eq!(kinds, ["planned", "task_started", "task_finished", "goal_completed"]);
    stop.stop("the end");
    running.await.unwrap();
    let goal = book.look(&goal.id, Clone::clone).unwrap();
    assert_eq!(
        (goal.status, goal.tasks[0].status),
        (Status::Completed, TaskStatus::Completed)
    );
    assert_eq!(goal.tasks[0].specialist, "data_agent");
    assert!(goal.tasks[0].root_task_id.as_ref().unwrap().starts_with("task-"));
    assert_eq!(goal.usage.unwrap().spent.tool_calls, 1);
    let said = home.0.lock().unwrap().clone();
    assert_eq!(said, ["Sir, a background goal is done. 15/100*240 = 36"]);
}
