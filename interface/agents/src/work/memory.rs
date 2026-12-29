//! What JARVIS remembers (`behaviors/memory.ts`). Before something new is kept,
//! a helper looks whether it is known already.

use jarvis_base::{found, hits, replaced};
use jarvis_core::words::alike::alike;
use serde_json::{Value, json};

use super::tools::{of_memory, work};
use super::{Job, said};
use crate::crew::{Made, Trouble, Wanted};
use crate::roles::MEMORY_CHECK;

const SAME: f64 = 0.8;
const RELATED: f64 = 0.4;

/// "Remember that my sister lives in Lahore": what is to be kept.
fn to_remember(task: &str) -> Option<String> {
    let hit = found!(
        r"^\s*(?:please\s+)?(?:remember|note|keep in mind|save|don't forget)\s+(?:that\s+)?(.+?)[.!]?\s*$",
        "i",
        task
    )?;
    Some(hit.text(1).trim().to_owned()).filter(|fact| !fact.is_empty())
}

/// The lines of `search_memory`: "1. [importance: 3] fact".
fn facts(output: &str) -> Vec<String> {
    let lines = output.lines().map(|line| {
        replaced!(line, r"^\s*\d+\.\s*(\[[^\]]*\]\s*)?", "", "")
            .trim()
            .to_owned()
    });
    lines
        .filter(|line| !line.is_empty() && !hits!("^no relevant facts", "i", line))
        .collect()
}

/// Whether a fact is new, known, or changes one that is known.
fn propose(fact: &str, known: &[String]) -> Value {
    let mut best: Option<(&str, f64)> = None;
    for one in known {
        let score = alike(fact, one);
        if best.is_none_or(|(_, most)| score > most) {
            best = Some((one, score));
        }
    }
    match best {
        Some((existing, score)) if score >= RELATED => json!({
            "operation": if score >= SAME { "NONE" } else { "UPDATE" }, "fact": fact, "existing": existing,
            "similarity": (score * 100.0).round() / 100.0,
        }),
        _ => json!({"operation": "ADD", "fact": fact, "similarity": best.map_or(0.0, |(_, score)| score)}),
    }
}

pub(super) async fn check(job: &Job) -> Result<Made, Trouble> {
    let fact = said(job.input().get("fact").unwrap_or(&Value::Null), &job.description());
    let outcome = job.call("search_memory", json!({"query": fact, "top_k": 5})).await?;
    if !outcome.success {
        let code = outcome.code();
        let why = if code.is_empty() { &outcome.output } else { code };
        let made = Made::new(format!("could not search memory: {why}"), 0.2);
        return Ok(made.but(vec!["search_memory failed".into()]));
    }
    let proposal = propose(&fact, &facts(&outcome.output));
    let existing = said(&proposal["existing"], "");
    let summary = match proposal["operation"].as_str() {
        Some("ADD") => "New: nothing similar is remembered.".into(),
        Some("NONE") => format!("Already remembered: \"{existing}\"."),
        _ => format!("Related to \"{existing}\"; the new detail would update it."),
    };
    Ok(Made::new(summary, 0.8).with(json!({ "proposal": proposal })))
}

pub(super) async fn search(job: &Job) -> Result<Made, Trouble> {
    work(job, &of_memory(false)).await
}

pub(super) async fn specialist(job: &Job) -> Result<Made, Trouble> {
    let Some(fact) = to_remember(&job.description()) else {
        return work(job, &of_memory(true)).await;
    };
    let mut proposal = Value::Null;
    let mut limitations = Vec::new();
    let wanted = Wanted::new(
        MEMORY_CHECK,
        format!("Check against memory: {fact}"),
        "check for duplicates before storing",
    );
    match job.help(wanted.given(json!({ "fact": fact }))) {
        Err(refused) => limitations.push(refused.reasons.join("; ")),
        Ok(helper) => {
            let done = job.wait(&[helper]).await;
            proposal = done[0].data.get("proposal").cloned().unwrap_or_default();
            if proposal.is_null() {
                limitations.push(format!("consistency check {}", done[0].status.low()));
            }
        }
    }
    let existing = said(&proposal["existing"], "");
    let operation = proposal["operation"].as_str().unwrap_or_default().to_owned();
    let known = if proposal.is_null() {
        json!({})
    } else {
        json!({ "proposal": proposal })
    };
    if operation == "NONE" {
        let summary = format!("I already remember that: \"{existing}\". Nothing new was stored.");
        return Ok(Made::new(summary, 0.85).but(limitations).with(known));
    }
    // New, or a change, or nobody could look: the model may keep it, through the guard.
    let mut made = work(job, &of_memory(true)).await?;
    if operation == "UPDATE" {
        made.summary += &format!("\n(This updates what I had: \"{existing}\".)");
    }
    limitations.append(&mut made.limitations);
    Ok(made.but(limitations).with(known))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fact_is_new_known_or_a_change() {
        let known = facts("1. [importance: 5] My sister lives in Lahore\n2. The owner likes tea\n");
        assert_eq!(known, ["My sister lives in Lahore", "The owner likes tea"]);
        assert!(facts("No relevant facts found.").is_empty());
        let is = |fact: &str| propose(fact, &known)["operation"].clone();
        assert_eq!(is("my sister lives in Lahore"), "NONE");
        assert_eq!(is("my sister lives in Karachi now"), "UPDATE");
        assert_eq!(is("the exam is on Friday"), "ADD");
        let fact = to_remember("Please remember that the exam is on Friday.");
        assert_eq!(fact.as_deref(), Some("the exam is on Friday"));
        assert_eq!(to_remember("what do you remember"), None);
    }
}
