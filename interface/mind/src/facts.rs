//! What goes between JARVIS and this program (system/mindFeed.ts).

use serde::{Deserialize, Serialize};

/// The version of the connector this program understands (`MIND_VERSION`).
pub const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Unknown,
    Healthy,
    Stale,
    Degraded,
    Failing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartId {
    WakeWord,
    Hearing,
    Voice,
    LanguageModel,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub id: PartId,
    pub state: State,
    pub blocked: bool,
    pub key_missing: bool,
    pub last_ok: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    pub name: String,
    pub off: bool,
    /// Counted since JARVIS's connector started.
    pub ok: u64,
    pub failed: u64,
    pub failures_in_row: u64,
    pub last_ok_at: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Facts {
    pub v: u32,
    /// Another one means that JARVIS was restarted and counts from zero.
    pub boot: String,
    pub rev: u64,
    /// JARVIS's clock, in milliseconds; every time in the facts is by it.
    pub now: u64,
    pub parts: Vec<Part>,
    pub tools: Vec<Tool>,
    /// JARVIS before phase 6 does not tell them.
    #[serde(default)]
    pub goals: Vec<Goal>,
}

/// A background goal: when, not what.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    pub id: String,
    pub due_at: Option<u64>,
    /// It waits for the owner: an approval, a check, or it is stuck.
    pub needs_you: bool,
    /// When it last changed.
    pub at: u64,
    pub ended: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    /// It worked, not long ago, and has not failed since.
    Works,
    /// It worked once; there is no fresh proof.
    WorkedBefore,
    Fails,
    /// Something it needs is missing: its program, its key, or another part.
    Blocked,
    /// It cannot run on this computer.
    Off,
    NeverTried,
}

/// How much the counted results say about a tool. Not a percentage: a small
/// number of results is little proof, however good they are.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Proof {
    /// It worked often, and almost always.
    Enough,
    Little,
    /// It has never worked.
    None,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PartPicture {
    pub id: PartId,
    pub standing: Standing,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolPicture {
    pub name: String,
    pub standing: Standing,
    pub ok: u64,
    pub failed: u64,
    pub failures_in_row: u64,
    pub proof: Proof,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Picture {
    pub v: u32,
    pub boot: String,
    pub parts: Vec<PartPicture>,
    pub tools: Vec<ToolPicture>,
}
