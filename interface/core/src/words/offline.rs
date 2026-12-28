//! What JARVIS can still do and say when no language model answers
//! (`core/offlinePlan.ts`). Fixed words only; everything else says that no
//! model can be reached. A chosen tool goes through the guard like every other.

use jarvis_base::numbers::trim;
use jarvis_base::{hits, pattern, replaced};
use serde::Serialize;
use serde_json::{Value, json};

use super::camera;
use super::tools::{ABOUT_THE_OWNER, IMPROVE_WORDS, QUIET_WORDS, one_app};

pattern!(
    NOW,
    r"\bwhat(?: am|'m| m) i (?:doing|working on|looking at|using|busy with)\b|\bwhat(?:'s| is|s) (?:going on|in front)\b"
);
pattern!(
    EARLIER_DAY,
    r"\bwhat did (?:i|we) (?:ask|say|do|tell)\b.*?\b(today|yesterday)\b"
);
pattern!(
    /// "remember that my favourite colour is blue": one thing, one short value, nothing after it.
    PLAIN_FACT, r"^(?:please )?remember (?:that )?my (favou?rite [a-z ]{2,24}|name|birthday|age|university|home city|city) is ([\p{L}\p{N}][\p{L}\p{N} '-]{0,40})$", "iu");
pattern!(
    PLAIN_HOME,
    r"^(?:please )?remember (?:that )?i live in ([\p{L}][\p{L} '-]{1,40})$",
    "iu"
);
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Use {
    pub tool: &'static str,
    pub args: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Offline {
    Use(Use),
    /// The tasks of a day are read out: "today" or "yesterday".
    TellTasks {
        day: String,
    },
    /// Which program is in front, and the next goal.
    TellNow,
}

/// "Do you know my face.": without the signs at the end.
fn bare(input: &str) -> String {
    trim(&replaced!(trim(input), r"[.!?]+$", "", "")).to_owned()
}

/// The owner's own words for the camera: their face, a photo, one look. Used
/// also when a model answers: offered the one tool for it, a model said "I know
/// you, sir" and never looked (owner's PC, 2026-12-28).
pub fn for_camera(input: &str, face_known: bool) -> Option<Use> {
    // A plan made anew after a failure: not the same step once more.
    if input.contains("[SYSTEM NOTE:") {
        return None;
    }
    let asked = bare(input);
    let tool = if camera::face(&asked, face_known).is_some() {
        "owner_face"
    } else if hits!(r"\b(?:and|then)\b", "i", &asked) {
        return None;
    } else if camera::asks_for_photo(&asked) {
        "take_photo"
    } else if camera::look(&asked).is_some() {
        "look_through_camera"
    } else {
        return None;
    };
    Some(Use { tool, args: json!({}) })
}

pub fn offline(input: &str, face_known: bool) -> Option<Offline> {
    let asked = bare(input);
    let clean = asked.to_lowercase().replace('’', "'");
    let run = |tool, args| Some(Offline::Use(Use { tool, args }));
    if let Some(hit) = PLAIN_FACT.find(&asked) {
        let relation = replaced!(&trim(hit.text(1)).to_uppercase(), r"\s+", "g", "_");
        return run(
            "save_relation",
            json!({ "entity1": "User", "relation": relation, "entity2": trim(hit.text(2)) }),
        );
    }
    if let Some(hit) = PLAIN_HOME.find(&asked) {
        return run(
            "save_relation",
            json!({ "entity1": "User", "relation": "LIVES_IN", "entity2": trim(hit.text(1)) }),
        );
    }
    if let Some(app) = one_app(&asked) {
        return run("control_app", json!(app));
    }
    if let Some(camera) = for_camera(input, face_known) {
        return Some(Offline::Use(camera));
    }
    // "Do not", "write", "forget": a change needs the words understood, not only found.
    if IMPROVE_WORDS.hits(&clean) && !hits!(r"\bwrite\b", &clean) {
        return run("improvements", json!({ "action": "list" }));
    }
    if QUIET_WORDS.hits(&clean.replace('\'', " ")) {
        let off = hits!(
            r"\b(?:be quiet|(?:do not|don'?t|never) (?:you )?(?:speak|talk)|quiet mode(?: on)?$|turn off speak)",
            &clean
        ) && !hits!(r"\bquiet mode off\b", &clean);
        return run("speak_first", json!({ "action": if off { "off" } else { "status" } }));
    }
    if let Some(hit) = EARLIER_DAY.find(&clean) {
        return Some(Offline::TellTasks {
            day: hit.text(1).to_owned(),
        });
    }
    if NOW.hits(&clean) {
        return Some(Offline::TellNow);
    }
    if ABOUT_THE_OWNER.hits(&clean.replace('\'', "")) {
        return run("search_memory", json!({ "query": asked }));
    }
    None
}
