//! The log, line by line as the owner knows it: `[Memory] 12 facts read`.
//! No line leaves with a key in it: each one goes through the rules of
//! `secrets`, and every key of the settings is taken out by its value, too.

use std::fmt::{Debug, Write as _};
use std::io::Write;
use std::sync::Mutex;

use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;

use crate::secrets::{Secret, redact};
use crate::settings::Settings;

/// Shorter values are words that stand in other lines, too.
const SHORTEST_KEY: usize = 6;

pub struct Log<W> {
    out: Mutex<W>,
    keys: Vec<Secret>,
    most: Level,
}

impl<W: Write> Log<W> {
    pub fn new(out: W, settings: &Settings) -> Self {
        let mut keys = settings.all_secrets();
        keys.retain(|k| k.reveal().len() >= SHORTEST_KEY);
        Self {
            out: Mutex::new(out),
            keys,
            most: if settings.is_on("JARVIS_VERBOSE_LOGS") {
                Level::DEBUG
            } else {
                Level::INFO
            },
        }
    }

    fn safe(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for key in &self.keys {
            if text.contains(key.reveal()) {
                text = text.replace(key.reveal(), "[REDACTED:setting]");
            }
        }
        redact(&text)
    }
}

/// From here on every `tracing` line of this program goes to `log`.
///
/// # Errors
/// When there is a log already.
pub fn start<W: Write + Send + 'static>(log: Log<W>) -> Result<(), tracing_subscriber::util::TryInitError> {
    tracing_subscriber::registry().with(log).try_init()
}

#[derive(Default)]
struct Words {
    message: String,
    rest: String,
}

impl Visit for Words {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.record_debug(field, &format_args!("{value}"));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        let _ = if field.name() == "message" {
            write!(self.message, "{value:?}")
        } else {
            write!(self.rest, " {}={value:?}", field.name())
        };
    }
}

/// `jarvis_brain::start` is "Brain" for the owner.
fn part(target: &str) -> String {
    let name = target.split("::").next().unwrap_or(target);
    let Some(own) = name.strip_prefix("jarvis_") else {
        return name.to_owned();
    };
    let mut letters = own.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_ascii_uppercase().to_string() + letters.as_str()
    })
}

impl<S: Subscriber, W: Write + 'static> Layer<S> for Log<W> {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let about = event.metadata();
        // Other people's packages only when something is wrong.
        let most = if about.target().starts_with("jarvis") {
            self.most
        } else {
            Level::WARN
        };
        if *about.level() > most {
            return;
        }
        let mut words = Words::default();
        event.record(&mut words);
        let sign = match *about.level() {
            Level::ERROR => "❌ ",
            Level::WARN => "⚠️  ",
            _ => "",
        };
        let line = self.safe(&format!(
            "[{}] {sign}{}{}",
            part(about.target()),
            words.message,
            words.rest
        ));
        // A console that is gone does not stop JARVIS.
        if let Ok(mut out) = self.out.lock() {
            let _ = writeln!(out, "{line}");
            let _ = out.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[derive(Clone, Default)]
    struct Kept(Arc<Mutex<Vec<u8>>>);

    impl Write for Kept {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn logged(settings: &Settings, say: impl FnOnce()) -> String {
        let kept = Kept::default();
        let log = tracing_subscriber::registry().with(Log::new(kept.clone(), settings));
        tracing::subscriber::with_default(log, say);
        let bytes = kept.0.lock().unwrap().clone();
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn lines_look_as_the_owner_knows_them() {
        let text = logged(&Settings::default(), || {
            tracing::info!(target: "jarvis_memory::facts", count = 12, "facts read");
            tracing::warn!(target: "jarvis_brain", "slow");
            tracing::debug!(target: "jarvis_brain", "not shown");
            tracing::info!(target: "hyper::client", "not shown");
        });
        assert_eq!(text, "[Memory] facts read count=12\n[Brain] ⚠️  slow\n");
    }

    #[test]
    fn no_key_reaches_a_line_by_its_shape_or_by_its_value() {
        let settings = Settings::of([("GEMINI_API_KEY", " blue horse nine "), ("NEO4J_PASSWORD", "neo4j")]);
        let text = logged(&settings, || {
            tracing::info!(target: "jarvis_models", answer = "blue horse nine", "sent blue horse nine to Gemini");
            tracing::error!(target: "jarvis_models", "Bearer abcdefghijklmnop was refused by neo4j");
        });
        assert_eq!(
            text,
            "[Models] sent [REDACTED:setting] to Gemini answer=[REDACTED:setting]\n\
             [Models] ❌ Bearer [REDACTED:bearer] was refused by neo4j\n"
        );
    }

    #[test]
    fn more_is_said_when_the_owner_asks_for_it() {
        let settings = Settings::of([("JARVIS_VERBOSE_LOGS", "true")]);
        assert_eq!(
            logged(&settings, || tracing::debug!(target: "jarvis_tools", "small")),
            "[Tools] small\n"
        );
    }
}
