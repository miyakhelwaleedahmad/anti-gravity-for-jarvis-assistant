//! The models, held against tests/recordings/models.jsonl: which one is asked,
//! in which order, and what exactly is sent. The servers are scripts.

mod server;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use jarvis_base::settings::Settings;
use jarvis_models::fault::ModelFault;
use jarvis_models::providers::{Patience, Providers};
use jarvis_models::route::{CHECKING, Category, Routes};
use jarvis_models::router::Router;
use jarvis_models::talk::{Later, Message, Provider, Reply, Request, Takes, Tell, Tokens, ToolCall};
use jarvis_models::{Backup, Claude, Compatible};
use serde_json::{Value, json};
use server::Server;

fn cases() -> Vec<(Value, Value)> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/recordings/models.jsonl");
    let text = std::fs::read_to_string(file).unwrap();
    let cases = text.lines().map(|line| serde_json::from_str::<Value>(line).unwrap());
    cases.map(|case| (case["in"].clone(), case["out"].clone())).collect()
}

/// The settings of the recorder, and those of the case.
fn settings(more: &Value) -> Settings {
    let mut all: BTreeMap<String, String> = [
        ("JARVIS_LLM_PROVIDER", "gemini"),
        ("GEMINI_API_KEY", "not-a-key"),
        ("JARVIS_BRAIN_MODEL", "brain-model"),
        ("JARVIS_FAST_MODEL", "fast-model"),
    ]
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .into();
    all.extend(only(more));
    Settings::of(all)
}

fn only(settings: &Value) -> Vec<(String, String)> {
    let settings = settings.as_object().into_iter().flatten();
    settings
        .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
        .collect()
}

fn request(written: &Value) -> Request {
    let tool_choice = written
        .get("tool_choice")
        .map(|c| serde_json::from_value(c.clone()).unwrap());
    Request {
        model: written["model"].as_str().map(str::to_owned),
        messages: written["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| serde_json::from_value::<Message>(m.clone()).unwrap())
            .collect(),
        temperature: written["temperature"].as_f64(),
        max_tokens: written["max_tokens"].as_u64(),
        tools: written["tools"].as_array().cloned().unwrap_or_default(),
        tool_choice,
        category: written
            .get("category")
            .map(|c| serde_json::from_value(c.clone()).unwrap()),
        agent: written["agentRole"].as_str().map(str::to_owned),
        exact: written["exactModel"] == true,
        ..Request::default()
    }
}

fn got(result: Result<Reply, ModelFault>) -> Value {
    match result {
        Ok(reply) => json!(reply),
        Err(fault) => json!({ "threw": fault.message() }),
    }
}

#[test]
fn every_kind_of_work_goes_where_it_went() {
    let mut seen = 0;
    for (input, before) in cases()
        .iter()
        .filter(|(i, _)| i.as_object().unwrap().keys().eq(["settings"]))
    {
        let settings = settings(&input["settings"]);
        let providers = Providers::of(&settings);
        let routes = Routes {
            settings: &settings,
            providers: &providers,
        };
        let by_category: HashMap<_, _> = Category::ALL.map(|c| (c.name(), routes.of(c, None))).into();
        let agents: HashMap<_, _> = ["coding_agent", "qa_agent", "research_agent"]
            .map(|agent| (agent, routes.of(Category::Planning, Some(agent))))
            .into();
        let now = json!({
            "routes": by_category, "agents": agents,
            "helperOfQa": routes.inherited(Category::Planning, Some(CHECKING)),
            "qa": routes.independence(), "qaMustDiffer": routes.checking_must_differ(),
        });
        assert_eq!(&now, before, "{input}");
        seen += 1;
    }
    assert_eq!(seen, 13);
}

#[test]
fn the_keys_choose_the_provider_as_before() {
    let mut seen = 0;
    for (input, before) in cases().iter().filter(|(i, _)| i.get("keysAndSettings").is_some()) {
        let p = Providers::of(&Settings::of(only(&input["keysAndSettings"])));
        let mut now = json!({
            "primary": p.first(), "provider": p.main.name(), "apiKey": p.key.reveal(), "baseURL": p.address,
            "model": p.brain, "fastModel": p.fast, "notes": p.notes,
        });
        if let Some(claude) = p.claude {
            now["anthropic"] = json!({ "model": claude.brain, "fastModel": claude.fast });
        }
        if let Some(effort) = p.effort {
            now["reasoningEffort"] = effort.into();
        }
        assert_eq!(&now, before, "{input}");
        seen += 1;
    }
    assert_eq!(seen, 11);
    for (input, before) in cases().iter().filter(|(i, _)| i.get("modelFor").is_some()) {
        let now = Providers::of(&settings(&json!({})))
            .model_for(input["modelFor"].as_str().unwrap(), input["asked"].as_str());
        assert_eq!(&json!(now), before, "{input}");
    }
    for (input, before) in cases().iter().filter(|(i, _)| i.get("error").is_some()) {
        let status = input["status"].as_u64().filter(|s| *s > 0).map(|s| s as u16);
        let fault = ModelFault::new(status, input["error"].as_str().unwrap());
        let mut now = json!({ "kind": fault.why, "message": fault.message() });
        if let Some(status) = status {
            now["status"] = status.into();
        }
        assert_eq!(&now, before, "{input}");
    }
}

/// A provider that answers with its name, or fails as the case says.
struct StandIn {
    name: &'static str,
    ready: bool,
    fails: Option<String>,
    model: Option<&'static str>,
    asked: Arc<Mutex<Vec<Value>>>,
}

impl StandIn {
    fn step(&self, r: &Request) -> Result<(), ModelFault> {
        let mut asked = json!({ "provider": self.name });
        for (name, value) in [
            ("model", json!(r.model)),
            ("category", json!(r.category)),
            ("agentRole", json!(r.agent)),
            ("failoverAvailable", json!(r.backup_follows)),
            ("exactModel", json!(r.exact)),
            ("max_tokens", json!(r.max_tokens)),
        ] {
            if !value.is_null() && value != false {
                asked[name] = value;
            }
        }
        self.asked.lock().unwrap().push(asked);
        match &self.fails {
            None => Ok(()),
            Some(how) => Err(ModelFault::new(
                how[..3].parse().ok(),
                format!("Request failed with status code {how}"),
            )),
        }
    }
}

impl Provider for StandIn {
    fn takes(&self) -> Option<Takes> {
        Some(Takes {
            streaming: true,
            tools: true,
            images: false,
            audio: false,
            own_breaker: false,
        })
    }

    fn is_ready(&self) -> bool {
        self.ready
    }

    fn own_model(&self) -> Option<&str> {
        self.model
    }

    fn ask(&self, request: Request) -> Later<'_, Result<Reply, ModelFault>> {
        Box::pin(async move {
            self.step(&request)?;
            Ok(Reply {
                content: format!("{} here", self.name),
                model: request.model,
                ..Reply::default()
            })
        })
    }

    fn stream<'a>(&'a self, request: Request, tell: Tell<'a>) -> Later<'a, Result<Option<Tokens>, ModelFault>> {
        Box::pin(async move {
            self.step(&request)?;
            tell(self.name);
            tell(" here");
            Ok(None)
        })
    }
}

/// A folder of its own for the usage records.
fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("jarvis-models-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

#[tokio::test]
async fn who_answers_when_one_fails_is_as_before() {
    let data = folder("order");
    let mut seen = 0;
    for (input, before) in cases().iter().filter(|(i, _)| i.get("down").is_some()) {
        let settings = settings(&input["settings"]);
        let asked = Arc::new(Mutex::new(Vec::new()));
        let provider = |name: &'static str, ready, model| -> (String, Arc<dyn Provider>) {
            let fails = input["down"][name].as_str().map(str::to_owned);
            (
                name.to_owned(),
                Arc::new(StandIn {
                    name,
                    ready,
                    fails,
                    model,
                    asked: Arc::clone(&asked),
                }),
            )
        };
        let order = vec![
            provider("gemini", true, None),
            provider("openai", true, Some("gpt-4o-mini")),
            provider("groq", false, None),
        ];
        let providers = Providers::of(&settings);
        let router = Router::with(settings, providers, order, HashMap::new(), &data);

        let mut written = input["request"].clone();
        if written.get("messages").is_none() {
            written["messages"] = json!([{ "role": "user", "content": input["about"] }]);
        }
        let now = if input["stream"] == true {
            let mut text = String::new();
            let done = router
                .stream(request(&written), &mut |piece| text.push_str(piece))
                .await;
            done.map_or_else(|fault| json!({ "threw": fault.message() }), |()| text.into())
        } else {
            got(router.ask(request(&written)).await)
        };
        let now = json!({ "asked": *asked.lock().unwrap(), "got": now });
        assert_eq!(&now, before, "{input}");
        seen += 1;
    }
    assert_eq!(seen, 16);
    let written = std::fs::read_to_string(data.join("usage/model_usage.jsonl")).unwrap();
    assert!(
        written.lines().count() > 20 && !written.contains("a plain question"),
        "every call, and no question"
    );
    std::fs::remove_dir_all(data).unwrap();
}

/// A number made of the clock, as the recorder writes it.
fn without_clock(calls: &mut [ToolCall]) {
    for call in calls {
        call.id = jarvis_base::replaced!(&call.id, r"call_\d{13}_", "", "call_<time>_");
    }
}

#[tokio::test(start_paused = true)]
async fn exactly_the_same_is_sent_to_gemini_and_the_backup() {
    let settings = settings(&json!({}));
    let server = Arc::new(Server::default());
    let new = || Compatible::new(Providers::of(&settings), Patience::of(&settings), server.clone());
    let shared = new();
    let mut seen = 0;
    for (input, before) in cases().iter().filter(|(i, _)| i["provider"] == "gemini") {
        let about = input["about"].as_str().unwrap();
        server.script(&input["server"]);
        // Those that end in a pause had a client of their own.
        let own = (about.starts_with("too many") || about.starts_with("exactly")).then(new);
        let mut result = own.as_ref().unwrap_or(&shared).ask(request(&input["request"])).await;
        if let Ok(reply) = &mut result {
            without_clock(&mut reply.tool_calls);
        }
        let sent: Vec<Value> = server
            .sent()
            .into_iter()
            .map(|ask| {
                assert_eq!(ask.header("Authorization"), Some("Bearer not-a-key"));
                json!({ "to": ask.url, "method": "POST", "headers": ["Content-Type", "Authorization"], "body": ask.body })
            })
            .collect();
        assert_eq!(&json!({ "sent": sent, "got": got(result) }), before, "{about}");
        seen += 1;
    }
    assert_eq!(seen, 10);

    let backup = Backup::of(
        &Settings::of([
            ("JARVIS_FALLBACK_BASE_URL", "https://openrouter.ai/api/v1"),
            ("JARVIS_FALLBACK_API_KEY", "k"),
            ("JARVIS_FALLBACK_MODEL", "backup-model"),
        ]),
        server.clone(),
    );
    for (input, before) in cases().iter().filter(|(i, _)| i["provider"] == "backup") {
        server.script(&input["server"]);
        let mut asked = request(&input["request"]);
        asked.category = Some(Category::Conversation);
        let mut result = backup.ask(asked).await;
        let mut before = before.clone();
        if let Ok(reply) = &mut result {
            without_clock(&mut reply.tool_calls);
            // On purpose: a call without a number and arguments gets them here, as with the main provider.
            if let Some(call) = before["got"].get_mut("tool_calls").and_then(|calls| calls.get_mut(1)) {
                call["id"] = "call_<time>_1".into();
                call["function"]["arguments"] = "{}".into();
            }
        }
        let sent: Vec<Value> = server
            .sent()
            .into_iter()
            .map(|ask| json!({ "path": ask.url.strip_prefix("https://openrouter.ai/api/v1").unwrap(), "body": ask.body }))
            .collect();
        assert_eq!(
            json!({ "sent": sent, "got": got(result) }),
            before,
            "{}",
            input["about"]
        );
        seen += 1;
    }
    assert_eq!(seen, 14);
}

#[tokio::test]
async fn exactly_the_same_is_sent_to_claude() {
    let server = Arc::new(Server::default());
    let claude = Claude::of(&Settings::of([("ANTHROPIC_API_KEY", "k")]), server.clone());
    let answer = json!({
        "model": "claude-x", "stop_reason": "tool_use", "usage": { "input_tokens": 7, "output_tokens": 3 },
        "content": [{ "type": "text", "text": "I look." }, { "type": "tool_use", "id": "t1", "name": "web_search", "input": { "query": "dogs" } }],
    });
    let mut seen = 0;
    for (input, before) in cases().iter().filter(|(i, _)| i["provider"] == "anthropic") {
        let mut script = vec![json!({ "status": 200, "body": answer })];
        if seen == 0 {
            script.insert(0, json!({ "status": 200, "body": { "id": "claude-x" } }));
        }
        server.script(&script.into());
        let result = claude.ask(request(&input["request"])).await;
        let mut asks = server.sent();
        if seen == 0 {
            let look_up = asks.remove(0);
            assert_eq!(
                (look_up.url.as_str(), look_up.body),
                ("https://api.anthropic.com/v1/models/claude-x", None)
            );
        }
        let sent: Vec<Value> = asks
            .into_iter()
            .map(|ask| {
                assert_eq!(ask.url, "https://api.anthropic.com/v1/messages?beta=true");
                assert_eq!(ask.header("x-api-key"), Some("k"));
                assert_eq!(ask.header("anthropic-version"), Some("2023-06-01"));
                let mut body = ask.body.clone().unwrap();
                // The library takes them as a field and sends them as a header.
                if let Some(beta) = ask.header("anthropic-beta") {
                    body["betas"] = json!([beta]);
                }
                body
            })
            .collect();
        assert_eq!(&json!({ "sent": sent, "got": got(result) }), before, "{input}");
        seen += 1;
    }
    assert_eq!(seen, 4);
}
