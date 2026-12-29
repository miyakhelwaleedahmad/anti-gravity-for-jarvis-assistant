//! Between JARVIS and its self-aware layer (`system/mindFeed.ts`). Out go names
//! of JARVIS's own tools and goals, fixed words, numbers and times. In come the
//! layer's picture, the plain name of the program in front, and proposals. No
//! request, no answer, no window title and no error text goes either way, so
//! nothing private leaves here, and nothing that comes can be read as an order.
//!
//! It allows and refuses nothing. A picture that is not renewed is forgotten.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_health::Time;
use jarvis_health::first::{Answer, Kind};
use jarvis_health::heal::Later;
use jarvis_health::improve::{ChangeFacts, IssueFacts};
use jarvis_health::ledger::{Part, State, Status, is_fault};
use jarvis_health::now::{Owner, Scene};
use jarvis_mind::facts::{PartId, PartPicture, Picture, Proof, Standing, ToolPicture};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::watch;

use crate::keys::secret;

const VERSION: u32 = 1;
pub const HOLD: Duration = Duration::from_secs(10);
/// Changes that come together are sent together.
const GATHER: Duration = Duration::from_millis(300);
/// Nobody tells of a voice program that went away, so it is looked at while the layer waits.
const LOOK: Duration = Duration::from_secs(1);
/// So long a picture counts that is not renewed, in milliseconds.
const KEPT: i64 = 90_000;
const TOOLS: usize = 400;
const GOALS: usize = 100;

const PARTS: [(Part, PartId); 4] = [
    (Part::WakeToStt, PartId::WakeWord),
    (Part::SttToBrain, PartId::Hearing),
    (Part::BrainToTts, PartId::Voice),
    (Part::BrainToLlm, PartId::LanguageModel),
];

/// The name of a program: letters, digits and a few signs, and not a sentence.
fn is_a_name(name: &str) -> bool {
    let is_one = |c: char| c.is_alphanumeric() || " ._+-".contains(c);
    (1..=40).contains(&name.chars().count()) && name.chars().all(is_one)
}

/// A background goal: when, and not what.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalFacts {
    pub id: String,
    pub due_at: Option<i64>,
    /// It waits for the owner.
    pub needs_you: bool,
    pub at: i64,
    pub ended: bool,
}

#[derive(Clone, Debug)]
pub struct Tool {
    pub name: String,
    /// It cannot run on this PC.
    pub off: bool,
}

/// JARVIS, as the layer needs it.
pub trait Known: Send + Sync {
    fn part(&self, part: Part) -> Status;
    fn has_model_key(&self) -> bool;
    fn tools(&self) -> Vec<Tool>;
    /// Those that are open, or ended within a day.
    fn goals(&self) -> Vec<GoalFacts>;
    fn repairs(&self) -> (Vec<IssueFacts>, Vec<ChangeFacts>);
    /// What the layer thinks of repairs. `Err`: why it is not taken.
    fn improve<'a>(&'a self, propose: &'a Value, judged: &'a Value) -> Later<'a, Result<(), String>>;
    /// A subject JARVIS could speak of.
    fn suggest<'a>(&'a self, kind: Kind, about: &'a str, since: Option<i64>) -> Later<'a, Answer>;
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PartFacts {
    id: PartId,
    state: State,
    failures_in_row: usize,
    blocked: bool,
    backup_answers: bool,
    key_missing: bool,
    last_at: Option<i64>,
    last_ok: Option<bool>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Counts {
    ok: u64,
    failed: u64,
    checked_ok: u64,
    checked_failed: u64,
    failures_in_row: u64,
    last_ok_at: Option<i64>,
    last_failed_at: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
struct ToolFacts {
    name: String,
    off: bool,
    #[serde(flatten)]
    counts: Counts,
}

#[derive(Clone, Debug, Serialize)]
pub struct Facts {
    v: u32,
    pub boot: String,
    pub rev: u64,
    now: i64,
    since: i64,
    parts: Vec<PartFacts>,
    tools: Vec<ToolFacts>,
    goals: Vec<GoalFacts>,
    issues: Vec<IssueFacts>,
    changes: Vec<ChangeFacts>,
}

#[derive(Default)]
struct Heard {
    counts: HashMap<String, Counts>,
    /// What can change without being told.
    outline: String,
    picture: Option<(Picture, i64)>,
    scene: Option<Scene>,
}

pub struct Layer {
    now: Time,
    jarvis: Arc<dyn Known>,
    pub boot: String,
    since: i64,
    rev: watch::Sender<u64>,
    /// Counts the questions: a new one takes the place of one that waits.
    asked: watch::Sender<u64>,
    questions: AtomicU64,
    heard: Mutex<Heard>,
}

impl Layer {
    pub fn new(jarvis: Arc<dyn Known>, now: Time) -> Self {
        let me = Self {
            since: now(),
            now,
            jarvis,
            boot: secret(),
            rev: watch::Sender::new(1),
            asked: watch::Sender::new(0),
            questions: AtomicU64::new(0),
            heard: Mutex::default(),
        };
        let outline = me.outline();
        me.heard().outline = outline;
        me
    }

    fn heard(&self) -> MutexGuard<'_, Heard> {
        self.heard.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // ── What JARVIS tells ────────────────────────────────────────────────────

    /// A part did something, or a goal or a problem changed.
    pub fn changed(&self) {
        self.rev.send_modify(|rev| *rev += 1);
    }

    /// A tool was called. `error`: why it did not work.
    pub fn called(&self, tool: &str, error: Option<&str>, at: i64) {
        // A refusal or a wrong wish is no fault of the tool.
        if error.is_some_and(|why| !is_fault(why)) {
            return;
        }
        let mut heard = self.heard();
        let counts = heard.counts.entry(tool.to_owned()).or_default();
        if error.is_none() {
            counts.ok += 1;
            counts.failures_in_row = 0;
            counts.last_ok_at = Some(at);
        } else {
            counts.failed += 1;
            counts.failures_in_row += 1;
            counts.last_failed_at = Some(at);
        }
        drop(heard);
        self.changed();
    }

    /// Somebody looked whether a tool did what it said.
    pub fn checked(&self, tool: &str, is_so: bool) {
        let mut heard = self.heard();
        let counts = heard.counts.entry(tool.to_owned()).or_default();
        if is_so {
            counts.checked_ok += 1;
        } else {
            counts.checked_failed += 1;
        }
        drop(heard);
        self.changed();
    }

    fn outline(&self) -> String {
        let parts = PARTS.map(|(part, _)| {
            let status = self.jarvis.part(part);
            format!("{:?} {}", status.state, status.blocked_by.is_some())
        });
        format!("{parts:?} {}", self.jarvis.has_model_key())
    }

    fn look(&self) {
        let outline = self.outline();
        let mut heard = self.heard();
        if heard.outline != outline {
            heard.outline = outline;
            drop(heard);
            self.changed();
        }
    }

    // ── What the layer asks ──────────────────────────────────────────────────

    /// What is so now, or after the next change.
    pub async fn facts(&self, after: u64, wait: Duration) -> Facts {
        let me = self.questions.fetch_add(1, Ordering::Relaxed) + 1;
        self.asked.send_modify(|asked| *asked = me.max(*asked));
        self.look();
        let mut news = self.rev.subscribe();
        if after == *news.borrow_and_update() && !wait.is_zero() {
            let change = async {
                if news.changed().await.is_ok() {
                    tokio::time::sleep(GATHER).await;
                }
            };
            let looks = async {
                loop {
                    tokio::time::sleep(LOOK).await;
                    self.look();
                }
            };
            let mut asked = self.asked.subscribe();
            let newer = asked.wait_for(|asked| *asked > me);
            tokio::select! {
                () = change => {}
                () = tokio::time::sleep(wait.min(HOLD)) => {}
                () = looks => {}
                _ = newer => {}
            }
        }
        self.read()
    }

    fn read(&self) -> Facts {
        let parts = PARTS.map(|(part, id)| {
            let status = self.jarvis.part(part);
            PartFacts {
                id,
                state: status.state,
                failures_in_row: status.failures_in_row,
                blocked: status.blocked_by.is_some(),
                backup_answers: status.backup_answers,
                key_missing: id == PartId::LanguageModel && !self.jarvis.has_model_key(),
                last_at: status.last.as_ref().map(|did| did.at),
                last_ok: status.last.as_ref().map(|did| did.ok),
            }
        });
        let tools = {
            let heard = self.heard();
            let counts = |name: &str| heard.counts.get(name).cloned().unwrap_or_default();
            let tools = self.jarvis.tools().into_iter();
            tools
                .map(|tool| ToolFacts {
                    counts: counts(&tool.name),
                    name: tool.name,
                    off: tool.off,
                })
                .collect()
        };
        let (issues, changes) = self.jarvis.repairs();
        let mut goals = self.jarvis.goals();
        goals.truncate(GOALS);
        Facts {
            v: VERSION,
            boot: self.boot.clone(),
            rev: *self.rev.borrow(),
            now: (self.now)(),
            since: self.since,
            parts: parts.into(),
            tools,
            goals,
            issues,
            changes,
        }
    }

    /// Takes the layer's picture.
    ///
    /// # Errors
    /// Why it is not taken.
    pub fn take_picture(&self, body: &Value) -> Result<(), &'static str> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct One {
            name: String,
            standing: Standing,
            ok: u64,
            failed: u64,
            /// From the layer's 0.5.0 on, and the next one too.
            #[serde(default)]
            failures_in_row: Option<u64>,
            #[serde(default)]
            proof: Option<Proof>,
        }
        if body["v"] != VERSION {
            return Err("another version");
        }
        if body["boot"] != self.boot.as_str() {
            return Err("about another run of JARVIS");
        }
        let (Some(parts), Some(tools)) = (body["parts"].as_array(), body["tools"].as_array()) else {
            return Err("not a picture");
        };
        if tools.len() > TOOLS {
            return Err("not a picture");
        }
        let mut picture = Picture {
            v: VERSION,
            boot: self.boot.clone(),
            parts: Vec::new(),
            tools: Vec::new(),
        };
        for part in parts {
            let part: PartPicture = serde_json::from_value(part.clone()).map_err(|_| "an unknown part")?;
            if picture.parts.iter().any(|known| known.id == part.id) {
                return Err("an unknown part");
            }
            picture.parts.push(part);
        }
        let mut names: HashSet<String> = self.jarvis.tools().into_iter().map(|tool| tool.name).collect();
        for tool in tools {
            let tool: One = serde_json::from_value(tool.clone()).map_err(|_| "an unknown tool")?;
            if !names.remove(&tool.name) {
                return Err("an unknown tool");
            }
            picture.tools.push(ToolPicture {
                name: tool.name,
                standing: tool.standing,
                ok: tool.ok,
                failed: tool.failed,
                failures_in_row: tool.failures_in_row.unwrap_or_default(),
                proof: tool.proof.unwrap_or(Proof::Little),
            });
        }
        self.heard().picture = Some((picture, (self.now)()));
        Ok(())
    }

    /// The layer's picture and when it came, while it is fresh.
    pub fn picture(&self) -> Option<(Picture, i64)> {
        let now = (self.now)();
        self.heard().picture.clone().filter(|(_, at)| now - at <= KEPT)
    }

    /// Takes what the layer sees at the PC.
    ///
    /// # Errors
    /// Why it is not taken.
    pub fn take_scene(&self, body: &Value) -> Result<(), &'static str> {
        if body["v"] != VERSION {
            return Err("another version");
        }
        let app = match &body["app"] {
            Value::Null if body.get("app").is_some() => None,
            Value::String(name) if is_a_name(name) => Some(name.clone()),
            _ => return Err("not a program name"),
        };
        let owner = match body["owner"].as_str() {
            Some("here") => Owner::Here,
            Some("away") => Owner::Away,
            Some("locked") => Owner::Locked,
            _ => return Err("not a scene"),
        };
        let (Some(private), Some(full_screen)) = (body["private"].as_bool(), body["fullScreen"].as_bool()) else {
            return Err("not a scene");
        };
        let at = (self.now)();
        let since = |name: &str| {
            let seconds = body[name].as_i64().filter(|seconds| (0..100_000_000).contains(seconds));
            seconds.map(|seconds| at - seconds * 1_000)
        };
        self.heard().scene = Some(Scene {
            app,
            private,
            owner,
            full_screen,
            app_since: since("appSeconds"),
            owner_since: since("ownerSeconds"),
            at,
        });
        Ok(())
    }

    /// What the layer sees at the PC, while it is fresh.
    pub fn scene(&self) -> Option<Scene> {
        let now = (self.now)();
        self.heard().scene.clone().filter(|scene| now - scene.at <= KEPT)
    }

    /// Takes a subject the layer proposes. `None`: it is none.
    pub async fn suggest(&self, body: &Value) -> Option<Answer> {
        if body["v"] != VERSION || body["boot"] != self.boot.as_str() {
            return None;
        }
        let kind: Kind = serde_json::from_value(body["kind"].clone()).ok()?;
        let about = body["about"].as_str()?;
        let since = match &body["since"] {
            Value::Null => None,
            other => Some(other.as_i64()?),
        };
        // Only something JARVIS itself told the layer of.
        let is_known = match kind {
            Kind::WhileAway => about.is_empty(),
            Kind::ToolStopped => self.jarvis.tools().iter().any(|tool| tool.name == about),
            Kind::GoalDue | Kind::GoalNeedsYou => self.jarvis.goals().iter().any(|goal| goal.id == about),
        };
        if !is_known {
            return None;
        }
        Some(self.jarvis.suggest(kind, about, since).await)
    }

    /// Takes what the layer says about repairs.
    ///
    /// # Errors
    /// Why it is not taken.
    pub async fn improve(&self, body: &Value) -> Result<(), String> {
        if body["v"] != VERSION || body["boot"] != self.boot.as_str() {
            return Err("about another run of JARVIS".into());
        }
        self.jarvis.improve(&body["propose"], &body["judged"]).await
    }
}
