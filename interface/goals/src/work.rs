//! A goal's task in the hands of the specialists (`core/goalExecutor.ts`).

use std::sync::Arc;

use jarvis_agents::crew::{Answer, Cause, Crew, Order as Task, State, StoppedBy};
use jarvis_agents::limits::{Purse, Spent};
use jarvis_agents::roles::MEMORY;
use jarvis_agents::told::stopped_early;
use jarvis_agents::work::verify::Verdict;
use jarvis_base::hits;
use jarvis_base::settings::Settings;
use jarvis_guard::Guard;
use jarvis_guard::gate::Decider;
use jarvis_guard::question::{Goal as OfGoal, Source as Asker};
use jarvis_models::talk::Later;
use serde_json::{Map, Value};

use crate::clip;
use crate::life::{Class, Source, TaskResult, Verified};
use crate::recover::{Asked, Failure, NO_TOOLS_LEFT, NOT_CHECKED};
use crate::run::{Before, Came, Order, Workers};

pub struct Specialists {
    pub crew: Arc<Crew>,
    pub guard: Arc<Guard>,
}

/// What a task came to, as a goal keeps it.
fn kept(answer: &Answer, role: &str, helpers: Vec<String>, at: i64) -> TaskResult {
    let sources = answer.sources.iter().take(10);
    TaskResult {
        status: answer.status.name().into(),
        summary: answer.answer.trim().into(),
        confidence: answer.confidence,
        findings: answer
            .findings
            .iter()
            .take(10)
            .map(|one| clip(&one.text, 300))
            .collect(),
        sources: sources
            .map(|one| Source {
                title: one.title.clone(),
                url: Some(one.url.clone()).filter(|url| !url.is_empty()),
            })
            .collect(),
        agent: role.into(),
        agents: helpers,
        conflicts: answer.conflicts.len(),
        usage: Some(answer.specialist.usage),
        finished_at: at,
        ..TaskResult::default()
    }
}

/// An empty purse for tools is no failure of a model.
fn word(cause: &Cause) -> &str {
    if cause.code == "BUDGET_EXCEEDED" && cause.budget == Some(Purse::ToolCalls) {
        NO_TOOLS_LEFT
    } else {
        &cause.code
    }
}

impl Specialists {
    /// The specialist's name and those of its helpers.
    fn names(&self, root: &str, specialist: &str) -> Vec<String> {
        let mut names = vec![specialist.to_owned()];
        let helpers = self.crew.look(root, |run| {
            let helpers = run
                .agents
                .iter()
                .filter(|one| !one.permanent && one.parent_agent_id.is_some());
            helpers.map(|one| one.name.clone()).collect::<Vec<_>>()
        });
        for name in helpers.unwrap_or_default() {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// The owner said no to something this task wanted, or nothing at all.
    fn refused(&self, root: &str) -> Option<Failure> {
        let refused: Vec<_> = self
            .guard
            .gate
            .decisions(50)
            .into_iter()
            .filter(|one| !one.approved && one.root_task.as_deref() == Some(root))
            .collect();
        let last = refused.last()?;
        let silent = |by: Decider| matches!(by, Decider::Timeout | Decider::Unavailable);
        let asked = if !refused.iter().all(|one| silent(one.by)) {
            Asked::Denied
        } else if last.by == Decider::Unavailable {
            Asked::Unavailable
        } else {
            Asked::TimedOut
        };
        let how = if asked == Asked::Denied {
            "not approved"
        } else {
            "not answered"
        };
        let message = format!("{} on {} was {how}", last.action, last.target);
        Some(Failure {
            asked: Some(asked),
            ..Failure::of(Class::Approval, message).coded("APPROVAL_DENIED")
        })
    }

    /// Why a task that ended is not good.
    fn trouble(&self, root: &str, answer: &Answer) -> Option<Failure> {
        if let Some(refused) = self.refused(root) {
            return Some(refused);
        }
        match answer.status {
            State::Completed => {
                let empty = answer.answer.trim().is_empty();
                empty.then(|| Failure::of(Class::Evidence, "the agent finished without a result"))
            }
            State::Cancelled => {
                let why = answer.limitations.iter().find(|one| one.starts_with("Stopped"));
                let why = why.map_or("the agent work was stopped", String::as_str);
                Some(Failure::of(Class::Interrupted, why).coded("CANCELLED"))
            }
            State::TimedOut => Some(Failure::new("the agents ran out of time").coded("TIMED_OUT")),
            _ => {
                let Some(fault) = &answer.specialist.error else {
                    let why = Some(answer.answer.as_str()).filter(|text| !text.is_empty());
                    return Some(Failure::new(why.unwrap_or("the agent could not finish")));
                };
                let mut causes: Vec<String> = Vec::new();
                for one in fault.causes.iter().map(word) {
                    if !causes.iter().any(|known| known == one) {
                        causes.push(one.to_owned());
                    }
                }
                if causes.len() < 2 {
                    causes.clear();
                }
                let code = Cause {
                    code: fault.code.clone(),
                    budget: fault.budget,
                };
                Some(Failure {
                    causes,
                    ..Failure::new(&fault.message).coded(word(&code))
                })
            }
        }
    }
}

impl Workers for Specialists {
    fn work(&self, order: Order) -> Later<'_, Came> {
        Box::pin(async move {
            let (goal, task) = (&order.goal, &order.task);
            // The task in its own words is what is asked; the goal stands beside it.
            let mut input = Map::from_iter([("question".to_owned(), Value::from(task.description.as_str()))]);
            if !order.context.is_empty() {
                input.insert("goalContext".into(), order.context.as_str().into());
            }
            let begun = self.crew.begin(Task {
                request: task.description.clone(),
                source: if goal.source == "voice" {
                    Asker::Voice
                } else {
                    Asker::Cli
                },
                specialist: task.specialist.clone(),
                input,
                priority: Some(goal.priority),
                budget: order.budget,
                goal: Some(OfGoal {
                    id: goal.id.clone(),
                    task: task.id.clone(),
                    title: clip(&goal.description, 100),
                }),
                ..Task::default()
            });
            let begun = match begun {
                Ok(begun) => begun,
                Err(refused) => {
                    return Came {
                        failure: Some(Failure::new(refused.to_string()).coded(refused.code)),
                        spent: Some(Spent::default()),
                        result: None,
                    };
                }
            };
            let root = begun.root.clone();
            (order.begun)(&root);
            let answer = begun.answer();
            tokio::pin!(answer);
            let answer = tokio::select! {
                biased;
                answer = &mut answer => answer,
                () = order.stop.stopped() => {
                    self.crew.stop(&root, order.stop.why(), StoppedBy::User);
                    answer.await
                }
            };
            let at = self.crew.time();
            let mut result = kept(&answer, &task.specialist, self.names(&root, &task.specialist), at);
            let mut failure = self.trouble(&root, &answer);
            if failure.is_none() {
                let missed = not_remembered(&answer.limitations, &task.specialist, &task.description);
                failure = missed.map(|why| Failure::of(Class::Inconclusive, why).coded("MEMORY_NOT_STORED"));
            }
            if failure.is_none() && stopped_early(&answer) {
                let why = "the specialist stopped at the limit of its steps before it was done";
                failure = Some(Failure::of(Class::Inconclusive, why).coded("STEP_LIMIT"));
            }
            if failure.is_none() && self.crew.needs_check(&answer) {
                let checked = self.crew.check(&answer, goal.aim()).await;
                let bad = checked.iter().flat_map(|checked| &checked.checks).filter(|one| !one.ok);
                let bad: Vec<&str> = bad.map(|one| one.note.as_str()).collect();
                let note = match &checked {
                    Some(_) => clip(&bad.join("; "), 300),
                    None => "the check did not finish".into(),
                };
                let verdict = checked.as_ref().map(|checked| checked.verdict);
                failure = match verdict {
                    Some(Verdict::Issues) => Some(Failure::of(
                        Class::Evidence,
                        format!("the Verification agent found issues: {note}"),
                    )),
                    None | Some(Verdict::Inconclusive) => {
                        let why = Some(note.as_str()).filter(|note| !note.is_empty());
                        let why = why.unwrap_or("the check did not finish");
                        let text = format!("the Verification agent could not check everything: {why}");
                        Some(Failure::new(text).coded(NOT_CHECKED))
                    }
                    Some(_) => None,
                };
                result.verification = Some(Verified {
                    verdict: verdict.map_or("not verified", Verdict::name).into(),
                    note,
                });
            }
            Came {
                result: Some(result),
                failure,
                spent: Some(answer.specialist.usage),
            }
        })
    }

    fn before(&self, root: &str) -> Option<Before> {
        let file = self.crew.folder()?.join(format!("{root}.json"));
        let kept: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        let answer = &kept["result"];
        let texts = |list: &Value| -> Vec<String> {
            let texts = list
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|one| one["text"].as_str());
            texts.map(str::to_owned).collect()
        };
        let found = Some(&answer["findings"]).filter(|list| list.is_array());
        let findings = texts(found.unwrap_or(&kept["workspace"]["findings"]));
        let words = |list: &Value| -> Vec<String> {
            let words = list.as_array().into_iter().flatten().filter_map(Value::as_str);
            words.map(str::to_owned).collect()
        };
        let mut agents = kept["agents"].as_array().into_iter().flatten();
        let by = if agents.any(|agent| agent["role"] == MEMORY) {
            MEMORY
        } else {
            ""
        };
        let request = kept["request"].as_str().unwrap_or_default();
        // A step that did not keep its fact runs again, and says so.
        let missed = not_remembered(&words(&answer["limitations"]), by, request);
        let early = words(&answer["limitations"])
            .iter()
            .any(|one| one.contains("step limit"));
        let is_done = kept["status"] == "COMPLETED" && answer.is_object() && missed.is_none() && !early;
        let sources = answer["sources"].as_array().into_iter().flatten().take(10);
        let sources = sources.filter_map(|one| {
            Some(Source {
                title: one["title"].as_str()?.to_owned(),
                url: one["url"].as_str().map(str::to_owned),
            })
        });
        Some(Before {
            result: is_done.then(|| TaskResult {
                status: "COMPLETED".into(),
                summary: answer["answer"].as_str().unwrap_or_default().trim().into(),
                confidence: answer["confidence"].as_f64().unwrap_or(0.0),
                findings: findings.iter().take(10).map(|one| clip(one, 300)).collect(),
                sources: sources.collect(),
                agent: "archived".into(),
                conflicts: answer["conflicts"].as_array().map_or(0, Vec::len),
                finished_at: self.crew.time(),
                ..TaskResult::default()
            }),
            findings: findings.into_iter().take(5).collect(),
        })
    }
}

impl Specialists {
    /// Whether the goals are worked on at all.
    pub fn is_on(settings: &Settings) -> bool {
        settings.raw("JARVIS_GOAL_RUNTIME") != Some("0")
    }
}

/// Whether a step asks to keep a fact, and not to look one up.
fn keeps_a_fact(step: &str) -> bool {
    let looks_up = hits!(
        r"^\s*(?:(?:first|then|next|finally|also|and)\b\s*,?\s*)?(?:please\s+)?(?:remember|note|recall)\s+(?:what|which|whether|how|if|when|where|who|why)\b",
        "i",
        step
    );
    if looks_up && !gives_a_value(step) {
        return false;
    }
    hits!(
        r"^\s*(?:(?:first|then|next|finally|also|and)\b\s*,?\s*)?(?:please\s+)?(?:remember\b(?!\s+to\b)|(?:don'?t|do not) forget\b(?!\s+to\b)|note\b|memori[sz]e\b|make a note\b|make sure to remember\b|log that\b|write down\b|learn that\b|persist\b|keep track of\b|(?:record|store|save|add)\s+(?:that\b|(?:the\s+)?(?:user|owner)'?s?\b|(?:my|our|this|these|it|facts?)\b|(?:the|a|an)\s+[^:.?!]*:\s*\S))",
        "i",
        step
    ) || hits!(
        r"^\s*(?:(?:first|then|next|finally|also|and)\b\s*,?\s*)?(?:please\s+)?(?:keep|store|save|add|record|put)\b[^.?!]*\b(?:in|to|into)\s+(?:long-term\s+)?memory\b",
        "i",
        step
    ) || hits!(
        r"^\s*(?:(?:first|then|next|finally|also|and)\b\s*,?\s*)?(?:please\s+)?(?:update|set|change)\s+(?:the\s+)?(?:(?:user|owner)'?s?\s+|my\s+)?(?:profile|preferences?|(?:long-term\s+)?memory)\b",
        "i",
        step
    )
}

/// "remember when the bus goes: at eight". A clock (`8:15`) and an address are no value.
fn gives_a_value(step: &str) -> bool {
    step.match_indices(':').any(|(at, _)| {
        let digit = |sign: Option<char>| sign.is_some_and(|sign| sign.is_ascii_digit());
        let after = &step[at + 1..];
        let has_words = !after.trim_start().is_empty();
        if digit(step[..at].chars().next_back()) {
            has_words && !digit(after.chars().next()) && !after.starts_with('/')
        } else {
            has_words && !after.starts_with("//")
        }
    })
}

/// Inside a goal nothing goes into the long memory, whatever the text says.
fn not_remembered(limitations: &[String], specialist: &str, step: &str) -> Option<String> {
    let refused = "Tool refused or failed: ";
    let failed = limitations
        .iter()
        .filter_map(|one| one.strip_prefix(refused))
        .find(|one| one.starts_with("save_relation:"));
    if let Some(failed) = failed {
        let why = clip(failed.trim_start(), 200);
        return Some(format!("the fact was not stored in long-term memory: {why}"));
    }
    (specialist == MEMORY && keeps_a_fact(step)).then(|| {
        "the fact was not stored in long-term memory: inside a goal nothing is stored there; tell me the fact yourself \
         to keep it"
            .into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_keeps_a_fact() {
        for step in [
            "Remember that my bus goes at eight",
            "then please note the owner's birthday",
            "Remember when the bus goes: at eight",
            "remember when: 8 in the morning",
            "save the code: 12",
            "Put the result into long-term memory",
            "update my profile",
            "don't forget the milk",
        ] {
            assert!(keeps_a_fact(step), "{step}");
        }
        for step in [
            "Remember what I said about tea",
            "remember when the bus goes, 8:15 or 9:20",
            "note which one of https://a.example is best",
            "remember to call them",
            "Read about memory",
            "save the file",
        ] {
            assert!(!keeps_a_fact(step), "{step}");
        }
    }

    #[test]
    fn what_was_not_kept_is_told() {
        let limits = ["Tool refused or failed: save_relation: refused - inside the goal".to_owned()];
        let why = not_remembered(&limits, "research_agent", "read").unwrap();
        assert!(
            why.ends_with("memory: save_relation: refused - inside the goal"),
            "{why}"
        );
        assert_eq!(not_remembered(&[], "research_agent", "remember that I like tea"), None);
        assert!(not_remembered(&[], MEMORY, "remember that I like tea").is_some());
        assert_eq!(not_remembered(&[], MEMORY, "what do I like"), None);
    }
}
