//! The tasks a goal is made of (`core/goalPlanner.ts`). A model writes the plan;
//! when it cannot, or its plan is no good, the whole goal is one task.

use std::collections::BTreeSet;

use jarvis_agents::Models;
use jarvis_agents::roles::{BROWSER, CODING, PC, RESEARCH, SPECIALISTS};
use jarvis_base::{found, hits, pattern};
use jarvis_core::words::delegation::specialist;
use jarvis_models::route::Category;
use jarvis_models::talk::{Message, Request, Role};
use serde::Serialize;
use serde_json::Value;

use crate::clip;
use crate::learn::Lesson;
use crate::life::{Effects, Goal, Milestone, Plans, Step};

const MOST_TASKS: usize = 6;
/// They use the owner's screen.
const SCREEN: [&str; 2] = [PC, BROWSER];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Planned {
    pub title: String,
    pub description: String,
    pub specialist: String,
    /// By title.
    pub depends_on: Vec<String>,
    pub side_effects: Effects,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub tasks: Vec<Planned>,
    /// "model" or "fallback"
    pub via: &'static str,
    pub note: String,
}

/// What a plan is made from.
#[derive(Clone, Debug)]
pub struct Input {
    pub goal: Goal,
    /// The step of a permanent goal.
    pub step: Option<Milestone>,
    pub lessons: Vec<Lesson>,
    /// What the failures before said should change.
    pub advice: Vec<String>,
    /// What is done already: titles and results.
    pub done: Vec<(String, String)>,
}

/// Who may work for a goal.
pub fn allowed(goal: &Goal) -> Vec<&'static str> {
    let may = |role: &&str| goal.policy.allow_desktop || !SCREEN.contains(role);
    SPECIALISTS.iter().map(|role| role.role).filter(may).collect()
}

pub fn effects(specialist: &str) -> Effects {
    if SCREEN.contains(&specialist) || specialist == CODING {
        Effects::Possible
    } else {
        Effects::None
    }
}

fn subject(goal: &Goal, step: Option<&Milestone>) -> String {
    match step {
        Some(step) => format!("{} (part of: {})", step.title, goal.aim()),
        None => goal.aim().to_owned(),
    }
}

const APPS: &str = r"(?:notepad|calculator|calc|paint|wordpad|word|excel|powerpoint|outlook|chrome|edge|firefox|spotify|vlc|(?:file )?explorer|task manager|control panel|settings|vs ?code|visual studio(?: code)?|obsidian|whatsapp|telegram|discord|steam)";
pattern!(
    WORK_IN_AN_APP,
    format!(
        r"^\s*(?:please\s+)?(?:open|launch|start|run|close|quit|restart|minimi[sz]e|maximi[sz]e|switch to|focus)\s+(?:up\s+)?(?:the\s+|my\s+)?{APPS}\b"
    ),
    "i"
);

/// Work at the screen: an app, the mouse, the keys. Only what plainly is.
pub fn needs_screen(objective: &str) -> bool {
    WORK_IN_AN_APP.hits(objective)
        || hits!(
            r"^\s*(?:please\s+)?(?:(?:double|right|left)[- ]?click|click|drag|scroll|press)\b",
            "i",
            objective
        )
}

/// The whole goal as one task.
pub fn single(input: &Input, note: impl Into<String>) -> Plan {
    let subject = subject(&input.goal, input.step.as_ref());
    let who = if needs_screen(&subject) {
        PC
    } else {
        specialist(&subject)
    };
    let who = Some(who).filter(|who| allowed(&input.goal).contains(who));
    let who = who.unwrap_or(RESEARCH);
    let skip = input.advice.len().saturating_sub(3);
    let avoid = if input.advice.is_empty() {
        String::new()
    } else {
        format!("\nAvoid what failed before: {}", input.advice[skip..].join("; "))
    };
    Plan {
        via: "fallback",
        note: note.into(),
        tasks: vec![Planned {
            title: clip(subject.split('\n').next().unwrap_or_default(), 80),
            description: format!("{subject}{avoid}"),
            specialist: who.to_owned(),
            depends_on: Vec::new(),
            side_effects: effects(who),
        }],
    }
}

/// Why a plan cannot be used.
pub fn problem(tasks: &[Planned], allowed: &[&str]) -> Option<String> {
    if tasks.is_empty() {
        return Some("the plan has no tasks".into());
    }
    if tasks.len() > MOST_TASKS {
        return Some(format!("the plan has more than {MOST_TASKS} tasks"));
    }
    let mut titles = BTreeSet::new();
    for task in tasks {
        if task.title.trim().is_empty() || task.description.trim().is_empty() {
            return Some("a task has no title or description".into());
        }
        if !titles.insert(task.title.as_str()) {
            return Some(format!("two tasks are called \"{}\"", task.title));
        }
        if !allowed.contains(&task.specialist.as_str()) {
            return Some(format!("\"{}\" is not a specialist this goal may use", task.specialist));
        }
    }
    for task in tasks {
        if let Some(unknown) = task.depends_on.iter().find(|one| !titles.contains(one.as_str())) {
            return Some(format!("\"{}\" depends on unknown \"{unknown}\"", task.title));
        }
    }
    // Who waits for nobody is taken out, until nobody is left or all wait for each other.
    let mut left: Vec<&Planned> = tasks.iter().collect();
    loop {
        let waiting: BTreeSet<&str> = left.iter().map(|task| task.title.as_str()).collect();
        let before = left.len();
        left.retain(|task| task.depends_on.iter().any(|one| waiting.contains(one.as_str())));
        if left.is_empty() {
            return None;
        }
        if left.len() == before {
            let names: Vec<&str> = left.iter().map(|task| task.title.as_str()).collect();
            return Some(format!("the dependencies form a cycle ({})", names.join(", ")));
        }
    }
}

/// The data in an answer, with words before it, after it or a fence around it.
fn data_in(text: &str) -> Option<Value> {
    let fenced = found!(r"```(?:json)?\s*([\s\S]*?)```", text).map(|hit| hit.text(1).to_owned());
    let text = fenced.as_deref().unwrap_or(text).trim();
    let text = &text[text.find(['[', '{'])?..];
    let end = text.rfind([']', '}']).map(|end| end + 1)?;
    serde_json::from_str(text)
        .or_else(|_| serde_json::from_str(&text[..end]))
        .ok()
}

fn said(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.trim().to_owned(),
        other => other.to_string(),
    }
}

pub(crate) fn asking(category: Category, system: &str, user: String, heat: f64, most: u64) -> Request {
    Request {
        messages: vec![Message::new(Role::System, system), Message::new(Role::User, user)],
        temperature: Some(heat),
        max_tokens: Some(most),
        category: Some(category),
        background: true,
        ..Request::default()
    }
}

fn list<T: AsRef<str>>(lines: impl IntoIterator<Item = T>) -> String {
    let lines: Vec<String> = lines.into_iter().map(|line| format!("- {}", line.as_ref())).collect();
    lines.join("\n")
}

fn paragraphs(parts: impl IntoIterator<Item = String>) -> String {
    let parts: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    parts.join("\n\n")
}

/// `title` and `rest`, or nothing when there is no rest.
fn titled(title: &str, rest: &str) -> String {
    if rest.is_empty() {
        String::new()
    } else {
        format!("{title}{rest}")
    }
}

fn question(input: &Input, allowed: &[&str]) -> String {
    let goal = &input.goal;
    let criteria = input
        .step
        .as_ref()
        .map_or(&goal.success_criteria, |step| &step.success_criteria);
    let criteria: Vec<&str> = criteria.iter().map(|one| one.description.as_str()).collect();
    let done = input
        .done
        .iter()
        .map(|(title, summary)| format!("{title}: {}", clip(summary, 200)));
    let skip = input.advice.len().saturating_sub(5);
    let lessons = input.lessons.iter().take(5).map(|lesson| lesson.text.as_str());
    let roles = SPECIALISTS.iter().filter(|role| allowed.contains(&role.role));
    let roles = roles.map(|role| format!("{}: {}", role.role, role.description));
    paragraphs([
        format!("Objective: {}", subject(goal, input.step.as_ref())),
        titled("Constraints: ", &goal.constraints.join("; ")),
        titled("Done when: ", &criteria.join("; ")),
        titled("Already done:\n", &list(done)),
        titled("What failed before and should change:\n", &list(&input.advice[skip..])),
        titled("Lessons from earlier goals:\n", &list(lessons)),
        titled("Specialists:\n", &list(roles)),
        format!(
            "Write the smallest plan that reaches the objective: 1 to {MOST_TASKS} tasks. Use one task when one \
             specialist can do it. Tasks that do not depend on each other run at the same time. Reply with JSON only: \
             [{{\"title\": \"...\", \"description\": \"...\", \"specialist\": \"<one of the specialists>\", \
             \"dependsOn\": [\"<title>\"]}}]"
        ),
    ])
}

fn read(data: &Value) -> Option<Vec<Planned>> {
    let list = data.as_array().or_else(|| data["tasks"].as_array())?;
    let one = |task: &Value| {
        let who = said(&task["specialist"]);
        let title = said(&task["title"]);
        let description = Some(&task["description"]).filter(|text| !text.is_null());
        let before = task["dependsOn"].as_array().into_iter().flatten();
        Planned {
            description: clip(&description.map_or_else(|| title.clone(), said), 1_200),
            title: clip(&title, 80),
            depends_on: before.map(said).collect(),
            side_effects: effects(&who),
            specialist: who,
        }
    };
    Some(list.iter().map(one).collect())
}

pub async fn plan(models: &dyn Models, input: &Input) -> Plan {
    if input.goal.policy.planner == Some(Plans::Single) {
        return single(input, "the goal asks for a single task");
    }
    let allowed = allowed(&input.goal);
    let system = "You plan work for JARVIS's specialist agents. Reply with JSON only.";
    let request = asking(Category::Planning, system, question(input, &allowed), 0.2, 900);
    let reply = match models.ask(request).await {
        Ok(reply) => reply,
        Err(fault) => {
            let why = clip(&fault.to_string(), 120);
            return single(input, format!("the model could not plan ({why})"));
        }
    };
    let Some(tasks) = data_in(&reply.content).as_ref().and_then(read) else {
        return single(input, "the model's plan was not a list of tasks");
    };
    match problem(&tasks, &allowed) {
        Some(problem) => single(input, format!("the model's plan was not usable: {problem}")),
        None => Plan {
            tasks,
            via: "model",
            note: String::new(),
        },
    }
}

/// The next step of a permanent goal that has none left: its title, and when it is done.
pub async fn next_step(models: &dyn Models, goal: &Goal, lessons: &[Lesson]) -> Option<(String, Vec<String>)> {
    let done = goal.milestones.iter().map(|step| {
        let evidence = step.evidence.as_deref().filter(|text| !text.is_empty());
        let evidence = evidence.map(|text| format!(" ({})", clip(text, 120)));
        format!(
            "{}: {}{}",
            step.title,
            Step::name(step.status),
            evidence.unwrap_or_default()
        )
    });
    let done = titled("Milestones so far:\n", &list(done));
    let user = paragraphs([
        format!("Long-term goal: {}", goal.aim()),
        titled("Constraints: ", &goal.constraints.join("; ")),
        if done.is_empty() {
            "No milestones yet.".into()
        } else {
            done
        },
        titled("Lessons:\n", &list(lessons.iter().take(5).map(|one| one.text.as_str()))),
        "Propose ONE next milestone that is small, useful and checkable, and that needs no purchases, deployments or \
         changes to security settings. Reply {\"title\": \"...\", \"successCriteria\": [\"...\"]}, or {\"title\": \
         \"\"} if no useful next step exists."
            .into(),
    ]);
    let system = "You propose the next milestone of a long-term goal. Reply with JSON only.";
    let reply = models
        .ask(asking(Category::Planning, system, user, 0.3, 400))
        .await
        .ok()?;
    let data = data_in(&reply.content)?;
    let title = Some(said(&data["title"])).filter(|title| !title.is_empty())?;
    let criteria = data["successCriteria"].as_array().into_iter().flatten().map(said);
    let criteria = criteria.filter(|one| !one.is_empty()).take(4).collect();
    Some((clip(&title, 160), criteria))
}
