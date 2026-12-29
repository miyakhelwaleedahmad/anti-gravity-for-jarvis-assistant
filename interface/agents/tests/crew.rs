//! What a recording does not show: stopping, time, spending, a crash, a restart,
//! and that nobody gets more than they may.

mod bench;

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bench::{Place, Script, noon};
use jarvis_agents::crew::{Answer, Begun, Order, State, StoppedBy};
use jarvis_agents::hand::{Ask, HandOver, Home, StopWork};
use jarvis_agents::limits::Spent;
use jarvis_agents::told::speech;
use jarvis_agents::{Crew, roles};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_guard::Who;
use jarvis_guard::question::Goal;
use jarvis_guard::risk::Args;
use jarvis_tools::Tool;
use serde_json::{Value, json};

struct Bench {
    place: Place,
    script: Arc<Script>,
    crew: Arc<Crew>,
}

fn bench(name: &str, settings: &[(&str, &str)], step: Value, takes: u64) -> Bench {
    let place = Place::new(name);
    let script = Script::slow(place.registry(), step, Duration::from_millis(takes));
    let settings = Settings::of(settings.iter().copied());
    let crew = Crew::new(settings, script.clone(), &place.0, noon());
    crew.equip(script.clone());
    Bench { place, script, crew }
}

fn order(who: &str, request: &str) -> Order {
    Order {
        request: request.into(),
        specialist: who.into(),
        ..Order::default()
    }
}

impl Bench {
    fn begin(&self, who: &str, request: &str) -> Begun {
        self.crew.begin(order(who, request)).unwrap()
    }

    async fn does(&self, who: &str, request: &str) -> Arc<Answer> {
        self.begin(who, request).answer().await
    }

    fn tasks(&self, root: &str) -> Vec<(String, State)> {
        let all = |run: &jarvis_agents::crew::Run| {
            let one = |task: &jarvis_agents::crew::Task| (run.name(&task.agent_id), task.status);
            run.tasks.iter().map(one).collect()
        };
        self.crew.look(root, all).unwrap()
    }
}

/// Until the work is under way.
async fn a_while(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

fn talks() -> Value {
    json!({"model": [{"says": "It is fine."}]})
}

#[tokio::test(start_paused = true)]
async fn a_stop_reaches_everybody_below_and_the_tool_that_runs() {
    let step = json!({"tools": {"windows_overview": [{"gives": "Notepad"}]}, "model": [
        {"calls": [["windows_overview", {}]]}
    ]});
    let bench = bench("stop", &[], step, 1_000);
    let begun = bench.begin(roles::PC, "look at the windows; look at the apps");
    let root = begun.root.clone();
    a_while(1_500).await;
    let tasks = bench.tasks(&root);
    assert_eq!(tasks.len(), 4, "{tasks:?}");
    assert_eq!(bench.crew.at_work().len(), 3);
    assert_eq!(bench.script.calls.lock().unwrap().len(), 2, "both run a tool now");
    assert!(bench.crew.stop(&root, "stopped by the user", StoppedBy::User));
    let answer = begun.answer().await;
    assert_eq!(answer.status, State::Cancelled);
    assert!(answer.limitations.contains(&"Stopped: stopped by the user".to_owned()));
    let over = bench.tasks(&root).iter().all(|(_, state)| *state == State::Cancelled);
    assert!(over, "{:?}", bench.tasks(&root));
    let calls = bench.script.calls.lock().unwrap().len();
    a_while(10_000).await;
    assert_eq!(bench.script.calls.lock().unwrap().len(), calls, "nobody goes on");
    assert_eq!(bench.crew.places(), [(0, 4, 0), (0, 2, 0)], "all places are free again");
    assert_eq!(speech(&answer, None), "", "it was said when the owner stopped it");
    assert!(!bench.crew.stop(&root, "again", StoppedBy::User));
}

#[tokio::test(start_paused = true)]
async fn whoever_has_no_time_left_is_stopped_and_what_was_found_stays() {
    let step = json!({"tools": {"browser_state": [{"gives": "My shop"}]}, "model": [
        {"calls": [["browser_state", {}]]}
    ]});
    let bench = bench("time", &[("JARVIS_AGENT_TASK_TIMEOUT_MS", "5000")], step, 900);
    let answer = bench.does(roles::BROWSER, "which tabs are open").await;
    // Four rounds of two would take longer.
    assert_eq!((answer.status, answer.specialist.code()), (State::TimedOut, "TIMEOUT"));
    assert_eq!(answer.specialist.why(), "deadline passed after 5 s");
    assert!(answer.specialist.truncated && answer.findings.len() == 1);
    assert!(speech(&answer, None).contains("ran out of time. Its partial findings"));

    // The whole task has a time of its own.
    let short = Order {
        within: Some(Duration::from_secs(2)),
        ..order(roles::BROWSER, "which tabs are open")
    };
    let answer = bench.crew.begin(short).unwrap().answer().await;
    assert_eq!(answer.status, State::TimedOut);
}

#[tokio::test(start_paused = true)]
async fn who_does_nothing_any_more_is_stopped_and_who_waits_is_not() {
    let settings = [("JARVIS_AGENT_IDLE_TIMEOUT_MS", "3000")];
    let bench_1 = bench("idle", &settings, talks(), 60_000);
    let answer = bench_1.does(roles::BROWSER, "which tabs are open").await;
    assert_eq!((answer.status, answer.specialist.code()), (State::TimedOut, "STALLED"));
    assert_eq!(answer.specialist.why(), "no activity for 3 s");
    // The specialist waits longer than that for its helpers, which work.
    let step = json!({"tools": {"windows_overview": [{"gives": "x"}]}, "model": [
        {"calls": [["windows_overview", {}]], "times": 4}, {"says": "Done."}
    ]});
    let bench = bench("waits", &settings, step, 2_000);
    let answer = bench.does(roles::PC, "look at the windows; look at the apps").await;
    assert_eq!(answer.status, State::Completed, "{:?}", answer.specialist.error);
}

#[tokio::test(start_paused = true)]
async fn only_so_many_work_and_ask_at_once() {
    let settings = [
        ("JARVIS_AGENT_MAX_CONCURRENT", "2"),
        ("JARVIS_AGENT_LLM_CONCURRENCY", "1"),
        ("JARVIS_AGENT_MAX_ROOT_TASKS", "1"),
    ];
    let step = json!({"tools": {"windows_overview": [{"gives": "x"}]}, "model": [
        {"calls": [["windows_overview", {}]], "times": 4}, {"says": "Done."}
    ]});
    let bench = bench("places", &settings, step, 1_000);
    let begun = bench.begin(roles::PC, "look at one; look at two; look at three; look at four");
    let refused = bench.crew.begin(order(roles::PC, "another")).err().unwrap();
    assert_eq!(refused.code, "ROOT_LIMIT");
    a_while(100).await;
    let [work, models] = bench.crew.places();
    assert_eq!(
        (work, models),
        ((2, 2, 2), (1, 1, 1)),
        "the specialist gave its place away"
    );
    let answer = begun.answer().await;
    assert_eq!(answer.status, State::Completed);
    assert!(bench.script.most.load(Ordering::SeqCst) <= 2);
    let unknown = bench.crew.begin(order(roles::PAGE, "x")).err().unwrap();
    assert_eq!(unknown.code, "NOT_A_SPECIALIST");
}

#[tokio::test]
async fn a_helper_spends_from_the_purse_of_the_one_it_helps() {
    let step = json!({"tools": {"windows_overview": [{"gives": "x"}]}, "model": [
        {"calls": [["windows_overview", {}], ["windows_overview", {}]]}
    ]});
    let bench = bench("purse", &[], step, 0);
    let few = Order {
        budget: Some(Spent {
            llm_calls: 40,
            tool_calls: 5,
            tokens: 400_000,
        }),
        ..order(roles::PC, "look at the windows; look at the apps")
    };
    let answer = bench.crew.begin(few).unwrap().answer().await;
    assert_eq!(bench.script.calls.lock().unwrap().len(), 5);
    assert_eq!(answer.specialist.usage.tool_calls, 5);
    let root = answer.root_task_id.as_str();
    let spent = |run: &jarvis_agents::crew::Run| {
        let failed = run.tasks.iter().filter_map(|task| task.result.as_ref()?.error.clone());
        failed.collect::<Vec<_>>()
    };
    let failed = bench.crew.look(root, spent).unwrap();
    assert!(failed.iter().any(|one| one.code == "BUDGET_EXCEEDED"), "{failed:?}");
    // More than the settings allow is not given.
    let much = Order {
        budget: Some(Spent {
            llm_calls: 1_000,
            tool_calls: 1_000,
            tokens: 0,
        }),
        ..order(roles::PC, "look at the windows")
    };
    let answer = bench.crew.begin(much).unwrap().answer().await;
    assert!(
        answer.limitations[0].contains("the model-call budget was used up"),
        "{answer:?}"
    );
}

#[tokio::test]
async fn a_call_is_made_in_the_name_of_the_agent_and_of_the_goal() {
    let step = json!({"tools": {"windows_overview": [{"gives": "x"}]}, "model": [
        {"calls": [["windows_overview", {}], ["control_app", {"action": "close", "target": "notepad"}],
                   ["run_command", {"command": "dir"}], ["delegate_task", {"task": "x"}]], "times": 1},
        {"says": "Done."}
    ]});
    let bench = bench("name", &[], step, 0);
    let goal = Goal {
        id: "g1".into(),
        task: "t1".into(),
        title: "Tidy up".into(),
    };
    let order = Order {
        goal: Some(goal.clone()),
        ..order(roles::PC, "look at the windows")
    };
    let answer = bench.crew.begin(order).unwrap().answer().await;
    let who = bench.script.who.lock().unwrap();
    assert_eq!(who.len(), 1, "only the one it may use reached a tool");
    assert_eq!(
        who[0].agent.as_deref(),
        Some("JARVIS › Desktop & System Operations Agent")
    );
    assert_eq!(
        (who[0].request.as_deref(), &who[0].goal),
        (Some("look at the windows"), &Some(goal))
    );
    let ids = who[0].agent_ids.as_ref().unwrap();
    assert_eq!((ids.agent.as_str(), &ids.root_task), (roles::PC, &answer.root_task_id));
    let denied: Vec<Value> = bench
        .crew
        .recent(100)
        .into_iter()
        .filter(|event| event.kind == "PERMISSION_DENIED")
        .map(|event| event.data["code"].clone())
        .collect();
    assert_eq!(
        denied,
        ["AGENT_SCOPE_DENIED", "AGENT_SCOPE_DENIED", "AGENT_TOOL_DENIED"]
    );
}

#[tokio::test]
async fn the_owner_can_switch_checking_remembering_and_keeping_off() {
    let step = json!({"tools": {"data_tools": [{"gives": "{\"success\":true,\"result\":4}"}],
        "browser_state": [{"gives": "My shop"}]}, "model": [{"calls": [["browser_state", {}]], "times": 1}, {"says": "One tab."}]});
    let off = [
        ("JARVIS_AGENT_VERIFY", "0"),
        ("JARVIS_AGENT_MEMORY", "0"),
        ("JARVIS_AGENT_ARCHIVE", "0"),
    ];
    for (settings, is_on) in [(&off[..], false), (&[][..], true)] {
        let bench = bench("switches", settings, step.clone(), 0);
        let answer = bench.does(roles::DATA, "what is 2 + 2").await;
        assert_eq!(bench.crew.needs_check(&answer), is_on);
        let checked = bench.crew.check(&answer, "q").await.unwrap();
        let home = AtHome {
            said: Mutex::default(),
            shown: Mutex::default(),
            facts: Mutex::default(),
        };
        let kept = bench.crew.keep_known(&answer, "q", Some(&checked), &home);
        assert_eq!(kept > 0, is_on);
        assert_eq!(bench.place.0.join("agents").exists(), is_on);
        // What a tool gave back is no fact, however sure it is.
        let mut answer = Answer::clone(&*bench.does(roles::BROWSER, "which tabs are open").await);
        assert!(!answer.findings.is_empty());
        for one in &mut answer.findings {
            one.confidence = 0.9;
        }
        let kept = bench.crew.keep_known(&answer, "q", Some(&checked), &home);
        assert_eq!(kept, usize::from(is_on), "only the answer");
        assert!(bench.script.asks.lock().unwrap().iter().all(|ask| ask.background));
    }
}

/// Who writes the code may not check it, when the owner wants another one for that.
#[tokio::test]
async fn checking_is_done_by_another_model_or_not_at_all() {
    let must = ("JARVIS_QA_REQUIRE_INDEPENDENT", "true");
    let writes = ("JARVIS_MODEL_AGENT_CODING_AGENT", "anthropic:claude-opus-5-5");
    let checks = ("JARVIS_MODEL_AGENT_QA_AGENT", "openai:gpt-6-luna");
    let is = |served: Option<&str>| {
        let mut says = json!({"says": "It passes."});
        if let Some(served) = served {
            says["served"] = served.into();
        }
        json!({"model": [says]})
    };
    let backup = ("JARVIS_FALLBACK_MODEL", "gpt-6-luna");
    for (settings, served, code, why) in [
        (vec![must], None, "MODEL_UNAVAILABLE", "both use"),
        (
            vec![must, writes, checks, backup],
            None,
            "MODEL_IDENTITY_UNCONFIRMED",
            "did not report which model",
        ),
        (
            vec![must, writes, checks, backup],
            Some("gpt-latest"),
            "MODEL_IDENTITY_UNCONFIRMED",
            "a floating alias",
        ),
        (
            vec![must, writes, checks, backup],
            Some("anthropic/claude-opus-5.5"),
            "MODEL_UNAVAILABLE",
            "a model coding may also use",
        ),
        (vec![must, writes, checks, backup], Some("gpt-6-luna"), "", ""),
    ] {
        let bench = bench("checks", &settings, is(served), 0);
        let answer = bench.does(roles::CHECKING, "run the type check").await;
        assert_eq!(answer.specialist.code(), code, "{served:?}: {:?}", answer.specialist);
        assert!(answer.specialist.why().contains(why), "{:?}", answer.specialist.error);
        if code.is_empty() {
            assert_eq!(answer.specialist.data["independence"]["status"], "independent");
        }
        // Also when it only hands on.
        let answer = bench.does(roles::CHECKING, "run the type check; run the lint").await;
        assert_eq!(
            answer.status == State::Completed,
            code.is_empty(),
            "{:?}",
            answer.specialist
        );
    }
}

struct AtHome {
    said: Mutex<Vec<String>>,
    shown: Mutex<Vec<String>>,
    facts: Mutex<Vec<(String, f64)>>,
}

impl Home for AtHome {
    fn say(&self, text: &str) {
        self.said.lock().unwrap().push(text.into());
    }
    fn show(&self, text: &str) {
        self.shown.lock().unwrap().push(text.into());
    }
    fn remember(&self, fact: &str, weight: f64) -> Result<(), String> {
        self.facts.lock().unwrap().push((fact.into(), weight));
        Ok(())
    }
}

/// A tool as the owner's words use it, through the real guard.
async fn use_tool(bench: &Bench, tool: Arc<dyn Tool>, args: Value) -> String {
    let mut registry = jarvis_tools::Registry::new(
        bench.place.guard(),
        bench::nothing(),
        &bench.place.0,
        &Settings::default(),
        true,
    );
    let mut about = jarvis_tools::about::catalogue().unwrap();
    let at = about.iter().position(|one| one.name == "agent_status").unwrap();
    registry.add(about.swap_remove(at), tool).unwrap();
    let args: Args = args.as_object().unwrap().clone();
    let done = registry
        .execute("agent_status", &args, &Who::default(), &Stop::new())
        .await;
    assert!(done.success, "{done:?}");
    done.output
}

#[tokio::test(start_paused = true)]
async fn the_owner_hands_over_asks_and_stops() {
    let home = Arc::new(AtHome {
        said: Mutex::default(),
        shown: Mutex::default(),
        facts: Mutex::default(),
    });
    let step = json!({"tools": {"data_tools": [{"gives": "{\"success\":true,\"result\":36}"}]}, "model": [
        {"says": "It is fine."}
    ]});
    let bench = bench("owner", &[], step, 300);
    let ask = |question: &str| {
        use_tool(
            &bench,
            Arc::new(Ask(bench.crew.clone())),
            json!({ "question": question }),
        )
    };
    assert_eq!(ask("summary").await, "No agents have been used yet, sir.");
    let hand = Arc::new(HandOver {
        crew: bench.crew.clone(),
        home: home.clone(),
    });
    // `task` is not among the arguments of the tool that lends its name here.
    let said = use_tool(&bench, hand.clone(), json!({"task": "What is 15% of 240?"})).await;
    let said: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(
        (&said["success"], &said["specialist"]),
        (&json!(true), &json!("data_agent"))
    );
    a_while(100).await;
    let now = ask("summary").await;
    assert!(
        now.starts_with("1 agent is working on \"What is 15% of 240?\", sir: the Data Agent is using"),
        "{now}"
    );
    assert!(
        ask("count")
            .await
            .starts_with("1 agent is active, sir: 1 working, 0 waiting")
    );
    assert!(
        ask("remaining")
            .await
            .starts_with("0 of 1 tasks are done, about 0 percent")
    );
    a_while(5_000).await;
    // Checked by the other agent, said, shown and remembered.
    let words = home.said.lock().unwrap().clone();
    assert_eq!(
        words,
        ["Sir, the Data Agent has finished. 15/100*240 = 36 The full report is in the console."]
    );
    assert!(home.shown.lock().unwrap()[0].contains("\nVerification: verified ("));
    let facts = home.facts.lock().unwrap().clone();
    assert_eq!(
        facts[0].0,
        "Research (2026-12-28) \"What is 15% of 240?\": 15/100*240 = 36"
    );
    assert_eq!((facts.len(), facts[0].1, facts[1].1), (2, 6.0, 4.0));
    // The check is no task of the owner.
    assert!(
        ask("summary")
            .await
            .contains("The last task, \"What is 15% of 240?\", completed.")
    );
    assert!(ask("failures").await.starts_with("No agent has failed, sir."));

    let stop = Arc::new(StopWork(bench.crew.clone()));
    assert!(
        use_tool(&bench, stop.clone(), json!({}))
            .await
            .contains("No agents are working, sir.")
    );
    use_tool(&bench, hand, json!({"task": "look at the windows on the desktop"})).await;
    a_while(100).await;
    let said = use_tool(&bench, stop, json!({})).await;
    assert!(
        said.contains("Stopped \\\"look at the windows on the desktop\\\" and all its agents"),
        "{said}"
    );
    a_while(2_000).await;
    assert_eq!(home.said.lock().unwrap().len(), 1, "a stop is not told twice");
    // The last one, or all of them.
    let stop: Arc<dyn Tool> = Arc::new(StopWork(bench.crew.clone()));
    for (args, stopped) in [(json!({}), 1), (json!({"which": "all"}), 2)] {
        let (one, two) = (
            bench.begin(roles::PC, "look at one"),
            bench.begin(roles::PC, "look at two"),
        );
        a_while(100).await;
        let said = use_tool(&bench, stop.clone(), args).await;
        let said: Value = serde_json::from_str(&said).unwrap();
        assert_eq!(said["stopped"], stopped);
        let first = one.answer().await.status;
        let is_stopped = first == State::Cancelled;
        assert_eq!(
            (is_stopped, two.answer().await.status),
            (stopped == 2, State::Cancelled)
        );
    }
}

#[tokio::test]
async fn only_what_was_verified_is_remembered() {
    let home = AtHome {
        said: Mutex::default(),
        shown: Mutex::default(),
        facts: Mutex::default(),
    };
    let step = json!({"tools": {"data_tools": [{"gives": "{\"success\":true,\"result\":4}"}]}});
    let bench = bench("verified", &[], step, 0);
    let answer = bench.does(roles::DATA, "what is 2 + 2").await;
    let mut checked = bench.crew.check(&answer, "what is 2 + 2").await.unwrap();
    assert_eq!(bench.crew.keep_known(&answer, "q", None, &home), 0);
    for verdict in ["issues", "inconclusive", "unverified"] {
        checked.verdict = serde_json::from_value(json!(verdict)).unwrap();
        assert_eq!(
            bench.crew.keep_known(&answer, "q", Some(&checked), &home),
            0,
            "{verdict}"
        );
    }
    assert!(home.facts.lock().unwrap().is_empty());
    checked.verdict = serde_json::from_value(json!("verified")).unwrap();
    assert_eq!(bench.crew.keep_known(&answer, "q", Some(&checked), &home), 2);
    // A check that has no time left is none.
    let slow = [("JARVIS_AGENT_VERIFY_TIMEOUT_MS", "500")];
    let step = json!({"tools": {"github_repo": [{"gives": "{}"}]}});
    let slow = self::bench("late", &slow, step, 5_000);
    let mut told = Answer::clone(&answer);
    told.sources.push(jarvis_agents::board::Source::new(
        "https://github.com/a/b",
        "a/b",
        "github",
        0.9,
    ));
    assert!(slow.crew.check(&told, "q").await.is_none());
}

#[tokio::test]
async fn what_was_done_is_kept_and_what_was_cut_off_is_marked() {
    let bench = bench("kept", &[], talks(), 0);
    let answer = bench.does(roles::BROWSER, "which tabs are open").await;
    let folder = bench.place.0.join("agents");
    let file = folder.join(format!("{}.json", answer.root_task_id));
    let kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        (&kept["status"], &kept["request"]),
        (&json!("COMPLETED"), &json!("which tabs are open"))
    );
    assert_eq!(kept["result"]["answer"], "It is fine.");
    assert_eq!(kept["agents"][1]["role"], "browser_agent");
    assert_eq!(kept["source"], "cli");
    // One that was at work when the PC went off, and a damaged one.
    let cut = folder.join("task-cut.json");
    std::fs::write(&cut, r#"{"rootTaskId":"task-cut","status":"RUNNING","other":1}"#).unwrap();
    std::fs::write(folder.join("bad.json"), "{").unwrap();
    // One that is at work now is not cut off.
    let slow = self::bench("kept-now", &[], talks(), 1_000);
    let now = slow.begin(roles::BROWSER, "now");
    let its = slow.place.0.join("agents").join(format!("{}.json", now.root));
    while !its.exists() {
        a_while(5).await;
    }
    assert!(slow.crew.mark_cut_off().is_empty());
    slow.crew.stop_all();
    now.answer().await;
    assert_eq!(bench.crew.mark_cut_off(), ["task-cut"]);
    let cut: Value = serde_json::from_slice(&std::fs::read(&cut).unwrap()).unwrap();
    assert_eq!((&cut["status"], &cut["other"]), (&json!("INTERRUPTED"), &json!(1)));
    assert_eq!(std::fs::read_to_string(folder.join("bad.json")).unwrap(), "{");
    assert!(bench.crew.mark_cut_off().is_empty());
    // The last ten can still be asked about.
    for _ in 0..12 {
        bench.does(roles::BROWSER, "again").await;
    }
    assert_eq!(bench.crew.look_at_all(<[_]>::len), 10);
    assert_eq!(
        bench.crew.counters().completed,
        26,
        "twice for each: the task and its specialist"
    );
}

#[tokio::test(start_paused = true)]
async fn the_end_of_jarvis_ends_them_all() {
    let bench = bench("end", &[], talks(), 60_000);
    let (one, two) = (bench.begin(roles::BROWSER, "one"), bench.begin(roles::PC, "two"));
    a_while(100).await;
    assert_eq!(bench.crew.stop_all(), 2);
    let (one, two) = tokio::join!(one.answer(), two.answer());
    assert_eq!((one.status, two.status), (State::Cancelled, State::Cancelled));
    assert_eq!(bench.crew.stop_all(), 0);
}

#[tokio::test]
async fn a_part_that_breaks_does_not_break_the_rest() {
    // The script has no text for this call, and that is a panic inside the tool.
    let step = json!({"tools": {"windows_overview": [{}]}, "model": [
        {"calls": [["windows_overview", {}]], "times": 1}, {"says": "Something broke."}
    ]});
    let bench = bench("breaks", &[], step, 0);
    let answer = bench.does(roles::PC, "look at the windows").await;
    assert_eq!(answer.status, State::Completed);
    assert!(
        answer.limitations[0].contains("The tool broke. (TOOL_CRASHED)"),
        "{answer:?}"
    );
    // And without its tools nobody begins.
    let crew = Crew::new(Settings::default(), bench.script.clone(), &bench.place.0, noon());
    assert_eq!(crew.begin(order(roles::PC, "x")).err().unwrap().code, "NOT_READY");
}
