//! Plans, held against tests/recordings/plans.jsonl: how they are built and
//! checked, in which order the steps run, and what is made of a failure.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_core::plan::check::{self, Outlook, Signal, Verdict};
use jarvis_core::plan::judge::{Judgement, Kind, Remedy, Thinks, judge};
use jarvis_core::plan::recover::{Diagnosis, Server, diagnose, looks_again_at};
use jarvis_core::plan::run::{Done, Hands, Runner};
use jarvis_core::plan::{Facts, Past, Plan, PlanState, Risk, State, Step, Tools};
use jarvis_models::fault::{ModelFault, Why};
use jarvis_models::talk::{Called, Later, Reply, Request, ToolCall};
use serde_json::{Value, json};
use tokio::time::Instant;

fn recorded(name: &str) -> Vec<Value> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/recordings")
        .join(name);
    std::fs::read_to_string(file)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The tools as they were recorded, and a past a test gives them.
#[derive(Default)]
struct Known {
    facts: HashMap<String, Facts>,
    past: HashMap<String, Past>,
}

impl Known {
    fn new() -> Self {
        let texts = |list: &Value| -> Vec<String> {
            list.as_array()
                .into_iter()
                .flatten()
                .map(|v| v.as_str().unwrap().to_owned())
                .collect()
        };
        let one = |case: Value| {
            let out = &case["out"];
            let facts = Facts {
                risk: match out["riskLevel"].as_str().unwrap() {
                    "low" => Risk::Low,
                    "medium" => Risk::Medium,
                    _ => Risk::High,
                },
                needs: texts(&out["offered"]["function"]["parameters"]["required"]),
                instead: texts(&out["fallbacks"]),
            };
            (case["in"].as_str().unwrap().to_owned(), facts)
        };
        Self {
            facts: recorded("tools.jsonl").into_iter().map(one).collect(),
            past: HashMap::new(),
        }
    }
}

impl Tools for Known {
    fn facts(&self, tool: &str) -> Option<Facts> {
        self.facts.get(tool).cloned()
    }
    fn past(&self, tool: &str) -> Past {
        self.past.get(tool).cloned().unwrap_or_default()
    }
}

fn call(name: &str, args: &Value) -> ToolCall {
    ToolCall {
        id: "c".into(),
        kind: "function".into(),
        function: Called {
            name: name.into(),
            arguments: args.as_str().map_or_else(|| args.to_string(), str::to_owned),
        },
        extra_content: None,
    }
}

fn calls(list: &Value) -> Vec<ToolCall> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|c| call(c[0].as_str().unwrap(), &c[1]))
        .collect()
}

/// As the recorder writes a step.
fn written(step: &Step) -> Value {
    let mut out = json!({
        "id": step.id, "tool": step.tool, "args": step.args, "waitsFor": step.waits_for, "status": step.state,
        "tries": step.tries, "mayTry": step.may_retry,
    });
    if let Some(result) = &step.result {
        out["result"] = json!(result);
    }
    if let Some(error) = &step.error {
        out["error"] = json!(error);
        if let Some(trouble) = step.trouble {
            out["kind"] = json!(trouble);
        }
    }
    if let Some(on) = &step.blocked_by {
        out["blockedBy"] = json!(on);
    }
    out
}

/// Tools that give what a script says: a text, or a failure after "!".
#[derive(Default)]
struct Script {
    gives: Mutex<BTreeMap<String, VecDeque<String>>>,
    ran: Mutex<Vec<(String, Instant)>>,
    takes: Duration,
}

impl Hands for Script {
    fn run<'a>(&'a self, step: &'a Step, stop: &'a Stop) -> Later<'a, Result<Done, String>> {
        self.ran
            .lock()
            .unwrap()
            .push((format!("{} {}", step.tool, json!(step.args)), Instant::now()));
        let given = self
            .gives
            .lock()
            .unwrap()
            .get_mut(&step.tool)
            .and_then(VecDeque::pop_front);
        Box::pin(async move {
            stop.unless(tokio::time::sleep(self.takes))
                .await
                .map_err(|_| "ABORTED".to_owned())?;
            let given = given.unwrap_or_else(|| "done".into());
            match given.strip_prefix('!') {
                Some(error) => Err(error.to_owned()),
                None => Ok(Done {
                    result: given,
                    check: None,
                }),
            }
        })
    }
}

/// A model with one answer, or none; it keeps what it was asked.
struct Adviser {
    says: Option<String>,
    asked: Mutex<Vec<Value>>,
}

impl Thinks for Adviser {
    fn ask(&self, request: Request) -> Later<'_, Result<Reply, ModelFault>> {
        self.asked.lock().unwrap().push(json!(request.messages));
        let reply = self.says.clone().map(|content| Reply {
            content,
            ..Reply::default()
        });
        Box::pin(async move { reply.ok_or_else(|| ModelFault::of(Why::Network, "no model")) })
    }
}

/// The order of the names in an object says nothing.
fn sorted(ran: &str) -> (String, Value) {
    let (tool, args) = ran.split_once(' ').unwrap();
    (tool.into(), serde_json::from_str(args).unwrap())
}

fn failed(tool: &str, args: &Value, error: &str) -> Plan {
    let mut plan = Plan::from_calls("do it", &[call(tool, args)]).unwrap();
    let step = &mut plan.steps[0];
    (step.state, step.error, step.tries) = (State::Failed, Some(error.into()), 1);
    plan.state = PlanState::Failed;
    plan
}

#[tokio::test(start_paused = true)]
async fn plans_are_built_run_and_judged_as_before() {
    let tools = Known::new();
    let nobody = Adviser {
        says: None,
        asked: Mutex::default(),
    };
    let mut seen = [0; 3];
    for case in recorded("plans.jsonl") {
        let (input, before) = (&case["in"], &case["out"]);
        let now = if input["calls"].is_array() {
            seen[0] += 1;
            run_one(input, &tools, &nobody).await
        } else if input["args"].is_object() {
            seen[1] += 1;
            let plan = failed(
                input["failed"].as_str().unwrap(),
                &input["args"],
                input["error"].as_str().unwrap(),
            );
            json!({
                "judged": judge(&plan, Some(&nobody)).await, "repair": diagnose(&plan.steps[0], &|_| None),
                "looksAgainAt": looks_again_at(&plan.steps[0].tool), "instead": check::other_ways(&plan.steps[0], &tools),
            })
        } else if input["failed"].is_string() {
            seen[2] += 1;
            let mut plan = failed("web_search", &json!({ "query": "a" }), input["error"].as_str().unwrap());
            plan.state = PlanState::Building;
            let adviser = Adviser {
                says: input["modelSays"].as_str().map(str::to_owned),
                asked: Mutex::default(),
            };
            let judged = judge(&plan, Some(&adviser)).await;
            json!({ "asked": *adviser.asked.lock().unwrap(), "judged": judged })
        } else {
            let runner = Runner::new(&Settings::default());
            json!([(); 4].map(|()| runner.may_plan_anew("again")))
        };
        assert_eq!(without_order(now), without_order(before.clone()), "{input}");
    }
    assert_eq!(seen, [17, 33, 9]);
}

/// What ran, without the order of the names in the arguments.
fn without_order(mut out: Value) -> Value {
    if let Some(ran) = out.get_mut("ran").and_then(Value::as_array_mut) {
        for one in ran {
            *one = json!(sorted(one.as_str().unwrap()));
        }
    }
    // An empty list of changed steps is left out of a refused plan.
    if out["before"]["patchedNodes"] == json!([]) {
        out["before"].as_object_mut().unwrap().remove("patchedNodes");
    }
    out
}

async fn run_one(input: &Value, tools: &Known, nobody: &Adviser) -> Value {
    let mut plan = match Plan::from_calls(input["goal"].as_str().unwrap(), &calls(&input["calls"])) {
        Ok(plan) => plan,
        Err(why) => return json!({ "threw": why }),
    };
    plan.retry_only_what_reads(tools);
    let built: Vec<Value> = plan.steps.iter().map(written).collect();
    let before = check::before(&mut plan, tools);
    let valid = check::valid(&plan, tools);
    let texts = |list: &Value| {
        list.as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect()
    };
    let gives = input["gives"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(tool, list)| (tool.clone(), texts(list)));
    let script = Script {
        gives: Mutex::new(gives.collect()),
        ..Script::default()
    };
    let plan = Arc::new(Mutex::new(plan));
    if before.verdict != Verdict::Rejected {
        Runner::new(&Settings::default())
            .run(&plan, &script, &Stop::new())
            .await;
    }
    let plan = plan.lock().unwrap().clone();
    let count = |state| plan.steps.iter().filter(|step| step.state == state).count();
    let failure = |step: &Step| {
        let mut out = json!({ "nodeId": step.id, "tool": step.tool, "error": step.error, "retries": step.tries });
        if let Some(trouble) = step.trouble {
            out["errorType"] = json!(trouble);
        }
        out
    };
    let failures: Vec<Value> = plan
        .steps
        .iter()
        .filter(|s| s.state == State::Failed)
        .map(failure)
        .collect();
    json!({
        "built": built, "before": before, "valid": valid,
        "ran": script.ran.lock().unwrap().iter().map(|(what, _)| what).collect::<Vec<_>>(),
        "after": plan.steps.iter().map(written).collect::<Vec<_>>(),
        "summary": {
            "goal": plan.goal, "status": plan.state, "totalNodes": plan.steps.len(), "succeededNodes": count(State::Done),
            "failedNodes": count(State::Failed), "skippedNodes": count(State::Skipped),
            "retryTotal": plan.steps.iter().map(|s| s.tries).sum::<u32>(), "failures": failures,
        },
        "said": plan.in_short().replace(&plan.id, "<graph>"),
        "judged": judge(&plan, Some(nobody)).await,
    })
}

// ── What the recordings do not show ──────────────────────────────────────────

fn shared(plan: Plan) -> Arc<Mutex<Plan>> {
    Arc::new(Mutex::new(plan))
}

#[tokio::test(start_paused = true)]
async fn three_at_once_and_one_tool_after_the_other() {
    let list = json!([["a", {}], ["a", {}], ["b", {}], ["c", {}], ["d", { "_depends_on": [3] }]]);
    let plan = shared(Plan::from_calls("x", &calls(&list)).unwrap());
    let script = Script {
        takes: Duration::from_millis(100),
        ..Script::default()
    };
    let start = Instant::now();
    Runner::new(&Settings::default())
        .run(&plan, &script, &Stop::new())
        .await;
    let ran = script.ran.lock().unwrap();
    let at: Vec<(&str, u128)> = ran
        .iter()
        .map(|(what, at)| (&what[..1], (*at - start).as_millis()))
        .collect();
    // The second "a" waits a quarter of a second after the start of the first, and "c" for a free place.
    assert_eq!(at, [("a", 0), ("b", 0), ("a", 250), ("c", 350), ("d", 450)]);
    assert_eq!(plan.lock().unwrap().state, PlanState::Completed);
}

#[tokio::test(start_paused = true)]
async fn a_failure_is_tried_again_later_and_later() {
    let plan = shared(Plan::from_calls("x", &calls(&json!([["a", {}]]))).unwrap());
    let script = Script {
        gives: Mutex::new([("a".to_owned(), ["!no", "!no", "!no"].map(str::to_owned).into())].into()),
        ..Script::default()
    };
    let start = Instant::now();
    Runner::new(&Settings::default())
        .run(&plan, &script, &Stop::new())
        .await;
    let ran = script.ran.lock().unwrap();
    assert_eq!(
        ran.iter().map(|(_, at)| (*at - start).as_secs()).collect::<Vec<_>>(),
        [0, 1, 3]
    );
}

#[tokio::test(start_paused = true)]
async fn a_stop_ends_the_plan_and_what_is_done_stays_done() {
    let list = json!([["a", {}], ["b", { "_depends_on": [0] }], ["c", { "_depends_on": [1] }]]);
    let plan = shared(Plan::from_calls("x", &calls(&list)).unwrap());
    let script = Script {
        takes: Duration::from_millis(100),
        ..Script::default()
    };
    let stop = Stop::new();
    let runner = Runner::new(&Settings::default());
    tokio::join!(runner.run(&plan, &script, &stop), async {
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(
            plan.lock().unwrap().steps[1].state,
            State::Running,
            "others can look at it"
        );
        stop.stop("the owner said stop");
    });
    let plan = plan.lock().unwrap().clone();
    assert_eq!(plan.state, PlanState::Interrupted);
    assert_eq!(
        plan.steps.iter().map(|s| s.state).collect::<Vec<_>>(),
        [State::Done, State::Failed, State::Skipped]
    );
    let judged = judge(&plan, None).await;
    assert_eq!(
        (judged.failure_class, judged.should_speak),
        (Some(Kind::AbortError), false)
    );
}

#[tokio::test(start_paused = true)]
async fn a_repaired_step_takes_those_that_waited_for_it_along() {
    let list = json!([["a", {}], ["b", { "_depends_on": [0] }], ["c", { "_depends_on": [1] }], ["d", {}]]);
    let plan = shared(Plan::from_calls("x", &calls(&list)).unwrap());
    let script = Script {
        gives: Mutex::new(
            [
                ("a".to_owned(), ["!K is not set"].map(str::to_owned).into()),
                ("d".to_owned(), ["!policy"].map(str::to_owned).into()),
            ]
            .into(),
        ),
        ..Script::default()
    };
    let runner = Runner::new(&Settings::default());
    runner.run(&plan, &script, &Stop::new()).await;
    let blocked = |i: usize| plan.lock().unwrap().steps[i].blocked_by.clone();
    assert_eq!(
        (blocked(1).as_deref(), blocked(2).as_deref()),
        (Some("task_1_a"), Some("task_1_a"))
    );
    plan.lock().unwrap().reset(&["task_1_a".into()]);
    let states = || plan.lock().unwrap().steps.iter().map(|s| s.state).collect::<Vec<_>>();
    assert_eq!(
        states(),
        [State::Pending, State::Pending, State::Pending, State::Failed],
        "d failed on its own"
    );
    runner.run(&plan, &script, &Stop::new()).await;
    assert_eq!(states(), [State::Done, State::Done, State::Done, State::Failed]);
}

#[tokio::test(start_paused = true)]
async fn the_same_words_get_only_so_many_plans() {
    let runner = Runner::new(&Settings::default());
    let script = Script::default();
    let new = || shared(Plan::from_calls("again", &calls(&json!([["a", {}]]))).unwrap());
    assert!(runner.may_plan_anew("again") && runner.may_plan_anew("again"));
    let worn_out = new();
    runner.run(&worn_out, &script, &Stop::new()).await;
    assert_eq!(worn_out.lock().unwrap().steps[0].state, State::Skipped);
    let asked_again = new();
    runner.run(&asked_again, &script, &Stop::new()).await;
    assert_eq!(
        asked_again.lock().unwrap().state,
        PlanState::Completed,
        "the owner may ask again"
    );
    // What went well has all its new plans again.
    assert!(runner.may_plan_anew("again"));
    runner.run(&new(), &script, &Stop::new()).await;
    assert!(runner.may_plan_anew("again") && runner.may_plan_anew("again"));
}

#[test]
fn a_past_of_failures_makes_a_plan_risky() {
    let mut tools = Known::new();
    let plan = |list: Value| Plan::from_calls("x", &calls(&list)).unwrap();
    let search = plan(json!([["web_search", { "query": "a" }]]));
    assert_eq!(check::outlook(&search, &tools), Outlook::Low);
    assert_eq!(
        check::outlook(&plan(json!([["web_search", {}]])), &tools),
        Outlook::High,
        "an argument is missing"
    );
    let past = |calls, good, failed_in_a_row, broken, usual_ms| Past {
        calls,
        good,
        failed_in_a_row,
        broken,
        usual_ms,
        last_failure: None,
    };
    for (known, confidence, outlook) in [
        (past(2, 0, 2, false, 0.0), 0.75, Outlook::Low),
        (past(10, 10, 0, false, 0.0), 1.0, Outlook::Low),
        (past(10, 8, 2, false, 0.0), 0.56, Outlook::Medium),
        (past(10, 9, 0, false, 12_000.0), 0.675, Outlook::Low),
        (past(10, 5, 3, true, 0.0), 0.15, Outlook::High),
        (past(10, 6, 0, false, 0.0), 0.6, Outlook::Medium),
    ] {
        tools.past.insert("web_search".into(), known.clone());
        assert!(
            (check::confidence("web_search", &tools) - confidence).abs() < 1e-9,
            "{known:?}"
        );
        assert_eq!(check::outlook(&search, &tools), outlook, "{known:?}");
    }
}

#[test]
fn trouble_while_it_runs_is_seen() {
    let mut plan = Plan::from_calls("x", &calls(&json!([["a", {}], ["b", {}], ["c", {}], ["d", {}]]))).unwrap();
    let mut look = |states: [State; 4], finished: Option<&str>, started: u64| {
        for (step, state) in plan.steps.iter_mut().zip(states) {
            step.state = state;
            step.started = Some(started);
        }
        check::during(&plan, 30_000, finished)
    };
    use State::{Done, Failed, Pending, Running};
    let now = jarvis_base::time::now_ms();
    assert_eq!(
        look([Done, Pending, Pending, Pending], None, now),
        (Signal::Continue, "1/4 nodes complete, execution healthy.".into())
    );
    assert_eq!(look([Failed, Pending, Pending, Pending], None, now).0, Signal::Warn);
    assert_eq!(
        look([Failed, Done, Pending, Pending], None, now),
        (Signal::Replan, "High failure rate: 50% of settled nodes failed.".into())
    );
    assert_eq!(look([Failed, Failed, Pending, Pending], None, now).0, Signal::Abort);
    assert_eq!(
        look([Running, Pending, Pending, Pending], None, now - 31_000),
        (Signal::Abort, "1 node(s) exceeded 30s stall threshold.".into())
    );
    assert_eq!(
        look([Running, Pending, Pending, Pending], Some("task_1_a"), now - 31_000).0,
        Signal::Continue
    );
}

async fn says(errors: &[(&str, &str)], goal: &str) -> Judgement {
    let list: Vec<ToolCall> = errors
        .iter()
        .map(|(tool, _)| call(tool, &json!({ "action": "close" })))
        .collect();
    let mut plan = Plan::from_calls(goal, &list).unwrap();
    for (step, (_, error)) in plan.steps.iter_mut().zip(errors) {
        (step.state, step.error, step.tries, step.may_retry) = (State::Failed, Some((*error).into()), 1, 0);
    }
    judge(&plan, None).await
}

#[tokio::test]
async fn what_may_have_happened_is_never_done_again() {
    let mark = "TIMEOUT (outcome unknown)";
    for (error, said) in [
        (
            format!("{mark}: JARVIS stopped waiting for it after 20 seconds"),
            "I stopped waiting for \"send it\" after 20 seconds, sir. It may still finish, so check before asking me to try again.",
        ),
        (
            format!("{mark}: npm test was stopped after 1 second; part of it may already have run"),
            "npm test was stopped after 1 second, sir. Part of it may already have run, so please check before trying again.",
        ),
        (
            format!(
                "{mark}: JARVIS lost contact with its Chrome after the click, so it does not know whether that happened; the page may have changed. It was not tried again"
            ),
            "I lost contact with my Chrome during \"send it\", sir, so I can't tell whether it worked; the page may have changed. Please check before asking me to try again.",
        ),
    ] {
        let judged = says(&[("dev", &error)], "send it\n\n[SYSTEM NOTE: a secret note]").await;
        assert_eq!(
            (judged.repair_strategy, judged.voice_message.as_deref()),
            (Remedy::Abort, Some(said))
        );
    }
    let judged = says(&[("web_search", "fetch failed"), ("dev", mark)], "x").await;
    assert_eq!(
        judged.failure_class,
        Some(Kind::OutcomeUnknown),
        "one such step decides"
    );
    assert!(
        judged
            .voice_message
            .unwrap()
            .starts_with("I stopped waiting for the dev close step, sir.")
    );
}

#[tokio::test]
async fn a_refusal_is_said_plainly() {
    for (tool, error, said) in [
        (
            "files",
            "APPROVAL_DENIED: no",
            "Cancelled, sir. You did not approve it, so nothing was done.",
        ),
        (
            "files",
            "RATE_LIMITED: slow down",
            "I've done that too many times in the last minute, sir. Try again in a minute.",
        ),
        (
            "dev",
            "PERMISSION_DENIED: level 2",
            "That needs full control mode, sir. Say 'enable full control mode', then ask again.",
        ),
        (
            "open_app",
            "VERIFICATION_FAILED: open_app; the check found that no window is there.",
            "I tried, sir, but I could not confirm it worked: no window is there.",
        ),
        (
            "control_app",
            "Which chrome window, sir? \"A\" or \"B\"?",
            "Which chrome window, sir? \"A\" or \"B\"?",
        ),
        (
            "control_app",
            "RISK_REFUSED: Refused by safety policy: that is a policy",
            "I couldn't do that, sir. that is a policy",
        ),
        (
            "browser_click",
            "Error: Your everyday Chrome is the browser for this, sir.",
            "Your everyday Chrome is the browser for this, sir.",
        ),
        (
            "control_app",
            "Camera is still loading on this PC; ask me again in a moment.",
            "I couldn't do that yet, sir. Camera is still loading on this PC; ask me again in a moment.",
        ),
        (
            "obscura_browse",
            "Error: The page did not open: 30 s",
            "The page did not open in Obscura, sir; it gave up after 30 seconds.",
        ),
        (
            "browser_click",
            "Error: JARVIS's own Chrome is not running on port 9222",
            "My own Chrome is not running, sir, so I couldn't do that. I only see the Chrome I open myself, not your everyday one.",
        ),
        (
            "x",
            "Error: it broke\nat line 3",
            "One of my tools failed, sir. it broke",
        ),
    ] {
        assert_eq!(says(&[(tool, error)], "x").await.voice_message.as_deref(), Some(said));
    }
    let long = format!("Error: {}", "x".repeat(130));
    assert_eq!(
        says(&[("x", &long)], "x").await.voice_message.as_deref(),
        Some("One of my tools failed, sir.")
    );
}

#[test]
fn a_known_server_is_started_or_stopped() {
    let step = |tool: &str, error: &str| Step {
        tool: tool.into(),
        error: Some(error.into()),
        ..Step::default()
    };
    let known = |process| {
        move |port| {
            (port == 3000).then(|| Server {
                project: r"W:\work\web".into(),
                script: "dev".into(),
                process,
            })
        }
    };
    let refused = step(
        "browser_navigate",
        "net::ERR_CONNECTION_REFUSED at http://localhost:3000/",
    );
    let Diagnosis::Repair { failure, steps } = diagnose(&refused, &known(None)) else {
        panic!("no repair")
    };
    assert_eq!(failure, "nothing answers on port 3000");
    assert_eq!(
        steps[0].args,
        json!({ "action": "start_server", "project": r"W:\work\web", "script": "dev", "port": 3000 })
    );
    assert_eq!(steps[0].did, "started the dev server of web on port 3000");
    assert!(
        matches!(diagnose(&refused, &known(Some(7))), Diagnosis::Ask { .. }),
        "it runs already"
    );

    let in_use = step("dev", "Port 3000 is already in use");
    let Diagnosis::Repair { steps, .. } = diagnose(&in_use, &known(Some(7))) else {
        panic!("no repair")
    };
    assert_eq!(
        (steps[0].says.as_str(), &steps[0].args["pid"]),
        ("stop the old dev server (process 7) on port 3000", &json!(7))
    );
    assert!(matches!(diagnose(&in_use, &known(None)), Diagnosis::Ask { .. }));

    let no_tab = step("browser_tab", "No open tab matches \"example.com\"");
    let Diagnosis::Repair { steps, .. } = diagnose(&no_tab, &known(None)) else {
        panic!("no repair")
    };
    assert_eq!(steps[0].args, json!({ "action": "new", "url": "https://example.com" }));
    let with_password = step("browser_tab", "No open tab matches \"https://me:pw@example.com\"");
    assert_eq!(diagnose(&with_password, &known(None)), Diagnosis::None);
}

#[tokio::test(start_paused = true)]
async fn a_step_left_out_holds_nobody_up() {
    let mut plan = Plan::from_calls("x", &calls(&json!([["a", {}], ["b", { "_depends_on": [0] }]]))).unwrap();
    plan.steps[0].state = State::Skipped;
    let plan = shared(plan);
    Runner::new(&Settings::default())
        .run(&plan, &Script::default(), &Stop::new())
        .await;
    assert_eq!(plan.lock().unwrap().steps[1].state, State::Done);
}

#[tokio::test]
async fn a_model_is_asked_only_while_something_can_be_tried() {
    let mut plan = failed("web_search", &json!({}), "never seen");
    let adviser = Adviser {
        says: Some("{\"repairStrategy\":\"replan\"}".into()),
        asked: Mutex::default(),
    };
    assert_eq!(judge(&plan, Some(&adviser)).await.repair_strategy, Remedy::Replan);
    plan.steps[0].tries = 3;
    assert_eq!(judge(&plan, Some(&adviser)).await.repair_strategy, Remedy::Abort);
    assert_eq!(adviser.asked.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_call_refused_before_it_ran_gets_a_new_plan() {
    assert_eq!(
        says(&[("files", "Unknown tool: files")], "x").await.repair_strategy,
        Remedy::Replan
    );
    let judged = says(&[("a", "fetch failed"), ("b", "Unexpected token in JSON")], "x").await;
    assert_eq!(
        judged.failure_class,
        Some(Kind::NetworkError),
        "of two kinds with one step each the first counts"
    );
}
