//! Whether a goal is reached (`core/goalVerifier.ts`). Nothing is taken as
//! reached because somebody says so: each criterion is held against the results,
//! and what nobody can judge waits for the owner.

use std::collections::BTreeSet;
use std::sync::Arc;

use jarvis_agents::Models;
use jarvis_base::numbers::fixed;
use jarvis_base::secrets::redact;
use jarvis_base::{found, replaced};
use jarvis_models::jev::{Jev, YesNo};
use jarvis_models::route::Category;
use jarvis_models::talk::Later;
use serde_json::{Value, json};

use crate::clip;
use crate::life::{Criterion, Measure, Task, TaskResult, TaskStatus};
use crate::plan::asking;

/// How sure Jev has to be. Below it the usual model is asked.
const SURE: f64 = 0.8;

/// Whether a criterion is met and why, or why nobody can tell.
pub type Judged = Result<(bool, String), String>;

pub struct Question<'a> {
    pub objective: &'a str,
    pub criterion: &'a str,
    pub evidence: &'a str,
}

pub trait Judge: Send + Sync {
    fn judge<'a>(&'a self, question: &'a Question<'a>) -> Later<'a, Judged>;
}

/// The model for reviews, after Jev when the owner has switched it on.
pub struct Judges {
    pub models: Arc<dyn Models>,
    pub jev: Option<Jev>,
}

impl Judge for Judges {
    fn judge<'a>(&'a self, question: &'a Question<'a>) -> Later<'a, Judged> {
        Box::pin(async move {
            if let Some(jev) = &self.jev {
                let whole = |n: f64| fixed(n * 100.0, 0);
                let note = match jev.decide(&asked_of_jev(question)).await {
                    Ok(Some(yes)) if yes >= SURE => {
                        let sure = whole(yes);
                        let why = format!("Jev judged it met, {sure}% sure (a yes/no decision; Jev writes no reason).");
                        return Ok((true, why));
                    }
                    Ok(Some(yes)) if 1.0 - yes >= SURE => {
                        let sure = whole(1.0 - yes);
                        let why =
                            format!("Jev judged it not met, {sure}% sure (a yes/no decision; Jev writes no reason).");
                        return Ok((false, why));
                    }
                    Ok(Some(yes)) => format!("was unsure ({}% met)", whole(yes)),
                    Ok(None) => "refused".into(),
                    Err(why) => format!("failed ({why})"),
                };
                tracing::info!("Jev {note}; the model for reviews is asked");
            }
            self.model(question).await
        })
    }
}

fn asked_of_jev(question: &Question<'_>) -> YesNo {
    let evidence = Some(question.evidence).filter(|text| !text.is_empty());
    YesNo {
        state: json!({
            "objective": question.objective, "criterion": question.criterion,
            "evidence": evidence.unwrap_or("(none)"),
        }),
        instructions: "Using only the evidence given, was the criterion met for the objective? If the evidence does \
                       not show it, it was not met.",
        yes: "The evidence shows the criterion was met.",
        no: "The evidence does not show the criterion was met, or shows it was not.",
    }
}

impl Judges {
    async fn model(&self, question: &Question<'_>) -> Judged {
        let evidence = Some(question.evidence).filter(|text| !text.is_empty());
        let user = format!(
            "Objective: {}\nCriterion: {}\n\nEvidence:\n{}\n\nReply {{\"met\": true|false, \"reason\": \"one sentence \
             citing the evidence\"}}. If the evidence does not show it, met is false.",
            question.objective,
            question.criterion,
            evidence.unwrap_or("(none)")
        );
        let system =
            "You check whether work met a success criterion, using only the evidence given. Reply with JSON only.";
        let reply = self.models.ask(asking(Category::Review, system, user, 0.0, 200)).await;
        let reply = reply.map_err(|fault| fault.to_string())?;
        let not_so = "the review model's answer was not in the expected form";
        let Some(data) = found!(r"\{[\s\S]*\}", &reply.content) else {
            return Err(not_so.into());
        };
        let data: Value = serde_json::from_str(data.all()).map_err(|fault| fault.to_string())?;
        let met = data["met"].as_bool().ok_or(not_so)?;
        let why = data["reason"].as_str().map(str::to_owned);
        let why = why.unwrap_or_else(|| {
            let other = &data["reason"];
            if other.is_null() {
                String::new()
            } else {
                other.to_string()
            }
        });
        Ok((met, why))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Looked {
    pub id: String,
    pub description: String,
    /// `None`: the owner must look.
    pub met: Option<bool>,
    pub evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub met: Option<bool>,
    pub checks: Vec<Looked>,
    /// What came out, from the results.
    pub summary: String,
}

fn results(tasks: &[Task]) -> impl Iterator<Item = &TaskResult> {
    tasks.iter().filter_map(|task| task.result.as_ref())
}

/// The results as the judge reads them.
fn evidence(tasks: &[Task]) -> String {
    let one = |task: &Task| {
        let result = task.result.as_ref()?;
        let sources = result.sources.iter().take(5);
        let sources: Vec<&str> = sources.map(|one| one.url.as_deref().unwrap_or(&one.title)).collect();
        let sources = if sources.is_empty() {
            String::new()
        } else {
            format!("\nSources: {}", sources.join("; "))
        };
        let findings: Vec<String> = result.findings.iter().take(5).map(|one| format!("- {one}")).collect();
        let checked = result.verification.as_ref();
        let checked = checked.map(|checked| format!(", verification: {}", checked.verdict));
        Some(format!(
            "## {} (by {}, confidence {}{})\n{}\n{}{sources}",
            task.title,
            result.agent,
            fixed(result.confidence, 2),
            checked.unwrap_or_default(),
            result.summary,
            findings.join("\n")
        ))
    };
    let all: Vec<String> = tasks.iter().filter_map(one).collect();
    clip(&all.join("\n\n"), 4_000)
}

fn summary(tasks: &[Task]) -> String {
    let texts = results(tasks).map(|result| result.summary.trim());
    let texts: Vec<&str> = texts.filter(|text| !text.is_empty()).collect();
    clip(&texts.join(" "), 600)
}

/// Whether every task came to a result.
fn all_done(tasks: &[Task]) -> (bool, String) {
    let open: Vec<&Task> = tasks
        .iter()
        .filter(|task| task.status != TaskStatus::Completed)
        .collect();
    let has_words = |task: &Task| {
        task.result
            .as_ref()
            .is_some_and(|result| !result.summary.trim().is_empty())
    };
    let empty = tasks
        .iter()
        .filter(|task| task.status == TaskStatus::Completed && !has_words(task))
        .count();
    if tasks.is_empty() {
        (false, "no tasks ran".into())
    } else if !open.is_empty() {
        let names = open
            .iter()
            .map(|task| format!("{} ({})", task.title, task.status.name()));
        let names: Vec<String> = names.collect();
        (
            false,
            format!("{} task(s) not completed: {}", open.len(), names.join(", ")),
        )
    } else if empty > 0 {
        (false, format!("{empty} task(s) completed without a result"))
    } else {
        (true, format!("{} task(s) completed", tasks.len()))
    }
}

/// Whether the Verification Agent found the results good.
fn verified(tasks: &[Task]) -> (Option<bool>, String) {
    let checked: Vec<&str> = results(tasks)
        .filter_map(|result| result.verification.as_ref())
        .map(|checked| checked.verdict.as_str())
        .collect();
    let bad = checked.iter().filter(|one| **one == "issues").count();
    let mut open: Vec<&str> = checked.clone();
    open.retain(|one| !matches!(*one, "verified" | "issues"));
    let many = open.len();
    if checked.is_empty() {
        (Some(false), "no result was checked by the Verification agent".into())
    } else if bad > 0 {
        (
            Some(false),
            format!("the Verification agent found issues in {bad} result(s)"),
        )
    } else if many > 0 {
        let mut kinds: Vec<&str> = Vec::new();
        for one in open {
            if !kinds.contains(&one) {
                kinds.push(one);
            }
        }
        (
            None,
            format!(
                "{many} result(s) not fully verified ({}); waiting for your review",
                kinds.join(", ")
            ),
        )
    } else {
        (Some(true), format!("{} result(s) verified", checked.len()))
    }
}

/// Holds the results against the criteria.
pub async fn check(objective: &str, tasks: &[Task], criteria: &[Criterion], judge: Option<&dyn Judge>) -> Verdict {
    let (done, how) = all_done(tasks);
    let mut checks = vec![Looked {
        id: "all_tasks".into(),
        description: "every task completed with a result".into(),
        met: Some(done),
        evidence: how.clone(),
    }];
    let evidence = evidence(tasks);
    for one in criteria {
        let (met, said) = match one.kind {
            Measure::TasksCompleted => (Some(done), how.clone()),
            Measure::MinConfidence => {
                let (mut sum, mut many) = (0.0, 0_u32);
                for result in results(tasks) {
                    (sum, many) = (sum + result.confidence, many + 1);
                }
                let mean = if many == 0 { 0.0 } else { sum / f64::from(many) };
                let want = one.value.unwrap_or(0.6);
                (
                    Some(mean >= want),
                    format!("average confidence {} (needs {want})", fixed(mean, 2)),
                )
            }
            Measure::Verified => verified(tasks),
            Measure::Sources => {
                let all = results(tasks).flat_map(|result| &result.sources);
                let all: BTreeSet<&str> = all.map(|one| one.url.as_deref().unwrap_or(&one.title)).collect();
                let want = one.value.unwrap_or(2.0);
                #[allow(clippy::cast_precision_loss, reason = "a handful")]
                let enough = all.len() as f64 >= want;
                (Some(enough), format!("{} distinct source(s) (needs {want})", all.len()))
            }
            Measure::Judge => match judge {
                None => (None, "no model to check this; waiting for your review".into()),
                Some(judge) => {
                    let question = Question {
                        objective,
                        criterion: &one.description,
                        evidence: &evidence,
                    };
                    match judge.judge(&question).await {
                        Ok((met, why)) => (Some(met), clip(&why, 300)),
                        Err(why) => {
                            let why = replaced!(&redact(&why), r"\s+", "g", " ");
                            let why = Some(clip(why.trim(), 240)).filter(|why| !why.is_empty());
                            let why = why.unwrap_or_else(|| "model unavailable".into());
                            (
                                None,
                                format!("the check could not run ({why}); waiting for your review"),
                            )
                        }
                    }
                }
            },
        };
        checks.push(Looked {
            id: one.id.clone(),
            description: one.description.clone(),
            met,
            evidence: said,
        });
    }
    let met = if checks.iter().any(|one| one.met == Some(false)) {
        Some(false)
    } else if checks.iter().any(|one| one.met.is_none()) {
        None
    } else {
        Some(true)
    };
    Verdict {
        met,
        checks,
        summary: summary(tasks),
    }
}
