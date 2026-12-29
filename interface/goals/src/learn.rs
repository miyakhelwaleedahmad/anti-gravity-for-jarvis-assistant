//! What JARVIS learns from its goals (`core/goalLearning.ts`): what went wrong
//! and what helped, for the next plan like it. It changes nothing by itself.

use std::cmp::Ordering;

use jarvis_core::words::alike::alike;
use serde::{Deserialize, Serialize};

use crate::book::{All, new_id};
use crate::clip;
use crate::life::{Class, Goal, Kind, Milestone, Status, Task, TaskStatus};
use crate::when::DAY;

const MOST: usize = 500;
/// So often in a week: it is no accident.
const OFTEN: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum From {
    Success,
    Failure,
    /// The owner said it.
    UserFeedback,
    Retry,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lesson {
    pub id: String,
    pub text: String,
    pub source: From,
    pub goal_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specialist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_class: Option<Class>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    pub created_at: i64,
    /// Plans that used it, and how those goals ended.
    #[serde(default)]
    pub applied: u32,
    #[serde(default)]
    pub successes_after: u32,
    #[serde(default)]
    pub failures_after: u32,
}

/// For the long memory.
#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    pub text: String,
    /// 1 to 10
    pub weight: f64,
    pub sure: f64,
}

/// How a goal, or one step of it, came out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Good,
    /// Given up.
    Failed,
    /// Blocked, or too late.
    Stuck,
}

/// The same trouble again and again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub specialist: String,
    pub class: Class,
    pub times: usize,
}

impl Pattern {
    pub fn told(&self) -> String {
        let help = match self.class {
            Class::Transient => {
                "check the network, the model provider and the search key (SERPER_API_KEY), or lower how many goals \
                 run at once"
            }
            Class::Permission => {
                "give the goal the permission it needs (full control mode or allow_desktop), or change the goal so it \
                 does not need it"
            }
            Class::Approval => "answer approvals when they appear, or change the goal so it needs fewer approvals",
            Class::Evidence => "add better sources or narrower success criteria to these goals",
            Class::InvalidPlan => "describe the objective more concretely, or name the specialist to use",
            Class::Budget => "raise the goal budget or narrow the goal",
            Class::Dependency => "check the service the tasks depend on",
            Class::Unrecoverable => "look at the failure messages; the task may be outside what JARVIS can do",
            _ => "look at the failures",
        };
        format!(
            "{} failed {} times this week with \"{}\" problems; suggestion: {help}.",
            self.specialist,
            self.times,
            self.class.name()
        )
    }
}

impl All {
    /// Lessons for a goal like this one, the best first. One that did not help is left out.
    pub fn lessons_for(&self, goal: &Goal, step: Option<&Milestone>) -> Vec<Lesson> {
        let subject = format!("{} {}", step.map_or("", |step| step.title.as_str()), goal.aim());
        let mut fitting: Vec<(f64, &Lesson)> = self
            .lessons
            .iter()
            .filter(|one| one.goal_id != goal.id || one.source == From::UserFeedback)
            .filter(|one| one.failures_after <= one.successes_after + 2)
            .map(|one| {
                let said = if one.source == From::UserFeedback { 0.2 } else { 0.0 };
                let helped = (f64::from(one.successes_after) * 0.02).min(0.1);
                (alike(&subject, &one.text) + said + helped, one)
            })
            .filter(|(score, _)| *score >= 0.12)
            .collect();
        fitting.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(Ordering::Equal));
        fitting.into_iter().take(5).map(|(_, one)| one.clone()).collect()
    }

    /// `false`: it is known already.
    fn learn(&mut self, lesson: Lesson) -> bool {
        if self.lessons.iter().any(|one| alike(&one.text, &lesson.text) >= 0.8) {
            return false;
        }
        self.lessons.push(lesson);
        let many = self.lessons.len().saturating_sub(MOST);
        if many > 0 {
            // The least useful go first.
            self.lessons.sort_by_key(|one| (one.applied, one.created_at));
            self.lessons.drain(..many);
        }
        true
    }

    /// A task is done. When it did not work at first, what helped is worth knowing.
    pub fn learn_from_task(&mut self, now: i64, goal: &Goal, task: &Task) {
        let is_real = |one: &&crate::life::TaskFailure| one.class != Class::Interrupted;
        let Some(last) = task.failures.iter().rfind(is_real) else {
            return;
        };
        let helped = last
            .advice
            .as_ref()
            .map(|advice| format!("this change: {}", clip(advice, 160)));
        let checked = task.result.as_ref().and_then(|result| result.verification.as_ref());
        let checked = checked.map(|checked| format!(", verification {}", checked.verdict));
        self.learn(Lesson {
            text: format!(
                "For \"{}\", step \"{}\" ({}): the first attempt failed ({}: {}); it worked after {}.",
                clip(goal.aim(), 100),
                task.title,
                task.specialist,
                last.class.name(),
                clip(&last.message, 100),
                helped.unwrap_or_else(|| "a retry".into())
            ),
            task_id: Some(task.id.clone()),
            specialist: Some(task.specialist.clone()),
            failure_class: Some(last.class),
            evidence: Some(format!(
                "completed on attempt {}{}",
                task.attempts,
                checked.unwrap_or_default()
            )),
            ..lesson(now, From::Retry, &goal.id)
        });
    }

    /// A goal, or a step of it, came to an end: what is worth remembering for long.
    pub fn learn_from_goal(&mut self, now: i64, goal: &Goal, end: End) -> Vec<Fact> {
        for id in &goal.lessons_used {
            if let Some(one) = self.lessons.iter_mut().find(|one| one.id == *id) {
                one.applied += 1;
                match end {
                    End::Good => one.successes_after += 1,
                    End::Failed | End::Stuck => one.failures_after += 1,
                }
            }
        }
        let mut facts = Vec::new();
        let aim = clip(goal.aim(), 100);
        if end == End::Failed {
            let bad = |task: &&Task| matches!(task.status, TaskStatus::Failed | TaskStatus::Blocked);
            let failed: Vec<&Task> = goal.tasks.iter().filter(bad).collect();
            let class = |task: &Task| task.failures.last().map(|one| one.class);
            let why: Vec<String> = failed
                .iter()
                .take(3)
                .map(|task| {
                    let class = class(task).map_or("failed", Class::name);
                    format!("{} ({}): {class}", task.title, task.specialist)
                })
                .collect();
            let why = if why.is_empty() {
                String::new()
            } else {
                format!(": {}", why.join("; "))
            };
            let outcome = goal.outcome.as_deref();
            let text = format!("Goal \"{aim}\" failed{why}. {}", clip(outcome.unwrap_or_default(), 160));
            let text = text.trim().to_owned();
            let is_new = self.learn(Lesson {
                text: text.clone(),
                specialist: failed.first().map(|task| task.specialist.clone()),
                failure_class: failed.first().and_then(|task| class(task)),
                evidence: Some(clip(outcome.unwrap_or("failed"), 200)),
                ..lesson(now, From::Failure, &goal.id)
            });
            if is_new {
                facts.push(Fact {
                    text: format!("Lesson from a failed goal: {text}"),
                    weight: 5.0,
                    sure: 0.7,
                });
            }
        }
        if goal.status == Status::Completed && goal.retries > 0 {
            let mut who: Vec<&str> = Vec::new();
            for task in goal.tasks.iter().filter(|task| task.status == TaskStatus::Completed) {
                if !who.contains(&task.specialist.as_str()) {
                    who.push(&task.specialist);
                }
            }
            let evidence = goal.success_criteria.iter();
            let evidence: Vec<String> = evidence
                .map(|one| format!("{}: {}", one.description, one.evidence))
                .collect();
            self.learn(Lesson {
                text: format!(
                    "Goal \"{aim}\" succeeded after {} re-plan(s) with {}.",
                    goal.retries,
                    who.join(", ")
                ),
                evidence: Some(clip(&evidence.join("; "), 200)),
                ..lesson(now, From::Success, &goal.id)
            });
        }
        for one in self.patterns(now) {
            if self.announced.insert((one.specialist.clone(), one.class.name())) {
                facts.push(Fact {
                    text: format!("Repeated problem: {}", one.told()),
                    weight: 6.0,
                    sure: 0.8,
                });
            }
        }
        facts
    }

    /// The owner's word about a goal. `None`: it is known already.
    pub fn learn_from_owner(&mut self, now: i64, goal: &Goal, text: &str) -> Option<Fact> {
        let text = format!("The user said about \"{}\": {}", clip(goal.aim(), 80), clip(text, 300));
        let is_new = self.learn(Lesson {
            text: text.clone(),
            evidence: Some("stated by the user".into()),
            ..lesson(now, From::UserFeedback, &goal.id)
        });
        is_new.then_some(Fact {
            text,
            weight: 8.0,
            sure: 1.0,
        })
    }

    /// What failed again and again in the last week, the most first.
    pub fn patterns(&self, now: i64) -> Vec<Pattern> {
        let mut found: Vec<Pattern> = Vec::new();
        let goals = self
            .goals
            .iter()
            .filter(|goal| matches!(goal.kind, Kind::Temporary | Kind::Permanent));
        for task in goals.flat_map(|goal| &goal.tasks) {
            for one in &task.failures {
                if now - one.at > 7 * DAY || one.class == Class::Interrupted || one.attempt_id == "none" {
                    continue;
                }
                let known = found
                    .iter_mut()
                    .find(|known| known.specialist == task.specialist && known.class == one.class);
                match known {
                    Some(known) => known.times += 1,
                    None => found.push(Pattern {
                        specialist: task.specialist.clone(),
                        class: one.class,
                        times: 1,
                    }),
                }
            }
        }
        found.retain(|one| one.times >= OFTEN);
        found.sort_by_key(|one| std::cmp::Reverse(one.times));
        found
    }
}

fn lesson(now: i64, source: From, goal: &str) -> Lesson {
    Lesson {
        id: new_id("lesson", now),
        text: String::new(),
        source,
        goal_id: goal.to_owned(),
        task_id: None,
        specialist: None,
        failure_class: None,
        evidence: None,
        created_at: now,
        applied: 0,
        successes_after: 0,
        failures_after: 0,
    }
}
