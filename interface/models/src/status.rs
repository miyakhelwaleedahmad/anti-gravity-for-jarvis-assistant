//! What JARVIS knows about its models: the last answer, the last failure, and
//! whether a backup answered (`bridge/llmStatus.ts`). One record for the window,
//! the health check and the router. No key and no question is in it.

use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

use crate::fault::{ModelFault, Why};
use crate::providers::Providers;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Online,
    /// It answers, but not as it should.
    Degraded,
    Offline,
    /// Not asked yet.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Health {
    pub state: State,
    pub detail: String,
}

#[derive(Debug, Default)]
struct Seen {
    answered: Option<Instant>,
    failed: Option<(ModelFault, Instant)>,
    /// From which provider to which.
    backup: Option<(String, String, Instant)>,
}

pub struct Status {
    first: String,
    model: String,
    fast: String,
    key_setting: &'static str,
    has_key: bool,
    seen: Mutex<Seen>,
    /// Told of every answer and every failure, of each provider.
    follower: OnceLock<Follower>,
}

type Follower = Box<dyn Fn(&str, Option<&ModelFault>) + Send + Sync>;

pub fn title(provider: &str) -> &str {
    match provider {
        "anthropic" => "Claude",
        "gemini" => "Gemini",
        "groq" => "Groq",
        "openai" => "fallback provider",
        other => other,
    }
}

fn ago(since: Duration) -> String {
    let s = since.as_secs_f64().round();
    if s < 90.0 {
        format!("{s}s ago")
    } else {
        format!("{} min ago", (s / 60.0).round())
    }
}

impl Status {
    pub fn new(providers: &Providers) -> Self {
        Self {
            first: providers.first().to_owned(),
            model: providers
                .claude
                .as_ref()
                .map_or(&providers.brain, |claude| &claude.brain)
                .clone(),
            key_setting: match providers.first() {
                "anthropic" => "ANTHROPIC_API_KEY",
                "gemini" => "GEMINI_API_KEY",
                _ => "GROQ_API_KEY",
            },
            fast: providers
                .claude
                .as_ref()
                .map_or(&providers.fast, |claude| &claude.fast)
                .clone(),
            has_key: providers.claude.is_some() || !providers.key.is_empty(),
            seen: Mutex::default(),
            follower: OnceLock::new(),
        }
    }

    /// The first provider: the one that is asked before the others.
    pub fn provider(&self) -> &str {
        &self.first
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    pub fn fast_model(&self) -> &str {
        &self.fast
    }

    pub fn has_key(&self) -> bool {
        self.has_key
    }

    /// `who` is told of every answer (`None`) and every failure.
    pub fn follow(&self, who: impl Fn(&str, Option<&ModelFault>) + Send + Sync + 'static) {
        let _ = self.follower.set(Box::new(who));
    }

    fn tell(&self, provider: &str, fault: Option<&ModelFault>) {
        if let Some(follower) = self.follower.get() {
            follower(provider, fault);
        }
    }

    /// The last time another provider answered: from, to, how long ago, and why.
    pub fn last_backup(&self) -> Option<(String, String, Duration, String)> {
        let seen = self.seen();
        let (from, to, at) = seen.backup.as_ref()?;
        let why = seen.failed.as_ref().map(|(fault, _)| fault.to_string());
        Some((from.clone(), to.clone(), at.elapsed(), why.unwrap_or_default()))
    }

    fn seen(&self) -> std::sync::MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A question or a check was answered. Only the first provider counts here.
    pub fn answered(&self, provider: &str) {
        self.tell(provider, None);
        if provider == self.first {
            let mut seen = self.seen();
            // What is over is forgotten: an old failure is never shown again.
            *seen = Seen {
                answered: Some(Instant::now()),
                ..Seen::default()
            };
        }
    }

    pub fn failed(&self, provider: &str, fault: &ModelFault) {
        self.tell(provider, Some(fault));
        if provider == self.first && fault.why != Why::Aborted {
            let mut seen = self.seen();
            seen.failed = Some((fault.clone(), Instant::now()));
            seen.backup = None;
        }
    }

    /// `to` answered because `from` could not.
    pub fn backup_answered(&self, from: &str, to: &str) {
        self.seen().backup = Some((from.to_owned(), to.to_owned(), Instant::now()));
    }

    /// The latest that happened counts.
    pub fn health(&self) -> Health {
        let name = title(&self.first);
        let is = |state, detail| Health { state, detail };
        if !self.has_key {
            return is(State::Offline, format!("{name}: missing {}", self.key_setting));
        }
        let seen = self.seen();
        let status = |fault: &ModelFault| fault.status.map(|s| format!(" {s}")).unwrap_or_default();
        if let Some((from, to, at)) = &seen.backup {
            let why = seen.failed.as_ref().filter(|_| *from == self.first);
            let why = why.map(|(fault, _)| {
                let kind = serde_json::to_value(fault.why).unwrap_or_default();
                format!(" ({}{})", kind.as_str().unwrap_or_default(), status(fault))
            });
            let detail = format!(
                "{} failed{}; answered by {} ({})",
                title(from),
                why.unwrap_or_default(),
                title(to),
                ago(at.elapsed())
            );
            return is(State::Degraded, detail);
        }
        if let Some((fault, at)) = &seen.failed {
            let in_brackets = fault.status.map(|s| format!(" ({s})")).unwrap_or_default();
            let what = match fault.why {
                Why::Auth => format!("rejected the key{in_brackets}, check {}", self.key_setting),
                Why::RateLimit => "rate-limited (quota); requests will retry later".into(),
                Why::Timeout => "did not answer in time".into(),
                Why::Network => "not reachable (network)".into(),
                Why::Server => format!("server error{}", status(fault)),
                Why::Model => {
                    "does not offer the configured model, check JARVIS_BRAIN_MODEL / JARVIS_FAST_MODEL".into()
                }
                Why::BadRequest => format!("refused the request{in_brackets}"),
                Why::BadResponse => "answered without usable content".into(),
                Why::OtherModel => "answered with another model than the one that was asked".into(),
                Why::Aborted | Why::Unknown => "request failed".into(),
            };
            let state = if matches!(fault.why, Why::Auth | Why::Model) {
                State::Offline
            } else {
                State::Degraded
            };
            return is(
                state,
                format!("{name} · {}: {what} ({})", self.model, ago(at.elapsed())),
            );
        }
        match seen.answered {
            Some(at) => is(
                State::Online,
                format!("{name} · model: {} · OK {}", self.model, ago(at.elapsed())),
            ),
            None => is(
                State::Unknown,
                format!("{name} · model: {} · not checked yet", self.model),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jarvis_base::settings::Settings;

    #[tokio::test(start_paused = true)]
    async fn the_latest_counts() {
        let of = |settings: &[(&str, &str)]| Status::new(&Providers::of(&Settings::of(settings.iter().copied())));
        assert_eq!(of(&[]).health().detail, "Groq: missing GROQ_API_KEY");

        let status = of(&[("GEMINI_API_KEY", "k"), ("JARVIS_BRAIN_MODEL", "b")]);
        assert_eq!(
            status.health(),
            Health {
                state: State::Unknown,
                detail: "Gemini · model: b · not checked yet".into()
            }
        );
        status.failed("gemini", &ModelFault::new(Some(503), "high demand"));
        status.failed("openai", &ModelFault::new(Some(401), "no"));
        tokio::time::advance(Duration::from_secs(120)).await;
        assert_eq!(status.health().detail, "Gemini · b: server error 503 (2 min ago)");
        status.backup_answered("gemini", "openai");
        assert_eq!(
            status.health().detail,
            "Gemini failed (server 503); answered by fallback provider (0s ago)"
        );
        status.failed("gemini", &ModelFault::new(Some(401), "no"));
        assert_eq!(
            status.health(),
            Health {
                state: State::Offline,
                detail: "Gemini · b: rejected the key (401), check GEMINI_API_KEY (0s ago)".into()
            }
        );
        status.answered("openai");
        assert_eq!(status.health().state, State::Offline);
        status.answered("gemini");
        status.failed("gemini", &ModelFault::of(Why::Aborted, "stopped"));
        assert_eq!(
            status.health(),
            Health {
                state: State::Online,
                detail: "Gemini · model: b · OK 0s ago".into()
            }
        );
    }
}
