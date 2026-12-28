//! What is known about a tool before it is used (`core/toolCatalog.ts` and the
//! head of each tool). All of it is data: `tools.json`, one line for each tool.

use std::collections::BTreeMap;

use jarvis_core::plan;
use jarvis_guard::question::Undo;
use jarvis_guard::risk::Args;
use serde::Deserialize;
use serde_json::{Map, Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Category {
    Observation,
    Browser,
    Computer,
    Filesystem,
    Terminal,
    Development,
    Network,
    Memory,
    System,
}

impl Category {
    pub const ALL: [Self; 9] = [
        Self::Observation,
        Self::Browser,
        Self::Computer,
        Self::Filesystem,
        Self::Terminal,
        Self::Development,
        Self::Network,
        Self::Memory,
        Self::System,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Observation => "OBSERVATION",
            Self::Browser => "BROWSER",
            Self::Computer => "COMPUTER",
            Self::Filesystem => "FILESYSTEM",
            Self::Terminal => "TERMINAL",
            Self::Development => "DEVELOPMENT",
            Self::Network => "NETWORK",
            Self::Memory => "MEMORY",
            Self::System => "SYSTEM",
        }
    }
}

/// How a call is run: at once, one after the other, and for how long.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Low,
    Medium,
    High,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum External {
    #[default]
    None,
    /// Sends something out to get an answer.
    Query,
    /// Changes something outside the PC.
    Change,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    String,
    Number,
    Boolean,
    Object,
    Array,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Number => "number",
            Self::Boolean => "boolean",
            Self::Object => "object",
            Self::Array => "array",
        }
    }

    /// As JavaScript names it: nothing is an object.
    fn of(value: &Value) -> Self {
        match value {
            Value::String(_) => Self::String,
            Value::Number(_) => Self::Number,
            Value::Bool(_) => Self::Boolean,
            Value::Array(_) => Self::Array,
            Value::Object(_) | Value::Null => Self::Object,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub description: String,
    #[serde(default)]
    pub required: bool,
    #[serde(rename = "enum")]
    pub choices: Option<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub name: String,
    pub risk: u8,
    #[serde(default, deserialize_with = "undo")]
    pub reversible: Option<Undo>,
    /// Shown to the owner in a question.
    pub effect: Option<String>,
}

/// What it gives back.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub format: String,
    pub description: String,
}

/// When a call that failed is tried again, if not by the usual rule.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Retry {
    pub max_retries: Option<u32>,
    pub base_delay_ms: Option<u64>,
    pub skip_retry_on_timeout: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Requirement {
    Windows,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct About {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub inputs: Vec<Input>,
    pub level: Level,
    /// The session level it always needs.
    #[serde(default)]
    pub floor: u8,
    /// It may ask the owner while it runs; that time is not the tool's.
    #[serde(default)]
    pub asks_owner: bool,
    /// The same call within half a minute gets the same answer.
    #[serde(default)]
    pub cacheable: bool,
    #[serde(default)]
    pub fallbacks: Vec<String>,
    /// What another tool calls an argument of this one.
    #[serde(default)]
    pub fallback_args: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    pub retry: Retry,
    pub category: Category,
    /// With actions: the highest of them.
    pub risk: u8,
    #[serde(deserialize_with = "undo_always")]
    pub reversible: Undo,
    #[serde(default)]
    pub external: External,
    pub effect: String,
    pub output: Output,
    pub actions: Option<Vec<Action>>,
    #[serde(default)]
    pub requires: Vec<Requirement>,
    /// It changes something, and nothing can look at it afterwards: why.
    pub uncheckable: Option<String>,
}

fn undo_always<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Undo, D::Error> {
    match String::deserialize(from)?.as_str() {
        "yes" => Ok(Undo::Yes),
        "partial" => Ok(Undo::Partial),
        "no" => Ok(Undo::No),
        other => Err(serde::de::Error::custom(format!("not a word for undoing: {other}"))),
    }
}

fn undo<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Undo>, D::Error> {
    undo_always(from).map(Some)
}

/// The tools JARVIS has, in the order in which they are offered.
///
/// # Errors
/// The list is not as it must be. A test makes sure that it is.
pub fn catalogue() -> Result<Vec<About>, serde_json::Error> {
    serde_json::from_str(include_str!("../tools.json"))
}

impl About {
    fn action(&self, args: &Args) -> Option<&Action> {
        let wanted = args.get("action").and_then(Value::as_str)?.to_lowercase();
        self.actions.as_ref()?.iter().find(|action| action.name == wanted)
    }

    /// The risk of one call. An action nobody knows has the tool's highest.
    pub fn risk_of(&self, args: &Args) -> u8 {
        let risk = self.action(args).map_or(self.risk, |action| action.risk);
        if self.external == External::Change {
            risk.max(2)
        } else {
            risk
        }
    }

    /// The highest risk of all its actions.
    pub fn highest_risk(&self) -> u8 {
        let actions = self.actions.iter().flatten().map(|action| action.risk);
        let risk = actions.chain([self.risk]).max().unwrap_or(4);
        if self.external == External::Change {
            risk.max(2)
        } else {
            risk
        }
    }

    /// From the least to the most, for the list of what JARVIS can do.
    pub fn risks(&self) -> (u8, u8) {
        let risks = || self.actions.iter().flatten().map(|action| action.risk);
        (risks().min().unwrap_or(self.risk), risks().max().unwrap_or(self.risk))
    }

    pub fn effect_of(&self, args: &Args) -> &str {
        self.action(args)
            .and_then(|action| action.effect.as_deref())
            .unwrap_or(&self.effect)
    }

    pub fn undo_of(&self, args: &Args) -> Undo {
        self.action(args)
            .and_then(|action| action.reversible)
            .unwrap_or(self.reversible)
    }

    /// A call that only reads or asks can be done twice.
    pub fn may_repeat(&self, args: &Args) -> bool {
        let risk = self.risk_of(args);
        risk == 0 || (self.external == External::Query && risk <= 1)
    }

    /// The call does more than look (`core/actionHonesty.ts`).
    pub fn acts(&self, args: &Args) -> bool {
        let asks = self.category == Category::Network && self.external == External::Query && self.actions.is_none();
        let looks = asks || self.risk_of(args) == 0;
        !looks || jarvis_core::honesty::runs_a_command(&self.name, args)
    }

    /// Why it cannot run on this PC.
    pub fn missing(&self, windows: bool) -> Option<String> {
        (self.requires.contains(&Requirement::Windows) && !windows)
            .then(|| format!("{} needs Windows, and this computer is not running Windows", self.name))
    }

    /// What is wrong with the arguments.
    pub fn wrong(&self, args: &Args) -> Option<String> {
        for input in &self.inputs {
            let name = &input.name;
            let Some(value) = args.get(name) else {
                if input.required {
                    return Some(format!("Missing required argument: \"{name}\""));
                }
                continue;
            };
            let kind = Kind::of(value);
            if kind != input.kind {
                return Some(format!(
                    "Argument \"{name}\" expects type \"{}\" but got \"{}\"",
                    input.kind.name(),
                    kind.name()
                ));
            }
            if let (Some(choices), Value::String(value)) = (&input.choices, value) {
                let value = value.to_lowercase();
                if !choices.iter().any(|choice| choice.to_lowercase() == value) {
                    return Some(format!("Argument \"{name}\" must be one of: {}", choices.join(", ")));
                }
            }
        }
        None
    }

    /// As a model sees it.
    pub fn offered(&self) -> Value {
        let properties = self.inputs.iter().map(|input| {
            let mut about = json!({"type": input.kind.name(), "description": input.description});
            if let Some(choices) = &input.choices {
                about["enum"] = json!(choices);
            }
            (input.name.clone(), about)
        });
        let required: Vec<&str> = self
            .inputs
            .iter()
            .filter(|input| input.required)
            .map(|input| input.name.as_str())
            .collect();
        json!({"type": "function", "function": {
            "name": self.name,
            "description": self.description,
            "parameters": {"type": "object", "properties": properties.collect::<Map<_, _>>(), "required": required},
        }})
    }

    pub fn facts(&self) -> plan::Facts {
        plan::Facts {
            risk: match self.level {
                Level::Low => plan::Risk::Low,
                Level::Medium => plan::Risk::Medium,
                Level::High => plan::Risk::High,
            },
            needs: self
                .inputs
                .iter()
                .filter(|input| input.required)
                .map(|input| input.name.clone())
                .collect(),
            instead: self.fallbacks.clone(),
        }
    }
}
