//! How much the specialists may do (`core/agents/config.ts`). Each number can be
//! set in `.env`; the usual ones suit a slow PC and a model that may be asked
//! only a few times a minute.

use std::time::Duration;

use jarvis_base::numbers::number;
use jarvis_base::settings::Settings;
use serde::{Deserialize, Serialize};

/// What a task may spend, or has spent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spent {
    pub llm_calls: u64,
    pub tool_calls: u64,
    /// As the model counts them. A call without a count costs none.
    pub tokens: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Purse {
    LlmCalls,
    ToolCalls,
    Tokens,
}

impl Purse {
    pub const ALL: [Self; 3] = [Self::LlmCalls, Self::ToolCalls, Self::Tokens];

    pub fn name(self) -> &'static str {
        match self {
            Self::LlmCalls => "llmCalls",
            Self::ToolCalls => "toolCalls",
            Self::Tokens => "tokens",
        }
    }
}

impl Spent {
    pub fn of(&self, purse: Purse) -> u64 {
        match purse {
            Purse::LlmCalls => self.llm_calls,
            Purse::ToolCalls => self.tool_calls,
            Purse::Tokens => self.tokens,
        }
    }

    pub fn of_mut(&mut self, purse: Purse) -> &mut u64 {
        match purse {
            Purse::LlmCalls => &mut self.llm_calls,
            Purse::ToolCalls => &mut self.tool_calls,
            Purse::Tokens => &mut self.tokens,
        }
    }

    /// The smaller of each.
    #[must_use]
    pub fn least(mut self, other: &Self) -> Self {
        for purse in Purse::ALL {
            *self.of_mut(purse) = self.of(purse).min(other.of(purse));
        }
        self
    }
}

/// Depth counts from JARVIS, who is 0. A specialist is 1, its helpers are 2.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    /// Who is this deep gets no helpers.
    pub max_depth: usize,
    /// Helpers of one agent at once.
    pub max_children_per_agent: usize,
    /// Helpers there are at once, for all tasks.
    pub max_active_agents: usize,
    /// Agents that work at once. One that waits for its helpers does not count.
    pub max_concurrent_agents: usize,
    /// Questions to the models at once.
    pub max_concurrent_llm_calls: usize,
    pub max_task_depth: usize,
    /// A whole task of the owner, from its start to its answer.
    max_root_lifetime_ms: u64,
    /// A helper's task when nobody says how long.
    default_task_timeout_ms: u64,
    /// Who works and does nothing for so long is stopped.
    idle_timeout_ms: u64,
    /// How often a helper that failed is replaced.
    pub max_retries: usize,
    /// Tasks of the owner at once.
    pub max_root_tasks: usize,
    /// For a whole task of the owner. Helpers get parts of it.
    pub root_budget: Spent,
}

impl Limits {
    /// What the settings say, and what was wrong with them.
    pub fn of(settings: &Settings) -> (Self, Vec<String>) {
        let mut warnings = Vec::new();
        let mut read = |name: &str, usual: u64, least: u64, most: u64| {
            let Some(set) = settings.raw(name).map(str::trim).filter(|set| !set.is_empty()) else {
                return usual;
            };
            let n = number(set);
            if n.fract() != 0.0 || !n.is_finite() {
                warnings.push(format!("{name}=\"{set}\" is not a whole number; using {usual}."));
                return usual;
            }
            #[allow(
                clippy::cast_precision_loss,
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss
            )]
            let held = n.clamp(least as f64, most as f64) as u64;
            #[allow(clippy::cast_precision_loss)]
            if (held as f64 - n).abs() > 0.0 {
                warnings.push(format!("{name}={n} is outside {least}–{most}; using {held}."));
            }
            held
        };
        #[allow(clippy::cast_possible_truncation)]
        let mut few = |name: &str, usual, least, most| read(name, usual, least, most) as usize;
        let limits = Self {
            max_depth: few("JARVIS_AGENT_MAX_DEPTH", 4, 1, 8),
            max_children_per_agent: few("JARVIS_AGENT_MAX_CHILDREN", 5, 1, 20),
            max_active_agents: few("JARVIS_AGENT_MAX_ACTIVE", 20, 1, 200),
            max_concurrent_agents: few("JARVIS_AGENT_MAX_CONCURRENT", 4, 1, 32),
            max_concurrent_llm_calls: few("JARVIS_AGENT_LLM_CONCURRENCY", 2, 1, 16),
            max_task_depth: few("JARVIS_AGENT_MAX_TASK_DEPTH", 6, 1, 12),
            max_root_lifetime_ms: read("JARVIS_AGENT_MAX_LIFETIME_MS", 600_000, 1_000, 3_600_000),
            default_task_timeout_ms: read("JARVIS_AGENT_TASK_TIMEOUT_MS", 300_000, 500, 3_600_000),
            idle_timeout_ms: read("JARVIS_AGENT_IDLE_TIMEOUT_MS", 120_000, 200, 3_600_000),
            max_retries: 0,
            max_root_tasks: 0,
            root_budget: Spent::default(),
        };
        #[allow(clippy::cast_possible_truncation)]
        let limits = Self {
            max_retries: read("JARVIS_AGENT_MAX_RETRIES", 1, 0, 5) as usize,
            max_root_tasks: read("JARVIS_AGENT_MAX_ROOT_TASKS", 3, 1, 20) as usize,
            root_budget: Spent {
                llm_calls: read("JARVIS_AGENT_BUDGET_LLM_CALLS", 40, 0, 10_000),
                tool_calls: read("JARVIS_AGENT_BUDGET_TOOL_CALLS", 120, 0, 100_000),
                tokens: read("JARVIS_AGENT_BUDGET_TOKENS", 400_000, 0, 100_000_000),
            },
            ..limits
        };
        (limits, warnings)
    }

    pub fn lifetime(&self) -> Duration {
        Duration::from_millis(self.max_root_lifetime_ms)
    }

    pub fn for_a_task(&self) -> Duration {
        Duration::from_millis(self.default_task_timeout_ms)
    }

    pub fn idle(&self) -> Duration {
        Duration::from_millis(self.idle_timeout_ms)
    }
}
