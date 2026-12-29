//! A note in the owner's vault for each problem (`core/obsidianMirror.ts`), to
//! read. `data/repairs/issues.json` counts, the note only shows it. A note that
//! JARVIS did not write is never touched.

use std::path::Path;

use jarvis_base::secrets::redact;
use jarvis_base::settings::Settings;
use jarvis_base::text::first;
use jarvis_base::{hits, replaced};
use jarvis_memory::vault::{Field, Head, Vault};
use serde::{Deserialize, Serialize};

use crate::problems::{Hint, Problem, State};

const ACTIVE: &str = "01 Active Errors";
const RESOLVED: &str = "02 Resolved Errors";
/// Where they were once.
const EARLIER: [&str; 2] = ["Repairs", "Repairs/Resolved"];

/// What became of the note.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mirrored {
    /// "disabled", "synced", "conflict" or "failed".
    pub sync_status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

/// The owner's notes, as the problems need them.
pub trait Mirror: Send + Sync {
    /// Writes a problem's note, or moves it.
    fn write(&self, issue: &Problem, at: &str) -> Mirrored;

    /// Notes that may help, at most three.
    ///
    /// # Errors
    /// Why nothing was searched.
    fn search(&self, question: &str) -> Result<Vec<Hint>, String>;

    /// The folder of the notes about problems.
    ///
    /// # Errors
    /// Why there is no vault.
    fn folder(&self) -> Result<String, String>;
}

/// The vault, for the problems.
pub struct Notes {
    vault: Vault,
    find: Find,
}

/// Finds notes: a question, and each note's path, title and points, the best first.
pub type Find = Box<dyn Fn(&str) -> Vec<(String, String, f64)> + Send + Sync>;

impl Notes {
    /// `data`: `data/brain`.
    pub fn new(settings: &Settings, data: &Path, find: Find) -> Self {
        Self {
            vault: Vault::new(settings, data),
            find,
        }
    }
}

impl Mirror for Notes {
    fn write(&self, issue: &Problem, at: &str) -> Mirrored {
        let vault = match self.vault.open() {
            Ok(vault) => vault,
            Err(away) if away.not_set => {
                return Mirrored {
                    sync_status: "disabled".into(),
                    ..Mirrored::default()
                };
            }
            Err(away) => return failed(None, away.why, at),
        };
        if !hits!("^iss-[0-9a-f]{12}$", &issue.issue_id) {
            return failed(None, format!("unexpected issue id {}", issue.issue_id), at);
        }
        let closed = matches!(issue.status, State::Resolved | State::Cancelled);
        let (here, there) = if closed { (RESOLVED, ACTIVE) } else { (ACTIVE, RESOLVED) };
        let path = |folder: &str| format!("{folder}/{}.md", issue.issue_id);
        let shown = format!("JARVIS/{}", path(here));
        let (head, body) = (head(issue), body(issue));
        // A note of an earlier time has other numbers in its head; it is JARVIS's own all the same.
        let written = self.vault.write(&vault, &path(here), &issue.issue_id, &head, &body);
        if let Err(why) = written {
            if !why.contains("did not write") {
                return failed(Some(shown), why, at);
            }
            let why = "a note JARVIS did not write is at this path; it was left unchanged";
            return Mirrored {
                sync_status: "conflict".into(),
                ..failed(Some(shown), why.into(), at)
            };
        }
        for folder in std::iter::once(there).chain(EARLIER) {
            let old = self.vault.ours(&vault, &path(folder)).ok().flatten();
            if old.is_some_and(|note| note.ours && note.number() == issue.issue_id)
                && let Ok(place) = self.vault.place(&vault, &path(folder))
            {
                // The new one is written. An old one that stays does no harm.
                let _ = std::fs::remove_file(place);
            }
        }
        Mirrored {
            sync_status: "synced".into(),
            path: Some(shown),
            error: None,
            at: Some(at.to_owned()),
        }
    }

    fn search(&self, question: &str) -> Result<Vec<Hint>, String> {
        self.vault.open().map_err(|away| away.why)?;
        // The notes about problems would only find the problem itself.
        let is_own = |path: &str| hits!("^JARVIS/(?:01 Active Errors|02 Resolved Errors|Repairs)/", path);
        let found = (self.find)(question).into_iter();
        let found = found.filter(|(path, _, points)| *points >= 2.0 && !is_own(path));
        Ok(found.take(3).map(|(path, title, _)| Hint { path, title }).collect())
    }

    fn folder(&self) -> Result<String, String> {
        let vault = self.vault.open().map_err(|away| away.why)?;
        Ok(vault.join("JARVIS").join(ACTIVE).to_string_lossy().into_owned())
    }
}

fn failed(path: Option<String>, why: String, at: &str) -> Mirrored {
    Mirrored {
        sync_status: "failed".into(),
        path,
        error: Some(why),
        at: Some(at.to_owned()),
    }
}

fn head(issue: &Problem) -> Head {
    #[allow(clippy::cast_precision_loss, reason = "a handful")]
    let count = |n: u64| Field::Number(n as f64);
    let mut head = Head::new([
        ("jarvis_issue_id", issue.issue_id.as_str().into()),
        ("jarvis_managed", Field::Is(true)),
        ("jarvis_id", issue.issue_id.as_str().into()),
        ("jarvis_kind", "error".into()),
        ("jarvis_record", "repair-issue".into()),
        ("schema_version", Field::Number(1.0)),
        ("status", issue.status.name().into()),
        ("signature", issue.signature.as_str().into()),
        ("category", issue.category.name().into()),
        ("severity", issue.severity.name().into()),
        ("component", issue.component.as_str().into()),
        ("first_seen", issue.first_seen.as_str().into()),
        ("last_seen", issue.last_seen.as_str().into()),
        ("occurrences", count(issue.occurrence_count)),
        ("recurrences", count(issue.recurrence_count)),
    ]);
    if let Some(at) = &issue.resolved_at {
        head.set("resolved_at", at.as_str());
    }
    head.set("tags", Field::List(vec!["jarvis/repair".into()]));
    head
}

fn body(issue: &Problem) -> String {
    let place = &issue.source_location;
    let at = match place.line_of() {
        Some(line) => {
            let column = place.column.map(|n| format!(":{n}")).unwrap_or_default();
            let symbol = place
                .symbol
                .as_ref()
                .map(|name| format!(" in `{name}`"))
                .unwrap_or_default();
            format!("`{line}{column}`{symbol} (commit `{}`)", place.commit)
        }
        None => format!(
            "{}: {}",
            place.status(),
            place.reason.as_deref().unwrap_or("not stated")
        ),
    };
    let title = match issue.status {
        State::Resolved => "Resolved",
        State::Cancelled => "Closed",
        _ => "Open",
    };
    let mut lines = vec![
        format!("# {title}: {}", issue.component),
        String::new(),
        "> Written by JARVIS from its issue record (data/repairs/issues.json, the authority). Edits here are \
         overwritten."
            .into(),
        String::new(),
        format!("**Summary:** {}", issue.summary),
        String::new(),
        format!("**Where:** {at}"),
        String::new(),
        format!(
            "**Pipeline:** {} · **Tool:** {}",
            issue.pipeline.as_deref().unwrap_or("none"),
            issue.tool.as_deref().unwrap_or("none")
        ),
        String::new(),
    ];
    if let Some(why) = &issue.blocked_reason {
        lines.extend([format!("**Blocked:** {why}"), String::new()]);
    }
    if let Some(next) = &issue.next_action {
        lines.extend([format!("**Next action:** {next}"), String::new()]);
    }
    if let Some(proof) = &issue.verification {
        let how = if proof.passed { "passed" } else { "failed" };
        let line = format!("**Verification ({how}, {}):** {}", proof.at, proof.evidence);
        lines.extend([line, String::new()]);
    }
    let known = &issue.diagnosis;
    lines.extend(["## Diagnosis".into(), String::new()]);
    lines.push(format!(
        "- Confidence: {}; reproduced: {}",
        known.confidence.name(),
        known.reproduced
    ));
    lines.extend(known.facts.iter().map(|fact| format!("- Fact: {fact}")));
    lines.extend(known.hypotheses.iter().map(|text| format!("- Hypothesis: {text}")));
    lines.push(String::new());
    lines.extend(found(issue));
    lines.extend(["## Recent occurrences".into(), String::new()]);
    lines.push("| Time | Correlation | Location | Message |".into());
    lines.push("|---|---|---|---|".into());
    for one in &issue.recent[issue.recent.len().saturating_sub(10)..] {
        let at = one.source.line_of().unwrap_or_else(|| one.source.status().into());
        let said = one.message.replace('|', "\\|").replace('\n', " ");
        lines.push(format!(
            "| {} | {} | {at} | {} |",
            one.at,
            one.correlation_id,
            first(&said, 160)
        ));
    }
    lines.extend([String::new(), "## History".into(), String::new()]);
    for turn in &issue.history[issue.history.len().saturating_sub(20)..] {
        let from = turn.from.map_or("new", State::name);
        lines.push(format!("- {}: {from} → {} ({})", turn.at, turn.to.name(), turn.reason));
    }
    lines.push(String::new());
    redact(&lines.join("\n"))
}

/// What was looked up about it: other problems, causes, notes, tries.
fn found(issue: &Problem) -> Vec<String> {
    let known = &issue.diagnosis;
    let Some(at) = &known.analyzed_at else {
        return Vec::new();
    };
    let in_link = |text: &str| replaced!(text, r"[\[\]|\r\n]", "g", " ").trim().to_owned();
    let mut lines = vec![format!("_Investigated {at}._"), String::new()];
    let mut part = |title: &str, nothing: &str, some: Vec<String>| {
        lines.extend([format!("## {title}"), String::new()]);
        lines.extend(if some.is_empty() {
            vec![nothing.to_owned()]
        } else {
            some
        });
        lines.push(String::new());
    };
    let related = known.related.iter().flatten().map(|one| {
        let before = if one.resolved { " (fixed before)" } else { "" };
        format!("- [[{}]]{before}: {}", one.issue_id, one.reasons.join("; "))
    });
    part("Related errors", "- None found.", related.collect());
    let causes = known.causes.iter().flatten().flat_map(|one| {
        let others = one.issue_ids.iter().filter(|id| **id != issue.issue_id);
        let others: Vec<String> = others.map(|id| format!("[[{id}]]")).collect();
        let others = if one.issue_ids.len() > 1 {
            format!(" ({})", others.join(", "))
        } else {
            String::new()
        };
        [
            format!("- **{} confidence:** {}{others}", one.confidence.name(), one.cause),
            format!("  - Evidence: {}", one.evidence.join("; ")),
        ]
    });
    let nothing = "- None found: no evidence links this error to others.";
    part("Possible common causes", nothing, causes.collect());
    let notes = known.notes.iter().flatten().map(|note| {
        let path = replaced!(&note.path, r"\.md$", "i", "");
        format!("- [[{}|{}]]", in_link(&path), in_link(&note.title))
    });
    part("Notes that may help", "- None found in the vault.", notes.collect());
    let tries = known.attempts.iter().flatten();
    let tries = tries.map(|one| format!("- {} ({}): {}. {}", one.run_id, one.at, one.result, one.detail));
    part("Previous repair attempts", "- None.", tries.collect());
    lines
}

/// No vault: for tests, and where there is none.
pub struct Nowhere;

impl Mirror for Nowhere {
    fn write(&self, _: &Problem, _: &str) -> Mirrored {
        Mirrored {
            sync_status: "disabled".into(),
            ..Mirrored::default()
        }
    }

    fn search(&self, _: &str) -> Result<Vec<Hint>, String> {
        Err("there is no vault".into())
    }

    fn folder(&self) -> Result<String, String> {
        Err("there is no vault".into())
    }
}
