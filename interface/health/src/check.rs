//! What JARVIS says of itself when it is asked (`core/selfCheck.ts`): "check
//! yourself", "run a full self-check", "show the repair report", "why are you
//! stuck?" and "how are you?". It only looks. It says how many things were seen
//! to work, of how many, and what was not looked at; never that all is well.

use jarvis_base::text::first;
use jarvis_mind::facts::Picture;
use serde::Serialize;

use crate::heal::{Item, Runs, Stands};
use crate::ledger::{Ledger, Part, State as Health, Status};
use crate::picture::{and, failing, part_name, sentence, standing};
use crate::problems::{Problem, State};
use crate::{iso, moment};

const SHOWN: usize = 10;
const WEEK: i64 = 7 * 24 * 3_600_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Quick,
    Full,
    Report,
    Stuck,
}

impl Mode {
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "quick" => Self::Quick,
            "full" => Self::Full,
            "report" => Self::Report,
            "stuck" => Self::Stuck,
            _ => return None,
        })
    }
}

/// A problem in one line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub issue_id: String,
    pub status: State,
    pub component: String,
    pub summary: String,
    pub occurrences: u64,
    pub last_seen: String,
    pub location: String,
}

impl From<&Problem> for Line {
    fn from(issue: &Problem) -> Self {
        let place = &issue.source_location;
        Self {
            issue_id: issue.issue_id.clone(),
            status: issue.status,
            component: issue.component.clone(),
            summary: issue.summary.clone(),
            occurrences: issue.occurrence_count,
            last_seen: issue.last_seen.clone(),
            location: place.line_of().unwrap_or_else(|| place.status().into()),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub mode: Mode,
    pub at: String,
    pub items: Vec<Item>,
    pub issues: Vec<Line>,
    pub spoken: String,
    /// For the console.
    pub details: Vec<String>,
}

/// A service as somebody asked it just now.
#[derive(Clone, Debug, Default)]
pub struct Service {
    pub name: String,
    /// "online", "offline", "degraded" or something else.
    pub status: String,
    pub detail: Option<String>,
    /// JARVIS does without it, in another way.
    pub fallback: bool,
}

/// JARVIS's own Chrome. Looking at it starts nothing.
#[derive(Clone, Debug, Default)]
pub struct Chrome {
    /// It answers on this port.
    pub running: Option<u16>,
    /// The port the owner set.
    pub fixed: Option<u16>,
    /// Where Chrome is.
    pub installed: Option<String>,
    /// JARVIS may not start it.
    pub is_off: bool,
}

/// What only a full check asks.
#[derive(Clone, Debug, Default)]
pub struct Whole {
    pub services: Vec<Service>,
    pub chrome: Chrome,
    /// Whether windows and programs can be seen and moved; `Err`: why not. `None`: this is no Windows.
    pub desktop: Option<Result<(), String>>,
}

/// What was going on when the owner asked, before the question took its place.
#[derive(Clone, Debug, Default)]
pub struct Before {
    pub at: i64,
    /// "IDLE", "EXECUTING"
    pub state: String,
    pub since: Option<i64>,
    pub request: Option<String>,
    pub trace: Option<String>,
    /// There was a plan. Its steps that ran, and since when.
    pub plan: Option<Vec<(String, Option<i64>)>>,
    pub failed: Vec<String>,
    /// What the owner was asked.
    pub approval: Option<String>,
}

/// A goal that waits or cannot go on.
#[derive(Clone, Debug, Default)]
pub struct Waiting {
    pub title: String,
    pub status: String,
    /// What it waits for, or why it cannot go on.
    pub why: Option<String>,
}

/// A specialist at work.
#[derive(Clone, Debug, Default)]
pub struct AtWork {
    pub name: String,
    pub status: String,
    pub task: Option<String>,
    pub progress: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Agents {
    pub running: usize,
    pub waiting: usize,
    pub all: Vec<AtWork>,
}

/// What the owner allows now, as it is said.
pub fn permission(level: u8, seconds_left: Option<u64>) -> String {
    match (level, seconds_left) {
        (2, None) => "full control".into(),
        (2, Some(s)) if s < 60 => "full control, less than 1 min left".into(),
        (2, Some(s)) => format!("full control, {} min left", (s + 30) / 60),
        (1, _) => "level 1, safe control".into(),
        (0, _) => "level 0, read only".into(),
        _ => format!("level {level}"),
    }
}

fn name_of(part: Part) -> &'static str {
    // One call says nothing of the others.
    if part == Part::ToolExecution {
        "last tool call"
    } else {
        part.label()
    }
}

fn item(status: &Status, now: i64) -> Item {
    let mut detail = status.detail.clone();
    if status.pipeline == Part::ToolExecution {
        // What ran and when, and not "working".
        detail = match &status.last {
            Some(did) if status.state == Health::Healthy => format!(
                "{} {} s ago; not a check of what the tools can do",
                did.cause,
                (now - did.at + 500).div_euclid(1_000)
            ),
            _ => detail.strip_prefix("tools: ").unwrap_or(&detail).to_owned(),
        };
    }
    let state = match status.state {
        Health::Healthy => Stands::Verified,
        Health::Degraded | Health::Failing if status.blocked_by.is_some() => Stands::Blocked,
        Health::Degraded | Health::Failing => Stands::Failing,
        Health::Unknown | Health::Stale => Stands::NotVerified,
    };
    Item {
        name: name_of(status.pipeline).into(),
        state,
        detail,
    }
}

fn service(one: &Service) -> Item {
    let name = format!("service {}", one.name);
    if one.fallback {
        return Item {
            name,
            state: Stands::NotVerified,
            detail: "Redis is not connected; JARVIS uses its in-memory cache instead".into(),
        };
    }
    Item {
        name,
        state: match one.status.as_str() {
            "online" => Stands::Verified,
            "offline" | "degraded" => Stands::Failing,
            _ => Stands::NotVerified,
        },
        detail: one.detail.clone().unwrap_or_else(|| one.status.clone()),
    }
}

fn chrome(it: &Chrome) -> Item {
    let (state, detail) = match it {
        Chrome {
            running: Some(port), ..
        } => (
            Stands::Verified,
            format!("Chrome is running and answers on port {port}"),
        ),
        Chrome { fixed: Some(port), .. } => (
            Stands::Failing,
            format!("nothing answers on JARVIS_CDP_PORT {port}, so JARVIS can't open or read web pages"),
        ),
        Chrome {
            installed: Some(place),
            is_off: true,
            ..
        } => (
            Stands::Blocked,
            format!(
                "not running, and JARVIS_CHROME_AUTOSTART is off, so JARVIS will not start it (Chrome found: {place})"
            ),
        ),
        Chrome {
            installed: Some(place), ..
        } => (
            Stands::NotVerified,
            format!("not running; it starts when JARVIS opens a page (Chrome found: {place})"),
        ),
        _ => (
            Stands::Failing,
            "Chrome is not installed where JARVIS looks (or JARVIS_CHROME_PATH is wrong), so web pages can't open"
                .into(),
        ),
    };
    Item {
        name: "Chrome for web pages".into(),
        state,
        detail,
    }
}

fn desktop(it: Option<&Result<(), String>>) -> Item {
    let (state, detail) = match it {
        None => (
            Stands::Blocked,
            "desktop control needs Windows, and this computer is not running Windows".to_owned(),
        ),
        Some(Ok(())) => (Stands::Verified, "Windows answers".into()),
        Some(Err(why)) => (
            Stands::Failing,
            format!("Windows did not answer ({why}), so desktop control cannot work"),
        ),
    };
    Item {
        name: "desktop control".into(),
        state,
        detail,
    }
}

/// "3 of 5 checks verified, 1 failing (speech output), 1 not verified yet"
fn tally(items: &[Item]) -> String {
    let names = |state: Stands| {
        let of = items.iter().filter(|item| item.state == state);
        of.map(|item| item.name.as_str()).collect::<Vec<_>>()
    };
    let mut parts = vec![format!(
        "{} of {} checks verified",
        names(Stands::Verified).len(),
        items.len()
    )];
    for (state, said) in [(Stands::Failing, "failing"), (Stands::Blocked, "blocked")] {
        let names = names(state);
        if !names.is_empty() {
            parts.push(format!("{} {said} ({})", names.len(), names.join(", ")));
        }
    }
    for (state, said) in [(Stands::NotVerified, "not verified yet"), (Stands::Skipped, "skipped")] {
        match names(state).len() {
            0 => {}
            n => parts.push(format!("{n} {said}")),
        }
    }
    parts.join(", ")
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn about(open: &[Problem]) -> String {
    let Some(top) = open.first() else {
        return "No open issues are recorded.".into();
    };
    format!(
        "{} open issue{}; the latest: {}, {} (seen {} time{}).",
        open.len(),
        plural(open.len()),
        top.component,
        first(&top.summary, 90),
        top.occurrence_count,
        if top.occurrence_count == 1 { "" } else { "s" }
    )
}

fn lines(items: &[Item]) -> impl Iterator<Item = String> + '_ {
    let line = |item: &Item| format!("  [{}] {}: {}", item.state.name(), item.name, item.detail);
    items.iter().map(line)
}

/// Looks at JARVIS. It changes nothing.
pub struct Look<'a> {
    pub runs: &'a Runs,
    pub ledger: &'a Ledger,
    /// The voice programs that are connected, when that is known.
    pub connected: Option<&'a [String]>,
    pub permission: String,
    pub picture: Option<&'a Picture>,
}

impl Look<'_> {
    fn report(&self, mode: Mode, items: Vec<Item>, open: &[Problem], spoken: String, details: Vec<String>) -> Report {
        Report {
            mode,
            at: iso(self.runs.problems.now()),
            items,
            issues: open.iter().take(SHOWN).map(Line::from).collect(),
            spoken,
            details,
        }
    }

    /// "Check yourself"; with `whole`, everything that can be asked.
    pub fn health(&self, whole: Option<&Whole>) -> Report {
        let now = self.runs.problems.now();
        let all = self.ledger.all(self.connected, now);
        let mut items: Vec<Item> = all.iter().map(|status| item(status, now)).collect();
        if let Some(whole) = whole {
            items.extend(whole.services.iter().map(service));
            items.push(chrome(&whole.chrome));
            items.push(desktop(whole.desktop.as_ref()));
        }
        let open = self.runs.problems.active();
        let head = if whole.is_some() {
            "Full self-check"
        } else {
            "Self-check"
        };
        let tools = self.picture.map(sentence).unwrap_or_default();
        let known = if tools.is_empty() {
            String::new()
        } else {
            format!("{tools} ")
        };
        let spoken = format!(
            "{head}: {}. {} {known}Permission: {}.",
            tally(&items),
            about(&open),
            self.permission
        );
        let mut details = vec![
            format!("{head} (read-only; nothing was changed):"),
            format!("Permission: {}", self.permission),
        ];
        details.extend(lines(&items));
        details.push(format!("Open issues: {}", open.len()));
        details.extend(open.iter().take(SHOWN).map(|issue| {
            let line = Line::from(issue);
            format!(
                "  {} [{}] {}: {} ×{} ({})",
                line.issue_id,
                line.status.name(),
                line.component,
                line.summary,
                line.occurrences,
                line.location
            )
        }));
        if let Some(picture) = self.picture {
            details.push(format!("What I know about myself (from the self-aware layer): {tools}"));
            let parts = picture.parts.iter();
            details.extend(parts.map(|part| format!("  {}: {}", part_name(part.id), standing(part.standing))));
            for name in failing(picture).into_iter().take(20) {
                let tool = picture.tools.iter().find(|tool| tool.name == name);
                let (ok, failed) = tool.map_or((0, 0), |tool| (tool.ok, tool.failed));
                details.push(format!("  {name}: fails (worked {ok}, failed {failed})"));
            }
        }
        if whole.is_some() {
            details.extend(
                [
                    "Not observed by these checks: failures outside tool calls, speech, the wake word, the language \
                     model,",
                    "the Python services and goal tasks; and a pipeline marked \"not verified\" has had no outcome \
                     this run.",
                    "Chrome and the desktop are checked only for whether they answer, not for every action that uses \
                     them.",
                ]
                .map(str::to_owned),
            );
        }
        let trouble = self.runs.problems.trouble();
        details.extend(trouble.map(|why| format!("Issue record: {why}")));
        let mode = if whole.is_some() { Mode::Full } else { Mode::Quick };
        self.report(mode, items, &open, spoken, details)
    }

    /// "Show the repair report."
    pub fn repairs(&self) -> Report {
        let problems = &self.runs.problems;
        let run = self.runs.latest();
        let open = problems.active();
        let since = problems.now() - WEEK;
        let mut solved = problems.all();
        solved.retain(|issue| {
            let at = issue.resolved_at.as_deref().and_then(moment);
            issue.status == State::Resolved && at.is_some_and(|at| at >= since)
        });
        let first = run.as_ref().map_or("No repair run has been recorded.".into(), |run| {
            let status = run.status.name().to_lowercase();
            format!("The latest repair run, {}, is {status}: {}", run.run_id, run.summary)
        });
        let were = if solved.len() == 1 { " was" } else { "s were" };
        let spoken = format!(
            "{first} {} {} issue{were} resolved with evidence in the last 7 days.",
            about(&open),
            solved.len()
        );
        let mut details = vec!["Repair report (read-only):".to_owned(), first];
        if let Some(run) = &run {
            let end = run.finished_at.as_ref().map(|at| format!(", finished {at}"));
            details.push(format!("  started {}{}", run.started_at, end.unwrap_or_default()));
            details.extend(lines(&run.items));
        }
        details.push(format!("Open issues: {}", open.len()));
        details.extend(open.iter().take(SHOWN).map(|issue| {
            let why = issue.blocked_reason.as_ref().map(|why| format!(" — blocked: {why}"));
            format!(
                "  {} [{}] {}: {}{}",
                issue.issue_id,
                issue.status.name(),
                issue.component,
                issue.summary,
                why.unwrap_or_default()
            )
        }));
        details.push(format!("Resolved in the last 7 days: {}", solved.len()));
        details.extend(solved.iter().take(SHOWN).map(|issue| {
            let proof = issue.verification.as_ref().map(|proof| proof.evidence.as_str());
            format!(
                "  {} {}: {}",
                issue.issue_id,
                issue.component,
                proof.unwrap_or_default()
            )
        }));
        details.push(format!(
            "Full record: {} (issues.json, occurrences.jsonl)",
            problems.folder().display()
        ));
        let items = run.map(|run| run.items).unwrap_or_default();
        self.report(Mode::Report, items, &open, spoken, details)
    }

    /// "Why are you stuck?"
    pub fn stuck(&self, before: Option<&Before>, goals: &[Waiting], agents: &Agents) -> Report {
        let now = self.runs.problems.now();
        let mut items = Vec::new();
        let mut found = Vec::new();
        match before {
            Some(before) => in_front(before, &mut items, &mut found),
            None => items.push(Item {
                name: "foreground request".into(),
                state: Stands::Skipped,
                detail: "no snapshot of the request in flight was taken".into(),
            }),
        }
        for goal in goals.iter().take(5) {
            let why = goal.why.as_ref().unwrap_or(&goal.status);
            items.push(Item {
                name: first(&format!("goal {}", goal.title), 80).to_owned(),
                state: if goal.status == "blocked" {
                    Stands::Blocked
                } else {
                    Stands::NotVerified
                },
                detail: format!("{}: {why}", goal.status),
            });
        }
        if let Some(goal) = goals.first() {
            found.push(format!(
                "{} background goal{} waiting or blocked; the first: {} ({}).",
                goals.len(),
                if goals.len() == 1 { " is" } else { "s are" },
                first(&goal.title, 60),
                goal.why.as_ref().unwrap_or(&goal.status)
            ));
        }
        if agents.running + agents.waiting > 0 {
            found.push(format!(
                "{} agent{} running, {} waiting.",
                agents.running,
                plural(agents.running),
                agents.waiting
            ));
            items.extend(agents.all.iter().take(5).map(|one| {
                let task = one.task.as_ref().map(|task| format!(": {}", first(task, 60)));
                let far = one.progress.as_ref().map(|far| format!(" ({far})"));
                Item {
                    name: format!("agent {}", one.name),
                    state: if one.status == "WAITING" {
                        Stands::Blocked
                    } else {
                        Stands::NotVerified
                    },
                    detail: format!("{}{}{}", one.status, task.unwrap_or_default(), far.unwrap_or_default()),
                }
            }));
        }
        let mut ill = self.ledger.all(None, now);
        ill.retain(|status| matches!(status.state, Health::Degraded | Health::Failing));
        items.extend(ill.iter().map(|status| item(status, now)));
        if !ill.is_empty() {
            let names: Vec<&str> = ill.iter().map(|status| name_of(status.pipeline)).collect();
            found.push(format!("Failing: {}.", names.join(", ")));
        }
        let spoken = match (found.is_empty(), before) {
            (false, _) => found.join(" "),
            (true, Some(_)) => {
                "I am not stuck: no request was running, and no goal, agent or pipeline is waiting or failing.".into()
            }
            (true, None) => "I found nothing waiting or failing; I did not see what was running when you asked.".into(),
        };
        let mut details = vec!["Why stuck (read-only; nothing was changed):".to_owned()];
        let trace = before.and_then(|before| before.trace.as_ref());
        details.extend(trace.map(|trace| format!("  request trace: {trace}")));
        details.extend(lines(&items));
        let open = self.runs.problems.active();
        details.push(format!("Open issues: {}", open.len()));
        self.report(Mode::Stuck, items, &open, spoken, details)
    }

    /// "How are you?" At once, from what was seen. The raw error is not said.
    pub fn how(&self) -> String {
        let now = self.runs.problems.now();
        let parts = [
            (Part::WakeToStt, "wake word"),
            (Part::SttToBrain, "hearing"),
            (Part::BrainToTts, "voice"),
            (Part::BrainToLlm, "language model"),
        ];
        let parts = parts.map(|(part, name)| (name, self.ledger.status(part, self.connected, now)));
        let is = |status: &Status, states: &[Health]| states.contains(&status.state);
        let ill: Vec<_> = parts
            .iter()
            .filter(|(_, status)| is(status, &[Health::Failing, Health::Degraded]))
            .collect();
        let details = "Say \"check yourself\" for details.";
        if let [(_, only)] = ill[..]
            && only.pipeline == Part::BrainToLlm
            && only.backup_answers
        {
            return format!(
                "I can answer, sir, but my main language model is failing. The backup is helping. {details}"
            );
        }
        if !ill.is_empty() {
            let said = ill.iter().map(|(name, status)| match &status.blocked_by {
                Some(why) if why.ends_with(" not connected") && !status.detail.contains("depends on") => {
                    format!("my {name} is not connected")
                }
                Some(_) => format!("my {name} waits for the wake word"),
                None if status.failures_in_row >= 2 => {
                    format!("my {name} failed {} times in a row", status.failures_in_row)
                }
                None => format!("my {name} failed the last time"),
            });
            return format!("Not fully well, sir: {}. {details}", and(&said.collect::<Vec<_>>()));
        }
        let working = parts.iter().filter(|(_, status)| is(status, &[Health::Healthy]));
        let working: Vec<String> = working.map(|(name, _)| (*name).to_owned()).collect();
        if !working.is_empty() {
            let are = if working.len() == 1 { "is" } else { "are" };
            return format!("Good, sir. My {} {are} working.", and(&working));
        }
        if parts.iter().any(|(_, status)| is(status, &[Health::Stale])) {
            "Ready, sir. Nothing has failed, but I have not used everything lately.".into()
        } else {
            "Ready, sir. I have not checked everything yet.".into()
        }
    }
}

/// What JARVIS did when the owner asked.
fn in_front(before: &Before, items: &mut Vec<Item>, found: &mut Vec<String>) {
    let state = &before.state;
    let is_still = matches!(state.as_str(), "IDLE" | "LISTENING");
    let name = "foreground request".to_owned();
    let ago = |at: i64| {
        let seconds = ((before.at - at + 500).div_euclid(1_000)).max(0);
        if seconds < 90 {
            format!("{seconds} s")
        } else {
            format!("{} min", (seconds + 30) / 60)
        }
    };
    // A plan that runs or a question that waits is work, whatever the state says.
    if is_still && before.plan.is_none() && before.approval.is_none() {
        items.push(Item {
            name,
            state: Stands::Verified,
            detail: format!("idle ({state}): no request was running"),
        });
    } else {
        let since = before.since.map(|at| format!(" for {}", ago(at))).unwrap_or_default();
        let steps = before.plan.iter().flatten().map(|(tool, at)| match at {
            Some(at) => format!("{tool} (running {})", ago(*at)),
            None => tool.clone(),
        });
        let steps = steps.collect::<Vec<_>>().join(", ");
        let step = if steps.is_empty() {
            "no step was running"
        } else {
            &steps
        };
        let what = before
            .request
            .as_ref()
            .map(|text| format!(" on \"{}\"", first(text, 80)));
        let what = what.unwrap_or_default();
        let doing = if is_still {
            format!("A request was still in flight{what}")
        } else {
            format!("I was {}{since}{what}", state.to_lowercase())
        };
        let asked = before.approval.as_ref();
        let waits = asked.map(|what| format!(" It was waiting for your answer: {what}."));
        found.push(format!(
            "{doing}; {step}.{} Asking stopped that request; background goals and agents keep running.",
            waits.unwrap_or_default()
        ));
        let waits = asked.map(|what| format!("; waiting for approval: {what}"));
        items.push(Item {
            name,
            state: if asked.is_some() {
                Stands::Blocked
            } else {
                Stands::NotVerified
            },
            detail: format!("{state}{since}; {step}{}", waits.unwrap_or_default()),
        });
    }
    if !before.failed.is_empty() {
        found.push(format!("Failed steps: {}.", before.failed.join(", ")));
    }
}
