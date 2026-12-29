//! What JARVIS says of its own accord (`self_healing/alertManager.ts`): it waits
//! until nobody speaks and the moment is good, and says nothing twice within an
//! hour. What waits too long is only shown.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_base::replaced;
use jarvis_base::settings::Settings;
use jarvis_base::text::first;
use jarvis_base::time::now_ms;
use tokio::sync::Notify;
use tokio::time::Instant;

const AGAIN: Duration = Duration::from_secs(60 * 60);
const WAITS: Duration = Duration::from_secs(5 * 60);
/// While the owner is away or watches something.
const WAITS_FOR_A_MOMENT: Duration = Duration::from_secs(60 * 60);
const MOST_WAITING: usize = 3;
const COOL: Duration = Duration::from_secs(5 * 60);
const KEPT: usize = 200;

/// Something the owner should know.
#[derive(Clone, Debug)]
pub struct Alert {
    pub id: String,
    pub at: u64,
    pub severity: &'static str,
    pub from: String,
    pub message: String,
}

struct Waiting {
    text: String,
    since: Instant,
    until: Instant,
}

#[derive(Default)]
struct State {
    waiting: VecDeque<Waiting>,
    said: HashMap<String, Instant>,
    raised: HashMap<String, Instant>,
    alerts: VecDeque<Alert>,
}

/// The lowest severity that is said.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Critical,
    Warning,
    Off,
}

pub struct Aloud {
    state: Mutex<State>,
    level: Level,
    pub news: Notify,
}

/// The text without its numbers: "in 5 s" and "in 6 s" are the same news.
fn same(text: &str) -> String {
    replaced!(text, r"\d+(?:[.,]\d+)*", "g", "#")
}

impl Aloud {
    pub fn new(settings: &Settings) -> Self {
        let level = settings.text("JARVIS_VOICE_ALERT_LEVEL").unwrap_or_default();
        Self {
            state: Mutex::default(),
            level: match level.to_lowercase().as_str() {
                "warning" => Level::Warning,
                "off" => Level::Off,
                _ => Level::Critical,
            },
            news: Notify::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Says it at the next good moment.
    pub fn say(&self, text: &str) {
        let now = Instant::now();
        let mut state = self.lock();
        state.said.retain(|_, at| now - *at < AGAIN);
        if state.said.insert(same(text), now).is_some() {
            return;
        }
        if state.waiting.len() == MOST_WAITING {
            state.waiting.pop_front();
        }
        state.waiting.push_back(Waiting {
            text: text.to_owned(),
            since: now,
            until: now + WAITS,
        });
        drop(state);
        self.news.notify_one();
    }

    /// Something is wrong. Gives `false` when the same was told just now.
    pub fn raise(&self, severity: &'static str, from: &str, message: &str, may_be_said: bool) -> bool {
        let now = Instant::now();
        let mut state = self.lock();
        state.raised.retain(|_, at| now - *at < COOL);
        let key = format!("{severity} {from} {}", first(&same(message), 60));
        let is_new = state.raised.insert(key, now).is_none();
        let at = now_ms();
        let id = format!("alert_{at}_{}", state.alerts.len());
        if state.alerts.len() == KEPT {
            state.alerts.pop_front();
        }
        state.alerts.push_back(Alert {
            id,
            at,
            severity,
            from: from.to_owned(),
            message: message.to_owned(),
        });
        drop(state);
        if !is_new {
            return false;
        }
        tracing::warn!("{severity}: {from}: {message}");
        let name = from.replace('_', " ");
        if may_be_said && severity == "critical" && self.level != Level::Off {
            self.say(&format!(
                "Sir, a critical failure has been detected in my {name} system. {message}"
            ));
        } else if may_be_said && severity == "warning" && self.level == Level::Warning {
            self.say(&format!("Sir, I've detected a warning in my {name} system."));
        }
        true
    }

    /// The newest first.
    pub fn alerts(&self, most: usize) -> Vec<Alert> {
        self.lock().alerts.iter().rev().take(most).cloned().collect()
    }

    /// The next one to say now, if there is one. `is_good`: the owner is there
    /// and nothing fills the screen. `is_quiet`: nobody speaks or works.
    pub fn next(&self, is_good: bool, is_quiet: bool) -> Option<String> {
        let now = Instant::now();
        let mut state = self.lock();
        if !is_good {
            // A bad moment does not use up the time to wait for a quiet one.
            for one in &mut state.waiting {
                one.until = (now + WAITS).min(one.since + WAITS_FOR_A_MOMENT);
            }
        }
        state.waiting.retain(|one| now <= one.until);
        if !(is_good && is_quiet) {
            return None;
        }
        state.waiting.pop_front().map(|one| one.text)
    }

    pub fn is_waiting(&self) -> bool {
        !self.lock().waiting.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn it_waits_for_a_good_moment_and_is_not_said_twice() {
        let aloud = Aloud::new(&Settings::default());
        aloud.say("Sir, 3 goals are done.");
        aloud.say("Sir, 4 goals are done.");
        assert_eq!(aloud.next(true, false), None);
        assert_eq!(aloud.next(true, true).unwrap(), "Sir, 3 goals are done.");
        assert_eq!(aloud.next(true, true), None);
        tokio::time::advance(AGAIN).await;
        aloud.say("Sir, 5 goals are done.");
        // The owner is away for half an hour.
        for _ in 0..30 {
            tokio::time::advance(Duration::from_secs(60)).await;
            assert_eq!(aloud.next(false, true), None);
        }
        assert!(aloud.next(true, true).is_some());
        // Too long is too long.
        aloud.say("one");
        tokio::time::advance(WAITS + Duration::from_secs(1)).await;
        assert_eq!(aloud.next(true, true), None);
        // Three wait, the newest.
        for text in ["a", "b", "c", "d"] {
            aloud.say(text);
        }
        assert_eq!(aloud.next(true, true).unwrap(), "b");
    }

    #[tokio::test(start_paused = true)]
    async fn only_what_is_bad_is_said_unless_the_owner_wants_more() {
        let of = |level| Aloud::new(&Settings::of([("JARVIS_VOICE_ALERT_LEVEL", level)]));
        for (level, critical, warning) in [("", true, false), ("warning", true, true), ("off", false, false)] {
            let aloud = of(level);
            assert!(aloud.raise("critical", "tts", "it broke", true));
            assert_eq!(aloud.next(true, true).is_some(), critical, "{level}");
            aloud.raise("warning", "stt", "it is slow", true);
            assert_eq!(aloud.next(true, true).is_some(), warning, "{level}");
            assert!(!aloud.raise("critical", "tts", "it broke", true), "the same again");
            assert_eq!(aloud.alerts(10).len(), 3, "shown each time");
        }
    }
}
