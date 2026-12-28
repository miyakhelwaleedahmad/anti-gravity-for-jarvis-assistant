//! What goes to a model and what comes back, in the form most providers speak.

use std::future::Future;
use std::pin::Pin;

use jarvis_base::secrets::redact;
use jarvis_base::stop::Stop;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::fault::ModelFault;
use crate::route::Category;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Content {
    Text(String),
    /// Text and pictures.
    Parts(Vec<Value>),
    #[default]
    Nothing,
}

impl Content {
    /// The text in it; pictures have none.
    pub fn text(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Parts(parts) => {
                let texts = parts
                    .iter()
                    .filter_map(|p| p["text"].as_str())
                    .filter(|t| !t.is_empty());
                texts.collect::<Vec<_>>().join("\n")
            }
            Self::Nothing => String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Called {
    pub name: String,
    /// JSON, as text: that is how the models give it.
    pub arguments: String,
}

/// The model wants a tool to run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    /// Always "function".
    #[serde(rename = "type")]
    pub kind: String,
    pub function: Called,
    /// Given back as it came: Gemini refuses the next request without its signature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_content: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: Content,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    /// The call this is the result of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The tool's name, for its result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl Message {
    pub fn new(role: Role, text: impl Into<String>) -> Self {
        Self {
            role,
            content: Content::Text(text.into()),
            tool_calls: Vec::new(),
            tool_call_id: None,
            name: None,
        }
    }

    /// Without keys and passwords, whoever wrote them: tools, memory or the owner.
    fn redacted(mut self) -> Self {
        match &mut self.content {
            Content::Text(text) => *text = redact(text),
            Content::Parts(parts) => {
                for part in parts {
                    if let Some(Value::String(text)) = part.get_mut("text") {
                        *text = redact(text);
                    }
                }
            }
            Content::Nothing => {}
        }
        for call in &mut self.tool_calls {
            call.function.arguments = redact(&call.function.arguments);
        }
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    Auto,
    None,
    Required,
}

/// A question for a model. The fields from `category` on are for the router
/// and the usage record; no provider gets them.
#[derive(Clone, Debug, Default)]
pub struct Request {
    pub model: Option<String>,
    pub messages: Vec<Message>,
    pub temperature: Option<f64>,
    pub max_tokens: Option<u64>,
    pub tools: Vec<Value>,
    pub tool_choice: Option<Choice>,

    pub category: Option<Category>,
    /// The specialist who asks, for its own model.
    pub agent: Option<String>,
    /// A helper of the coding or checking specialist uses that one's model.
    pub route_as: Option<String>,
    /// Exactly this model and no other.
    pub exact: bool,
    /// Another provider is asked when this one fails, so it need not try long.
    pub backup_follows: bool,
    /// Asked by an agent or a goal: the owner's own talk goes first.
    pub background: bool,
    /// Which request of the owner this belongs to.
    pub trace: Option<String>,
    pub stop: Stop,
}

impl Request {
    pub fn redacted(mut self) -> Self {
        self.messages = self.messages.into_iter().map(Message::redacted).collect();
        self
    }
}

/// What the provider counted. `None` is "not told", never "nothing".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
}

impl Tokens {
    pub fn read(counts: &Value) -> Self {
        Self {
            prompt_tokens: counts["prompt_tokens"].as_u64(),
            completion_tokens: counts["completion_tokens"].as_u64(),
            total_tokens: counts["total_tokens"].as_u64(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Reply {
    pub content: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Tokens>,
    /// The model that answered, as the provider says; never copied from the question.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// The calls in an answer. Some servers leave out the number or the arguments.
pub(crate) fn tool_calls(message: &Value) -> Vec<ToolCall> {
    let calls = message["tool_calls"].as_array().map_or(&[][..], Vec::as_slice);
    let filled = |value: &Value, otherwise: String| match value.as_str() {
        Some(text) if !text.is_empty() => text.to_owned(),
        _ => otherwise,
    };
    calls
        .iter()
        .enumerate()
        .map(|(i, call)| ToolCall {
            id: filled(&call["id"], format!("call_{}_{i}", jarvis_base::time::now_ms())),
            kind: "function".into(),
            function: Called {
                name: filled(&call["function"]["name"], String::new()),
                arguments: filled(&call["function"]["arguments"], "{}".into()),
            },
            extra_content: call.get("extra_content").filter(|extra| !extra.is_null()).cloned(),
        })
        .collect()
}

pub(crate) fn served_model(answer: &Value) -> Option<String> {
    answer["model"]
        .as_str()
        .filter(|model| !model.is_empty())
        .map(str::to_owned)
}

pub type Later<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Gets the pieces of a reply as they come.
pub type Tell<'a> = &'a mut (dyn FnMut(&str) + Send);

/// What a provider can take. A request that needs more is not sent to it.
#[derive(Clone, Copy, Debug)]
pub struct Takes {
    pub streaming: bool,
    pub tools: bool,
    pub images: bool,
    pub audio: bool,
    /// Counts "too many requests" itself; the router does not count again.
    pub own_breaker: bool,
}

pub trait Provider: Send + Sync {
    /// `None`: it says nothing, and nothing is refused.
    fn takes(&self) -> Option<Takes>;

    /// Has a key, or needs none.
    fn is_ready(&self) -> bool {
        true
    }

    /// The model it always sends, whatever was asked for.
    fn own_model(&self) -> Option<&str> {
        None
    }

    fn ask(&self, request: Request) -> Later<'_, Result<Reply, ModelFault>>;

    /// The reply in pieces; at the end what was counted.
    fn stream<'a>(&'a self, request: Request, tell: Tell<'a>) -> Later<'a, Result<Option<Tokens>, ModelFault>>;

    /// The names this provider knows the model by: "opus" and the one with its date.
    fn names_of(&self, model: &str) -> Vec<String> {
        vec![model.to_owned()]
    }
}
