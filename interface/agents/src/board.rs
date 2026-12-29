//! What the agents of one task gather together (`core/agents/workspace.ts`):
//! sources, findings, claims that contradict each other, and what each came to.
//! Nothing stands here twice.

use std::sync::Arc;

use jarvis_base::numbers::{fixed, number, trim};
use jarvis_base::replaced;
use jarvis_core::words::alike::plain;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::crew::Done;
use crate::random;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    pub title: String,
    /// "github", "web", "news" …
    pub kind: String,
    /// 0 to 1: the maker's own words are worth more than a forum.
    pub quality: f64,
    pub retrieved_at: i64,
    pub added_by: String,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub metadata: Map<String, Value>,
}

impl Source {
    pub fn new(url: &str, title: &str, kind: &str, quality: f64) -> Self {
        Self {
            url: url.into(),
            title: title.into(),
            kind: kind.into(),
            quality,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: String,
    pub text: String,
    pub source_ids: Vec<String>,
    /// 0 to 1.
    pub confidence: f64,
    pub added_by: String,
    pub task_id: String,
    pub added_at: i64,
    /// Others who found the same by themselves.
    pub corroborated_by: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub data: Value,
}

impl Finding {
    pub fn new(text: impl Into<String>, confidence: f64, tag: &str) -> Self {
        Self {
            text: trim(&text.into()).to_owned(),
            confidence,
            tags: vec![tag.into()],
            ..Self::default()
        }
    }

    #[must_use]
    pub fn from(mut self, source: &str) -> Self {
        self.source_ids.push(source.into());
        self
    }

    #[must_use]
    pub fn with(mut self, data: Value) -> Self {
        self.data = data;
        self
    }

    pub fn is(&self, tag: &str) -> bool {
        self.tags.iter().any(|one| one == tag)
    }
}

/// The licence of a project is MIT: something that can be checked.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Claim {
    pub id: String,
    pub subject: String,
    pub attribute: String,
    pub value: String,
    pub source_ids: Vec<String>,
    pub confidence: f64,
    pub added_by: String,
    pub added_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Settled {
    Open,
    Resolved,
    Unresolved,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Resolution {
    pub value: String,
    pub reason: String,
    pub confidence: f64,
    pub by: String,
    pub at: i64,
}

/// Two sources say different things about the same.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    pub id: String,
    pub subject: String,
    pub attribute: String,
    pub claim_ids: Vec<String>,
    pub status: Settled,
    pub detected_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<Resolution>,
}

/// Who adds something, for which task, and when.
#[derive(Clone, Debug)]
pub struct By {
    pub agent: String,
    pub task: String,
    pub at: i64,
}

/// Something happened on the board: a kind, and what about it.
pub type Told = Option<(&'static str, Value)>;

#[derive(Debug, Default)]
pub struct Board {
    pub sources: Vec<Source>,
    pub findings: Vec<Finding>,
    pub claims: Vec<Claim>,
    pub conflicts: Vec<Conflict>,
    pub results: Vec<Arc<Done>>,
    /// Who took which helper and why, or did not.
    pub decisions: Vec<Value>,
    /// The answer to the whole question, and how sure it is.
    pub answer: Option<(String, f64)>,
}

pub fn held(n: f64) -> f64 {
    if n.is_finite() { n.clamp(0.0, 1.0) } else { 0.0 }
}

/// An address without what does not matter: its scheme, "www.", what is asked of it, and ".git".
fn address(url: &str) -> String {
    let Some((_, rest)) = url.split_once("://") else {
        return plain(url);
    };
    let rest = rest.split(['?', '#']).next().unwrap_or_default().to_lowercase();
    let rest = rest.strip_prefix("www.").unwrap_or(&rest).trim_end_matches('/');
    rest.strip_suffix(".git").unwrap_or(rest).to_owned()
}

fn same_value(value: &str) -> String {
    let value = trim(value).to_lowercase().replace(',', "");
    let n = number(&value);
    if n.is_finite() && !value.is_empty() {
        n.to_string()
    } else {
        plain(&value)
    }
}

impl Board {
    /// The source as it stands on the board; an address stands there once.
    pub fn source(&mut self, new: Source, by: &By) -> Source {
        let key = |source: &Source| {
            if source.url.is_empty() {
                format!("title:{}", plain(&source.title))
            } else {
                address(&source.url)
            }
        };
        let wanted = key(&new);
        if let Some(known) = self.sources.iter_mut().find(|source| key(source) == wanted) {
            known.quality = known.quality.max(held(new.quality));
            known.metadata.extend(new.metadata);
            return known.clone();
        }
        let source = Source {
            id: format!("src-{}", random(8)),
            quality: held(new.quality),
            retrieved_at: by.at,
            added_by: by.agent.clone(),
            ..new
        };
        self.sources.push(source.clone());
        source
    }

    /// The same sentence from somebody else makes the first one surer.
    pub fn finding(&mut self, new: Finding, by: &By) -> Told {
        let key = |text: &str| {
            replaced!(&text.to_lowercase(), "[^a-z0-9]+", "g", " ")
                .trim()
                .to_owned()
        };
        let wanted = key(&new.text);
        if let Some(known) = self.findings.iter_mut().find(|finding| key(&finding.text) == wanted) {
            if known.added_by != by.agent && !known.corroborated_by.contains(&by.agent) {
                known.corroborated_by.push(by.agent.clone());
                known.confidence = (known.confidence.max(held(new.confidence)) + 0.05).min(0.95);
            }
            for source in new.source_ids {
                if !known.source_ids.contains(&source) {
                    known.source_ids.push(source);
                }
            }
            return None;
        }
        let finding = Finding {
            id: format!("fnd-{}", random(8)),
            confidence: held(new.confidence),
            added_by: by.agent.clone(),
            task_id: by.task.clone(),
            added_at: by.at,
            ..new
        };
        let told = json!({
            "findingId": finding.id, "text": finding.text, "confidence": finding.confidence,
            "sourceIds": finding.source_ids, "tags": finding.tags, "data": finding.data,
        });
        self.findings.push(finding);
        Some(("FINDING_DISCOVERED", told))
    }

    /// Something that can be checked. When another source says something else, that is a conflict.
    pub fn claim(
        &mut self,
        subject: &str,
        attribute: &str,
        value: &str,
        source: &str,
        confidence: f64,
        by: &By,
    ) -> Told {
        let is_same = |a: &str, b: &str| plain(a) == plain(b);
        let claim = Claim {
            id: format!("clm-{}", random(8)),
            subject: trim(subject).into(),
            attribute: trim(attribute).into(),
            value: trim(value).into(),
            source_ids: vec![source.into()],
            confidence: held(confidence),
            added_by: by.agent.clone(),
            added_at: by.at,
        };
        self.claims.push(claim.clone());
        let same: Vec<&Claim> = self
            .claims
            .iter()
            .filter(|one| is_same(&one.subject, &claim.subject) && is_same(&one.attribute, &claim.attribute))
            .collect();
        if same
            .iter()
            .all(|one| same_value(&one.value) == same_value(&claim.value))
        {
            return None;
        }
        let all: Vec<String> = same.iter().map(|one| one.id.clone()).collect();
        let open = self.conflicts.iter_mut().find(|one| {
            one.status == Settled::Open
                && is_same(&one.subject, &claim.subject)
                && is_same(&one.attribute, &claim.attribute)
        });
        let conflict = if let Some(open) = open {
            open.claim_ids.push(claim.id);
            open.clone()
        } else {
            let new = Conflict {
                id: format!("cfl-{}", random(8)),
                subject: claim.subject,
                attribute: claim.attribute,
                claim_ids: all,
                status: Settled::Open,
                detected_at: by.at,
                resolution: None,
            };
            self.conflicts.push(new.clone());
            new
        };
        let values: Vec<&str> = conflict
            .claim_ids
            .iter()
            .filter_map(|id| self.claims.iter().find(|one| one.id == *id))
            .map(|one| one.value.as_str())
            .collect();
        let told = json!({
            "conflictId": conflict.id, "subject": conflict.subject, "attribute": conflict.attribute, "values": values,
        });
        Some(("CONFLICT_DETECTED", told))
    }

    pub fn conflict(&self, id: &str) -> Option<&Conflict> {
        self.conflicts.iter().find(|one| one.id == id)
    }

    /// Settles a conflict for the value whose sources are better by `ahead`.
    /// Otherwise it stays unresolved, or open for somebody to look (`leave_open`).
    pub fn settle(&mut self, id: &str, ahead: f64, leave_open: bool, by: &By) -> Told {
        let conflict = self
            .conflicts
            .iter()
            .find(|one| one.id == id && one.status == Settled::Open)?;
        let mut scores: Vec<(String, String, f64)> = Vec::new();
        for claim in conflict
            .claim_ids
            .iter()
            .filter_map(|id| self.claims.iter().find(|one| one.id == *id))
        {
            let quality = claim.source_ids.iter().map(|id| {
                let source = self.sources.iter().find(|source| source.id == *id);
                source.map_or(0.3, |source| source.quality)
            });
            let quality = quality.reduce(f64::max).unwrap_or(0.3);
            let key = same_value(&claim.value);
            let score = quality * claim.confidence;
            match scores.iter_mut().find(|(known, ..)| *known == key) {
                Some((_, _, sum)) => *sum += score,
                None => scores.push((key, claim.value.clone(), score)),
            }
        }
        scores.sort_by(|a, b| b.2.total_cmp(&a.2));
        let total: f64 = scores.iter().map(|(.., score)| score).sum();
        let total = if total > 0.0 { total } else { 1.0 };
        let (status, value, reason, sure) = match scores.as_slice() {
            [first, second, ..] if first.2 - second.2 >= ahead => {
                let reason = format!(
                    "better-supported sources ({} vs {})",
                    fixed(first.2, 2),
                    fixed(second.2, 2)
                );
                (Settled::Resolved, first.1.clone(), reason, first.2 / total)
            }
            _ if leave_open => return None,
            all => (
                Settled::Unresolved,
                String::new(),
                "sources of similar quality disagree".to_owned(),
                all.first().map_or(0.0, |first| first.2 / total),
            ),
        };
        let told = json!({"conflictId": id, "status": status, "value": value, "reason": reason});
        let conflict = self.conflicts.iter_mut().find(|one| one.id == id)?;
        conflict.status = status;
        conflict.resolution = Some(Resolution {
            value,
            reason,
            confidence: held(sure),
            by: by.agent.clone(),
            at: by.at,
        });
        Some(("CONFLICT_RESOLVED", told))
    }

    pub fn result(&self, task: &str) -> Option<&Arc<Done>> {
        self.results.iter().find(|done| done.task_id == task)
    }

    /// As it is kept on the disk.
    pub fn kept(&self, root: &str, question: &str, created_at: i64) -> Value {
        let done: Vec<f64> = self
            .results
            .iter()
            .filter(|done| done.is_good())
            .map(|done| done.confidence)
            .collect();
        #[allow(clippy::cast_precision_loss)]
        let mean = done.iter().sum::<f64>() / done.len().max(1) as f64;
        json!({
            "rootTaskId": root, "question": question, "createdAt": created_at, "sources": self.sources,
            "findings": self.findings, "claims": self.claims, "conflicts": self.conflicts, "results": self.results,
            "decisions": self.decisions,
            "finalSynthesis": self.answer.as_ref().map(|(text, sure)| json!({"summary": text, "confidence": sure})),
            "confidence": self.answer.as_ref().map_or(mean, |(_, sure)| *sure),
        })
    }
}
