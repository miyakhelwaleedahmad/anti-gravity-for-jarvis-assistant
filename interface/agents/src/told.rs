//! What the owner hears of the agents (`core/agents/jarvisAgents.ts`): what they
//! came to, what they do now, and why there are so many of them.

use jarvis_base::numbers::fixed;
use jarvis_base::pattern::Pattern;
use jarvis_base::replaced;
use jarvis_base::text::{first, length};
use serde::Serialize;
use serde_json::Value;

use crate::crew::{Answer, Crew, Run, State, Task};
use crate::work::spoken;
use crate::work::tools::STEP_LIMIT;
use crate::work::verify::{Verdict, Verification};

/// As many whole sentences as fit.
pub(crate) fn sentences(text: &str, most: usize) -> String {
    let one = replaced!(text, r"\s+", "g", " ");
    let whole = Pattern::fixed(r"[^.!?]+[.!?]+", "g");
    let mut said = String::new();
    for sentence in whole.all(&one) {
        if length(&said) + length(sentence.text(0)) > most {
            break;
        }
        said += sentence.text(0);
    }
    let said = if said.is_empty() { first(text, most) } else { &said };
    said.trim().to_owned()
}

/// Whether a specialist had to stop at the limit of its steps. The old brain said
/// that it had finished.
pub fn stopped_early(answer: &Answer) -> bool {
    answer.limitations.iter().any(|one| one.contains(STEP_LIMIT))
}

/// Said aloud when a task is over; empty when there is nothing to say.
pub fn speech(answer: &Answer, checked: Option<&Verification>) -> String {
    let who = spoken(answer.specialist.role).unwrap_or("The agents");
    match answer.status {
        State::Completed if stopped_early(answer) => format!(
            "Sir, the {who} stopped before it was done, because it reached the limit of its steps. What it has so far is \
             in the console."
        ),
        State::Completed => {
            let more = match checked.map(|checked| checked.verdict) {
                Some(Verdict::Issues) => " The Verification Agent found problems with it; they are listed there.",
                Some(Verdict::Inconclusive) => {
                    " The Verification Agent could not check everything; it needs your review."
                }
                _ => "",
            };
            let said = sentences(&answer.answer, 280);
            format!("Sir, the {who} has finished. {said} The full report is in the console.{more}")
        }
        // That it stopped was said when the owner stopped it.
        State::Cancelled if answer.findings.is_empty() => String::new(),
        State::Cancelled => format!(
            "Sir, before the {who} was stopped it had {} findings; they are in the console.",
            answer.findings.len()
        ),
        State::TimedOut if answer.findings.is_empty() => format!("Sir, the {who} ran out of time."),
        State::TimedOut => format!("Sir, the {who} ran out of time. Its partial findings are in the console."),
        _ => {
            let why = answer.specialist.why();
            let why = if why.is_empty() { &answer.answer } else { why };
            format!("Sir, the {who} could not finish: {}", sentences(why, 160))
        }
    }
}

/// All of it, for the console.
pub fn report(answer: &Answer) -> String {
    #[allow(clippy::cast_precision_loss)]
    let seconds = (answer.duration_ms as f64 / 1_000.0).round();
    let mut lines = vec![
        format!(
            "═══ Delegated task {}: {} ({seconds} s, confidence {}) ═══",
            answer.root_task_id,
            answer.status.name(),
            fixed(answer.confidence, 2)
        ),
        answer.answer.clone(),
    ];
    let mut part = |title: &str, all: Vec<String>| {
        if !all.is_empty() {
            lines.extend([String::new(), format!("{title}:")]);
            lines.extend(all);
        }
    };
    let ranking = answer.specialist.data.get("ranking").and_then(Value::as_array);
    let ranked = ranking.into_iter().flatten().enumerate().map(|(i, one)| {
        let text = |name: &str| one[name].as_str().unwrap_or_default().to_owned();
        format!(
            "  {}. {}  {}  score {}  licence {}",
            i + 1,
            text("fullName"),
            text("url"),
            one["score"],
            one["license"].as_str().unwrap_or("none")
        )
    });
    part("Ranking", ranked.collect());
    let sources = answer.sources.iter().take(12).map(|source| {
        let url = if source.url.is_empty() {
            String::new()
        } else {
            format!("  {}", source.url)
        };
        format!("  - {}{url}", source.title)
    });
    part("Sources", sources.collect());
    let conflicts = answer.conflicts.iter().map(|one| {
        let value = one.resolution.as_ref().map_or("", |resolution| &resolution.value);
        let value = if value.is_empty() {
            String::new()
        } else {
            format!(" → {value}")
        };
        let status = serde_json::to_value(one.status).unwrap_or_default();
        let status = status.as_str().unwrap_or_default();
        format!("  - {} {}: {status}{value}", one.subject, one.attribute)
    });
    part("Conflicts", conflicts.collect());
    let few = |all: &[String]| all.iter().take(12).map(|one| format!("  - {one}")).collect();
    part("Limitations", few(&answer.limitations));
    part("Next", few(&answer.recommended_next_actions));
    lines.join("\n")
}

/// What the check came to, below the report. `None`: it did not finish.
pub fn report_of_check(checked: Option<&Verification>) -> String {
    let Some(checked) = checked else {
        return "\nVerification: not verified (the check did not finish).".into();
    };
    let good = checked.checks.iter().filter(|check| check.ok).count();
    let mut text = format!(
        "\nVerification: {} ({good}/{} checks passed, by {})",
        checked.verdict.name(),
        checked.checks.len(),
        checked.checked_by
    );
    for check in checked.checks.iter().filter(|check| !check.ok) {
        let sign = if check.inconclusive { "?" } else { "✗" };
        text += &format!("\n  {sign} {}: {}", check.name, check.note);
    }
    text
}

// ── What they do now ─────────────────────────────────────────────────────────

impl Run {
    /// The task and all below it, as lines with branches.
    pub fn tree(&self) -> String {
        let mut lines = Vec::new();
        if let Some(root) = self.tasks.first() {
            self.branch(root, "", true, true, &mut lines);
        }
        lines.join("\n")
    }

    fn branch(&self, task: &Task, before: &str, is_last: bool, is_top: bool, lines: &mut Vec<String>) {
        let sign = match (is_top, is_last) {
            (true, _) => "",
            (false, true) => "└─ ",
            (false, false) => "├─ ",
        };
        let after = if task.dependencies.is_empty() {
            String::new()
        } else {
            format!(" [after {} task(s)]", task.dependencies.len())
        };
        let failure = task.result.as_ref().and_then(|done| done.error.as_ref());
        let more = match (failure, &task.progress) {
            (Some(failure), _) => format!(" — {}: {}", failure.code, failure.message),
            (None, Some(progress)) => format!(" — {}", progress.note),
            _ => String::new(),
        };
        let findings = self.board.findings.iter().filter(|one| one.task_id == task.task_id);
        lines.push(format!(
            "{before}{sign}{} ({}, {} finding(s)){after}{more}",
            self.name(&task.agent_id),
            task.status.low(),
            findings.count()
        ));
        let below = match (is_top, is_last) {
            (true, _) => String::new(),
            (false, true) => format!("{before}   "),
            (false, false) => format!("{before}│  "),
        };
        let children: Vec<&Task> = self.children(&task.task_id).collect();
        for (i, child) in children.iter().enumerate() {
            self.branch(child, &below, i + 1 == children.len(), false, lines);
        }
    }

    /// All below JARVIS's own.
    fn work(&self) -> impl Iterator<Item = &Task> {
        self.tasks.iter().skip(1)
    }

    /// "Research Agent", or a helper's own name.
    fn called(&self, agent: &str) -> String {
        spoken(agent).map_or_else(|| self.name(agent), str::to_owned)
    }

    /// How much is left of it.
    pub fn left_to_do(&self) -> Left {
        let count = |states: &[State]| self.work().filter(|task| states.contains(&task.status)).count();
        let total = self.work().count();
        let finished = self.work().filter(|task| task.status.is_over()).count();
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        let percent = (finished as f64 / total.max(1) as f64 * 100.0).round() as u64;
        Left {
            total,
            finished,
            running: count(&[State::Running]),
            waiting: count(&[State::Waiting]),
            not_started: count(&[State::Created, State::Validating, State::Starting]),
            percent,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Left {
    pub total: usize,
    pub finished: usize,
    pub running: usize,
    pub waiting: usize,
    pub not_started: usize,
    pub percent: u64,
}

/// An agent at work, for the window and the owner.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AtWork {
    pub agent_id: String,
    pub name: String,
    pub role: &'static str,
    pub status: State,
    pub depth: usize,
    pub task: String,
    pub progress: Option<String>,
}

fn many(n: usize, one: &str, more: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { more })
}

/// Cut between two words.
fn clip(text: &str, most: usize) -> String {
    if length(text) <= most {
        return text.to_owned();
    }
    let cut = first(text, most);
    let at = cut.rfind(' ').filter(|at| *at + 15 >= cut.len()).unwrap_or(cut.len());
    format!("{}…", cut[..at].trim())
}

impl Crew {
    /// Everybody at work now.
    pub fn at_work(&self) -> Vec<AtWork> {
        self.look_at_all(|runs| {
            let of = |run: &Run| -> Vec<AtWork> {
                let open = run.work().filter(|task| !task.status.is_over());
                open.map(|task| AtWork {
                    agent_id: task.agent_id.clone(),
                    name: run.name(&task.agent_id),
                    role: task.role,
                    status: task.status,
                    depth: run.agent(&task.agent_id).map_or(0, |agent| agent.depth),
                    task: task.description.clone(),
                    progress: task.progress.as_ref().map(|progress| progress.note.clone()),
                })
                .collect()
            };
            runs.iter().flat_map(of).collect()
        })
    }

    /// The task a question is about: the owner's running one, or their last one.
    fn current(&self) -> Option<String> {
        self.look_at_all(|runs| {
            let mine = || runs.iter().rev().filter(|run| !run.is_check);
            let open = mine().find(|run| run.ended.is_none());
            open.or_else(|| mine().next()).map(|run| run.id.clone())
        })
    }

    /// The answer to a question about the agents: a sentence to say, and below it the rest for the eyes.
    pub fn answer_about(&self, question: &str, agent: Option<&str>) -> String {
        let at_work = self.at_work();
        let count = |states: &[State]| at_work.iter().filter(|one| states.contains(&one.status)).count();
        let running: Vec<&AtWork> = at_work.iter().filter(|one| one.status == State::Running).collect();
        let waiting = count(&[State::Waiting]);
        let starting = count(&[State::Starting, State::Validating, State::Created]);
        let [work, models] = self.places();
        let about = |run: &Run| match question {
            "count" => {
                let starts = if starting > 0 {
                    format!(", {starting} starting")
                } else {
                    String::new()
                };
                format!(
                    "{} active, sir: {} working, {waiting} waiting for others{starts}.\nWork slots in use: {}/{}; model \
                     calls at once: {}/{}.",
                    many(at_work.len(), "agent is", "agents are"),
                    running.len(),
                    work.0,
                    work.1,
                    models.0,
                    models.1
                )
            }
            "tree" => format!(
                "Here is the task tree for \"{}\", sir; it is in the console.\n{}",
                first(&run.request, 80),
                run.tree()
            ),
            "findings" => findings(run),
            "failures" => failures(run),
            "remaining" => {
                let left = run.left_to_do();
                if run.ended.is_some() {
                    let how = run.state.low();
                    format!("That task has ended ({how}); nothing remains, sir.")
                } else {
                    format!(
                        "{} of {} tasks are done, about {} percent, sir. {} running, {} waiting, {} not started.",
                        left.finished, left.total, left.percent, left.running, left.waiting, left.not_started
                    )
                }
            }
            "spawns" => helpers(run, agent.unwrap_or("research_agent")),
            _ if at_work.is_empty() => format!(
                "No agents are working now, sir. The last task, \"{}\", {}.\n{}",
                first(&run.request, 80),
                run.state.low().replace('_', " "),
                run.tree()
            ),
            _ => {
                let doing: Vec<String> = running
                    .iter()
                    .take(3)
                    .map(|one| {
                        let name = spoken(&one.agent_id).unwrap_or(&one.name);
                        format!("the {name} is {}", one.progress.as_deref().unwrap_or("working"))
                    })
                    .collect();
                let doing = if doing.is_empty() {
                    String::new()
                } else {
                    format!(": {}", doing.join("; "))
                };
                let waits = if waiting > 0 {
                    format!(" {} waiting for others.", many(waiting, "is", "are"))
                } else {
                    String::new()
                };
                format!(
                    "{} working on \"{}\", sir{doing}.{waits}\n{}",
                    many(at_work.len(), "agent is", "agents are"),
                    clip(&run.request, 80),
                    run.tree()
                )
            }
        };
        let answer = self.current().and_then(|root| self.look(&root, about));
        answer.unwrap_or_else(|| "No agents have been used yet, sir.".into())
    }
}

fn findings(run: &Run) -> String {
    let mut by: Vec<(&str, Vec<&str>)> = Vec::new();
    for one in &run.board.findings {
        match by.iter_mut().find(|(agent, _)| *agent == one.added_by) {
            Some((_, all)) => all.push(&one.text),
            None => by.push((&one.added_by, vec![&one.text])),
        }
    }
    if by.is_empty() {
        return "No agent has reported a finding yet, sir.".into();
    }
    let lists: Vec<String> = by
        .iter()
        .map(|(agent, all)| {
            let lines: Vec<String> = all
                .iter()
                .take(8)
                .map(|text| format!("  - {}", first(text, 160)))
                .collect();
            format!("{}:\n{}", run.called(agent), lines.join("\n"))
        })
        .collect();
    let total: usize = by.iter().map(|(_, all)| all.len()).sum();
    format!(
        "{} reported {}, sir; the console lists them by agent.\n{}",
        many(by.len(), "agent has", "agents have"),
        many(total, "finding", "findings"),
        lists.join("\n")
    )
}

fn failures(run: &Run) -> String {
    let is_bad = |task: &&Task| task.status.is_over() && task.status != State::Completed;
    let bad: Vec<&Task> = run.work().filter(is_bad).collect();
    let waits = |task: &&Task| matches!(task.status, State::Waiting | State::Starting);
    let waiting: Vec<&Task> = run.work().filter(waits).collect();
    let mut text = if bad.is_empty() {
        "No agent has failed, sir.".to_owned()
    } else {
        let names: Vec<String> = bad
            .iter()
            .take(3)
            .map(|task| {
                format!(
                    "{} ({})",
                    run.called(&task.agent_id),
                    task.status.low().replace('_', " ")
                )
            })
            .collect();
        format!(
            "{} did not finish: {}.",
            many(bad.len(), "agent", "agents"),
            names.join(", ")
        )
    };
    if !waiting.is_empty() {
        text += &format!(" {} waiting.", many(waiting.len(), "is", "are"));
    }
    text.push('\n');
    let bad = bad.iter().map(|task| {
        let why = task.result.as_ref().map_or("", |done| done.why());
        let why = if why.is_empty() { &task.cancellation.reason } else { why };
        format!("✗ {}: {} {why}", run.called(&task.agent_id), task.status.name())
    });
    let waiting = waiting.iter().map(|task| {
        let why = if task.dependencies.is_empty() {
            ""
        } else {
            " (for its dependencies)"
        };
        format!("… {}: {}{why}", run.called(&task.agent_id), task.status.name())
    });
    text + &bad.chain(waiting).collect::<Vec<_>>().join("\n")
}

/// Which helpers an agent took, and why each.
fn helpers(run: &Run, agent: &str) -> String {
    let wanted = agent.to_lowercase();
    let known = run
        .agents
        .iter()
        .find(|one| one.agent_id == agent || one.name.to_lowercase() == wanted);
    let id = known.map_or(agent, |one| &one.agent_id);
    let all: Vec<&Task> = run
        .work()
        .filter(|task| task.parent_agent_id.as_deref() == Some(id))
        .collect();
    let who = run.called(id);
    if all.is_empty() {
        return format!("The {who} created no sub-agents for this task, sir.");
    }
    let names: Vec<String> = all.iter().map(|task| run.name(&task.agent_id)).collect();
    let lines: Vec<String> = all
        .iter()
        .map(|task| {
            let name = run.name(&task.agent_id);
            format!("- {name} ({}): {}", task.status.low(), task.reason)
        })
        .collect();
    format!(
        "The {who} created {}: {}. The reasons are in the console.\n{}",
        all.len(),
        names.join(", "),
        lines.join("\n")
    )
}
