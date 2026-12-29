//! What JARVIS is doing now, for the window (`system/interfaceFeed.ts`). The
//! window asks "what is new since 7?", and the answer comes with the next change,
//! or after ten seconds. It only tells.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_base::text::first;
use jarvis_health::Time;
use serde::Serialize;
use tokio::sync::watch;

use crate::keys::secret;

/// Another one when a field means something else; the window looks at it.
const VERSION: u32 = 1;
pub const HOLD: Duration = Duration::from_secs(10);
const WAITING: usize = 8;
/// The guard tells nobody of a question, so it is looked at while somebody waits.
const LOOK: Duration = Duration::from_millis(250);

/// A question of the guard, as the window shows it. The code for a dangerous one
/// is not in it: that stands in the console and nowhere else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asked {
    pub id: String,
    pub action: String,
    pub target: String,
    pub why: String,
    pub effect: String,
    pub risk: u8,
    pub reversible: String,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    pub needs_code: bool,
    pub age_ms: u64,
}

/// JARVIS now.
pub trait Now: Send + Sync {
    /// "IDLE", "EXECUTING" …
    fn state(&self) -> String;
    fn is_speaking(&self) -> bool;
    fn asked(&self) -> Option<Asked>;
    /// Whether the window may show the camera.
    fn camera(&self) -> bool;
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Ended {
    status: String,
    ago_ms: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Alert {
    severity: String,
    message: String,
    ago_ms: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Status {
    v: u32,
    /// Another one after a new start of JARVIS.
    boot: String,
    pub rev: u64,
    pub state: String,
    speaking: bool,
    approval: Option<Asked>,
    outcome: Option<Ended>,
    alert: Option<Alert>,
    camera: bool,
}

#[derive(Default)]
struct Last {
    question: Option<String>,
    /// What it was, and when. The field for "how long ago" holds the time itself.
    outcome: Option<Ended>,
    alert: Option<Alert>,
}

pub struct Live {
    now: Time,
    jarvis: Arc<dyn Now>,
    boot: String,
    rev: watch::Sender<u64>,
    last: Mutex<Last>,
    waiting: AtomicUsize,
}

/// Somebody who waits, until they have their answer or went away.
struct Place<'a>(&'a AtomicUsize);

impl Drop for Place<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Live {
    pub fn new(jarvis: Arc<dyn Now>, now: Time) -> Self {
        let question = jarvis.asked().map(|asked| asked.id);
        Self {
            now,
            jarvis,
            boot: secret(),
            rev: watch::Sender::new(1),
            last: Mutex::new(Last {
                question,
                ..Last::default()
            }),
            waiting: AtomicUsize::new(0),
        }
    }

    fn last(&self) -> MutexGuard<'_, Last> {
        self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The state changed, or JARVIS begins or ends to speak.
    pub fn changed(&self) {
        self.rev.send_modify(|rev| *rev += 1);
    }

    /// A task ended: "completed", "failed", "interrupted" …
    pub fn ended(&self, status: &str) {
        self.last().outcome = Some(Ended {
            status: status.to_owned(),
            ago_ms: (self.now)(),
        });
        self.changed();
    }

    pub fn alert(&self, severity: &str, message: &str) {
        self.last().alert = Some(Alert {
            severity: severity.to_owned(),
            message: first(message, 300).to_owned(),
            ago_ms: (self.now)(),
        });
        self.changed();
    }

    fn look(&self) {
        let question = self.jarvis.asked().map(|asked| asked.id);
        let mut last = self.last();
        if last.question != question {
            last.question = question;
            drop(last);
            self.changed();
        }
    }

    /// What is so now, or after the next change. `None`: too many wait already.
    pub async fn ask(&self, after: u64, wait: Duration) -> Option<Status> {
        self.look();
        let mut news = self.rev.subscribe();
        if after == *news.borrow_and_update() && !wait.is_zero() {
            if self.waiting.fetch_add(1, Ordering::Relaxed) >= WAITING {
                self.waiting.fetch_sub(1, Ordering::Relaxed);
                return None;
            }
            let _place = Place(&self.waiting);
            let looks = async {
                loop {
                    tokio::time::sleep(LOOK).await;
                    self.look();
                }
            };
            tokio::select! {
                _ = news.changed() => {}
                () = tokio::time::sleep(wait.min(HOLD)) => {}
                () = looks => {}
            }
        }
        Some(self.status())
    }

    fn status(&self) -> Status {
        let now = (self.now)();
        let last = self.last();
        Status {
            v: VERSION,
            boot: self.boot.clone(),
            rev: *self.rev.borrow(),
            state: self.jarvis.state(),
            speaking: self.jarvis.is_speaking(),
            approval: self.jarvis.asked(),
            outcome: last.outcome.clone().map(|one| Ended {
                ago_ms: now - one.ago_ms,
                ..one
            }),
            alert: last.alert.clone().map(|one| Alert {
                ago_ms: now - one.ago_ms,
                ..one
            }),
            camera: self.jarvis.camera(),
        }
    }
}
