//! The tools as a request sees them: what each came to, and the one way in.
//! The list itself, and how a call is let through, are in `jarvis-tools`.

use jarvis_base::stop::Stop;
use jarvis_guard::Who;
use jarvis_models::talk::Later;
use serde::Serialize;
use serde_json::Value;

use crate::plan::{Args, Check, Tools};

/// What a look at the effect of a call showed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Look {
    Verified(String),
    Failed(String),
    /// Nobody can tell.
    Unverifiable(String),
}

/// What became of a call.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub success: bool,
    pub output: String,
    /// The kind of failure, in a word or in its own words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The one that ran.
    pub tool: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attempt_number: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_fallback: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub from_cache: bool,
    #[serde(skip)]
    pub look: Option<Look>,
    /// What the tool said, when the look afterwards says otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
}

impl Outcome {
    pub fn no(tool: &str, error: impl Into<String>, output: impl Into<String>) -> Self {
        Self {
            tool: tool.to_owned(),
            error: Some(error.into()),
            output: output.into(),
            ..Self::default()
        }
    }

    pub fn code(&self) -> &str {
        self.error.as_deref().unwrap_or_default()
    }

    /// What was looked at, as a step keeps it.
    pub fn check(&self) -> Option<Check> {
        let (verified, evidence) = match self.look.as_ref()? {
            Look::Verified(evidence) => (true, evidence),
            Look::Failed(evidence) | Look::Unverifiable(evidence) => (false, evidence),
        };
        Some(Check {
            verified,
            evidence: evidence.clone(),
        })
    }

    pub fn evidence(&self) -> Option<&str> {
        match self.look.as_ref()? {
            Look::Verified(evidence) | Look::Failed(evidence) | Look::Unverifiable(evidence) => Some(evidence),
        }
    }

    /// The answer of a good call, as data.
    pub fn answer(&self) -> Option<Value> {
        self.success.then(|| data(&self.output)).flatten()
    }

    /// A text in the answer, whether the call went well or not.
    pub fn field(&self, name: &str) -> Option<String> {
        data(&self.output)?.get(name)?.as_str().map(str::to_owned)
    }
}

/// `None` for what is no data.
pub fn data(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok()
}

/// The registry, seen from the thinking part.
pub trait Toolbox: Tools {
    /// It exists, and can run on this PC.
    fn can(&self, tool: &str) -> bool;
    /// As a model sees them.
    fn offered(&self, tools: &[&str]) -> Vec<Value>;
    /// Which tools there are besides those that are offered.
    fn overview(&self) -> String;
    /// The call changes something or runs a command.
    fn acts(&self, tool: &str, args: &Args) -> bool;
    /// All of a call: the guard, the run, the look afterwards.
    fn execute<'a>(&'a self, tool: &'a str, args: &'a Args, who: &'a Who, stop: &'a Stop) -> Later<'a, Outcome>;
}
