//! Which problems belong together, and what may be behind them
//! (`core/issueRelations.ts`): fixed rules on what was written down, no model.
//! A cause is only possible, never a fact, and always told with what speaks for
//! it. A "no" of the owner or of the guard is never part of one.

use std::collections::{BTreeSet, HashSet};

use jarvis_base::hits;
use jarvis_base::secrets::redact;
use jarvis_base::signature::Kind;

use crate::problems::{Cause, Problem, Related, State, Sure};
use crate::{clip, moment};

/// Failures so close together may have one cause.
pub const CLOSE: i64 = 5 * 60_000;
const MOST: usize = 10;

fn is_net(text: &str) -> bool {
    hits!(
        r"\b(enotfound|eai_again|econnreset|econnrefused|etimedout|getaddrinfo|fetch failed|socket hang up|network|dns|timed? ?out|timeout|service unavailable)\b",
        "i",
        text
    )
}

/// No connection at all says more than a slow answer.
fn is_cut_off(text: &str) -> bool {
    hits!(
        r"\b(enotfound|eai_again|econnreset|econnrefused|getaddrinfo|socket hang up|dns)\b",
        "i",
        text
    )
}

fn is_missing(text: &str) -> bool {
    hits!(
        r"\b(no module named|module not found|cannot find module|not installed|command not found|is not recognized)\b",
        "i",
        text
    )
}

fn is_voice(name: &str) -> bool {
    matches!(
        name,
        "service:tts" | "service:stt" | "service:wakeword" | "brain_to_tts" | "stt_to_brain" | "wake_to_stt"
    )
}

/// How close two problems came.
fn gap(a: &Problem, b: &Problem) -> i64 {
    let times = |issue: &Problem| {
        let all: Vec<i64> = issue.recent.iter().filter_map(|one| moment(&one.at)).collect();
        if all.is_empty() { vec![issue.last_seen()] } else { all }
    };
    let others = times(b);
    let gaps = times(a)
        .into_iter()
        .flat_map(|x| others.iter().map(move |y| (x - y).abs()));
    gaps.min().unwrap_or(i64::MAX)
}

/// The files of JARVIS it was seen in, in the order they came up.
fn files(issue: &Problem) -> Vec<&str> {
    let recent = issue.recent.iter().map(|one| &one.source);
    let mut all = Vec::new();
    for file in std::iter::once(&issue.source_location)
        .chain(recent)
        .filter_map(|place| place.known())
    {
        if !all.contains(&file) {
            all.push(file);
        }
    }
    all
}

/// The file that raised it, and the files that asked for what it refused.
fn asked_by(issue: &Problem) -> Option<(&str, BTreeSet<&str>)> {
    let mut raised: Option<&str> = None;
    let mut asked = BTreeSet::new();
    let recent = issue.recent.iter().map(|one| &one.source);
    for place in recent.chain([&issue.source_location]) {
        let Some(file) = place.known() else { continue };
        let own = place.frames.iter().filter(|frame| frame.in_repo);
        let Some(caller) = own.map(|frame| frame.file.as_str()).find(|other| *other != file) else {
            continue;
        };
        if raised.is_some_and(|known| known != file) {
            continue;
        }
        raised = Some(file);
        asked.insert(caller);
    }
    raised.map(|raised| (raised, asked))
}

fn short(text: &str) -> String {
    clip(&redact(text.split('\n').next().unwrap_or_default()), 120)
}

fn minutes(ms: i64) -> String {
    let n = ((ms + 30_000) / 60_000).max(1);
    format!("{n} minute{}", if n == 1 { "" } else { "s" })
}

/// Problems that may belong to `issue`, those with the most in common first.
pub fn related(issue: &Problem, all: &[Problem]) -> Vec<Related> {
    let mine = files(issue);
    let mut found: Vec<(u32, Related)> = Vec::new();
    for other in all {
        if other.issue_id == issue.issue_id || other.status == State::Duplicate {
            continue;
        }
        let is_closed = !other.is_active();
        let mut points = 0;
        let mut reasons = Vec::new();
        let mut because = |reason: String, n: u32| {
            reasons.push(reason);
            points += n;
        };
        let mut requests = issue.correlation_ids.iter();
        if let Some(same) = requests.find(|id| *id != "UNKNOWN" && other.correlation_ids.contains(id)) {
            because(format!("same request ({same})"), 3);
        }
        let file = files(other).into_iter().find(|file| mine.contains(file));
        if let Some(file) = file {
            because(format!("same source file {file}"), 3);
        }
        let gap = gap(issue, other);
        if !is_closed && gap <= CLOSE {
            because(format!("failed within {} of each other", minutes(gap)), 2);
        }
        let is_same_part = other.component == issue.component;
        if is_same_part {
            because(format!("same part ({})", issue.component), 1);
        } else if let Some(line) = issue.pipeline.as_ref().filter(|line| *line != "tool_execution")
            && other.pipeline.as_ref() == Some(line)
        {
            because(format!("same pipeline ({line})"), 1);
        }
        // One that is over counts only as "this happened before": the same part or file.
        if reasons.is_empty() || (is_closed && !is_same_part && file.is_none()) {
            continue;
        }
        if is_closed {
            let proof = other.verification.as_ref().filter(|proof| proof.passed);
            let how = proof
                .map(|proof| format!(": {}", short(&proof.evidence)))
                .unwrap_or_default();
            let what = if other.status == State::Resolved {
                "resolved"
            } else {
                "cancelled"
            };
            let when = other.resolved_at.as_ref().unwrap_or(&other.last_seen);
            reasons.push(format!("{what} before ({when}){how}"));
        }
        let one = Related {
            issue_id: other.issue_id.clone(),
            reasons,
            resolved: is_closed,
        };
        found.push((points, one));
    }
    found.sort_by_key(|(points, _)| std::cmp::Reverse(*points));
    found.truncate(MOST);
    found.into_iter().map(|(_, one)| one).collect()
}

/// Groups in which each failed close to another one.
fn together<'a>(issues: &[&'a Problem]) -> Vec<Vec<&'a Problem>> {
    let mut left: Vec<&Problem> = issues.to_vec();
    let mut groups = Vec::new();
    while !left.is_empty() {
        let mut group = vec![left.remove(0)];
        let mut n = 0;
        while let Some(one) = group.get(n).copied() {
            let (near, far): (Vec<&Problem>, Vec<&Problem>) =
                left.into_iter().partition(|other| gap(one, other) <= CLOSE);
            group.extend(near);
            left = far;
            n += 1;
        }
        groups.push(group);
    }
    groups
}

fn ids(group: &[&Problem]) -> Vec<String> {
    group.iter().map(|issue| issue.issue_id.clone()).collect()
}

fn told(issue: &Problem) -> String {
    format!(
        "{} failed at {}: {}",
        issue.component,
        issue.last_seen,
        short(issue.last_message())
    )
}

/// A repair of before: its name, when it was and how it ended; `None` when it restarted nothing.
pub type Restarted<'a> = &'a dyn Fn(&str) -> Option<(String, String, String)>;

/// What may be behind these problems. `often`: so often solved and back again is no chance.
pub fn causes(issues: &[Problem], often: u64, restarted: Restarted<'_>) -> Vec<Cause> {
    let faults: Vec<&Problem> = issues
        .iter()
        .filter(|issue| issue.category != Kind::Permission && issue.status != State::Duplicate)
        .collect();
    let mut causes = Vec::new();
    let says = |issue: &Problem, is: fn(&str) -> bool| is(issue.last_message()) || is(&issue.summary);

    // The network, in different parts at about the same time.
    let net: Vec<&Problem> = faults.iter().copied().filter(|issue| says(issue, is_net)).collect();
    for group in together(&net) {
        let parts: BTreeSet<&str> = group.iter().map(|issue| issue.component.as_str()).collect();
        if parts.len() < 2 {
            continue;
        }
        let is_high = parts.len() >= 3 && group.iter().any(|issue| says(issue, is_cut_off));
        let mut evidence: Vec<String> = group.iter().map(|issue| told(issue)).collect();
        evidence.push(format!(
            "{} different parts failed within {} of each other",
            parts.len(),
            minutes(CLOSE)
        ));
        causes.push(Cause {
            cause: "a network or outside-service outage (the internet connection or a provider dropped)".into(),
            confidence: if is_high { Sure::High } else { Sure::Medium },
            evidence,
            issue_ids: ids(&group),
        });
    }

    let blamed = asked_wrongly(&faults, &mut causes);
    one_file(&faults, &blamed, &mut causes);

    // Starting again does not hold.
    for issue in faults.iter().filter(|issue| issue.recurrence_count >= often) {
        let runs: Vec<_> = issue.run_ids.iter().filter_map(|id| restarted(id)).collect();
        let mut evidence = vec![format!(
            "came back {} times after being fixed ({} failures since {})",
            issue.recurrence_count, issue.occurrence_count, issue.first_seen
        )];
        let last = &runs[runs.len().saturating_sub(5)..];
        evidence.extend(
            last.iter()
                .map(|(id, at, end)| format!("restarted in {id} ({at}): {end}")),
        );
        evidence.push(format!("last error: {}", short(issue.last_message())));
        causes.push(Cause {
            cause: format!(
                "restarts fix {} only for a while; a deeper cause is likely (a fault in its code, its settings or \
                 this PC)",
                issue.component
            ),
            confidence: if runs.is_empty() { Sure::Low } else { Sure::Medium },
            evidence,
            issue_ids: ids(&[issue]),
        });
    }

    let missing = faults.iter().copied();
    let missing = missing.filter(|issue| issue.category == Kind::Environment && is_missing(issue.last_message()));
    let missing: Vec<&Problem> = missing.collect();
    if missing.len() >= 2 {
        causes.push(Cause {
            cause: "a program or Python package is missing on this PC (or the wrong Python environment is used)".into(),
            confidence: Sure::Medium,
            evidence: missing.iter().map(|issue| told(issue)).collect(),
            issue_ids: ids(&missing),
        });
    }

    // The voice programs together, when nothing above explains it.
    let explained: HashSet<&String> = causes.iter().flat_map(|cause| &cause.issue_ids).collect();
    let voices: Vec<&Problem> = faults
        .iter()
        .copied()
        .filter(|issue| is_voice(&issue.component) || issue.pipeline.as_deref().is_some_and(is_voice))
        .filter(|issue| !explained.contains(&issue.issue_id))
        .collect();
    for group in together(&voices) {
        let part = |issue: &&'_ Problem| issue.pipeline.clone().unwrap_or_else(|| issue.component.clone());
        let parts: BTreeSet<String> = group.iter().map(part).collect();
        if parts.len() < 2 {
            continue;
        }
        causes.push(Cause {
            cause: "the voice processes failed together (the Python side, the audio device or the bridge between them)"
                .into(),
            confidence: if parts.len() >= 3 { Sure::Medium } else { Sure::Low },
            evidence: group.iter().map(|issue| told(issue)).collect(),
            issue_ids: ids(&group),
        });
    }
    causes.sort_by_key(|cause| std::cmp::Reverse(cause.confidence));
    causes
}

/// Lists with a name, in the order the names came up.
fn put<'k, T>(lists: &mut Vec<(&'k str, Vec<T>)>, name: &'k str, one: T) {
    match lists.iter_mut().find(|(known, _)| *known == name) {
        Some((_, list)) => list.push(one),
        None => lists.push((name, vec![one])),
    }
}

/// A check refused something: more likely the one who asked is wrong, and not the check.
fn asked_wrongly(faults: &[&Problem], causes: &mut Vec<Cause>) -> HashSet<String> {
    let mut by_file = Vec::new();
    for issue in faults.iter().filter(|issue| issue.category != Kind::Code) {
        if let Some((raised, asked)) = asked_by(issue) {
            put(&mut by_file, raised, (*issue, asked));
        }
    }
    let mut blamed = HashSet::new();
    for (raised, group) in by_file.into_iter().filter(|(_, group)| group.len() >= 2) {
        let callers: BTreeSet<&str> = group.iter().flat_map(|(_, asked)| asked.iter().copied()).collect();
        let list = |names: &BTreeSet<&str>| names.iter().copied().collect::<Vec<_>>().join(", ");
        let all = list(&callers);
        let is_one = callers.len() == 1;
        let of: Vec<&Problem> = group.iter().map(|(issue, _)| *issue).collect();
        blamed.extend(ids(&of));
        causes.push(Cause {
            cause: if is_one {
                format!(
                    "a faulty call in {all}: it asks {raised} for something refused there ({} errors raised in \
                     {raised}, all called from {all})",
                    group.len()
                )
            } else {
                format!(
                    "{raised} refuses what several parts ask for ({all}): either those calls or its rules are wrong"
                )
            },
            // With several who ask there are two explanations.
            confidence: if is_one && group.len() >= 3 {
                Sure::High
            } else {
                Sure::Medium
            },
            evidence: group
                .iter()
                .map(|(issue, asked)| {
                    format!(
                        "{}: raised in {raised}, called from {}: {}",
                        issue.component,
                        list(asked),
                        short(issue.last_message())
                    )
                })
                .collect(),
            issue_ids: ids(&of),
        });
    }
    blamed
}

/// Different errors in one file.
fn one_file(faults: &[&Problem], blamed: &HashSet<String>, causes: &mut Vec<Cause>) {
    let mut by_file: Vec<(&str, Vec<&Problem>)> = Vec::new();
    for issue in faults.iter().filter(|issue| !blamed.contains(&issue.issue_id)) {
        for file in files(issue) {
            put(&mut by_file, file, *issue);
        }
    }
    for (file, group) in by_file.into_iter().filter(|(_, group)| group.len() >= 2) {
        causes.push(Cause {
            cause: format!("a defect in {file} ({} different errors point at it)", group.len()),
            confidence: if group.len() >= 3 { Sure::High } else { Sure::Medium },
            evidence: group
                .iter()
                .map(|issue| {
                    let at = issue.source_location.known().filter(|known| *known == file);
                    let at = at.and_then(|_| issue.source_location.line_of());
                    let at = at.unwrap_or_else(|| file.to_owned());
                    format!("{} at {at}: {}", issue.component, short(issue.last_message()))
                })
                .collect(),
            issue_ids: ids(&group),
        });
    }
}
