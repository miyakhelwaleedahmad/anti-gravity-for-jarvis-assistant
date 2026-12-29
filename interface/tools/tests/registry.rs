//! The registry, held against tests/recordings/registry.jsonl with the same
//! made-up tools, and its list of real tools against tools.jsonl.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_core::plan::Tools;
use jarvis_guard::files::{Folders, ThisDisk};
use jarvis_guard::gate::Front;
use jarvis_guard::projects::Scripts;
use jarvis_guard::question::{About as AboutQuestion, Question};
use jarvis_guard::risk::{Args, PageElement, Seen, WindowElement};
use jarvis_guard::{Guard, Who};
use jarvis_models::talk::Later;
use jarvis_tools::about::{About, Level, catalogue};
use jarvis_tools::{Look, Outcome, Registry, Tool, Work};
use serde_json::{Map, Value, json};

fn recorded(name: &str) -> Vec<Value> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/recordings")
        .join(name);
    let text = std::fs::read_to_string(file).unwrap();
    text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

struct Nothing;

impl Seen for Nothing {
    fn page_element(&self, _: &str) -> Option<PageElement> {
        None
    }
    fn window_element(&self, _: &str) -> Option<WindowElement> {
        None
    }
    fn served(&self, _: u16) -> bool {
        false
    }
    fn is_own_server(&self, _: u64) -> bool {
        false
    }
    fn push_target(&self, _: &str) -> String {
        "origin/main".into()
    }
    fn scripts(&self, _: &str) -> Scripts {
        Scripts::new()
    }
    fn script_ran(&self, _: &str, _: &str) -> bool {
        false
    }
}

/// What happened, one after the other.
type Diary = Arc<Mutex<Vec<Value>>>;

/// The owner at the console. They read a question and answer it.
#[derive(Default)]
struct Owner {
    yes: Mutex<bool>,
    guard: Mutex<Weak<Guard>>,
}

impl Front for Owner {
    fn show(&self, text: &str) {
        let code = text.split("Type APPROVE ").nth(1).map(|rest| rest[..4].to_owned());
        let answer = match (*self.yes.lock().unwrap(), code) {
            (false, _) => "no".to_owned(),
            (true, Some(code)) if !code.contains(' ') => format!("approve {code}"),
            (true, _) => "approve".to_owned(),
        };
        let guard = self.guard.lock().unwrap().upgrade().unwrap();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(3)).await;
            guard.gate.typed(&answer);
        });
    }
    fn say(&self, _: &str) {}
}

/// A tool that does what is written for it.
struct Made {
    name: String,
    does: Mutex<VecDeque<Value>>,
    looks: Option<Mutex<VecDeque<Value>>>,
    diary: Diary,
}

impl Tool for Made {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            self.diary
                .lock()
                .unwrap()
                .push(json!({"ran": self.name, "args": work.args}));
            let does = self.does.lock().unwrap().pop_front();
            let does = does.unwrap_or_else(|| "nothing is written for this".into());
            if let Some(text) = does.as_str() {
                return Ok(text.to_owned());
            }
            if let Some(why) = does["throws"].as_str() {
                return Err(why.to_owned());
            }
            assert!(does["breaks"].is_null(), "a tool that breaks");
            if let Some(what) = does["asks"].as_str() {
                let decided = work.ask(Question::new(AboutQuestion {
                    title: Some("Really?"),
                    target: what,
                    risk: 2,
                    ..AboutQuestion::default()
                }));
                return Ok(format!("approved: {}", decided.await.approved));
            }
            let takes = tokio::time::sleep(Duration::from_millis(does["takes"].as_u64().unwrap()));
            if does["heeds"] == true {
                work.stop
                    .unless(takes)
                    .await
                    .map_err(|_| "stopped as asked".to_owned())?;
            } else {
                takes.await;
            }
            self.diary
                .lock()
                .unwrap()
                .push(json!({"ended": self.name, "args": work.args}));
            Ok(does["then"].as_str().unwrap().to_owned())
        })
    }

    fn needs(&self, _: &Args) -> Option<Duration> {
        (self.name == "start").then_some(Duration::from_secs(50))
    }

    fn look<'a>(&'a self, _: &'a Args, _: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async {
            let look = self.looks.as_ref()?.lock().unwrap().pop_front();
            let Some(look) = look else {
                return Some(Ok(Look::Verified("seen".into())));
            };
            if let Some(why) = look["throws"].as_str() {
                return Some(Err(why.to_owned()));
            }
            if look["status"] == "never" {
                std::future::pending::<()>().await;
            }
            let evidence = look["evidence"].as_str().unwrap().to_owned();
            Some(Ok(match look["status"].as_str().unwrap() {
                "verified" => Look::Verified(evidence),
                "failed" => Look::Failed(evidence),
                _ => Look::Unverifiable(evidence),
            }))
        })
    }
}

fn texts(value: &Value) -> Vec<String> {
    let list = value.as_array().into_iter().flatten();
    list.map(|v| v.as_str().unwrap().to_owned()).collect()
}

/// A made-up tool in the words of the real list.
fn about(tool: &Value) -> About {
    let name = tool["name"].as_str().unwrap();
    let needs = texts(&tool["needs"]);
    let inputs = needs.iter().cloned().chain(texts(&tool["may"])).map(|input| {
        let usual = if input == "n" { "number" } else { "string" };
        let mut about = json!({
            "name": input, "type": tool["kinds"][&input].as_str().unwrap_or(usual), "description": input,
            "required": needs.contains(&input),
        });
        if tool["choices"][&input].is_array() {
            about["enum"] = tool["choices"][&input].clone();
        }
        about
    });
    let mut about = json!({
        "name": name, "description": format!("It can {name}."), "inputs": inputs.collect::<Vec<_>>(),
        "level": tool["level"].as_str().unwrap_or("low"), "category": "SYSTEM", "risk": tool["risk"],
        "reversible": "yes", "effect": format!("It will {name}."), "output": {"format": "text", "description": "x"},
    });
    for same in [
        "floor",
        "fallbacks",
        "fallbackArgs",
        "cacheable",
        "retry",
        "external",
        "requires",
        "uncheckable",
        "asksOwner",
    ] {
        if let Some(value) = tool.get(same) {
            about[same] = value.clone();
        }
    }
    if let Some(actions) = tool["actions"].as_object() {
        let actions = actions.iter().map(|(name, risk)| json!({"name": name, "risk": risk}));
        about["actions"] = actions.collect();
    }
    serde_json::from_value(about).unwrap()
}

/// JARVIS with made-up tools, in a folder of its own.
struct Pc {
    guard: Arc<Guard>,
    registry: Arc<Registry>,
    owner: Arc<Owner>,
    diary: Diary,
    folder: PathBuf,
    refused: Vec<String>,
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Pc {
    fn new(name: &str, scene: &Value, policy: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("jarvis-registry-{name}-{policy}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let data = folder.join("data");
        let mut settings = Settings::of([("JARVIS_LEVEL2_POLICY", policy)]);
        for (name, value) in scene["settings"].as_object().into_iter().flatten() {
            settings = settings.with(name, value.as_str().unwrap());
        }
        let text = folder.to_str().unwrap().to_owned();
        let folders = Folders {
            style: jarvis_base::paths::HERE,
            jarvis: text.clone(),
            temp: text.clone(),
            home: text,
        };
        let owner = Arc::<Owner>::default();
        let guard = Guard::new(folders, Arc::new(ThisDisk), owner.clone(), &data, &settings);
        let guard = Arc::new(guard);
        guard.gate.has_console(true);
        *owner.guard.lock().unwrap() = Arc::downgrade(&guard);
        let windows = scene.get("system").is_none();
        let registry = Registry::new(guard.clone(), Arc::new(Nothing), &data, &settings, windows);
        let mut registry = registry.patient(Duration::from_millis(2));
        let diary = Diary::default();
        let mut refused = Vec::new();
        for tool in scene["tools"].as_array().unwrap() {
            let name = tool["name"].as_str().unwrap();
            let list = |of: &Value| of[name].as_array().map(|list| Mutex::new(list.clone().into()));
            let made = Made {
                name: name.to_owned(),
                does: list(&scene["does"]).unwrap_or_default(),
                looks: list(&scene["checks"]),
                diary: Arc::clone(&diary),
            };
            refused.extend(registry.add(about(tool), Arc::new(made)).err());
        }
        Self {
            guard,
            registry: Arc::new(registry),
            owner,
            diary,
            folder,
            refused,
        }
    }

    async fn call(&self, call: &Value) -> Value {
        let stop = Stop::new();
        if call["stopped"] == true {
            stop.stop("before it began");
        }
        let args = call["args"].as_object().cloned().unwrap_or_default();
        let tool = call["tool"].as_str().unwrap();
        told(self.registry.execute(tool, &args, &Who::default(), &stop).await)
    }

    fn log(&self, file: &str) -> Vec<Value> {
        let text = std::fs::read_to_string(self.folder.join(file)).unwrap_or_default();
        text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }
}

/// An outcome as the recording writes it.
fn told(outcome: Outcome) -> Value {
    let mut told = serde_json::to_value(&outcome).unwrap();
    told["verification"] = match &outcome.look {
        Some(Look::Verified(e)) => json!({"status": "verified", "evidence": e}),
        Some(Look::Failed(e)) => json!({"status": "failed", "evidence": e}),
        Some(Look::Unverifiable(e)) => json!({"status": "unverifiable", "evidence": e}),
        None => Value::Null,
    };
    let waited = jarvis_base::pattern::Pattern::fixed(r"after \d+ seconds?", "");
    told["output"] = waited.replace(&outcome.output, "after <seconds>").into();
    let fields = told.as_object().unwrap().clone().into_iter();
    fields.filter(|(_, v)| !v.is_null()).collect::<Map<_, _>>().into()
}

fn only(line: &Value, names: &[&str]) -> Value {
    let fields = names
        .iter()
        .filter_map(|n| Some(((*n).to_owned(), line.get(n)?.clone())));
    fields.collect::<Map<_, _>>().into()
}

#[tokio::test(start_paused = true)]
async fn every_call_goes_as_before() {
    let mut calls = 0;
    for (i, case) in recorded("registry.jsonl").iter().enumerate() {
        let (scene, before) = (&case["in"], &case["out"]);
        let what = scene["about"].as_str().unwrap();
        // The old brain read its rule anew for each call; the new one keeps it.
        let mut pcs: HashMap<&str, Pc> = HashMap::new();
        let policy = |call: &Value| match call["policy"].as_str() {
            Some("session") => "session",
            Some("trust") => "trust",
            _ => "ask",
        };
        // The log is written by a thread of its own, which knows no other clock than the real one.
        let real = what == "too slow, and it does not stop";
        if real {
            tokio::time::resume();
        }
        let list = scene["calls"].as_array().unwrap();
        let mixed = list.iter().any(|call| policy(call) != "ask");
        for (n, call) in list.iter().enumerate() {
            calls += 1;
            let rule = policy(call);
            let pc = pcs.entry(rule).or_insert_with(|| Pc::new(&i.to_string(), scene, rule));
            *pc.owner.yes.lock().unwrap() = call["owner"] == true;
            pc.diary.lock().unwrap().clear();
            let asked = pc.log("data/logs/security_audit.log").len();
            let got = match call["together"].as_array() {
                Some(both) => {
                    let (a, b) = tokio::join!(pc.call(&both[0]), pc.call(&both[1]));
                    json!([a, b])
                }
                None => pc.call(call).await,
            };
            let lines = pc.log("data/logs/security_audit.log");
            let asked = lines[asked..]
                .iter()
                .filter(|line| line["eventType"] == "APPROVAL_REQUESTED");
            let asked = asked.map(|line| {
                let risk = line["riskLevel"].as_str().unwrap()[6..].parse::<u8>().unwrap();
                json!({"asked": {"action": line["action"], "target": line["target"], "risk": risk, "effect": line["expectedEffect"]}})
            });
            let happened: Vec<Value> = asked.chain(pc.diary.lock().unwrap().iter().cloned()).collect();
            let was = &before["calls"][n];
            // What a tool answers depends on how often it was called under any rule.
            let quiet = |v: &Value| {
                let mut v = v.clone();
                if mixed && v["success"] == true {
                    v["output"] = Value::Null;
                }
                v
            };
            assert_eq!(quiet(&got), quiet(&was["got"]), "{what}, call {}", n + 1);
            assert_eq!(json!(happened), was["happened"], "{what}, call {}", n + 1);
        }
        if list.is_empty() {
            let pc = Pc::new(&i.to_string(), scene, "ask");
            assert_eq!(json!(pc.refused), before["refused"], "{what}");
        }
        if mixed || list.is_empty() {
            continue;
        }
        let pc = &pcs["ask"];
        tokio::time::sleep(Duration::from_secs(1)).await; // until the late ones have ended
        pc.registry.finish().await;
        if real {
            tokio::time::pause();
        }
        for number in before["numbers"].as_array().unwrap() {
            let past = pc.registry.past(number["tool"].as_str().unwrap());
            let now = json!({
                "tool": number["tool"], "calls": past.calls, "good": past.good, "bad": past.calls - past.good,
                "badInARow": past.failed_in_a_row, "broken": past.broken, "last": past.last_failure,
            });
            assert_eq!(
                only(&now, &["calls", "good", "bad", "badInARow", "broken"]),
                only(number, &["calls", "good", "bad", "badInARow", "broken"]),
                "{what}"
            );
            // On purpose: no key is kept there, either. The old brain kept it in its memory.
            let last = number["last"].as_str().map(jarvis_base::secrets::redact);
            assert_eq!(now["last"], json!(last), "{what}");
        }
        let history = pc.registry.books().latest(50);
        let history: Vec<Value> = history
            .iter()
            .map(|h| {
                let mut line =
                    json!({"tool": h.tool, "args": h.args, "success": h.success, "attempt": h.attempt_number});
                if let Some(error) = &h.error {
                    line["error"] = error.as_str().into();
                }
                line
            })
            .collect();
        assert_eq!(json!(history), before["history"], "{what}");
        let lines = |file: &str, names: &[&str]| -> Value {
            let lines: Vec<Value> = pc.log(file).iter().map(|line| only(line, names)).collect();
            if lines.is_empty() { Value::Null } else { json!(lines) }
        };
        assert_eq!(
            lines(
                "logs/jarvis-actions.jsonl",
                &["type", "tool", "reason", "result", "detail"]
            ),
            before["logged"],
            "{what}"
        );
        assert_eq!(
            lines("data/logs/tool_audit.log", &["tool", "risk", "args", "success"]),
            before["audited"],
            "{what}"
        );
    }
    assert!(calls > 70, "{calls}");
}

#[test]
fn every_tool_is_known_as_before() {
    let known = catalogue().unwrap();
    let before = recorded("tools.jsonl");
    assert_eq!(known.len(), before.len());
    for (about, case) in known.iter().zip(&before) {
        let was = &case["out"];
        let name = case["in"].as_str().unwrap();
        assert_eq!(about.name, name);
        assert_eq!(about.offered(), was["offered"], "{name}");
        let level = match about.level {
            Level::Low => "low",
            Level::Medium => "medium",
            Level::High => "high",
        };
        assert_eq!(level, was["riskLevel"], "{name}");
        assert_eq!(
            u64::from(about.floor),
            was["requiredLevel"].as_u64().unwrap_or(0),
            "{name}"
        );
        assert_eq!(about.asks_owner, was["asksOwner"] == true, "{name}");
        assert_eq!(about.cacheable, was["cacheable"] == true, "{name}");
        assert_eq!(json!(about.fallbacks), was["fallbacks"], "{name}");
        assert_eq!(
            about.retry.max_retries.map(u64::from),
            was["retryPolicy"]["maxRetries"].as_u64(),
            "{name}"
        );
        let meta = &was["meta"];
        assert_eq!(about.category.name(), meta["category"], "{name}");
        assert_eq!(u64::from(about.risk), meta["risk"], "{name}");
        assert_eq!(about.reversible.word(), meta["reversible"], "{name}");
        assert_eq!(
            format!("{:?}", about.external).to_lowercase(),
            meta["external"],
            "{name}"
        );
        assert_eq!(about.effect, meta["effect"], "{name}");
        assert_eq!(about.output.description, meta["output"]["description"], "{name}");
        assert_eq!(about.output.format, meta["output"]["format"], "{name}");
        assert_eq!(!about.requires.is_empty(), meta["requires"].is_array(), "{name}");
        let actions = about.actions.iter().flatten();
        let actions = actions.map(|action| {
            let mut a = json!({"risk": action.risk});
            if let Some(undo) = action.reversible {
                a["reversible"] = undo.word().into();
            }
            if let Some(effect) = &action.effect {
                a["effect"] = effect.as_str().into();
            }
            (action.name.clone(), a)
        });
        let actions: Map<String, Value> = actions.collect();
        assert_eq!(&actions, meta["actions"].as_object().unwrap_or(&Map::new()), "{name}");

        // The arguments that are refused.
        let good: Args = about
            .inputs
            .iter()
            .map(|input| {
                let kind = &was["offered"]["function"]["parameters"]["properties"][&input.name];
                let value = match kind["type"].as_str().unwrap() {
                    "string" => kind["enum"][0].as_str().unwrap_or("x").into(),
                    "number" => 1.into(),
                    "boolean" => true.into(),
                    "array" => json!([]),
                    _ => json!({}),
                };
                (input.name.clone(), value)
            })
            .collect();
        let wrong = |args: &Args| about.wrong(args).map_or(Value::Null, Value::from);
        assert_eq!(wrong(&Args::new()), was["refuses"]["nothing"], "{name}");
        assert_eq!(wrong(&good), was["refuses"]["good"], "{name}");
        for input in &about.inputs {
            let with = |value: Value| {
                let mut args = good.clone();
                args.insert(input.name.clone(), value);
                wrong(&args)
            };
            let other = if good[&input.name].is_string() {
                json!(5)
            } else {
                json!("x")
            };
            assert_eq!(with(other), was["refuses"][&input.name], "{name}, {}", input.name);
            if let Some(choices) = &input.choices {
                let said = |v: Value| v.as_str().map_or("null".to_owned(), str::to_owned);
                let now = format!(
                    "{} / {}",
                    said(with("nonsense".into())),
                    said(with(choices[0].to_uppercase().into()))
                );
                assert_eq!(now, was["refuses"][format!("{}, other", input.name)], "{name}");
            }
        }
    }
}

/// Calls in a row, each with what came of it.
async fn outputs(pc: &Pc, tool: &str, times: usize) -> Vec<String> {
    let mut outputs = Vec::new();
    for _ in 0..times {
        let got = pc.call(&json!({"tool": tool})).await;
        outputs.push(got["output"].as_str().unwrap().to_owned());
    }
    outputs
}

async fn after(seconds: u64) {
    tokio::time::advance(Duration::from_secs(seconds)).await;
}

#[tokio::test(start_paused = true)]
async fn a_minute_later_it_may_run_again_and_an_old_answer_is_forgotten() {
    let scene = json!({
        "tools": [{"name": "look", "risk": 0}, {"name": "see", "risk": 0, "cacheable": true}],
        "does": {"look": ["1", "2", "3"], "see": ["1", "2"]}, "settings": {"JARVIS_TOOL_RATE_LIMITS": "2"},
    });
    let pc = Pc::new("minute", &scene, "ask");
    assert_eq!(outputs(&pc, "look", 2).await, ["1", "2"]);
    after(59).await;
    assert!(outputs(&pc, "look", 1).await[0].starts_with("Rate limit: look ran 2 times"));
    after(2).await;
    assert_eq!(outputs(&pc, "look", 1).await, ["3"]);

    assert_eq!(outputs(&pc, "see", 2).await, ["1", "1"]);
    after(29).await;
    assert_eq!(outputs(&pc, "see", 1).await, ["1"]);
    after(2).await;
    assert_eq!(outputs(&pc, "see", 1).await, ["2"]);
}

#[tokio::test(start_paused = true)]
async fn a_limit_holds_for_its_level_alone() {
    let scene = json!({
        "tools": [{"name": "note", "risk": 1, "actions": {"read": 0, "write": 1}}],
        "settings": {"JARVIS_TOOL_RATE_LIMITS": "1, 2,x,-1"},
    });
    let pc = Pc::new("levels", &scene, "ask");
    let good =
        async |action: &str| pc.call(&json!({"tool": "note", "args": {"action": action}})).await["success"] == true;
    assert!(good("read").await && !good("read").await);
    assert!(good("write").await && good("write").await && !good("write").await);
}

#[tokio::test(start_paused = true)]
async fn a_tool_that_breaks_breaks_nothing_else() {
    // As the program does it. The other tests still see their own mistakes.
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |broken| {
        let _ = jarvis_base::broken::happened(broken);
        usual(broken);
    }));
    let scene = json!({
        "tools": [{"name": "look", "risk": 0}, {"name": "press", "risk": 1, "level": "medium"}],
        "does": {"look": [{"breaks": true}, "well"], "press": [{"breaks": true}, "well"]},
    });
    let pc = Pc::new("breaks", &scene, "ask");
    assert_eq!(outputs(&pc, "look", 1).await, ["well"]); // tried again: it only reads
    let told = outputs(&pc, "press", 2).await;
    let where_it_broke = "Error: the tool broke while it ran: panicked at tools";
    // Under Windows the compiler writes the path with its own sign.
    assert!(
        told[0].starts_with(where_it_broke) && told[0].contains("registry.rs:"),
        "{told:?}"
    );
    assert_eq!(told[1], "well");
}

/// The owner thinks for 3 s, and the tool has 2.
#[tokio::test(start_paused = true)]
async fn the_owners_time_is_not_the_tools() {
    let scene = json!({
        "tools": [{"name": "press", "risk": 1, "level": "medium"}, {"name": "save", "risk": 0, "asksOwner": true}],
        "does": {"press": [{"asks": "x"}, {"asks": "x"}], "save": [{"asks": "x"}, {"takes": 3000, "then": "x", "heeds": true}]},
        "settings": {"JARVIS_TOOL_BUDGET_MEDIUM_MS": "2000", "JARVIS_TOOL_BUDGET_LOW_MS": "2000"},
    });
    let pc = Pc::new("thinks", &scene, "ask");
    assert_eq!(outputs(&pc, "press", 1).await, ["approved: false"]);
    *pc.owner.yes.lock().unwrap() = true;
    assert_eq!(outputs(&pc, "press", 1).await, ["approved: true"]);
    assert_eq!(outputs(&pc, "save", 1).await, ["approved: true"]);
    // A tool that asks has its own time, also when it only reads.
    assert_eq!(outputs(&pc, "save", 1).await, ["Error: stopped as asked"]);
}

#[tokio::test(start_paused = true)]
async fn a_tool_says_that_it_needs_longer_and_gives_its_place_back() {
    let slow = json!({"takes": 25_000, "then": "done", "heeds": true});
    let scene = json!({
        "tools": [{"name": "press", "risk": 1, "level": "medium"}, {"name": "start", "risk": 1, "level": "medium"}],
        "does": {"press": [slow], "start": [slow, "1", "2", "3", "4", "5"]},
    });
    let pc = Pc::new("longer", &scene, "ask");
    assert_eq!(outputs(&pc, "press", 1).await, ["Error: stopped as asked"]);
    assert_eq!(outputs(&pc, "start", 6).await, ["done", "1", "2", "3", "4", "5"]);
}

#[tokio::test(start_paused = true)]
async fn the_level_is_looked_at_before_the_arguments() {
    let scene = json!({"tools": [{"name": "switch", "risk": 1, "level": "high", "floor": 3, "needs": ["what"]}]});
    let pc = Pc::new("before", &scene, "ask");
    assert_eq!(pc.call(&json!({"tool": "switch"})).await["error"], "PERMISSION_DENIED");
}

#[tokio::test]
async fn a_late_result_is_written_short_and_without_a_key() {
    let then = format!("password: correct-horse-battery {}", "x".repeat(300));
    let scene = json!({
        "tools": [{"name": "press", "risk": 1, "level": "medium"}], "does": {"press": [{"takes": 60, "then": then}]},
        "settings": {"JARVIS_TOOL_BUDGET_MEDIUM_MS": "10", "JARVIS_TOOL_STOP_GRACE_MS": "10"},
    });
    let pc = Pc::new("late", &scene, "ask");
    let who = Who {
        request: Some("w".repeat(200)),
        agent: Some("Research Agent".into()),
        trace: Some("t1".into()),
        ..Who::default()
    };
    pc.registry.execute("press", &Args::new(), &who, &Stop::new()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    pc.registry.finish().await;
    let lines = pc.log("logs/jarvis-actions.jsonl");
    assert_eq!(lines.len(), 2);
    let detail = lines[1]["detail"].as_str().unwrap();
    assert!(detail.starts_with("password: [REDACTED:secret] xxx") && detail.len() == 200);
    assert_eq!(lines[0]["callId"], lines[1]["callId"]);
    assert_eq!(lines[0]["userCommand"], format!("{}...", "w".repeat(157)));
    // An agent's work is not part of the request the owner waits for.
    assert_eq!(
        (lines[0].get("traceId"), &lines[0]["agentPath"]),
        (None, &json!("Research Agent"))
    );
}

#[tokio::test(start_paused = true)]
async fn a_yes_after_the_call_was_stopped_does_nothing() {
    let scene = json!({"tools": [{"name": "press", "risk": 1, "level": "medium"}], "does": {"press": [{"asks": "x"}]}});
    let pc = Pc::new("stopped", &scene, "ask");
    *pc.owner.yes.lock().unwrap() = true;
    let stop = Stop::new();
    let (args, who) = (Args::new(), Who::default());
    let call = pc.registry.execute("press", &args, &who, &stop);
    let (outcome, ()) = tokio::join!(call, async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        stop.stop("the owner said stop");
    });
    assert_eq!(outcome.output, "approved: false");
    assert!(!pc.guard.gate.still_asking());
}

#[tokio::test(start_paused = true)]
async fn a_look_has_its_time_and_a_window_is_never_closed_on_trust() {
    let close = json!({"tool": "control_window", "args": {"action": "close"}});
    let scene = json!({
        "tools": [
            {"name": "note", "risk": 1}, {"name": "run", "risk": 1, "uncheckable": "nobody can see that"},
            {"name": "control_window", "risk": 1, "actions": {"close": 1, "focus": 0}},
        ],
        "checks": {"note": [{"status": "never"}], "control_window": [
            {"status": "never"}, {"status": "unverifiable", "evidence": "no windows here"}, {"status": "unverifiable", "evidence": "no windows here"},
        ]},
        "system": "linux",
    });
    let pc = Pc::new("looks", &scene, "ask");
    let got = pc.call(&json!({"tool": "note"})).await;
    assert_eq!(got["verification"]["evidence"], "the check took longer than 5 s");
    assert_eq!(got["success"], true);
    let evidence = async |call: &Value| pc.call(call).await["verification"].clone();
    // It has no look of its own, so the reason of the list is given.
    let unchecked = Pc::new(
        "reason",
        &json!({"tools": [{"name": "run", "risk": 1, "uncheckable": "nobody can see that"}]}),
        "ask",
    );
    let got = unchecked.call(&json!({"tool": "run"})).await;
    assert_eq!(
        got["verification"],
        json!({"status": "unverifiable", "evidence": "nobody can see that"})
    );
    assert_eq!(
        evidence(&close).await,
        json!({"status": "failed", "evidence": "the close could not be checked: the check took longer than 5 s"})
    );
    assert_eq!(evidence(&close).await["status"], "failed");
    let focus = json!({"tool": "control_window", "args": {"action": "focus"}});
    assert_eq!(evidence(&focus).await["status"], "unverifiable");
}

#[tokio::test(start_paused = true)]
async fn a_reading_tool_is_told_to_stop_after_25_seconds() {
    let scene = json!({"tools": [{"name": "look", "risk": 0}], "does": {"look": [{"takes": 60_000, "then": "x", "heeds": true}, {"takes": 20_000, "then": "in time", "heeds": true}]}});
    let pc = Pc::new("slow", &scene, "ask");
    let begun = tokio::time::Instant::now();
    assert_eq!(outputs(&pc, "look", 1).await, ["in time"]);
    assert_eq!(begun.elapsed().as_secs(), 45);
}

#[test]
fn a_model_is_told_which_tools_there_are() {
    struct Idle;
    impl Tool for Idle {
        fn run(self: Arc<Self>, _: Work) -> Later<'static, Result<String, String>> {
            Box::pin(async { Ok(String::new()) })
        }
    }
    let pc = Pc::new("groups", &json!({"tools": []}), "ask");
    let mut registry = Registry::new(
        pc.guard.clone(),
        Arc::new(Nothing),
        &pc.folder,
        &Settings::default(),
        true,
    );
    assert_eq!(registry.overview(), "");
    for about in catalogue().unwrap() {
        registry.add(about, Arc::new(Idle)).unwrap();
    }
    let requests = recorded("requests.jsonl");
    let asked = &requests[2]["out"][0]["happened"][0]["model"]["messages"];
    assert_eq!(registry.overview(), asked[1]["content"]);
    let offered = registry.offered(&["files", "nobody", "web_search"]);
    assert_eq!(offered.len(), 2);
    assert_eq!(offered[1]["function"]["name"], "web_search");

    let about = |tool| registry.about(tool).unwrap();
    let args = |action: &str| Args::from_iter([("action".to_owned(), action.into())]);
    assert!(!about("web_search").acts(&Args::new()) && !about("files").acts(&args("list")));
    assert!(about("files").acts(&args("delete")) && about("run_command").acts(&Args::new()));
    assert!(about("dev").acts(&args("run")));
    // One that can also do something is judged by its risk.
    let mut both = about("web_search").clone();
    both.actions = Some(Vec::new());
    assert!(both.acts(&Args::new()));
}
