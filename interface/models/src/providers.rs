//! Which providers there are and with which models, from the settings
//! (`config/llmconfig.ts`, `config/llmTiming.ts`).

use std::time::Duration;

use jarvis_base::numbers::{number, trim};
use jarvis_base::secrets::Secret;
use jarvis_base::settings::Settings;
use jarvis_base::{hits, replaced};

/// Tries for one request.
pub const TRIES: u32 = 3;

/// The two that speak the same language and are served by one client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Main {
    Gemini,
    Groq,
}

impl Main {
    pub fn name(self) -> &'static str {
        match self {
            Self::Gemini => "gemini",
            Self::Groq => "groq",
        }
    }

    /// As it is shown.
    pub fn title(self) -> &'static str {
        match self {
            Self::Gemini => "Gemini",
            Self::Groq => "Groq",
        }
    }

    fn key_name(self) -> &'static str {
        match self {
            Self::Gemini => "GEMINI_API_KEY",
            Self::Groq => "GROQ_API_KEY",
        }
    }
}

/// Claude's models, when Claude is asked first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaudeModels {
    pub brain: String,
    pub fast: String,
}

#[derive(Clone, Debug)]
pub struct Providers {
    /// Set: Claude is asked first, and `main` is its backup.
    pub claude: Option<ClaudeModels>,
    pub main: Main,
    pub key: Secret,
    pub address: String,
    pub brain: String,
    pub fast: String,
    /// How long the model may think before it answers; `None`: not sent.
    pub effort: Option<String>,
    /// What the owner should know about the settings, for the start.
    pub notes: Vec<String>,
}

/// A value left as in `.env.example` ("your_api_key_here") is no key.
fn is_example(value: &str) -> bool {
    hits!("^your[_-]|_here$", "i", value) || value.ends_with("...")
}

fn without_slashes(url: &str) -> String {
    replaced!(trim(url), "/+$", "", "")
}

impl Providers {
    pub fn of(settings: &Settings) -> Self {
        const EFFORTS: [&str; 5] = ["none", "minimal", "low", "medium", "high"];
        let key = |name: &str| {
            settings
                .text(name)
                .filter(|key| !is_example(key))
                .map_or_else(String::new, str::to_owned)
        };
        let (groq, gemini) = (key("GROQ_API_KEY"), key("GEMINI_API_KEY"));
        let mut notes = Vec::new();

        let wanted = settings.text("JARVIS_LLM_PROVIDER").unwrap_or("").to_lowercase();
        let main = match wanted.as_str() {
            "groq" => Main::Groq,
            "gemini" => Main::Gemini,
            _ => {
                if !matches!(wanted.as_str(), "" | "anthropic") {
                    notes.push(format!(
                        "JARVIS_LLM_PROVIDER=\"{wanted}\" is not anthropic, groq or gemini; choosing from the keys instead."
                    ));
                }
                if !groq.is_empty() && !gemini.is_empty() {
                    notes.push(
                        "GROQ_API_KEY and GEMINI_API_KEY are both set; using Groq. Set JARVIS_LLM_PROVIDER=gemini to use Gemini."
                            .into(),
                    );
                }
                if groq.is_empty() && !gemini.is_empty() {
                    Main::Gemini
                } else {
                    Main::Groq
                }
            }
        };
        let of_main = |gemini: &'static str, groq: &'static str| if main == Main::Gemini { gemini } else { groq };

        let given = settings
            .text(of_main("GEMINI_API_URL", "GROQ_API_URL"))
            .unwrap_or(of_main(
                "https://generativelanguage.googleapis.com/v1beta/openai",
                "https://api.groq.com/openai/v1",
            ));
        let mut address = without_slashes(given);
        // Google's pages show the address without the part that speaks this language.
        if main == Main::Gemini && hits!(r"/v1(beta)?$", &address) {
            address.push_str("/openai");
            notes.push(format!(
                "GEMINI_API_URL extended to its OpenAI-compatible path: {address}"
            ));
        }

        // Gemini thinks before it answers, and that is paid out of the reply's
        // limit: a sentence was cut off in a word. "minimal" ends it.
        let effort = settings
            .text("JARVIS_LLM_REASONING_EFFORT")
            .unwrap_or("")
            .to_lowercase();
        let usual = (main == Main::Gemini).then(|| "minimal".to_owned());
        let effort = match effort.as_str() {
            "" => usual,
            "off" => None,
            known if EFFORTS.contains(&known) => Some(effort),
            _ => {
                notes.push(format!(
                    "JARVIS_LLM_REASONING_EFFORT=\"{effort}\" is not one of {} or off; ignored.",
                    EFFORTS.join(", ")
                ));
                usual
            }
        };

        let main_key = if main == Main::Gemini { gemini } else { groq };
        let claude = if wanted == "anthropic" {
            if key("ANTHROPIC_API_KEY").is_empty() {
                notes.push(format!(
                    "JARVIS_LLM_PROVIDER=anthropic but ANTHROPIC_API_KEY is empty; using {}.",
                    main.name()
                ));
                None
            } else {
                if main_key.is_empty() {
                    notes.push(format!(
                        "No {}: Claude has no fallback when a request fails.",
                        main.key_name()
                    ));
                }
                let model = |name, usual: &str| settings.text(name).unwrap_or(usual).to_owned();
                Some(ClaudeModels {
                    brain: model("JARVIS_ANTHROPIC_BRAIN_MODEL", "claude-opus-5-5"),
                    fast: model("JARVIS_ANTHROPIC_FAST_MODEL", "claude-haiku-5-5"),
                })
            }
        } else {
            None
        };

        let model = |name, usual: &str| settings.text(name).unwrap_or(usual).to_owned();
        Self {
            claude,
            main,
            key: Secret::new(main_key),
            address,
            brain: model("JARVIS_BRAIN_MODEL", of_main("gemini-3.5-flash", "qwen-2.5-32b")),
            fast: model(
                "JARVIS_FAST_MODEL",
                of_main("gemini-3.5-flash-lite", "llama-3.1-8b-instant"),
            ),
            effort,
            notes,
        }
    }

    /// The name of the provider that is asked first.
    pub fn first(&self) -> &'static str {
        if self.claude.is_some() {
            "anthropic"
        } else {
            self.main.name()
        }
    }

    /// The model to send to `provider`. With Claude first, "the brain" and "the
    /// fast one" become Claude's, and go back to the other's when that answers.
    pub fn model_for(&self, provider: &str, model: Option<&str>) -> Option<String> {
        let Some(claude) = &self.claude else {
            return model.map(str::to_owned);
        };
        let is_claude = model.is_some_and(|m| hits!("^claude", "i", m));
        let chosen = match (provider == "anthropic", is_claude) {
            (true, true) | (false, false) => return model.map(str::to_owned),
            (true, false) if model == Some(&self.fast) => &claude.fast,
            (true, false) => &claude.brain,
            (false, true) if model == Some(&claude.fast) => &self.fast,
            (false, true) => &self.brain,
        };
        Some(chosen.clone())
    }
}

/// How long a model may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Patience {
    /// One try.
    pub usual: Duration,
    /// One try when another provider answers after it.
    pub before_backup: Duration,
}

impl Patience {
    pub fn of(settings: &Settings) -> Self {
        const USUAL: f64 = 10_000.0;
        let ms = |n: f64| Duration::from_millis(n as u64);
        let positive = |n: f64| if n.is_finite() && n > 0.0 { n } else { USUAL };
        let usual = positive(settings.text("JARVIS_LLM_TIMEOUT_MS").map_or(USUAL, number));
        let before = settings.text("JARVIS_LLM_FAILOVER_TIMEOUT_MS").map_or(USUAL, number);
        Self {
            usual: ms(usual),
            before_backup: ms(if before == 0.0 {
                usual
            } else {
                usual.min(positive(before))
            }),
        }
    }

    /// Every try of one request, and a little more: planning may last this long.
    pub fn whole_request(&self) -> Duration {
        self.usual * TRIES + Duration::from_secs(2)
    }

    /// The limit for planning, and what to tell the owner about their own setting.
    pub fn planning(&self, settings: &Settings) -> (Duration, Option<String>) {
        const NAME: &str = "JARVIS_PLANNING_WATCHDOG_MS";
        let least = self.whole_request();
        let usual = least.max(Duration::from_secs(15));
        let Some(text) = settings.text(NAME) else {
            return (usual, None);
        };
        let set = number(text);
        if !(set.is_finite() && set > 0.0) {
            let shown = jarvis_base::text::first(text, 40);
            let note = format!(
                "{NAME}=\"{shown}\" is not a positive number of milliseconds: using {} instead.",
                usual.as_millis()
            );
            return (usual, Some(note));
        }
        let set = Duration::from_millis(set as u64);
        if set < least {
            let note = format!(
                "{NAME}={} would cut slow answers off: one request may try {TRIES} times. Using {}.",
                set.as_millis(),
                least.as_millis()
            );
            return (least, Some(note));
        }
        (set, None)
    }
}
