//! What the owner hears and sees of the goals (`core/goalTools.ts`).

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::book::All;
use crate::clip;
use crate::life::{Goal, Status, Step, Task, TaskStatus, Waits};

fn local(at: i64, how: &str) -> String {
    let at = Timestamp::from_millisecond(at).unwrap_or(Timestamp::UNIX_EPOCH);
    at.to_zoned_datetime(TimeZone::system()).strftime(how).to_string()
}

/// "in 5 min", or the day and the time.
pub fn when(at: i64, now: i64) -> String {
    let minutes = (at - now + 30_000).div_euclid(60_000);
    match minutes {
        0 => "now".into(),
        1..120 => format!("in {minutes} min"),
        _ => local(at, "%-m/%-d/%Y, %-I:%M:%S %p"),
    }
}

fn first_sentence_of(waits: Option<Waits>, before: &str) -> String {
    waits.map_or_else(String::new, |waits| format!("{before}{}", waits.name()))
}

/// One goal in one line.
pub fn line(goal: &Goal, now: i64) -> String {
    let tasks: Vec<&Task> = goal
        .tasks
        .iter()
        .filter(|task| task.status != TaskStatus::Cancelled)
        .collect();
    let done = tasks.iter().filter(|task| task.status == TaskStatus::Completed).count();
    let steps = goal
        .milestones
        .iter()
        .filter(|step| step.status == Step::Completed)
        .count();
    let reason = goal
        .blocked_reason
        .as_deref()
        .filter(|text| !text.is_empty())
        .map(|text| format!("— {}", clip(text, 120)));
    let is_told = matches!(goal.status, Status::Completed | Status::Failed | Status::Expired);
    let outcome = goal.outcome.as_deref().filter(|text| is_told && !text.is_empty());
    let parts = [
        Some(format!(
            "[{}{}]",
            goal.status.name(),
            first_sentence_of(goal.waiting_for, ": ")
        )),
        Some(format!("{} P{}", goal.kind.name(), goal.priority)),
        Some(format!("\"{}\"", clip(&goal.description, 70))),
        (!tasks.is_empty()).then(|| format!("{done}/{} tasks", tasks.len())),
        (!goal.milestones.is_empty()).then(|| format!("milestones {steps}/{}", goal.milestones.len())),
        goal.schedule.as_ref().map(crate::when::Schedule::told),
        goal.next_run_at
            .filter(|_| !goal.status.is_over())
            .map(|at| format!("next {}", when(at, now))),
        reason,
        outcome.map(|text| format!("— {}", clip(text, 120))),
    ];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    format!("{}  {}", goal.id, parts.join("  "))
}

/// All there is to one goal.
pub fn detail(goal: &Goal, now: i64) -> String {
    let mut lines = vec![line(goal, now), format!("Objective: {}", goal.aim())];
    if !goal.success_criteria.is_empty() {
        lines.push("Success criteria:".into());
        lines.extend(goal.success_criteria.iter().map(|one| {
            let mark = match one.met {
                Some(true) => "✓",
                Some(false) => "✗",
                None => "·",
            };
            let evidence = Some(&one.evidence).filter(|text| !text.is_empty());
            let evidence = evidence.map(|text| format!(" — {text}")).unwrap_or_default();
            format!("  {mark} {}{evidence}", one.description)
        }));
    }
    if !goal.milestones.is_empty() {
        lines.push("Milestones:".into());
        lines.extend(goal.milestones.iter().map(|step| {
            let own = if step.proposed { " (proposed)" } else { "" };
            format!("  [{}] {}{own}", step.status.name(), step.title)
        }));
    }
    if let Some(progress) = &goal.progress {
        lines.push(format!("Progress: {}% — {}", progress.percent, progress.note));
    }
    let tasks: Vec<&Task> = goal
        .tasks
        .iter()
        .filter(|task| task.status != TaskStatus::Cancelled)
        .collect();
    if !tasks.is_empty() {
        lines.push("Tasks:".into());
    }
    for task in &tasks[tasks.len().saturating_sub(10)..] {
        let result = task.result.as_ref();
        let helpers = result.map(|result| result.agents.as_slice()).unwrap_or_default();
        let helpers = helpers.get(1..).filter(|helpers| !helpers.is_empty());
        let helpers = helpers.map(|helpers| format!(" (with {})", helpers.join(", ")));
        let again = task.next_attempt_at.filter(|_| task.status == TaskStatus::Retry);
        let again = again.map(|at| format!(", retry {}", when(at, now)));
        lines.push(format!(
            "  [{}] {} → {}{} attempt {}/{}{}",
            task.status.name(),
            task.title,
            task.specialist,
            helpers.unwrap_or_default(),
            task.attempts,
            task.max_attempts,
            again.unwrap_or_default()
        ));
        if let Some(result) = result.filter(|result| !result.summary.is_empty()) {
            lines.push(format!("      {}", clip(&result.summary, 160)));
        }
        if let Some(last) = task.failures.last().filter(|_| task.status != TaskStatus::Completed) {
            lines.push(format!(
                "      last problem ({}): {} → {}",
                last.class.name(),
                clip(&last.message, 140),
                clip(&last.action, 100)
            ));
        }
    }
    lines.push("Recent history:".into());
    let history = &goal.history[goal.history.len().saturating_sub(6)..];
    lines.extend(history.iter().map(|one| {
        let at = local(one.at, "%-I:%M:%S %p");
        format!("  {at} {}: {}", one.event, clip(&one.reason, 140))
    }));
    lines.join("\n")
}

impl All {
    /// The answer to "how are my goals", or how one of them is. The first line is said.
    pub fn told(&self, which: &str, now: i64) -> String {
        if !which.is_empty() && which != "all" {
            let Some(goal) = self.meant(which) else {
                return format!("I have no goal matching \"{which}\", sir.");
            };
            return format!(
                "{} is {}{}, sir.\n{}",
                clip(&goal.description, 80),
                goal.status.name(),
                first_sentence_of(goal.waiting_for, ", waiting for "),
                detail(goal, now)
            );
        }
        if self.managed().next().is_none() {
            return "You have no goals yet, sir. Say, for example, \"make it a goal to research …\" or \"every morning \
                    at 9, check …\"."
                .into();
        }
        let live: Vec<&Goal> = self.managed().filter(|goal| !goal.status.is_over()).collect();
        let many = |is: &dyn Fn(&Goal) -> bool, what: &str| {
            let many = live.iter().filter(|goal| is(goal)).count();
            (many > 0).then(|| format!("{many} {what}"))
        };
        let of = |status: Status| move |goal: &Goal| goal.status == status;
        let for_the_owner =
            |goal: &Goal| goal.status == Status::Waiting && goal.waiting_for.is_some_and(Waits::is_for_the_owner);
        let all = live.len();
        let said = [
            Some(format!("{all} active goal{}, sir", if all == 1 { "" } else { "s" })),
            many(&of(Status::Executing), "working"),
            many(&for_the_owner, "waiting for you"),
            many(&of(Status::Blocked), "blocked"),
            many(&of(Status::Retry), "waiting to retry"),
        ];
        let said: Vec<String> = said.into_iter().flatten().collect();
        let is_told = |goal: &&Goal| matches!(goal.status, Status::Completed | Status::Failed | Status::Expired);
        let mut recent: Vec<&Goal> = self.managed().filter(is_told).collect();
        recent.sort_by_key(|goal| std::cmp::Reverse(goal.completed_at));
        let mut lines: Vec<String> = live.iter().map(|goal| line(goal, now)).collect();
        if !recent.is_empty() {
            lines.push("Recently finished:".into());
            lines.extend(recent.iter().take(5).map(|goal| line(goal, now)));
        }
        let troubles = self.patterns(now);
        if !troubles.is_empty() {
            lines.push("Suggestions from repeated problems:".into());
            lines.extend(troubles.iter().map(|one| format!("  - {}", one.told())));
        }
        format!("{}.\n{}", said.join(", "), lines.join("\n"))
    }

    /// For the list of what JARVIS does now: "2 active · 1 blocked".
    pub fn in_a_line(&self, now: i64, at_work: usize) -> String {
        let live: Vec<&Goal> = self.managed().filter(|goal| !goal.status.is_over()).collect();
        let many = |is: &dyn Fn(&Goal) -> bool| live.iter().filter(|goal| is(goal)).count();
        let waits = |what: Waits| move |goal: &Goal| goal.waiting_for == Some(what);
        let tries = live.iter().flat_map(|goal| &goal.tasks);
        let tries = tries.filter(|task| task.status == TaskStatus::Retry).count();
        let next = live
            .iter()
            .filter_map(|goal| goal.next_run_at)
            .filter(|at| *at > now)
            .min();
        let counted = [
            (at_work, "task(s) running"),
            (many(&waits(Waits::Approval)), "need approval"),
            (many(&waits(Waits::Review)), "need review"),
            (many(&|goal| goal.status == Status::Blocked), "blocked"),
            (tries, "retrying"),
        ];
        let mut parts = vec![format!("{} active", live.len())];
        parts.extend(
            counted
                .iter()
                .filter(|(n, _)| *n > 0)
                .map(|(n, what)| format!("{n} {what}")),
        );
        parts.extend(next.map(|at| format!("next {}", local(at, "%-I:%M:%S %p"))));
        parts.join(" · ")
    }
}
