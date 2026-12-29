//! Checking another agent's result (`behaviors/verify.ts`): by rules that need
//! no model, and by reading one of its sources again. A check that could not be
//! done is never counted as passed.

use jarvis_base::numbers::{fixed, trim};
use jarvis_base::pattern::Pattern;
use jarvis_base::{found, hits};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Job, said, tools};
use crate::board::{Finding, Settled};
use crate::crew::{Answer, Made, State, Trouble, Wanted};
use crate::roles::{EVIDENCE, RESEARCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Verified,
    Issues,
    /// The task itself did not end well.
    Unverified,
    /// Something could not be checked.
    Inconclusive,
}

impl Verdict {
    pub fn name(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Issues => "issues",
            Self::Unverified => "unverified",
            Self::Inconclusive => "inconclusive",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub note: String,
    /// It could not be done: not passed, and no fault found.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inconclusive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Verification {
    pub verdict: Verdict,
    pub checks: Vec<Check>,
    pub issues: Vec<String>,
    pub checked_by: String,
    pub at: i64,
}

/// The parts of a result that are checked.
pub(crate) fn to_check(answer: &Answer) -> Value {
    let findings = answer
        .findings
        .iter()
        .map(|one| json!({"text": one.text, "sourceIds": one.source_ids, "confidence": one.confidence}));
    let sources = answer
        .sources
        .iter()
        .map(|one| json!({"id": one.id, "title": one.title, "url": one.url}));
    let conflicts = answer
        .conflicts
        .iter()
        .map(|one| json!({"subject": one.subject, "attribute": one.attribute, "status": one.status}));
    json!({
        "specialistRole": answer.specialist.role, "status": answer.status, "answer": answer.answer,
        "confidence": answer.confidence, "findings": findings.collect::<Vec<_>>(),
        "sources": sources.collect::<Vec<_>>(), "conflicts": conflicts.collect::<Vec<_>>(),
        "limitations": answer.limitations,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Given {
    specialist_role: String,
    status: State,
    answer: String,
    confidence: f64,
    findings: Vec<GivenFinding>,
    sources: Vec<GivenSource>,
    conflicts: Vec<GivenConflict>,
    limitations: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GivenFinding {
    source_ids: Vec<String>,
    confidence: f64,
}

#[derive(Debug, Deserialize)]
struct GivenSource {
    id: String,
    #[serde(default)]
    url: String,
}

#[derive(Debug, Deserialize)]
struct GivenConflict {
    subject: String,
    attribute: String,
    status: Settled,
}

fn by_rules(given: &Given) -> Vec<Check> {
    let mut checks = Vec::new();
    let mut add = |name: &str, ok: bool, good: String, bad: String| {
        checks.push(Check {
            name: name.into(),
            ok,
            note: if ok { good } else { bad },
            inconclusive: false,
        });
    };
    let ended = format!("the task ended {}", given.status.low());
    let is_done = given.status == State::Completed;
    add("finished", is_done, "the task completed".into(), ended);
    let answer = trim(&given.answer);
    let answered = !answer.is_empty() && !hits!("^(no answer|not done|no rule matched)", "i", answer);
    add(
        "answered",
        answered,
        "there is an answer".into(),
        "there is no usable answer".into(),
    );
    let is_there = |id: &String| given.sources.iter().any(|source| source.id == *id);
    let lost = given
        .findings
        .iter()
        .filter(|one| !one.source_ids.iter().all(is_there))
        .count();
    add(
        "citations",
        lost == 0,
        "every cited source is present".into(),
        format!("{lost} finding(s) cite a source that is not in the result"),
    );
    if given.specialist_role == RESEARCH {
        let bare = given
            .findings
            .iter()
            .filter(|one| one.confidence >= 0.7 && one.source_ids.is_empty());
        let n = bare.count();
        add(
            "sourced",
            n == 0,
            "high-confidence findings have sources".into(),
            format!("{n} high-confidence finding(s) have no source"),
        );
    }
    let open: Vec<String> = given
        .conflicts
        .iter()
        .filter(|one| one.status != Settled::Resolved)
        .map(|one| format!("{} {}", one.subject, one.attribute))
        .collect();
    add(
        "conflicts",
        open.is_empty(),
        "no unsettled disagreement between sources".into(),
        format!("unsettled: {}", open.join(", ")),
    );
    let sure = fixed(given.confidence, 2);
    let nothing = given.findings.is_empty() && given.sources.is_empty();
    add(
        "confidence",
        !(given.confidence >= 0.8 && nothing),
        "confidence is backed by the evidence given".into(),
        format!("confidence {sure} with no findings or sources behind it"),
    );
    // What failed is told with the answer; the question is whether it made it less sure.
    let failed = given.limitations.iter().filter(|line| {
        hits!("refused|failed|budget|timed out|stopped early", "i", line) && !hits!("rules were used", "i", line)
    });
    let n = failed.count();
    let good = if n == 0 {
        "no tool failures".into()
    } else {
        format!("{n} tool failure(s) listed; confidence {sure} allows for them")
    };
    add(
        "failures weighed",
        n == 0 || given.confidence < 0.8,
        good,
        format!("confidence {sure} although {n} tool call(s) failed or were refused"),
    );
    checks
}

fn verdict(checks: &[Check]) -> Verdict {
    if checks.iter().any(|check| check.name == "finished" && !check.ok) {
        Verdict::Unverified
    } else if checks.iter().any(|check| !check.ok && !check.inconclusive) {
        Verdict::Issues
    } else if checks.iter().any(|check| check.inconclusive) {
        Verdict::Inconclusive
    } else {
        Verdict::Verified
    }
}

/// The verdict on a result, and what was not good.
#[cfg(test)]
pub(crate) fn looked(given: &Value) -> (&'static str, Vec<String>) {
    let checks = by_rules(&Given::deserialize(given).unwrap());
    let bad = checks.iter().filter(|check| !check.ok);
    (verdict(&checks).name(), bad.map(|check| check.name.clone()).collect())
}

/// "https://github.com/owner/name/tree/main": owner/name.
fn project_of(url: &str) -> Option<String> {
    let hit = found!(
        r"^https?:\/\/(?:www\.)?github\.com\/([A-Za-z0-9_.-]+)\/([A-Za-z0-9_.-]+?)(?:\.git)?(?:[/?#].*)?$",
        url
    )?;
    Some(format!("{}/{}", hit.text(1), hit.text(2)))
}

/// The licence the answer names beside the project.
fn stated_licence(answer: &str, project: &str) -> Option<String> {
    let name = project.split('/').nth(1)?;
    let name = Pattern::fixed(r"[.*+?^${}()|[\]\\]", "g").replace(name, r"\$&");
    let rule = format!(
        r"{name}[^\n]{{0,160}}?\b(MIT|Apache-2\.0|GPL-[23]\.0|AGPL-3\.0|BSD-[23]-Clause|MPL-2\.0|ISC|LGPL-[23]\.[01])\b"
    );
    let rule = Pattern::fixed(&rule, "i");
    rule.all(answer).next().map(|hit| hit.text(1).to_owned())
}

/// Reads one project again, and compares it with what the answer says.
pub(super) async fn evidence(job: &Job) -> Result<Made, Trouble> {
    let input = job.input();
    let repo = said(input.get("repo").unwrap_or(&Value::Null), "");
    let claimed = input.get("licence").and_then(Value::as_str);
    let outcome = job.call("github_repo", json!({ "repo": repo })).await?;
    let data: Value = serde_json::from_str(&outcome.output).unwrap_or(json!({}));
    if !outcome.success || data["success"] == false {
        let code = outcome.code();
        let why = said(&data["error"], if code.is_empty() { "failed" } else { code });
        let made = Made::new(format!("could not re-read {repo}: {why}"), 0.3);
        return Ok(made.with(json!({"reachable": false})));
    }
    let project = if data["repository"].is_object() {
        &data["repository"]
    } else {
        &data
    };
    let licence = project["license"].as_str().filter(|licence| !licence.is_empty());
    let is_same = match (claimed, licence) {
        (Some(claimed), Some(licence)) => claimed.eq_ignore_ascii_case(licence),
        _ => true,
    };
    let is_known = claimed.is_none() || licence.is_some();
    let mut summary = format!("{repo} exists");
    if let Some(licence) = licence {
        summary += &format!(", licence {licence}");
    }
    if let Some(claimed) = claimed {
        summary += &if !is_known {
            format!("; it states no licence, so the answer's licence ({claimed}) could not be confirmed")
        } else if is_same {
            "; matches the answer".into()
        } else {
            format!("; the answer says {claimed}")
        };
    }
    Ok(Made::new(summary, 0.9).with(json!({
        "reachable": true, "licence": licence, "claimed": claimed, "licenceOk": is_same, "licenceKnown": is_known,
    })))
}

fn not_checked(note: String) -> Check {
    Check {
        name: "source re-read".into(),
        ok: false,
        note: format!("not checked: {note}"),
        inconclusive: true,
    }
}

async fn read_again(job: &Job, repo: &str, answer: &str) -> Check {
    if !job.crew.scope(&job.root, &job.task).can_spawn {
        let why = format!("{repo} was not re-read (this agent may not create the Evidence Check Worker)");
        return not_checked(why);
    }
    let mut input = json!({ "repo": repo });
    if let Some(licence) = stated_licence(answer, repo) {
        input["licence"] = licence.into();
    }
    let task = format!("Re-read {repo} and compare it with the answer");
    let wanted = Wanted::new(EVIDENCE, task, "independent re-read of a cited source").given(input);
    let done = match job.help(wanted) {
        Ok(helper) => job.wait(&[helper]).await.remove(0),
        Err(refused) => return not_checked(refused.to_string()),
    };
    let is = |name: &str| done.data.get(name) == Some(&Value::Bool(true));
    if !done.is_good() || !is("reachable") {
        let why = if done.summary.is_empty() {
            "the worker did not finish"
        } else {
            &done.summary
        };
        return not_checked(why.into());
    }
    Check {
        name: "source re-read".into(),
        ok: is("licenceKnown") && is("licenceOk"),
        note: done.summary.clone(),
        inconclusive: !is("licenceKnown"),
    }
}

/// A result that was handed over is checked by rules, everything else with the tools.
pub(super) async fn specialist(job: &Job) -> Result<Made, Trouble> {
    let input = job.input();
    let Some(given) = input.get("verify") else {
        return tools::checking(job).await;
    };
    let given = Given::deserialize(given).map_err(|why| Trouble::Other(format!("nothing to check: {why}")))?;
    job.progress("checking the result");
    let mut checks = by_rules(&given);
    if let Some(repo) = given.sources.iter().find_map(|source| project_of(&source.url)) {
        checks.push(read_again(job, &repo, &given.answer).await);
    }
    let verdict = verdict(&checks);
    let lines = |inconclusive: bool| -> Vec<String> {
        checks
            .iter()
            .filter(|check| !check.ok && check.inconclusive == inconclusive)
            .map(|check| format!("{}: {}", check.name, check.note))
            .collect()
    };
    let (issues, open) = (lines(false), lines(true));
    let all: Vec<String> = issues.iter().chain(&open).cloned().collect();
    let more = if all.is_empty() {
        String::new()
    } else {
        format!(" — {}", all.join("; "))
    };
    let finding = Finding::new(format!("Verification: {}{more}", verdict.name()), 0.9, "verification");
    job.found(finding.with(json!({ "verdict": verdict })));
    let summary = match verdict {
        Verdict::Verified => format!("Verified: {} checks passed.", checks.len()),
        Verdict::Inconclusive => format!("Not fully verified; needs review: {}", open.join("; ")),
        Verdict::Unverified => format!("Not verified: {}", issues.join("; ")),
        Verdict::Issues => format!("Issues found: {}", issues.join("; ")),
    };
    let verification = Verification {
        verdict,
        checks,
        issues,
        checked_by: job.agent(),
        at: (job.crew.now)(),
    };
    Ok(Made::new(summary, 0.9).with(json!({ "verification": verification })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_licence_beside_the_project_is_the_one_that_is_checked() {
        let answer = "Take acme/cdp-kit, it is MIT. big/pilot has Apache-2.0.";
        assert_eq!(stated_licence(answer, "acme/cdp-kit").as_deref(), Some("MIT"));
        assert_eq!(stated_licence(answer, "big/pilot").as_deref(), Some("Apache-2.0"));
        assert_eq!(stated_licence("no word of it", "a/b"), None);
        assert_eq!(project_of("https://www.github.com/a/b.git").as_deref(), Some("a/b"));
        assert_eq!(project_of("https://github.com/a/b/tree/x?y").as_deref(), Some("a/b"));
        assert_eq!(project_of("https://example.com/github.com/a/b"), None);
    }
}
