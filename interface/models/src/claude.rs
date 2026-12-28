//! Claude, over its own Messages API (`bridge/anthropicProvider.ts`). It
//! answers first when the owner sets `JARVIS_LLM_PROVIDER=anthropic`, or only
//! for the work whose setting names it.
//!
//! A model is looked up once before its first use: a name nobody offers fails
//! with that reason. The temperature is not sent (these models refuse it).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use jarvis_base::secrets::Secret;
use jarvis_base::settings::Settings;
use serde_json::{Value, json};

use crate::fault::{ModelFault, Why};
use crate::talk::{Called, Choice, Later, Message, Provider, Reply, Request, Role, Takes, Tell, Tokens, ToolCall};
use crate::wire::{Answer, Ask, Lines, Wire, WireFault};

/// Tries after the first.
const MORE_TRIES: u32 = 2;
const LONGEST: u64 = 16_000;
/// A long repair may take its time; the router's own limits are shorter.
const LIMIT: Duration = Duration::from_secs(600);
const SILENCE: Duration = Duration::from_secs(60);

pub struct Claude {
    key: Secret,
    address: String,
    effort: String,
    /// The API may answer with another Claude model when this one declines.
    fallbacks: bool,
    wire: Arc<dyn Wire>,
    /// Models that were looked up, and the full name of each.
    known: Mutex<HashMap<String, String>>,
}

impl Claude {
    pub fn of(settings: &Settings, wire: Arc<dyn Wire>) -> Self {
        let effort = settings.text("JARVIS_ANTHROPIC_EFFORT").unwrap_or("").to_lowercase();
        let is_known = ["low", "medium", "high", "xhigh", "max"].contains(&effort.as_str());
        Self {
            key: settings.secret("ANTHROPIC_API_KEY"),
            address: settings
                .text("ANTHROPIC_BASE_URL")
                .unwrap_or("https://api.anthropic.com")
                .trim_end_matches('/')
                .to_owned(),
            effort: if is_known { effort } else { "high".into() },
            fallbacks: !settings
                .text("JARVIS_ANTHROPIC_FALLBACKS")
                .is_some_and(|v| v.eq_ignore_ascii_case("off")),
            wire,
            known: Mutex::default(),
        }
    }

    /// Tried again as Claude's own library does: a broken connection, too many
    /// requests, a server's failure. The server may say when, and whether.
    async fn send(&self, path: &str, body: Option<&Value>, beta: bool) -> Result<Answer, ModelFault> {
        let mut attempt = 0;
        loop {
            let mut headers = vec![
                ("x-api-key", self.key.reveal().to_owned()),
                ("anthropic-version", "2023-06-01".to_owned()),
            ];
            if beta {
                headers.push(("anthropic-beta", "server-side-fallback-2026-07-01".to_owned()));
            }
            let ask = Ask {
                url: format!("{}{path}", self.address),
                headers,
                body: body.cloned(),
            };
            let answer = tokio::time::timeout(LIMIT, self.wire.send(ask))
                .await
                .unwrap_or_else(|_| Err(WireFault("it did not answer in time".into())));
            let (again, wait) = match &answer {
                Ok(answer) => {
                    let usual = matches!(answer.status, 408 | 409 | 429 | 500..);
                    (!answer.is_good() && answer.try_again.unwrap_or(usual), answer.wait)
                }
                Err(_) => (true, None),
            };
            if !again || attempt == MORE_TRIES {
                return match answer {
                    Ok(answer) if answer.is_good() => Ok(answer),
                    Ok(answer) => Err(refusal(answer).await),
                    Err(fault) => Err(fault.into()),
                };
            }
            let usual = Duration::from_millis(500 << attempt);
            tokio::time::sleep(wait.filter(|wait| *wait < Duration::from_secs(60)).unwrap_or(usual)).await;
            attempt += 1;
        }
    }

    /// The model exists and this key may use it.
    async fn look_up(&self, model: &str) -> Result<(), ModelFault> {
        let known = || self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if known().contains_key(model) {
            return Ok(());
        }
        let info = match self.send(&format!("/v1/models/{model}"), None, false).await {
            Ok(answer) => answer.json().await?,
            Err(fault) if fault.why == Why::Model => {
                return Err(fault.told(format!(
                    "The model \"{model}\" is not available to this Anthropic key; set another in JARVIS_MODEL_<CATEGORY>."
                )));
            }
            Err(fault) => return Err(fault),
        };
        let id = info["id"].as_str().filter(|id| !id.is_empty()).unwrap_or(model);
        known().insert(model.to_owned(), id.to_owned());
        Ok(())
    }

    /// Whether the model can be reached. Nothing is written by it.
    ///
    /// # Errors
    /// What is wrong.
    pub async fn check(&self, model: &str) -> Result<(), ModelFault> {
        self.send(&format!("/v1/models/{model}"), None, false).await.map(drop)
    }

    async fn begin(&self, request: &Request, stream: bool) -> Result<Answer, ModelFault> {
        if !self.is_ready() {
            return Err(ModelFault::of(
                Why::Auth,
                "The Anthropic provider is not configured: set ANTHROPIC_API_KEY to use it.",
            ));
        }
        let Some(model) = request.model.as_deref().filter(|m| !m.is_empty()) else {
            return Err(ModelFault::of(
                Why::BadRequest,
                "The Anthropic provider needs a model (JARVIS_MODEL_<CATEGORY>=anthropic:<model>).",
            ));
        };
        self.look_up(model).await?;
        // Exactly this model means: no other Claude either.
        let fallbacks = self.fallbacks && !request.exact;
        let mut body = question(request, model, &self.effort, fallbacks);
        if stream {
            body["stream"] = true.into();
        }
        self.send("/v1/messages?beta=true", Some(&body), fallbacks).await
    }

    async fn speak(&self, request: &Request, tell: Tell<'_>) -> Result<Option<Tokens>, ModelFault> {
        let mut lines = Lines::new(self.begin(request, true).await?);
        let (mut prompt, mut completion, mut spoken) = (None, None, false);
        while let Some(event) = lines.next(SILENCE).await? {
            match event["type"].as_str().unwrap_or("") {
                "message_start" => prompt = event["message"]["usage"]["input_tokens"].as_u64(),
                "content_block_delta" if event["delta"]["type"] == "text_delta" => {
                    if let Some(text) = event["delta"]["text"].as_str().filter(|t| !t.is_empty()) {
                        spoken = true;
                        tell(text);
                    }
                }
                "message_delta" => {
                    completion = event["usage"]["output_tokens"].as_u64().or(completion);
                    prompt = event["usage"]["input_tokens"].as_u64().or(prompt);
                    // Before any word: another model can still answer.
                    if event["delta"]["stop_reason"] == "refusal" && !spoken {
                        return Err(declined(&event["delta"]));
                    }
                }
                "error" => {
                    let said = event["error"]["message"].as_str().unwrap_or("the stream broke");
                    let why = if event["error"]["type"] == "overloaded_error" {
                        Why::Server
                    } else {
                        Why::Unknown
                    };
                    return Err(ModelFault::of(why, format!("Anthropic API error: {said}")));
                }
                "message_stop" => break,
                _ => {}
            }
        }
        Ok(Some(tokens(prompt, completion)))
    }
}

fn tokens(prompt: Option<u64>, completion: Option<u64>) -> Tokens {
    Tokens {
        prompt_tokens: prompt,
        completion_tokens: completion,
        total_tokens: prompt.zip(completion).map(|(a, b)| a + b),
    }
}

/// The model said no by its own rules. That is an answer, and no fault of the provider.
fn declined(told: &Value) -> ModelFault {
    let category = told["stop_details"]["category"].as_str().map(|c| format!(" ({c})"));
    ModelFault::of(
        Why::BadRequest,
        format!("Anthropic declined the request{}", category.unwrap_or_default()),
    )
}

async fn refusal(answer: Answer) -> ModelFault {
    let status = answer.status;
    let bytes = answer.whole().await.unwrap_or_default();
    let told: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    let said = told["error"]["message"].as_str().unwrap_or("no reason given");
    let what = match status {
        429 => "rate limit reached".to_owned(),
        401 => "unauthorized (check ANTHROPIC_API_KEY)".to_owned(),
        404 => format!("not found ({said})"),
        529 => "overloaded".to_owned(),
        _ => said.to_owned(),
    };
    ModelFault::new(Some(status), format!("Anthropic API error {status}: {what}"))
}

/// JARVIS's question in Claude's form.
fn question(request: &Request, model: &str, effort: &str, fallbacks: bool) -> Value {
    let (system, messages) = turns(&request.messages, request.tool_choice == Some(Choice::Required));
    let mut body = json!({
        "model": model,
        "max_tokens": request.max_tokens.unwrap_or(LONGEST),
        "messages": messages,
        "output_config": { "effort": effort },
    });
    if !system.is_empty() {
        body["system"] = system.into();
    }
    if !request.tools.is_empty() {
        let tool = |tool: &Value| {
            let tool = tool.get("function").unwrap_or(tool);
            let parameters = tool.get("parameters").filter(|p| !p.is_null()).cloned();
            json!({
                "name": tool["name"].as_str().unwrap_or(""),
                "description": tool["description"].as_str().unwrap_or(""),
                "input_schema": parameters.unwrap_or_else(|| json!({ "type": "object", "properties": {} })),
            })
        };
        body["tools"] = request.tools.iter().map(tool).collect();
        body["tool_choice"] =
            json!({ "type": if request.tool_choice == Some(Choice::None) { "none" } else { "auto" } });
    }
    if fallbacks {
        body["fallbacks"] = "default".into();
    }
    body
}

/// The words for the system stand apart; the results of one round of tools go
/// back together in one message. `force`: these models refuse a forced tool, so
/// it is asked for in words.
fn turns(messages: &[Message], force: bool) -> (String, Vec<Value>) {
    let mut system: Vec<String> = Vec::new();
    let mut turns: Vec<Value> = Vec::new();
    let mut in_results = false;
    let or = |text: String, empty: &str| if text.is_empty() { empty.to_owned() } else { text };
    for m in messages {
        let text = m.content.text();
        match m.role {
            Role::System => {
                if !text.is_empty() {
                    system.push(text);
                }
                continue;
            }
            Role::Tool => {
                let result = json!({
                    "type": "tool_result",
                    "tool_use_id": m.tool_call_id.as_deref().unwrap_or(""),
                    "content": or(text, "(no output)"),
                });
                match turns
                    .last_mut()
                    .filter(|_| in_results)
                    .and_then(|turn| turn["content"].as_array_mut())
                {
                    Some(results) => results.push(result),
                    None => turns.push(json!({ "role": "user", "content": [result] })),
                }
                in_results = true;
                continue;
            }
            Role::Assistant => {
                let mut blocks = Vec::new();
                if !text.is_empty() {
                    blocks.push(json!({ "type": "text", "text": text }));
                }
                for call in &m.tool_calls {
                    let input: Value = serde_json::from_str(&call.function.arguments).unwrap_or_default();
                    let input = if input.is_object() { input } else { json!({}) };
                    let name = &call.function.name;
                    blocks.push(json!({ "type": "tool_use", "id": call.id, "name": name, "input": input }));
                }
                if blocks.is_empty() {
                    continue;
                }
                turns.push(json!({ "role": "assistant", "content": blocks }));
            }
            Role::User => turns.push(json!({ "role": "user", "content": or(text, "(empty)") })),
        }
        in_results = false;
    }
    if force {
        system.push("Answer by calling one of the provided tools.".into());
    }
    (system.join("\n\n"), turns)
}

fn read(answer: &Value) -> Result<Reply, ModelFault> {
    if answer["stop_reason"] == "refusal" {
        return Err(declined(answer));
    }
    let mut reply = Reply {
        usage: Some(tokens(
            answer["usage"]["input_tokens"].as_u64(),
            answer["usage"]["output_tokens"].as_u64(),
        )),
        model: crate::talk::served_model(answer),
        ..Reply::default()
    };
    for block in answer["content"].as_array().into_iter().flatten() {
        match block["type"].as_str() {
            Some("text") => reply.content.push_str(block["text"].as_str().unwrap_or("")),
            Some("tool_use") => reply.tool_calls.push(ToolCall {
                id: block["id"].as_str().unwrap_or("").into(),
                kind: "function".into(),
                function: Called {
                    name: block["name"].as_str().unwrap_or("").into(),
                    arguments: block
                        .get("input")
                        .filter(|i| !i.is_null())
                        .map_or("{}".into(), Value::to_string),
                },
                extra_content: None,
            }),
            _ => {}
        }
    }
    Ok(reply)
}

impl Provider for Claude {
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
        !self.key.is_empty()
    }

    fn ask(&self, request: Request) -> Later<'_, Result<Reply, ModelFault>> {
        Box::pin(async move { read(&self.begin(&request, false).await?.json().await?) })
    }

    fn stream<'a>(&'a self, request: Request, tell: Tell<'a>) -> Later<'a, Result<Option<Tokens>, ModelFault>> {
        Box::pin(async move { self.speak(&request, tell).await })
    }

    fn names_of(&self, model: &str) -> Vec<String> {
        let mut names = vec![model.to_owned()];
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        names.extend(known.get(model).filter(|id| *id != model).cloned());
        names
    }
}
