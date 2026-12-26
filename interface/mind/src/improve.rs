//! Which recorded problem is worth a repair, and whether a repair helped.
//! Fixed rules on ids, counts and times, no model. It only advises: JARVIS
//! shows it (core/improvements.ts), and the owner decides.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::facts::{Change, Facts, Issue, IssueKind, VERSION};

const DAY: u64 = 24 * 3600 * 1000;
const WEEK: u64 = 7 * DAY;

/// So often in a week, on more than one day, is not bad luck.
const OFTEN: usize = 5;
/// So often is worth it even on one day.
const VERY_OFTEN: usize = 12;
/// Below this, twice as often is still chance.
const GROWING: usize = 4;
/// A solved problem may come back once by chance.
const BACK_AGAIN: usize = 2;
const AT_MOST: usize = 8;

/// A repair is not judged before this.
const WATCHED: u64 = 7 * DAY;
/// Nor before its tool was really used again.
const USED: u64 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    CameBack,
    Growing,
    Often,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    TooEarly,
    Helped,
    /// It happens less than half as often.
    Some,
    NoHelp,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Proposal {
    pub issue: String,
    pub why: Why,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Judged {
    pub issue: String,
    pub result: Outcome,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Advice {
    pub v: u32,
    pub boot: String,
    pub propose: Vec<Proposal>,
    pub judged: Vec<Judged>,
}

pub fn advice(facts: &Facts) -> Advice {
    let judged: Vec<_> = facts
        .changes
        .iter()
        .map(|c| Judged {
            issue: c.issue.clone(),
            result: outcome(c, facts.now),
        })
        .collect();
    let watched: BTreeSet<_> = judged
        .iter()
        .filter(|j| j.result != Outcome::NoHelp)
        .map(|j| j.issue.as_str())
        .collect();
    let mut worth: Vec<_> = facts
        .issues
        .iter()
        // A repair is given its time before the next one is proposed.
        .filter(|i| !watched.contains(i.id.as_str()))
        .filter_map(|i| why(i, facts.now).map(|w| (w, i)))
        .collect();
    worth.sort_by_key(|(w, i)| (*w as u8, std::cmp::Reverse(in_week(i, facts.now)), i.id.clone()));
    Advice {
        v: VERSION,
        boot: facts.boot.clone(),
        propose: worth
            .into_iter()
            .take(AT_MOST)
            .map(|(why, i)| Proposal {
                issue: i.id.clone(),
                why,
            })
            .collect(),
        judged,
    }
}

fn in_week(i: &Issue, now: u64) -> usize {
    i.lately.iter().filter(|at| now.saturating_sub(**at) < WEEK).count()
}

fn why(i: &Issue, now: u64) -> Option<Why> {
    if matches!(i.kind, IssueKind::External | IssueKind::Permission) {
        return None;
    }
    let week = in_week(i, now);
    let before = i.lately.len() - week;
    let days: BTreeSet<_> = i
        .lately
        .iter()
        .map(|at| now.saturating_sub(*at) / DAY)
        .filter(|d| *d < 7)
        .collect();
    if i.came_back > 0 && week >= BACK_AGAIN {
        Some(Why::CameBack)
    } else if before > 0 && week >= GROWING && week >= before * 2 {
        Some(Why::Growing)
    } else if week >= VERY_OFTEN || (week >= OFTEN && days.len() > 1) {
        Some(Why::Often)
    } else {
        None
    }
}

/// Compared by day: 14 days before the repair, and the days since.
fn outcome(c: &Change, now: u64) -> Outcome {
    let since = now.saturating_sub(c.at);
    // after / since  against  before / 14 days
    let as_often = |part: u64| {
        u128::from(c.after) * u128::from(14 * DAY) * u128::from(part) >= u128::from(c.before) * u128::from(since)
    };
    // Bad news needs no week: it already happened as often as in the 14 days before.
    if c.after >= 3 && c.after >= c.before {
        return Outcome::NoHelp;
    }
    if since < WATCHED {
        return Outcome::TooEarly;
    }
    match c.after {
        0 if c.worked.is_some_and(|n| n < USED) => Outcome::TooEarly,
        0 => Outcome::Helped,
        _ if as_often(2) => Outcome::NoHelp,
        _ => Outcome::Some,
    }
}
