//! The questions about errors of the past, for `memory_brain`
//! (`core/tools/secondBrainTool.ts`).

use std::sync::Arc;

use jarvis_base::text::first;
use jarvis_hands::notes::Errors;
use jarvis_hands::report::Report;
use jarvis_health::problems::{Problem, Problems, State};
use jarvis_memory::polarity::terms;
use serde_json::{Value, json};

pub struct Past(pub Arc<Problems>);

fn place(issue: &Problem) -> String {
    let at = &issue.source_location;
    let line = at.line_of().unwrap_or_else(|| "location unknown".into());
    match at.column.filter(|_| at.known().is_some()) {
        Some(column) => format!("{line}:{column}"),
        None => line,
    }
}

fn plural(n: u64, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn ago(issue: &Problem, now: i64) -> String {
    let minutes = ((now - issue.last_seen()) + 30_000).div_euclid(60_000);
    let hours = (minutes + 30).div_euclid(60);
    if minutes < 60 {
        format!("{} ago", plural(minutes.unsigned_abs(), "minute"))
    } else if hours < 48 {
        format!("{} ago", plural(hours.unsigned_abs(), "hour"))
    } else {
        format!("on {}", first(&issue.last_seen, 10))
    }
}

/// Solved, with a proof.
fn proof(issue: &Problem) -> Option<&str> {
    let proof = issue.verification.as_ref().filter(|proof| proof.passed)?;
    (issue.status == State::Resolved).then_some(proof.evidence.as_str())
}

fn told(issue: &Problem) -> Value {
    json!({"issueId": issue.issue_id, "status": issue.status, "component": issue.component, "where": place(issue)})
}

impl Errors for Past {
    fn find(&self, about: &str) -> Report {
        let all = self.0.all();
        let words = terms(about);
        let mut found: Vec<(usize, &Problem)> = all
            .iter()
            .map(|issue| {
                let kind = serde_json::to_value(issue.category).unwrap_or_default();
                let text = [
                    &issue.summary,
                    &issue.component,
                    &issue.signature,
                    issue.tool.as_deref().unwrap_or_default(),
                    issue.source_location.file.as_deref().unwrap_or_default(),
                    kind.as_str().unwrap_or_default(),
                ]
                .join(" ")
                .to_lowercase();
                (words.iter().filter(|word| text.contains(word.as_str())).count(), issue)
            })
            .filter(|(points, _)| words.is_empty() || *points > 0)
            .collect();
        if !words.is_empty() {
            found.sort_by(|(a, x), (b, y)| b.cmp(a).then_with(|| y.last_seen.cmp(&x.last_seen)));
        }
        found.truncate(3);
        let good = Report::good("find_error");
        let Some((_, issue)) = found.first() else {
            return good.with(
                "message",
                if about.trim().is_empty() {
                    "I have no errors on record, sir."
                } else {
                    "I have no record of an error like that, sir."
                },
            );
        };
        let end = match proof(issue) {
            Some(proof) => format!(" It was resolved, verified by: {proof}."),
            None => format!(" It is {}.", issue.status.name().to_lowercase()),
        };
        let back = match issue.recurrence_count {
            0 => String::new(),
            n => format!(", came back {}", plural(n, "time")),
        };
        let message = format!(
            "The last time was {}, sir: {} in {} ({}), {}{back}.{end}",
            ago(issue, self.0.now()),
            issue.summary,
            issue.component,
            place(issue),
            plural(issue.occurrence_count, "occurrence"),
        );
        let issues: Vec<Value> = found
            .iter()
            .map(|(_, issue)| {
                let mut one = told(issue);
                one["lastSeen"] = issue.last_seen.as_str().into();
                one
            })
            .collect();
        good.with("message", message).with("issues", issues)
    }

    fn lessons(&self, notes: &[(String, String)]) -> Report {
        let all = self.0.all();
        let solved: Vec<(&Problem, &str)> = all
            .iter()
            .filter_map(|issue| Some((issue, proof(issue)?)))
            .take(5)
            .collect();
        let good = Report::good("lessons");
        if solved.is_empty() && notes.is_empty() {
            return good.with("message", "I have no verified lessons from failures yet, sir.");
        }
        let parts: Vec<String> = solved
            .iter()
            .take(3)
            .map(|(issue, proof)| {
                format!(
                    "{}: {} — fixed and verified by {}",
                    issue.component,
                    first(&issue.summary, 80),
                    first(proof, 80)
                )
            })
            .collect();
        let titles = || {
            notes
                .iter()
                .map(|(_, title)| title.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        };
        let parts = if parts.is_empty() { titles() } else { parts.join("; ") };
        let fixes = solved.len();
        let more = match notes.len() {
            0 => String::new(),
            n => format!(" and {}", plural(n as u64, "lesson note")),
        };
        let message = format!(
            "From {fixes} verified fix{}{more}, sir: {parts}.",
            if fixes == 1 { "" } else { "es" }
        );
        let paths: Vec<&str> = notes.iter().map(|(path, _)| path.as_str()).collect();
        good.with("message", message).with("lessonNotes", json!(paths))
    }

    fn unresolved(&self) -> Report {
        let open = self.0.active();
        let good = Report::good("unresolved");
        if open.is_empty() {
            return good
                .with("message", "There are no unresolved errors, sir.")
                .with("issues", json!([]));
        }
        let now = self.0.now();
        let top: Vec<String> = open
            .iter()
            .take(3)
            .map(|issue| {
                let state = issue.status.name().to_lowercase();
                format!(
                    "{}: {} ({state}, last {})",
                    issue.component,
                    first(&issue.summary, 70),
                    ago(issue, now)
                )
            })
            .collect();
        let message = format!(
            "{}, sir. {}.",
            plural(open.len() as u64, "unresolved error"),
            top.join("; ")
        );
        let issues: Vec<Value> = open.iter().take(10).map(told).collect();
        good.with("message", message).with("issues", issues)
    }
}
