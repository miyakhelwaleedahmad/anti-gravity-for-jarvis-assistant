//! A crew at a bench: the real list of tools and the real guard, and tools and
//! models that follow a script.

#![allow(dead_code, reason = "each test uses its part of it")]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jarvis_agents::crew::{Hands, Models, Time};
use jarvis_agents::scope::Known;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_core::tool::Outcome;
use jarvis_guard::files::{Folders, ThisDisk};
use jarvis_guard::gate::Front;
use jarvis_guard::projects::Scripts;
use jarvis_guard::risk::{Args, PageElement, Seen, WindowElement};
use jarvis_guard::{Guard, Who};
use jarvis_models::fault::{ModelFault, Rule, Why};
use jarvis_models::talk::{Called, Later, Reply, Request, Tokens, ToolCall};
use jarvis_tools::about::catalogue;
use jarvis_tools::{About, Registry, Tool, Work};
use serde_json::{Value, json};

/// 2026-12-28, 12:00 UTC: the day of the recording.
pub const NOON: i64 = 1_798_459_200_000;

pub fn noon() -> Time {
    Arc::new(|| NOON)
}

struct Nobody;

impl Front for Nobody {
    fn show(&self, _: &str) {}
    fn say(&self, _: &str) {}
}

struct Nothing;

pub fn nothing() -> Arc<dyn Seen + Send> {
    Arc::new(Nothing)
}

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

struct Idle;

impl Tool for Idle {
    fn run(self: Arc<Self>, _: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async { Ok("done".into()) })
    }
}

/// A place of its own on the disk, gone at the end.
pub struct Place(pub PathBuf);

impl Place {
    pub fn new(name: &str) -> Self {
        let place = option_env!("CARGO_TARGET_TMPDIR")
            .map_or_else(std::env::temp_dir, PathBuf::from)
            .join(format!("agents-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(&place).unwrap();
        Self(place)
    }

    pub fn guard(&self) -> Arc<Guard> {
        let text = |name: &str| self.0.join(name).to_str().unwrap().to_owned();
        let folders = Folders {
            style: jarvis_base::paths::HERE,
            temp: text("temp"),
            jarvis: text(""),
            home: text("home"),
        };
        let settings = Settings::default();
        Arc::new(Guard::new(
            folders,
            Arc::new(ThisDisk),
            Arc::new(Nobody),
            &self.0,
            &settings,
        ))
    }

    /// Every tool of the list, which does nothing.
    pub fn registry(&self) -> Registry {
        let settings = Settings::default();
        let mut registry = Registry::new(self.guard(), nothing(), &self.0, &settings, true);
        for about in catalogue().unwrap() {
            registry.add(about, Arc::new(Idle)).unwrap();
        }
        registry
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The tools and the model of one step of the recording.
pub struct Script {
    registry: Registry,
    step: Value,
    used: Mutex<Vec<(String, u64)>>,
    pub calls: Mutex<Vec<Value>>,
    pub who: Mutex<Vec<Who>>,
    pub asks: Mutex<Vec<Request>>,
    /// How long each takes.
    pub takes: Duration,
    now: AtomicUsize,
    /// The most tools that ran at once.
    pub most: AtomicUsize,
}

impl Script {
    pub fn new(registry: Registry, step: Value) -> Arc<Self> {
        Self::slow(registry, step, Duration::ZERO)
    }

    pub fn slow(registry: Registry, step: Value, takes: Duration) -> Arc<Self> {
        Arc::new(Self {
            registry,
            step,
            used: Mutex::default(),
            calls: Mutex::default(),
            who: Mutex::default(),
            asks: Mutex::default(),
            takes,
            now: AtomicUsize::new(0),
            most: AtomicUsize::new(0),
        })
    }

    /// The first rule whose words are all in the text, and that is not used up.
    fn pick(&self, of: &str, rules: &Value, text: &str) -> Option<Value> {
        let mut used = self.used.lock().unwrap();
        for (i, rule) in rules.as_array()?.iter().enumerate() {
            let words = rule["when"].as_array().into_iter().flatten();
            let name = format!("{of} {i}");
            let times = used.iter().position(|(known, _)| *known == name);
            let n = times.map_or(0, |at| used[at].1);
            if words.filter_map(Value::as_str).all(|word| text.contains(word))
                && n < rule["times"].as_u64().unwrap_or(u64::MAX)
            {
                match times {
                    Some(at) => used[at].1 += 1,
                    None => used.push((name, 1)),
                }
                return Some(rule.clone());
            }
        }
        None
    }
}

impl Known for Script {
    fn about(&self, tool: &str) -> Option<&About> {
        self.registry.about(tool)
    }
    fn names(&self) -> Vec<&str> {
        self.registry.names().collect()
    }
}

impl Hands for Script {
    fn risk(&self, tool: &str, args: &Args, who: &Who) -> u8 {
        self.registry.risk(tool, args, who)
    }
    fn offered(&self, tools: &[&str]) -> Vec<Value> {
        self.registry.offered(tools)
    }
    fn refused(&self, _: &str, _: u8, _: &str) {}
    fn execute<'a>(&'a self, tool: &'a str, args: &'a Args, who: &'a Who, stop: &'a Stop) -> Later<'a, Outcome> {
        let args = Value::Object(args.clone());
        self.calls.lock().unwrap().push(json!({ tool: args }));
        self.who.lock().unwrap().push(who.clone());
        Box::pin(async move {
            let n = self.now.fetch_add(1, Ordering::SeqCst) + 1;
            self.most.fetch_max(n, Ordering::SeqCst);
            let _ = stop.unless(tokio::time::sleep(self.takes)).await;
            self.now.fetch_sub(1, Ordering::SeqCst);
            let rule = self.pick(tool, &self.step["tools"][tool], &args.to_string());
            let rule = rule.unwrap_or(json!({"fails": "not in this script"}));
            match rule["fails"].as_str() {
                Some(why) => Outcome::no(tool, "TOOL_FAILED", why),
                None => Outcome {
                    success: true,
                    output: rule["gives"].as_str().unwrap().into(),
                    tool: tool.into(),
                    ..Outcome::default()
                },
            }
        })
    }
}

impl Models for Script {
    fn ask(&self, request: Request) -> Later<'_, Result<Reply, ModelFault>> {
        self.asks.lock().unwrap().push(request.clone());
        Box::pin(async move {
            let _ = request.stop.unless(tokio::time::sleep(self.takes)).await;
            let text = |i: usize| request.messages[i].content.text();
            let rule = self.pick("model", &self.step["model"], &format!("{}\n{}", text(0), text(1)));
            let rule = rule.unwrap_or(json!({"fails": "no script"}));
            if let Some(why) = rule["fails"].as_str() {
                let kind = if rule["cause"].is_string() {
                    Why::OtherModel
                } else {
                    Why::Server
                };
                let fault = ModelFault::of(kind, why);
                return Err(if rule["named"].is_string() {
                    fault.by(Rule::Strict)
                } else {
                    fault
                });
            }
            let calls = rule["calls"].as_array().into_iter().flatten().enumerate();
            Ok(Reply {
                content: rule["says"].as_str().unwrap_or_default().into(),
                model: rule["served"].as_str().map(str::to_owned),
                usage: Some(Tokens {
                    total_tokens: Some(100),
                    ..Tokens::default()
                }),
                tool_calls: calls
                    .map(|(i, call)| ToolCall {
                        id: format!("c{i}"),
                        kind: "function".into(),
                        function: Called {
                            name: call[0].as_str().unwrap().into(),
                            arguments: call[1].to_string(),
                        },
                        extra_content: None,
                    })
                    .collect(),
            })
        })
    }
}

pub fn recorded(name: &str) -> Vec<(Value, Value)> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/recordings")
        .join(name);
    let text = std::fs::read_to_string(file).unwrap();
    let read = |line: &str| {
        let mut case: Value = serde_json::from_str(line).unwrap();
        (case["in"].take(), case["out"].take())
    };
    text.lines().map(read).collect()
}
