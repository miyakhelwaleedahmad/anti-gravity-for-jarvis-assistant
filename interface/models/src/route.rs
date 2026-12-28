//! Which model does which kind of work (`bridge/modelCategories.ts`), by the
//! owner's settings:
//!
//! - `JARVIS_MODEL_<CATEGORY>=<model>` or `=<provider>:<model>`, and
//!   `…_TIMEOUT_MS`, `…_MAX_TOKENS`
//! - `JARVIS_MODEL_AGENT_<ROLE>=…` for one specialist
//!
//! A model the owner chose for writing or checking code is never replaced by
//! another one: its failure is an error.

use std::time::Duration;

use jarvis_base::settings::Settings;
use jarvis_base::{found, hits, replaced};
use serde::{Deserialize, Serialize};

use crate::providers::Providers;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// A short decision.
    Intent,
    /// What JARVIS says.
    Conversation,
    /// Plans, tools, agents.
    Planning,
    /// Why something failed.
    RepairPlan,
    Coding,
    /// Checking a repair, or whether a goal is reached.
    Review,
}

impl Category {
    pub const ALL: [Self; 6] = [
        Self::Intent,
        Self::Conversation,
        Self::Planning,
        Self::RepairPlan,
        Self::Coding,
        Self::Review,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Intent => "intent",
            Self::Conversation => "conversation",
            Self::Planning => "planning",
            Self::RepairPlan => "repair_plan",
            Self::Coding => "coding",
            Self::Review => "review",
        }
    }

    /// The fast model?, the time and the length of a reply, when nothing is set.
    fn usual(self) -> (bool, u64, u64) {
        match self {
            Self::Intent => (true, 3_000, 256),
            Self::Conversation => (true, 30_000, 1_024),
            Self::Planning => (false, 60_000, 4_096),
            Self::RepairPlan => (false, 120_000, 8_000),
            Self::Coding => (false, 300_000, 16_000),
            Self::Review => (false, 120_000, 4_000),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Default,
    Config,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Route {
    pub category: Category,
    /// "default": the first provider, and the others when it fails.
    pub provider: String,
    pub model: String,
    pub source: Source,
    /// The setting that decided.
    pub key: String,
    pub timeout_ms: u64,
    pub max_tokens: u64,
    /// Set by the owner. Only then do the two hold for an ordinary call.
    pub explicit_timeout: bool,
    pub explicit_max_tokens: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_role: Option<String>,
    /// Exactly this model: a failure is an error.
    pub strict: bool,
    /// For checking: whether it is another model than the one that writes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub independent: Option<bool>,
}

impl Route {
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms)
    }

    pub fn is_default(&self) -> bool {
        self.provider == "default"
    }
}

pub const CODING: &str = "coding_agent";
pub const CHECKING: &str = "qa_agent";

/// The setting for one specialist's own model.
pub fn agent_key(role: &str) -> String {
    format!(
        "JARVIS_MODEL_AGENT_{}",
        replaced!(&role.to_uppercase(), "[^A-Z0-9]+", "g", "_")
    )
}

/// Where the settings and the providers meet.
#[derive(Clone, Copy)]
pub struct Routes<'a> {
    pub settings: &'a Settings,
    pub providers: &'a Providers,
}

/// A provider and a model, as they are compared.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Target {
    pub provider: String,
    pub model: String,
}

/// Whether what one model writes is checked by another one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Independence {
    pub coding: Route,
    pub qa: Route,
    pub coding_target: Target,
    pub qa_target: Target,
    pub independent: bool,
    pub reason: String,
}

impl Routes<'_> {
    /// Where a call goes. The specialist's own setting comes before the category's.
    pub fn of(&self, category: Category, agent: Option<&str>) -> Route {
        let (fast, usual_ms, usual_tokens) = category.usual();
        let own_key = agent.map(agent_key).filter(|key| self.settings.text(key).is_some());
        let by_agent = own_key.is_some();
        let key = own_key.unwrap_or_else(|| format!("JARVIS_MODEL_{}", category.name().to_uppercase()));
        let set = self.settings.text(&key);
        let mut provider = "default".to_owned();
        let mut model = if fast {
            &self.providers.fast
        } else {
            &self.providers.brain
        }
        .clone();
        if let Some(set) = set {
            match found!("^([a-z][a-z0-9_-]*):(.+)$", set).filter(|hit| hit.text(1) != "models") {
                Some(hit) => (provider, model) = (hit.text(1).to_owned(), hit.text(2).trim().to_owned()),
                None if set == "anthropic" => (provider, model) = (set.to_owned(), "claude-opus-5-5".to_owned()),
                None => model = set.to_owned(),
            }
        }
        let timeout_ms = self.settings.whole(&format!("{key}_TIMEOUT_MS"), 0, 1_000, 30 * 60_000);
        let max_tokens = self.settings.whole(&format!("{key}_MAX_TOKENS"), 0, 16, 128_000);
        let mut route = Route {
            category,
            provider,
            model,
            source: if set.is_some() { Source::Config } else { Source::Default },
            key,
            timeout_ms: if timeout_ms > 0 { timeout_ms } else { usual_ms },
            max_tokens: if max_tokens > 0 { max_tokens } else { usual_tokens },
            explicit_timeout: timeout_ms > 0,
            explicit_max_tokens: max_tokens > 0,
            agent_role: agent.filter(|_| by_agent).map(str::to_owned),
            strict: set.is_some()
                && (matches!(category, Category::Coding | Category::Review)
                    || (by_agent && matches!(agent, Some(CODING | CHECKING)))),
            independent: None,
        };
        if category == Category::Review {
            let coding = self.of(Category::Coding, None);
            let mut independent = coding.provider != route.provider || coding.model != route.model;
            // Not set: the fast model checks, when that is another one than the writer's.
            if set.is_none() && !independent && self.providers.fast != coding.model {
                route.model.clone_from(&self.providers.fast);
                independent = true;
            }
            route.independent = Some(independent);
        }
        route
    }

    /// The model a helper takes over from the specialist it works for: only one
    /// the owner chose for writing or checking code.
    pub fn inherited(&self, category: Category, parent: Option<&str>) -> Option<Route> {
        let route = self.of(category, Some(parent?));
        (route.strict && route.agent_role.as_deref() == parent).then_some(route)
    }

    /// How long a background call may wait for the owner's talk before it fails.
    pub fn longest_wait(&self) -> Option<Duration> {
        let ms = self.settings.whole("JARVIS_MODEL_QUEUE_WAIT_MS", 0, 1, 30 * 60_000);
        (ms > 0).then(|| Duration::from_millis(ms))
    }

    /// The model the backup always sends.
    pub fn backup_model(&self) -> &str {
        self.settings.raw("JARVIS_FALLBACK_MODEL").unwrap_or("gpt-4o-mini")
    }

    /// What a route really reaches.
    pub fn target(&self, provider: &str, model: &str) -> Target {
        let provider = if provider == "default" {
            self.providers.first()
        } else {
            provider
        };
        let model = match provider {
            "openai" => self.backup_model().to_owned(),
            "anthropic" => self.providers.model_for(provider, Some(model)).unwrap_or_default(),
            _ => model.to_owned(),
        };
        Target {
            provider: provider.to_owned(),
            model: model.trim().to_lowercase(),
        }
    }

    /// Whether checking must be done by another model: when the owner says so,
    /// or else when they gave the checking specialist a model of its own.
    pub fn checking_must_differ(&self) -> bool {
        match self
            .settings
            .text("JARVIS_QA_REQUIRE_INDEPENDENT")
            .unwrap_or("")
            .to_lowercase()
            .as_str()
        {
            "true" | "1" | "yes" | "on" => true,
            "false" | "0" | "no" | "off" => false,
            _ => self.of(Category::Planning, Some(CHECKING)).agent_role.is_some(),
        }
    }

    /// Whether the specialists for writing and for checking code use different
    /// models, by the settings alone.
    pub fn independence(&self) -> Independence {
        let [coding, qa] = [CODING, CHECKING].map(|role| self.of(Category::Planning, Some(role)));
        // Without a setting an agent sends its own usual model, not the planning one.
        let agent_model = self.settings.text("JARVIS_AGENT_MODEL").unwrap_or(&self.providers.fast);
        let target = |route: &Route| {
            let model = if route.source == Source::Default {
                agent_model
            } else {
                &route.model
            };
            self.target(&route.provider, model)
        };
        let (coding_target, qa_target) = (target(&coding), target(&qa));
        let same = self.maybe_same(&coding_target, &qa_target);
        let reason = match &same {
            Some(why) => format!("not independent: {why}"),
            None => format!(
                "independent: coding uses {} {}, QA uses {} {}",
                coding_target.provider, coding_target.model, qa_target.provider, qa_target.model
            ),
        };
        Independence {
            coding,
            qa,
            coding_target,
            qa_target,
            independent: same.is_none(),
            reason,
        }
    }

    /// Why two targets do not count as different models. A provider may answer
    /// with another of its models, and nobody would see it.
    fn maybe_same(&self, a: &Target, b: &Target) -> Option<String> {
        if a == b {
            return Some(format!("both use {} {}", a.provider, a.model));
        }
        if a.model == b.model {
            return Some(format!(
                "both may use the model {} ({}, {})",
                a.model, a.provider, b.provider
            ));
        }
        let key = plain_name(&a.model);
        if key == plain_name(&b.model) {
            return Some(format!(
                "{} {} and {} {} are the same model ({key})",
                a.provider, a.model, b.provider, b.model
            ));
        }
        if let Some(t) = [a, b].into_iter().find(|t| changes_over_time(&t.model)) {
            return Some(format!(
                "{} {} is a floating alias; which model it names is not known",
                t.provider, t.model
            ));
        }
        if a.provider != b.provider {
            None
        } else if a.provider == "anthropic" {
            Some("both use Claude, whose server-side fallbacks may answer with another Claude model".into())
        } else if matches!(a.provider.as_str(), "gemini" | "groq") {
            Some(format!(
                "both use {}, whose client may move either model to its fast model {} on a rate limit",
                a.provider, self.providers.fast
            ))
        } else {
            None
        }
    }
}

/// One name for a model that has several: without the seller, the date, the
/// version and the variant. More names under one only make more pairs "the same".
pub fn plain_name(model: &str) -> String {
    let mut name = replaced!(&model.trim().to_lowercase(), "^models/", "", "");
    name = name.rsplit('/').next().unwrap_or_default().to_owned();
    name = replaced!(&name, ":[^:]*$", "", "");
    name = replaced!(&name, r"^(?:[a-z][a-z-]*\.)+", "", "");
    name = replaced!(&name, r"(\d)\.(?=\d)", "g", "$1-");
    loop {
        let before = name.clone();
        name = replaced!(&name, r"(?:@|-)\d{8}$", "", "");
        name = replaced!(&name, r"-\d{4}-\d{2}-\d{2}$", "", "");
        name = replaced!(&name, r"-\d{3}$", "", "");
        name = replaced!(&name, r"(?<=\d)-v\d+$", "", "");
        if name == before {
            return name;
        }
    }
}

/// "gemini-flash-latest": which model answers is not known.
pub fn changes_over_time(model: &str) -> bool {
    hits!(r"(?:^|[-_.:@/])latest$", "i", model.trim()) || hits!(r"(?:^|[-_.])latest$", "i", &plain_name(model))
}

/// A model's name as it is compared with what a provider reports.
pub(crate) fn bare(model: &str) -> String {
    replaced!(&model.trim().to_lowercase(), "^models/", "", "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_model_under_many_names() {
        for (model, plain, changes) in [
            ("us.anthropic.claude-opus-5-5-20261101-v1:0", "claude-opus-5-5", false),
            ("models/Gemini-3.5-flash-001", "gemini-3-5-flash", false),
            ("openai/gpt-5.5@20261101", "gpt-5-5", false),
            ("x-2026-11-01-001", "x", false),
            ("qwen/qwen3.8-27b:free", "qwen3-8-27b", false),
            ("llama3:latest", "llama3", true),
            ("gemini-flash-latest", "gemini-flash-latest", true),
            ("a/b-latest:free", "b-latest", true),
            ("claude-opus-5-5", "claude-opus-5-5", false),
        ] {
            assert_eq!(
                (plain_name(model).as_str(), changes_over_time(model)),
                (plain, changes),
                "{model}"
            );
        }
    }
}
