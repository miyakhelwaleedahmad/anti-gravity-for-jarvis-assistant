//! What becomes of a goal, from the owner's words to its end: held against
//! tests/recordings/pursued.jsonl. The specialists and the model follow a script.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jarvis_agents::Models;
use jarvis_agents::limits::Spent;
use jarvis_base::pattern::Pattern;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_goals::book::New;
use jarvis_goals::check::Judges;
use jarvis_goals::hand::{Ask, Control, Create};
use jarvis_goals::learn::Fact;
use jarvis_goals::life::{CatchUp, Goal, Kind, Source, TaskResult, Verified};
use jarvis_goals::recover::{Asked, Failure};
use jarvis_goals::run::{Before, Came, Home, Order, Workers};
use jarvis_goals::when::zone_here;
use jarvis_goals::{Book, Runner};
use jarvis_models::fault::{ModelFault, Why};
use jarvis_models::talk::{Later, Reply, Request};
use jarvis_tools::Registry;
use serde_json::{Value, json};

mod bench;
use bench::Place;

const NOON: i64 = 1_798_459_200_000;

struct Script {
    story: Value,
    used: Mutex<HashMap<String, u64>>,
    asked: Mutex<Vec<Value>>,
    given: Mutex<Vec<Value>>,
    kept: Mutex<Vec<Value>>,
    archive: Mutex<HashMap<String, Before>>,
    hanging: AtomicUsize,
    now: Arc<AtomicI64>,
}

impl Script {
    fn pick(&self, rules: &str, text: &str) -> Option<Value> {
        let mut used = self.used.lock().unwrap();
        for (i, rule) in self.story[rules].as_array()?.iter().enumerate() {
            let words = rule["when"].as_array().into_iter().flatten();
            let n = used.entry(format!("{rules} {i}")).or_default();
            if words.filter_map(Value::as_str).all(|word| text.contains(word))
                && *n < rule["times"].as_u64().unwrap_or(u64::MAX)
            {
                *n += 1;
                return Some(rule.clone());
            }
        }
        None
    }
}

impl Models for Script {
    fn ask(&self, request: Request) -> Later<'_, Result<Reply, ModelFault>> {
        Box::pin(async move {
            let text: Vec<String> = request.messages.iter().map(|one| one.content.text()).collect();
            let text = text.join("\n");
            self.asked.lock().unwrap().push(json!({
                "heat": request.temperature, "most": request.max_tokens, "text": text,
            }));
            let rule = self.pick("model", &text).unwrap_or_default();
            match rule["says"].as_str() {
                Some(said) => Ok(Reply {
                    content: said.into(),
                    ..Reply::default()
                }),
                None => {
                    let why = rule["fails"].as_str().unwrap_or("No key is set");
                    Err(ModelFault::of(Why::Server, why))
                }
            }
        })
    }
}

impl Workers for Script {
    fn work(&self, order: Order) -> Later<'_, Came> {
        Box::pin(async move {
            let task = &order.task;
            let budget = order.budget.map(|budget| {
                let all = [
                    ("llmCalls", budget.llm_calls),
                    ("toolCalls", budget.tool_calls),
                    ("tokens", budget.tokens),
                ];
                let set = all.into_iter().filter(|(_, n)| *n != u64::MAX);
                set.map(|(name, n)| (name.to_owned(), json!(n))).collect::<Value>()
            });
            self.given.lock().unwrap().push(json!({
                "goal": order.goal.description, "task": task.title, "who": task.specialist,
                "budget": budget.unwrap_or(json!({})), "context": order.context,
            }));
            (order.begun)(&format!("root-{}", task.title));
            let rule = self.pick("work", &format!("{} {}", task.title, task.description));
            let rule = rule.unwrap_or(json!({"fails": "not in this script"}));
            if rule["hangs"] == true {
                self.hanging.fetch_add(1, Ordering::SeqCst);
                order.stop.stopped().await;
                self.hanging.fetch_sub(1, Ordering::SeqCst);
                return Came {
                    failure: Some(Failure::new("cancelled").coded("CANCELLED")),
                    spent: Some(Spent::default()),
                    result: None,
                };
            }
            let texts = |name: &str| -> Vec<String> {
                let all = rule[name].as_array().into_iter().flatten();
                all.map(|one| one.as_str().unwrap().to_owned()).collect()
            };
            let text = |name: &str| rule[name].as_str().unwrap_or_default();
            let result = TaskResult {
                summary: text("says").into(),
                confidence: rule["sure"].as_f64().unwrap_or(0.8),
                findings: texts("found"),
                sources: texts("from")
                    .into_iter()
                    .map(|url| Source {
                        title: url[8..].into(),
                        url: Some(url),
                    })
                    .collect(),
                agent: task.specialist.clone(),
                finished_at: self.now.load(Ordering::SeqCst),
                verification: rule["checked"].as_str().map(|verdict| Verified {
                    verdict: verdict.into(),
                    note: String::new(),
                }),
                ..TaskResult::default()
            };
            let spent = Some(Spent {
                llm_calls: 1,
                tool_calls: rule["tools"].as_u64().unwrap_or(0),
                tokens: 100,
            });
            if let Some(why) = rule["fails"].as_str() {
                return Came {
                    result: rule["found"].is_array().then_some(result),
                    spent,
                    failure: Some(Failure {
                        class: serde_json::from_value(rule["class"].clone()).ok(),
                        code: text("code").into(),
                        message: why.into(),
                        asked: match text("approval") {
                            "timeout" => Some(Asked::TimedOut),
                            "denied" => Some(Asked::Denied),
                            _ => None,
                        },
                        tool: text("tool").into(),
                        causes: texts("causes"),
                    }),
                };
            }
            let failure = result.summary.is_empty().then(|| {
                Failure::of(
                    jarvis_goals::life::Class::Evidence,
                    "the agent finished without a result",
                )
            });
            Came {
                result: Some(result),
                failure,
                spent,
            }
        })
    }

    fn before(&self, root: &str) -> Option<Before> {
        self.archive.lock().unwrap().get(root).cloned()
    }
}

impl Home for Script {
    fn remember(&self, fact: &Fact) {
        self.kept
            .lock()
            .unwrap()
            .push(json!([fact.text, "lesson", fact.weight, fact.sure]));
    }
    fn broke(&self, _: &Failure, _: &str, _: &str) -> Option<String> {
        Some("issue".into())
    }
}

/// Names of goals as they are first seen.
#[derive(Default)]
struct Names(Vec<String>);

impl Names {
    fn tidy(&mut self, book: &Book, value: &Value) -> Value {
        {
            let all = book.all();
            for id in all
                .goals
                .iter()
                .map(|goal| &goal.id)
                .chain(all.archive.iter().map(|old| &old.id))
            {
                if !self.0.contains(id) {
                    self.0.push(id.clone());
                }
            }
        }
        let mut text = value.to_string();
        for (i, id) in self.0.iter().enumerate() {
            text = text.replace(id, &format!("<goal {}>", i + 1));
        }
        for (rule, with) in [
            (
                r"\b(?:task|ms|crit|lesson|att|tgoal|pgoal|rgoal)_[0-9a-z]+_[0-9a-z]+\b",
                "<id>",
            ),
            (r"\b\d{1,2}:\d{2}(?::\d{2})?(?: (?:AM|PM))?\b", "<time>"),
        ] {
            text = Pattern::fixed(rule, "g").replace(&text, with);
        }
        // It was recorded in UTC. A PC with the same hours may call them otherwise ("Etc/UTC", "Atlantic/Reykjavik").
        text = text.replace(&zone_here(), "UTC");
        round(&serde_json::from_str(&text).unwrap())
    }
}

/// A whole number without a point, and nothing for null.
fn round(value: &Value) -> Value {
    match value {
        Value::Number(n) => {
            let n = (n.as_f64().unwrap() * 1e6).round() / 1e6;
            if n.fract() == 0.0 { json!(n as i64) } else { json!(n) }
        }
        Value::Array(all) => all.iter().map(round).collect(),
        Value::Object(all) => {
            let all = all.iter().filter(|(_, one)| !one.is_null());
            all.map(|(name, one)| (name.clone(), round(one))).collect()
        }
        other => other.clone(),
    }
}

fn goal(goal: &Goal, now: i64) -> Value {
    let after = |at: Option<i64>| at.map(|at| (at - now) as f64 / 1_000.0);
    let own = goal.is_managed();
    let mut policy = serde_json::to_value(&goal.policy).unwrap();
    policy["deadline"] = json!(after(goal.policy.deadline));
    let kinds = |one: &jarvis_goals::life::Criterion| serde_json::to_value(one.kind).unwrap();
    let text = |text: &str| Some(text.to_owned()).filter(|text| !text.is_empty());
    let criteria: Vec<Value> = goal
        .success_criteria
        .iter()
        .map(|one| json!([kinds(one), one.description, one.met, text(&one.evidence)]))
        .collect();
    let milestones: Vec<Value> = goal
        .milestones
        .iter()
        .map(|step| {
            let criteria: Vec<Value> = step
                .success_criteria
                .iter()
                .map(|one| json!([one.description, one.met, text(&one.evidence)]))
                .collect();
            json!([step.title, step.status, step.evidence, step.proposed, criteria])
        })
        .collect();
    let tasks: Vec<Value> = goal
        .tasks
        .iter()
        .map(|task| {
            let failures: Vec<Value> = task
                .failures
                .iter()
                .map(|one| {
                    json!([
                        one.class,
                        one.message,
                        one.action,
                        one.advice,
                        one.signature,
                        one.issue_id.is_some()
                    ])
                })
                .collect();
            json!({
                "title": task.title, "about": task.description, "who": task.specialist, "status": task.status,
                "acts": task.side_effects, "tries": [task.attempts, task.max_attempts], "waits": task.waiting_for,
                "next": after(task.next_attempt_at), "held": task.lease.is_some(),
                "partial": task.checkpoint.as_ref().map(|one| &one.partial),
                "result": task.result.as_ref().map(|one| json!([one.summary, one.origin])), "failures": failures,
            })
        })
        .collect();
    let history: Vec<String> = goal
        .history
        .iter()
        .map(|one| {
            let how = one
                .from
                .zip(one.to)
                .map(|(from, to)| format!(" [{} > {}]", from.name(), to.name()));
            format!("{}: {}{}", one.event, one.reason, how.unwrap_or_default())
        })
        .collect();
    json!({
        "title": goal.description, "objective": goal.objective, "kind": goal.kind, "status": goal.status,
        "waits": goal.waiting_for, "blocked": goal.blocked_reason, "outcome": goal.outcome,
        "priority": goal.priority, "retries": goal.retries, "cycles": goal.cycles, "bad": goal.consecutive_failures,
        "next": after(goal.next_run_at), "last": after(goal.last_run_at),
        "usage": goal.usage.as_ref().map(|used| {
            [used.tasks, used.spent.llm_calls, used.spent.tool_calls, used.spent.tokens]
        }),
        "plan": goal.plan_summary, "progress": goal.progress.as_ref().map(|one| json!([one.percent, one.note])),
        // Before the first plan there are none.
        "lessons": goal.plan_summary.is_some().then_some(goal.lessons_used.len()),
        "parent": goal.parent_goal_id, "key": goal.instance_key, "budget": goal.budget,
        "policy": own.then_some(policy), "schedule": goal.schedule, "criteria": criteria,
        "milestones": (!milestones.is_empty()).then_some(milestones),
        "tasks": (!tasks.is_empty()).then_some(tasks), "history": history,
    })
}

/// What a story comes to, step by step.
async fn story(n: usize, story: &Value) -> Value {
    let place = Place::new(&format!("pursued-{n}"));
    let clock = Arc::new(AtomicI64::new(NOON));
    let script = Arc::new(Script {
        story: story.clone(),
        used: Mutex::default(),
        asked: Mutex::default(),
        given: Mutex::default(),
        kept: Mutex::default(),
        archive: Mutex::default(),
        hanging: AtomicUsize::new(0),
        now: clock.clone(),
    });
    let most = story["most"].as_u64().unwrap_or(2).to_string();
    let settings = Settings::of([("JARVIS_GOAL_MAX_CONCURRENT", most.as_str())]);
    let start = |stop: &Stop| {
        let at = clock.clone();
        let book = Book::open(&place.0, Arc::new(move || at.load(Ordering::SeqCst)), &settings).unwrap();
        let judge = Judges {
            models: script.clone(),
            jev: None,
        };
        Runner::new(
            book,
            script.clone(),
            script.clone(),
            Some(Arc::new(judge)),
            script.clone(),
            &settings,
            stop,
        )
    };
    let mut stop = Stop::new();
    let mut runner = start(&stop);
    let mut registry = tools(&place, &runner);
    let mut events = runner.listen();
    runner.begin().await;
    let mut running = tokio::spawn(runner.clone().run());

    let mut names = Names::default();
    let mut before = Value::Null;
    let mut steps = Vec::new();
    for step in story["steps"].as_array().unwrap() {
        let mut said = Value::Null;
        let mut told: Vec<String> = Vec::new();
        if let Some(call) = step["tool"].as_array() {
            let args = call[1].as_object().unwrap();
            let done = registry
                .execute(call[0].as_str().unwrap(), args, &bench::owner(), &Stop::new())
                .await;
            // What the tool said itself; a look afterwards may have found otherwise.
            let text = done.details.clone().unwrap_or(done.output.clone());
            said = serde_json::from_str(&text)
                .ok()
                .filter(Value::is_object)
                .unwrap_or(json!(text));
            assert!(done.success || said.is_object(), "{done:?}");
        } else if step["create"].is_object() {
            let mut new = step["create"].clone();
            if let Some(words) = new.get_mut("successCriteria").and_then(Value::as_array_mut) {
                for one in words.iter_mut().filter(|one| one.is_string()) {
                    *one = json!({"kind": "judge", "description": one});
                }
            }
            let new: New = serde_json::from_value(new).unwrap();
            runner.book.create(new).await.unwrap();
        } else if let Some(ms) = step["later"].as_i64() {
            clock.fetch_add(ms, Ordering::SeqCst);
            // The time passes: whoever waits for a time looks.
            runner.look();
        } else if step["change"].is_object() {
            let id = runner.book.all().managed().next().unwrap().id.clone();
            runner
                .book
                .change(&id, |goal, _| goal.policy.catch_up = Some(CatchUp::None));
        } else if step["archived"].is_object() {
            let old = &step["archived"];
            let found = old["found"].as_array().into_iter().flatten();
            let before = Before {
                findings: found.map(|one| one.as_str().unwrap().to_owned()).collect(),
                result: old["says"].as_str().map(|said| TaskResult {
                    summary: said.into(),
                    confidence: 0.8,
                    agent: "archived".into(),
                    ..TaskResult::default()
                }),
            };
            script
                .archive
                .lock()
                .unwrap()
                .insert(format!("root-{}", old["task"].as_str().unwrap()), before);
        } else if step["tidy"] == true {
            said = json!(runner.book.put_away().await);
        } else if let Some(how) = step["restart"].as_str() {
            if how == "stopped" {
                stop.stop("the end");
                (&mut running).await.unwrap();
                while let Ok(event) = events.try_recv() {
                    told.push(format!("{}: {}", event.kind, event.text));
                }
            } else {
                // The power is gone: nothing is written any more.
                running.abort();
                runner.book.save().await;
                script.hanging.store(0, Ordering::SeqCst);
            }
            stop = Stop::new();
            runner = start(&stop);
            registry = tools(&place, &runner);
            events = runner.listen();
            let found = runner.begin().await;
            said =
                json!({"recovered": found.again, "needsReview": found.for_the_owner, "resumedFromArchive": found.done});
            running = tokio::spawn(runner.clone().run());
        }
        settle(&runner, &script).await;
        while let Ok(event) = events.try_recv() {
            told.push(format!("{}: {}", event.kind, event.text));
        }
        let now = clock.load(Ordering::SeqCst);
        let goals: Vec<Value> = runner.book.all().goals.iter().map(|one| goal(one, now)).collect();
        let goals = names.tidy(&runner.book, &json!(goals));
        let is_same = goals == before;
        let take = |list: &Mutex<Vec<Value>>| std::mem::take(&mut *list.lock().unwrap());
        let step = json!({
            "said": said, "told": told, "goals": if is_same { json!("as before") } else { goals.clone() },
            "given": take(&script.given), "asked": take(&script.asked), "kept": take(&script.kept),
            "wakes": runner.next_look() as f64 / 1_000.0,
        });
        steps.push(names.tidy(&runner.book, &step));
        before = goals;
    }
    stop.stop("the end");
    running.await.unwrap();
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(place.0.join("data/runtime/goals.json")).unwrap()).unwrap();
    let lessons: Vec<Value> = file["lessons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| {
            json!([
                one["source"],
                one["text"],
                one["evidence"],
                one["failureClass"],
                one["specialist"],
                one["applied"],
                one["successesAfter"],
                one["failuresAfter"]
            ])
        })
        .collect();
    let kept: Vec<&String> = file.as_object().unwrap().keys().collect();
    json!({
        "steps": steps, "lessons": names.tidy(&runner.book, &json!(lessons)), "kept": kept,
        "secret": file.to_string().contains("gsk_x"),
    })
}

fn tools(place: &Place, runner: &Arc<Runner>) -> Registry {
    let mut registry = place.registry();
    bench::add(&mut registry, "goal_create", Arc::new(Create(runner.book.clone())));
    bench::add(&mut registry, "goal_status", Arc::new(Ask(runner.book.clone())));
    bench::add(&mut registry, "goal_control", Arc::new(Control(runner.clone())));
    registry
}

/// Until nothing is done but what never ends by itself.
async fn settle(runner: &Arc<Runner>, script: &Script) {
    let mut quiet = 0;
    for _ in 0..20_000 {
        tokio::time::sleep(Duration::from_millis(1)).await;
        let open = runner.at_work().len();
        if open > script.hanging.load(Ordering::SeqCst) {
            quiet = 0;
            continue;
        }
        quiet += 1;
        if quiet == 1 {
            runner.look();
        }
        if quiet > 3 {
            return;
        }
    }
    panic!("it never comes to rest: {:?}", runner.at_work());
}

fn recorded() -> Vec<(Value, Value)> {
    let file: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/recordings/pursued.jsonl");
    let text = std::fs::read_to_string(file).unwrap();
    let read = |line: &str| {
        let mut case: Value = serde_json::from_str(line).unwrap();
        (case["in"].take(), case["out"].take())
    };
    text.lines().map(read).collect()
}

/// Where two answers differ.
fn differences(path: &str, old: &Value, new: &Value, all: &mut Vec<String>) {
    match (old, new) {
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                differences(&format!("{path}.{i}"), a, b, all);
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            let names: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            for name in names {
                differences(&format!("{path}.{name}"), &old[name], &new[name], all);
            }
        }
        _ if old != new => all.push(format!("{path}\n     old {old}\n     new {new}")),
        _ => {}
    }
}

/// Here two things happen at the same time, and either may be told first.
const AT_ONCE: [&str; 5] = [
    "three at once",
    "every hour",
    "hours that were missed",
    "every weekday at eight, somewhere",
    "what is over is put away",
];

fn in_order(out: &mut Value) {
    for step in out["steps"].as_array_mut().unwrap() {
        for name in ["told", "given", "asked"] {
            step[name].as_array_mut().unwrap().sort_by_key(Value::to_string);
        }
    }
}

/// What the old one does otherwise, on purpose or by chance.
fn as_it_should_be(old: &Value) -> Value {
    let key = format!("gsk_{}", "x".repeat(30));
    let text = old.to_string();
    // The list of tools takes keys out of every answer. The recording asked the tool itself.
    let text = text.replace(&format!("\\\"Read my {key}"), "\\\"Read my [REDACTED:groq-key]");
    let text = text.replace(&format!("\\\"Read my key {key}"), "\\\"Read my key [REDACTED:groq-key]");
    // It had begun already when it said when it would begin.
    let late = "\\\"Keep the garden green\\\" (permanent). It first runs 12/29/2026, <time>.";
    let begins = "\\\"Keep the garden green\\\" (permanent). I am starting on it now in the background.";
    serde_json::from_str(&text.replace(late, begins)).unwrap()
}

/// Mistakes of the old brain that this one does not make. What is new is looked at
/// here, and taken out of both. `false`: nothing is left to compare.
fn repaired(about: &str, old: &mut Value, new: &mut Value) -> bool {
    let last = |of: &mut Value| of["steps"].as_array_mut().unwrap().pop().unwrap();
    match about {
        // Without the screen nobody can open Notepad, and least of all who reads the web.
        "plans that cannot be used" => {
            let said = last(new)["said"]["error"].as_str().unwrap().to_owned();
            assert!(
                said.contains("\"Open notepad and write a list\" needs the screen"),
                "{said}"
            );
            last(old);
        }
        "the screen, when the owner allowed it" => {
            let now = last(new);
            assert_eq!(now["given"][0]["who"], "pc_agent");
            assert_eq!(now["goals"][0]["tasks"][0]["acts"], "possible");
            assert_eq!(now["goals"][0]["status"], "completed");
            return false;
        }
        // Resumed, it failed at once with the work it had. Now it works once more.
        "criteria that are never met" => {
            let told = last(new)["told"].to_string();
            for step in [
                "planned: Pick",
                "task_started: Pick",
                "task_finished: Pick",
                "goal_failed: Pick",
            ] {
                assert_eq!(told.matches(step).count(), 1, "{step}: {told}");
            }
            last(old);
        }
        _ => {}
    }
    true
}

#[tokio::test]
async fn every_goal_goes_the_same_way() {
    let only = std::env::var("ONLY").ok();
    let mut bad = 0;
    for (n, (asked, old)) in recorded().into_iter().enumerate() {
        let about = asked["about"].as_str().unwrap().to_owned();
        if only.as_ref().is_some_and(|only| !about.contains(only.as_str())) {
            continue;
        }
        let mut old = round(&as_it_should_be(&old));
        let mut new = round(&story(n, &asked).await);
        if !repaired(&about, &mut old, &mut new) {
            continue;
        }
        if AT_ONCE.contains(&about.as_str()) {
            in_order(&mut old);
            in_order(&mut new);
        }
        let mut all = Vec::new();
        differences("", &old, &new, &mut all);
        if !all.is_empty() {
            bad += 1;
            let shown: Vec<String> = all.iter().take(6).map(|one| one.chars().take(900).collect()).collect();
            println!("## {about}: {}\n   {}", all.len(), shown.join("\n   "));
        }
    }
    assert_eq!(bad, 0, "goals that go another way");
}

#[test]
fn kinds_have_names() {
    assert_eq!(Kind::named("permanent"), Some(Kind::Permanent));
    assert_eq!(Kind::named("request"), None);
}
