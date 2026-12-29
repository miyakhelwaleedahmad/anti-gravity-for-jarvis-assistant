//! The owner's tools for JARVIS itself (`core/tools/selfCheckTool.ts`,
//! `selfRepairTool.ts`, `improvementsTool.ts`, `speakFirstTool.ts`).

use serde_json::{Value, json};

use crate::first::{FirstWords, Mode, Verdict};
use crate::improve::{Improvements, told};

fn no(why: &str) -> Value {
    json!({"success": false, "error": why})
}

/// `improvements`. `is_owner`: an agent may read, and nothing more.
pub fn improve(it: &Improvements, action: &str, id: &str, is_owner: bool) -> Value {
    let list = it.view();
    if action == "list" {
        let items = list.iter().take(10).map(|one| {
            json!({
                "id": one.id, "part": one.part, "why": one.why, "times": one.times,
                "repair": one.repair.as_ref().map(|repair| repair.result),
            })
        });
        let items: Vec<Value> = items.collect();
        return json!({"success": true, "message": told(&list), "items": items});
    }
    if !is_owner {
        return no("Only the owner can change this.");
    }
    let first = list.first().map(|one| one.id.as_str()).unwrap_or_default();
    let id = if id.trim().is_empty() { first } else { id.trim() };
    if !list.iter().any(|one| one.id == id) {
        return no("There is no such proposal.");
    }
    match action {
        "write" => match it.write(id) {
            Ok(path) => {
                tracing::info!("the proposal for {id} is in {}", path.display());
                let said = "The proposal is written down, sir. The path is in the console.";
                json!({"success": true, "id": id, "path": path, "message": said})
            }
            Err(why) => no(&why),
        },
        "not_now" => {
            it.not_now(id);
            json!({"success": true, "id": id, "message": "I will leave that for 30 days, sir."})
        }
        "done" => {
            it.done(id);
            json!({"success": true, "id": id, "message": "Good, sir. I will count whether it still happens."})
        }
        _ => no(&format!("Unknown action \"{}\"", crate::clip(action, 20))),
    }
}

/// `speak_first`. `is_owner`: only the owner decides it, and no agent.
pub fn speak_first(it: &FirstWords, action: &str, id: &str, is_owner: bool) -> Value {
    if action == "status" {
        let mode = it.mode();
        return json!({"success": true, "mode": mode, "message": mode.told()});
    }
    if !is_owner {
        return no("Only the owner can change this.");
    }
    let verdict = match action {
        "useful" => Some(Verdict::Useful),
        "unwanted" => Some(Verdict::Unwanted),
        _ => None,
    };
    if let Some(verdict) = verdict {
        return if it.judge(id, verdict) {
            json!({"success": true, "message": "Noted, sir."})
        } else {
            no("There is no such message.")
        };
    }
    let Some(mode) = Mode::named(action) else {
        return no(&format!("Unknown action \"{}\"", crate::clip(action, 20)));
    };
    it.set(mode);
    json!({"success": true, "mode": mode, "message": mode.told()})
}
