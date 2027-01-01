//! JARVIS's settings: the environment, and the owner's `.env` for what is not
//! in it, as `dotenv` does it for the TypeScript brain. The file is read, never
//! written, and no value of it is ever put into a message.

use std::collections::HashMap;
use std::path::Path;

use crate::numbers::{number, trim};
use crate::pattern;
use crate::secrets::Secret;

// The line of an .env file as dotenv 17 reads it.
pattern!(
    LINE,
    r#"(?:^|^)\s*(?:export\s+)?([\w.-]+)(?:\s*=\s*?|:\s+?)(\s*'(?:\\'|[^'])*'|\s*"(?:\\"|[^"])*"|\s*`(?:\\`|[^`])*`|[^#\r\n]+)?\s*(?:#.*)?(?:$|$)"#,
    "gm"
);
// dotenv takes the quotes off with a rule that points back to the first quote.
// One rule for each kind of quote says the same.
pattern!(DOUBLE, r#"^"([\s\S]*)"$"#, "gm");
pattern!(SINGLE, r"^'([\s\S]*)'$", "gm");
pattern!(BACK, r"^`([\s\S]*)`$", "gm");
pattern!(LINE_ENDS, r"\r\n?", "g");
pattern!(OFF, r"^(?:off|0|false|no)$", "i");
pattern!(ON, r"^(?:on|1|true|yes)$", "i");

/// The settings in the text of an `.env` file. The last of two with one name counts.
pub fn read_env_file(text: &str) -> HashMap<String, String> {
    let text = LINE_ENDS.replace(text, "\n");
    LINE.all(&text)
        .map(|hit| {
            let mut value = trim(hit.text(2)).to_owned();
            let quote = value.chars().next();
            match quote {
                Some('\'') => value = SINGLE.replace(&value, "$1"),
                Some('`') => value = BACK.replace(&value, "$1"),
                Some('"') => {
                    value = DOUBLE.replace(&value, "$1").replace("\\n", "\n").replace("\\r", "\r");
                }
                _ => {}
            }
            (hit.text(1).to_owned(), value)
        })
        .collect()
}

/// Whose the setting is: the part of the Rust brain that reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Brain,
    Guard,
    Models,
    Memory,
    Voice,
    Tools,
    Agents,
    /// Health, repair, self-awareness, watching the PC.
    Own,
    /// The Control Center and the programs that connect to it.
    Door,
    /// Only the Python programs read it.
    Python,
}

#[derive(Clone, Copy, Debug)]
pub struct Known {
    pub name: &'static str,
    pub part: Part,
    /// A key, a token or a password.
    pub secret: bool,
}

#[derive(Clone, Default)]
pub struct Settings {
    values: HashMap<String, String>,
}

/// Only the names: a value may be a key.
impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Settings({} values)", self.values.len())
    }
}

impl Settings {
    /// For tests, and for settings that are not from this PC.
    pub fn of<K: Into<String>, V: Into<String>>(values: impl IntoIterator<Item = (K, V)>) -> Self {
        Self {
            values: values.into_iter().map(|(k, v)| (k.into(), v.into())).collect(),
        }
    }

    /// The environment, and the `.env` of JARVIS's folder for what it does not have.
    ///
    /// # Errors
    /// When there is an `.env` that cannot be read. A missing one is no error.
    pub fn load(jarvis: &Path) -> std::io::Result<Self> {
        let file = match std::fs::read(jarvis.join(".env")) {
            Ok(bytes) => read_env_file(&String::from_utf8_lossy(&bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
            Err(e) => return Err(e),
        };
        let mut settings = Self { values: file };
        // A name or value that is no text cannot be one of JARVIS's settings.
        let own = std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)));
        settings.values.extend(own);
        Ok(settings)
    }

    /// The same settings with another value for one of them.
    #[must_use]
    pub fn with(mut self, name: &str, value: &str) -> Self {
        self.values.insert(name.to_owned(), value.to_owned());
        self
    }

    /// The value exactly as it is set.
    pub fn raw(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    /// Every setting with its value. A value may be a key: never write one down.
    pub fn all(&self) -> impl Iterator<Item = (&str, &str)> {
        self.values.iter().map(|(name, value)| (name.as_str(), value.as_str()))
    }

    /// The value without white space around it, when anything is left.
    pub fn text(&self, name: &str) -> Option<&str> {
        self.raw(name).map(trim).filter(|v| !v.is_empty())
    }

    pub fn secret(&self, name: &str) -> Secret {
        Secret::new(self.text(name).unwrap_or(""))
    }

    /// On unless it is switched off: off, 0, false or no.
    pub fn not_off(&self, name: &str) -> bool {
        !self.text(name).is_some_and(|v| OFF.hits(v))
    }

    /// Off unless it is switched on: on, 1, true or yes.
    pub fn is_on(&self, name: &str) -> bool {
        self.text(name).is_some_and(|v| ON.hits(v))
    }

    /// Only the word `true` switches it on.
    pub fn is_true(&self, name: &str) -> bool {
        self.text(name).is_some_and(|v| v.eq_ignore_ascii_case("true"))
    }

    /// A whole number from `least` to `most`; anything else is `fallback`.
    pub fn whole(&self, name: &str, fallback: u64, least: u64, most: u64) -> u64 {
        let Some(n) = self.text(name).map(number) else {
            return fallback;
        };
        if n >= least as f64 && n <= most as f64 {
            return n.floor() as u64;
        }
        fallback
    }

    /// A number of 0 or more; anything else is `fallback`.
    pub fn amount(&self, name: &str, fallback: f64) -> f64 {
        self.text(name)
            .map(number)
            .filter(|n| n.is_finite() && *n >= 0.0)
            .unwrap_or(fallback)
    }

    /// Names that begin like a setting of JARVIS and are none: a typing mistake.
    pub fn unknown(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self
            .values
            .keys()
            .map(String::as_str)
            .filter(|n| n.starts_with("JARVIS_") && known(n).is_none())
            .collect();
        names.sort_unstable();
        names
    }

    /// The settings that hold a key and are set, by name.
    pub fn keys_set(&self) -> Vec<&'static str> {
        KNOWN
            .iter()
            .filter(|k| k.secret && self.text(k.name).is_some())
            .map(|k| k.name)
            .collect()
    }

    /// Every key that is set, so that a log line never has one, whatever its shape.
    pub fn all_secrets(&self) -> Vec<Secret> {
        KNOWN
            .iter()
            .filter(|k| k.secret)
            .filter_map(|k| self.text(k.name).map(Secret::new))
            .collect()
    }
}

/// What is known about a name: from the list, or as one of a family of names.
pub fn known(name: &str) -> Option<Known> {
    if let Some(known) = KNOWN.iter().find(|k| k.name == name) {
        return Some(*known);
    }
    FAMILIES
        .iter()
        .find(|k| name.len() > k.name.len() && name.starts_with(k.name))
        .copied()
}

/// Names that are put together: `JARVIS_MODEL_AGENT_<AGENT>`.
const FAMILIES: &[Known] = &[
    plain("JARVIS_MODEL_", Part::Models),
    plain("JARVIS_PROVIDER_", Part::Models),
    plain("JARVIS_TOOL_BUDGET_", Part::Tools),
    // The tests' own switches.
    plain("JARVIS_TEST_", Part::Own),
];

const fn plain(name: &'static str, part: Part) -> Known {
    Known {
        name,
        part,
        secret: false,
    }
}

const fn key(name: &'static str, part: Part) -> Known {
    Known {
        name,
        part,
        secret: true,
    }
}

/// Every setting JARVIS reads. `.env.example` tells what each one does.
#[rustfmt::skip]
pub const KNOWN: &[Known] = &[
    key("ANTHROPIC_API_KEY", Part::Models),
    plain("ANTHROPIC_BASE_URL", Part::Models),
    plain("BRIDGE_HOST", Part::Voice),
    plain("BRIDGE_PORT", Part::Voice),
    plain("BRIDGE_WS_URI", Part::Python),
    plain("EMBEDDING_MODEL", Part::Python),
    key("GEMINI_API_KEY", Part::Models),
    plain("GEMINI_API_URL", Part::Models),
    key("GITHUB_TOKEN", Part::Tools),
    key("GROQ_API_KEY", Part::Models),
    plain("GROQ_API_URL", Part::Models),
    plain("HEALTH_PORT", Part::Own),
    key("HF_TOKEN", Part::Python),
    key("HUGGING_FACE_HUB_TOKEN", Part::Python),
    plain("JARVIS_A2A_PORT", Part::Agents),
    key("JARVIS_A2A_TOKEN", Part::Agents),
    plain("JARVIS_ACTIVE_WINDOW_POLL_MS", Part::Own),
    plain("JARVIS_AGENT_ARCHIVE", Part::Agents),
    plain("JARVIS_AGENT_DEEP_ANALYSES", Part::Agents),
    plain("JARVIS_AGENT_LOG", Part::Agents),
    plain("JARVIS_AGENT_MEMORY", Part::Agents),
    plain("JARVIS_AGENT_MODEL", Part::Agents),
    plain("JARVIS_AGENT_VERIFY", Part::Agents),
    plain("JARVIS_AGENT_VERIFY_TIMEOUT_MS", Part::Agents),
    plain("JARVIS_ANTHROPIC_BRAIN_MODEL", Part::Models),
    plain("JARVIS_ANTHROPIC_EFFORT", Part::Models),
    plain("JARVIS_ANTHROPIC_FALLBACKS", Part::Models),
    plain("JARVIS_ANTHROPIC_FAST_MODEL", Part::Models),
    plain("JARVIS_APPROVAL_GRACE_MS", Part::Guard),
    plain("JARVIS_APPROVAL_TIMEOUT_S", Part::Guard),
    plain("JARVIS_BACKGROUND_YIELD_MS", Part::Agents),
    plain("JARVIS_BACKUP_INTERVAL_HOURS", Part::Brain),
    plain("JARVIS_BRAIN_ENGINE", Part::Brain),
    plain("JARVIS_BRAIN_MODEL", Part::Models),
    plain("JARVIS_BRIDGE_ALLOWED_ORIGINS", Part::Voice),
    plain("JARVIS_BRIDGE_DEV_MODE", Part::Voice),
    plain("JARVIS_BRIDGE_MAX_PAYLOAD_MB", Part::Voice),
    key("JARVIS_BRIDGE_TOKEN", Part::Voice),
    plain("JARVIS_CAMERA", Part::Tools),
    plain("JARVIS_CAMERA_BASE_URL", Part::Tools),
    plain("JARVIS_CAMERA_ONLINE", Part::Tools),
    plain("JARVIS_CDP_PORT", Part::Tools),
    plain("JARVIS_CHROME_AUTOSTART", Part::Tools),
    plain("JARVIS_CHROME_PATH", Part::Tools),
    plain("JARVIS_CHROME_PROFILE", Part::Tools),
    plain("JARVIS_CHROME_TABS_POLL_MS", Part::Own),
    plain("JARVIS_CONTROL_CENTER", Part::Door),
    plain("JARVIS_CONTROL_CENTER_PORT", Part::Door),
    key("JARVIS_CONTROL_CENTER_TOKEN", Part::Door),
    plain("JARVIS_DATA_ROOT", Part::Brain),
    plain("JARVIS_DEFAULT_PERMISSION_LEVEL", Part::Guard),
    plain("JARVIS_DEV_CONTAINMENT", Part::Tools),
    plain("JARVIS_DEV_KILL_MS", Part::Tools),
    plain("JARVIS_DEV_PORTS", Part::Tools),
    plain("JARVIS_DEV_PORT_CLOSE_MS", Part::Tools),
    plain("JARVIS_DEV_RUN_TIMEOUT_MS", Part::Tools),
    plain("JARVIS_DEV_SERVER_ID", Part::Brain),
    plain("JARVIS_DEV_SERVER_START_MS", Part::Tools),
    plain("JARVIS_DOWNLOAD_DIR", Part::Tools),
    plain("JARVIS_EYES", Part::Door),
    key("JARVIS_FALLBACK_API_KEY", Part::Models),
    plain("JARVIS_FALLBACK_BASE_URL", Part::Models),
    plain("JARVIS_FALLBACK_MODEL", Part::Models),
    plain("JARVIS_FALLBACK_THINKING_TOKENS", Part::Models),
    plain("JARVIS_FAST_MODEL", Part::Models),
    plain("JARVIS_FOLLOWUP_MAX_S", Part::Voice),
    plain("JARVIS_FOLLOWUP_MIN_LEVEL", Part::Voice),
    plain("JARVIS_FOLLOWUP_SECONDS", Part::Voice),
    plain("JARVIS_GC_WARN_MS", Part::Own),
    plain("JARVIS_GOAL_MAX_CONCURRENT", Part::Agents),
    plain("JARVIS_GOAL_RETENTION_DAYS", Part::Agents),
    plain("JARVIS_GOAL_RETRY_BASE_MS", Part::Agents),
    plain("JARVIS_GOAL_RETRY_MAX_MS", Part::Agents),
    plain("JARVIS_GOAL_RUNTIME", Part::Agents),
    plain("JARVIS_INTERFACE", Part::Door),
    key("JARVIS_JEV_API_KEY", Part::Models),
    plain("JARVIS_JEV_BASE_URL", Part::Models),
    plain("JARVIS_JEV_ENABLED", Part::Models),
    plain("JARVIS_JEV_MAX_CALLS_PER_HOUR", Part::Models),
    plain("JARVIS_JEV_MODEL", Part::Models),
    plain("JARVIS_JEV_TIMEOUT_MS", Part::Models),
    plain("JARVIS_JEV_ZDR", Part::Models),
    plain("JARVIS_LEVEL2_POLICY", Part::Guard),
    plain("JARVIS_LISTENING_WATCHDOG_MS", Part::Voice),
    plain("JARVIS_LLM_FAILOVER_TIMEOUT_MS", Part::Models),
    plain("JARVIS_LLM_PROVIDER", Part::Models),
    plain("JARVIS_LLM_REASONING_EFFORT", Part::Models),
    plain("JARVIS_LLM_SLOW_AFTER", Part::Models),
    plain("JARVIS_LLM_SLOW_COOLDOWN_S", Part::Models),
    plain("JARVIS_LLM_TIMEOUT_MS", Part::Models),
    plain("JARVIS_MEMORY_WRITE_DEBOUNCE_MS", Part::Memory),
    plain("JARVIS_MIND", Part::Door),
    plain("JARVIS_MIN_TOOL_GAP_MS", Part::Tools),
    plain("JARVIS_MODEL_AGENT_CODING_AGENT", Part::Models),
    plain("JARVIS_MODEL_AGENT_QA_AGENT", Part::Models),
    plain("JARVIS_MODEL_CHOICES_CODING", Part::Models),
    plain("JARVIS_MODEL_CHOICES_CONVERSATION", Part::Models),
    plain("JARVIS_MODEL_CHOICES_RESEARCH", Part::Models),
    plain("JARVIS_MODEL_CODING", Part::Models),
    plain("JARVIS_MODEL_CODING_TIMEOUT_MS", Part::Models),
    plain("JARVIS_MODEL_PRICES", Part::Models),
    plain("JARVIS_MODEL_QUEUE_WAIT_MS", Part::Models),
    plain("JARVIS_MODEL_REVIEW", Part::Models),
    plain("JARVIS_NEO4J_ENABLED", Part::Memory),
    plain("JARVIS_OBSCURA_PATH", Part::Tools),
    plain("JARVIS_OBSIDIAN_VAULT", Part::Memory),
    plain("JARVIS_OPEN_APPS_POLL_MS", Part::Own),
    plain("JARVIS_PAGE_LOAD_MS", Part::Tools),
    plain("JARVIS_PHONE", Part::Door),
    plain("JARVIS_PHONE_PORT", Part::Door),
    plain("JARVIS_PLANNING_STILL_WORKING_MS", Part::Models),
    plain("JARVIS_PLANNING_WATCHDOG_MS", Part::Models),
    plain("JARVIS_PROJECT_DIRS", Part::Tools),
    plain("JARVIS_QA_IDENTITY_LOOKUP_MS", Part::Models),
    plain("JARVIS_QA_REQUIRE_INDEPENDENT", Part::Models),
    plain("JARVIS_QUEUED_COMMAND_MAX_AGE_MS", Part::Voice),
    plain("JARVIS_REGION", Part::Tools),
    plain("JARVIS_REPAIR_MAX_ATTEMPTS", Part::Own),
    plain("JARVIS_REPAIR_MAX_MINUTES", Part::Own),
    plain("JARVIS_REPAIR_RECURRENCE_LIMIT", Part::Own),
    plain("JARVIS_REPAIR_TOKEN_CAP", Part::Own),
    plain("JARVIS_SELFHEAL_IDLE_GAP_MIN", Part::Own),
    plain("JARVIS_SELFHEAL_IDLE_MIN", Part::Own),
    plain("JARVIS_SELFHEAL_RESTART_WINDOW_MIN", Part::Own),
    plain("JARVIS_SERVICES_POLL_MS", Part::Own),
    plain("JARVIS_SERVICES_STARTUP_POLL_MS", Part::Own),
    plain("JARVIS_SERVICES_STARTUP_WINDOW_MS", Part::Own),
    plain("JARVIS_SPEAKING_WATCHDOG_MS", Part::Voice),
    plain("JARVIS_STOP_WORD", Part::Voice),
    plain("JARVIS_STT_CALIBRATION_DURATION", Part::Python),
    plain("JARVIS_STT_LISTEN_TIMEOUT", Part::Voice),
    plain("JARVIS_STT_MAX_FLOOR_RISE", Part::Python),
    plain("JARVIS_STT_MIN_ENERGY_RATIO", Part::Python),
    plain("JARVIS_STT_MODEL_DIR", Part::Voice),
    plain("JARVIS_STT_MODEL_WAIT_S", Part::Python),
    plain("JARVIS_STT_PAUSE_THRESHOLD", Part::Voice),
    plain("JARVIS_STT_PHRASE_TIME_LIMIT", Part::Voice),
    plain("JARVIS_STT_READY_TIMEOUT_MS", Part::Voice),
    plain("JARVIS_STT_RUST", Part::Voice),
    plain("JARVIS_STT_SESSION_MAX_MS", Part::Voice),
    plain("JARVIS_SYSTEM_STATE_WRITE_MS", Part::Own),
    plain("JARVIS_SYSTEM_STATS_POLL_MS", Part::Own),
    plain("JARVIS_TOOL_RATE_LIMITS", Part::Tools),
    plain("JARVIS_TOOL_STOP_GRACE_MS", Part::Tools),
    key("JARVIS_TTS_API_KEY", Part::Voice),
    plain("JARVIS_TTS_BASE_URL", Part::Voice),
    plain("JARVIS_TTS_EDGE_FIRST_TIMEOUT", Part::Python),
    plain("JARVIS_TTS_EDGE_LONG_FROM_CHARS", Part::Python),
    plain("JARVIS_TTS_EDGE_LONG_MAX", Part::Python),
    plain("JARVIS_TTS_EDGE_RETRY_TIMEOUT", Part::Python),
    plain("JARVIS_TTS_EDGE_SKIP_S", Part::Python),
    plain("JARVIS_TTS_EDGE_S_PER_100_CHARS", Part::Python),
    plain("JARVIS_TTS_EDGE_TIMEOUT", Part::Python),
    plain("JARVIS_TTS_FAILOVER", Part::Voice),
    plain("JARVIS_TTS_FALLBACK", Part::Python),
    plain("JARVIS_TTS_FALLBACK_TIMEOUT", Part::Python),
    plain("JARVIS_TTS_FLASH_LITE_MODEL", Part::Voice),
    plain("JARVIS_TTS_FLASH_MODEL", Part::Voice),
    plain("JARVIS_TTS_GEMINI", Part::Voice),
    plain("JARVIS_TTS_GEMINI_FLASH", Part::Voice),
    plain("JARVIS_TTS_GEMINI_FLASH_LITE", Part::Voice),
    plain("JARVIS_TTS_GEMINI_STYLE", Part::Voice),
    plain("JARVIS_TTS_GEMINI_TIMEOUT_MS", Part::Voice),
    plain("JARVIS_TTS_GEMINI_VOICE", Part::Voice),
    plain("JARVIS_TTS_WINDOWS", Part::Voice),
    plain("JARVIS_TTS_MIXER_RETRY_S", Part::Python),
    plain("JARVIS_TTS_MODE", Part::Voice),
    plain("JARVIS_TTS_OFFLINE_SKIP_S", Part::Python),
    plain("JARVIS_TTS_PITCH", Part::Python),
    plain("JARVIS_TTS_POLL_INTERVAL", Part::Python),
    plain("JARVIS_TTS_POST_PLAY_BASE_MS", Part::Voice),
    plain("JARVIS_TTS_POST_PLAY_MAX_MS", Part::Voice),
    plain("JARVIS_TTS_POST_PLAY_PER_WORD_MS", Part::Voice),
    plain("JARVIS_TTS_RATE", Part::Python),
    plain("JARVIS_TTS_RECOVERY_S", Part::Voice),
    plain("JARVIS_TTS_ZDR", Part::Voice),
    plain("JARVIS_UIA_TEXT_FILE", Part::Tools),
    plain("JARVIS_USAGE_LEDGER", Part::Models),
    plain("JARVIS_VECTOR_BACKGROUND_LOAD", Part::Memory),
    plain("JARVIS_VECTOR_BACKGROUND_MAX_S", Part::Memory),
    plain("JARVIS_VECTOR_PERSIST", Part::Memory),
    plain("JARVIS_VECTOR_PERSIST_EVERY", Part::Memory),
    plain("JARVIS_VECTOR_REBUILD_LIMIT", Part::Memory),
    plain("JARVIS_VECTOR_SEARCH_BUDGET_MS", Part::Memory),
    plain("JARVIS_VECTOR_STORE_DIR", Part::Memory),
    key("JARVIS_VECTOR_TOKEN", Part::Memory),
    plain("JARVIS_VECTOR_TORCH", Part::Memory),
    plain("JARVIS_VERBOSE_LOGS", Part::Brain),
    plain("JARVIS_VISION", Part::Voice),
    plain("JARVIS_VOICE_ALERT_LEVEL", Part::Own),
    plain("JARVIS_VOICE_APPROVAL_MAX_RISK", Part::Guard),
    plain("JARVIS_WAKEWORD_LOG_LEVEL", Part::Python),
    plain("JARVIS_WINDOWS_FIRST_POLL_DELAY_MS", Part::Own),
    plain("JARVIS_WORKSPACE_ROOT", Part::Brain),
    plain("JARVIS_WW_COMPLETION_WAIT_S", Part::Voice),
    plain("JARVIS_WW_PAUSE_THRESHOLD", Part::Voice),
    plain("JARVIS_WW_PHRASE_TIME_LIMIT", Part::Voice),
    plain("JARVIS_WW_WAKE_ALONE_WAIT_S", Part::Voice),
    plain("JARVIS_YOUTUBE_URL", Part::Tools),
    plain("LOG_LEVEL", Part::Python),
    key("NEO4J_PASSWORD", Part::Memory),
    plain("NEO4J_URI", Part::Memory),
    plain("NEO4J_USER", Part::Memory),
    key("OPENROUTER_API_KEY", Part::Models),
    plain("PYTHONUNBUFFERED", Part::Python),
    plain("REDIS_HOST", Part::Memory),
    key("REDIS_PASSWORD", Part::Memory),
    plain("REDIS_PORT", Part::Memory),
    plain("REDIS_URL", Part::Memory),
    key("SERPER_API_KEY", Part::Tools),
    plain("TTS_VOICE", Part::Voice),
    plain("VECTOR_EXACT_DEDUP", Part::Memory),
    plain("VECTOR_MIN_SCORE", Part::Memory),
    plain("VECTOR_NEAR_DEDUP_THRESHOLD", Part::Memory),
    plain("VECTOR_REQUEST_TIMEOUT", Part::Memory),
    plain("VISION_FPS", Part::Python),
    plain("WHISPER_MODEL", Part::Python),
    key("XAI_API_KEY", Part::Models),
    key("YOUTUBE_API_KEY", Part::Tools),
];
