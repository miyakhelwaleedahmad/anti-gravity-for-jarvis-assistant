//! Why a model did not answer (`bridge/llmStatus.ts`). The kind decides what
//! happens next: ask again, ask another model, or tell the owner.

use std::fmt;

use jarvis_base::hits;
use jarvis_base::secrets::redact;
use jarvis_base::text::first;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// The key is refused.
    Auth,
    /// Too many requests, or no quota left.
    RateLimit,
    Timeout,
    Network,
    Server,
    /// The model is not offered.
    Model,
    BadRequest,
    /// An answer without anything usable in it.
    BadResponse,
    /// Another model answered than the one that must, or nobody says which.
    OtherModel,
    /// The owner or the end of JARVIS stopped it. No failure of the provider.
    Aborted,
    Unknown,
}

impl Why {
    /// About this model or this request: the same provider may still answer
    /// with another model. Everything else is about the provider.
    pub fn is_about_the_model(self) -> bool {
        matches!(
            self,
            Self::Model | Self::BadRequest | Self::BadResponse | Self::OtherModel
        )
    }
}

/// Which rule of the router ended a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// A model the owner chose for this work failed, and no other may answer.
    Strict,
    /// A background call waited too long for the owner's talk and was not sent.
    WaitedTooLong,
    /// The time limit the owner set for this kind of work.
    TimeLimit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelFault {
    pub why: Why,
    /// What the server answered.
    pub status: Option<u16>,
    pub rule: Option<Rule>,
    message: String,
}

impl ModelFault {
    /// A failure told apart by its status first and its words second.
    pub fn new(status: Option<u16>, message: impl AsRef<str>) -> Self {
        let message = message.as_ref();
        Self {
            why: classify(status, message),
            status,
            rule: None,
            message: redact(message),
        }
    }

    pub fn of(why: Why, message: impl AsRef<str>) -> Self {
        Self {
            why,
            status: None,
            rule: None,
            message: redact(message.as_ref()),
        }
    }

    #[must_use]
    pub fn by(self, rule: Rule) -> Self {
        Self {
            rule: Some(rule),
            ..self
        }
    }

    /// The same failure in other words.
    #[must_use]
    pub fn told(self, message: impl AsRef<str>) -> Self {
        Self {
            message: redact(message.as_ref()),
            ..self
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    /// For the log, the status line and the usage record.
    pub fn short(&self, most: usize) -> &str {
        first(&self.message, most)
    }
}

impl fmt::Display for ModelFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ModelFault {}

impl From<ModelFault> for jarvis_base::fault::Fault {
    fn from(fault: ModelFault) -> Self {
        use jarvis_base::fault::Kind;
        let kind = match fault.why {
            Why::Aborted => Kind::Stopped,
            Why::Timeout => Kind::TooSlow,
            Why::RateLimit | Why::Network | Why::Server | Why::Unknown => Kind::Unreachable,
            Why::Auth | Why::BadRequest => Kind::Wrong,
            Why::Model => Kind::Missing,
            Why::BadResponse | Why::OtherModel => Kind::Broken,
        };
        Self::new(kind, fault.message)
    }
}

fn classify(status: Option<u16>, message: &str) -> Why {
    match status {
        Some(401 | 403) => return Why::Auth,
        Some(429) => return Why::RateLimit,
        Some(404) => return Why::Model,
        Some(500..) => return Why::Server,
        // Gemini answers 400 "API key not valid" to a wrong key.
        Some(400) if hits!(r"api[ _-]?key", "i", message) => return Why::Auth,
        Some(400..) => return Why::BadRequest,
        _ => {}
    }
    if hits!("does not offer the model", "i", message) {
        Why::Model
    } else if hits!(r"rate-limited|circuit broken|\b429\b", "i", message) {
        Why::RateLimit
    } else if hits!(r"LLM_TIMEOUT|timed? ?out|did not answer", "i", message) {
        Why::Timeout
    } else if hits!("LLM_ABORTED|aborted", "i", message) {
        Why::Aborted
    } else if hits!(
        "ECONNREFUSED|ENOTFOUND|EAI_AGAIN|ECONNRESET|ETIMEDOUT|fetch failed|getaddrinfo|socket hang up|certificate",
        "i",
        message
    ) {
        Why::Network
    } else if hits!(
        "no choices|empty content|max_tokens budget|Unexpected token|JSON",
        "i",
        message
    ) {
        Why::BadResponse
    } else {
        Why::Unknown
    }
}
