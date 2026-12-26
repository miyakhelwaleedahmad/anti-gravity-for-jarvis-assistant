//! When JARVIS could say something without being asked, and about what. Fixed
//! rules, no model. It only proposes: JARVIS decides, with its own switch and
//! its own limits, and makes the words (core/firstWords.ts).

use std::collections::BTreeMap;

use serde::Serialize;

use crate::eyes::{Owner, Told};
use crate::facts::{Facts, Picture, Standing, VERSION};

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;

/// A goal is worth a word this long before its time, and this long after.
const DUE_SOON: u64 = HOUR;
const DUE_OVER: u64 = 6 * HOUR;
/// What waits for the owner is not urgent at once: they may be about to see it.
const WAITS_LONG: u64 = 10 * MINUTE;
/// Away for less is only a coffee.
const LONG_AWAY: u64 = 20 * MINUTE;
const JUST_BACK: u64 = 15 * MINUTE;
const STOPPED_AFTER: u64 = 3;
/// Not while the owner sits down or goes through the windows.
const SETTLED_HERE: u64 = 20;
const SETTLED_APP: u64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    GoalDue,
    GoalNeedsYou,
    WhileAway,
    ToolStopped,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Suggestion {
    pub v: u32,
    pub boot: String,
    pub kind: Kind,
    /// The goal's id or the tool's name.
    pub about: String,
    /// For `while_away`: since when the owner was away.
    pub since: Option<u64>,
}

/// What JARVIS answered.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reply {
    Taken,
    Later,
    NotThis,
    /// This JARVIS does not speak first at all.
    Never,
}

#[derive(Default)]
pub struct Attention {
    /// Not before this time: for one subject, and for all.
    subject: BTreeMap<(Kind, String), u64>,
    all: u64,
    left_at: Option<u64>,
    /// Since when the owner had been away, and when they came back.
    back: Option<(u64, u64)>,
}

impl Attention {
    /// `told`: what the eyes see now; without them nothing is proposed.
    pub fn next(&mut self, facts: &Facts, picture: &Picture, told: Option<&Told>) -> Option<Suggestion> {
        let now = facts.now;
        let told = told?;
        if told.scene.owner != Owner::Here {
            let since = now.saturating_sub(told.owner_seconds * SECOND);
            // Locked after away is one absence.
            self.left_at = Some(self.left_at.map_or(since, |left| left.min(since)));
            return None;
        }
        if let Some(left) = self
            .left_at
            .take()
            .filter(|left| now.saturating_sub(*left) >= LONG_AWAY)
        {
            self.back = Some((left, now));
        }
        // A tool that works again may be spoken of when it stops the next time.
        for t in picture.tools.iter().filter(|t| t.standing != Standing::Fails) {
            self.subject.remove(&(Kind::ToolStopped, t.name.clone()));
        }
        let settled = told.owner_seconds >= SETTLED_HERE && told.app_seconds >= SETTLED_APP;
        if !settled || told.scene.full_screen || now < self.all {
            return None;
        }
        let (kind, about, since) = self
            .subjects(facts, picture)
            .into_iter()
            .find(|(kind, about, _)| self.subject.get(&(*kind, about.clone())).is_none_or(|at| now >= *at))?;
        Some(Suggestion {
            v: VERSION,
            boot: facts.boot.clone(),
            kind,
            about,
            since,
        })
    }

    pub fn answered(&mut self, s: &Suggestion, reply: Reply, now: u64) {
        let subject = (s.kind, s.about.clone());
        match reply {
            Reply::Taken => {
                // A broken tool is said once, until it works again.
                let again = if s.kind == Kind::ToolStopped {
                    u64::MAX
                } else {
                    now + 24 * HOUR
                };
                self.subject.insert(subject, again);
                self.all = now + 45 * MINUTE;
            }
            Reply::NotThis => {
                self.subject.insert(subject, now + 24 * HOUR);
            }
            Reply::Later => self.all = now + 5 * MINUTE,
            Reply::Never => self.all = u64::MAX,
        }
    }

    /// Everything worth a word now, the most important first.
    fn subjects(&self, facts: &Facts, picture: &Picture) -> Vec<(Kind, String, Option<u64>)> {
        let now = facts.now;
        let open = || facts.goals.iter().filter(|g| !g.ended);
        let mut due: Vec<_> = open()
            .filter_map(|g| g.due_at.map(|at| (at, g)))
            .filter(|(at, _)| *at <= now + DUE_SOON && now <= at.saturating_add(DUE_OVER))
            .collect();
        due.sort_by_key(|(at, _)| *at);
        let mut list: Vec<_> = due
            .into_iter()
            .map(|(_, g)| (Kind::GoalDue, g.id.clone(), None))
            .collect();
        list.extend(
            open()
                .filter(|g| g.needs_you && now.saturating_sub(g.at) >= WAITS_LONG)
                .map(|g| (Kind::GoalNeedsYou, g.id.clone(), None)),
        );
        if let Some((left, back)) = self.back.filter(|(_, back)| now.saturating_sub(*back) <= JUST_BACK)
            && facts.goals.iter().any(|g| g.ended && g.at >= left && g.at <= back)
        {
            list.push((Kind::WhileAway, String::new(), Some(left)));
        }
        list.extend(
            picture
                .tools
                .iter()
                .filter(|t| t.standing == Standing::Fails && t.ok > 0 && t.failures_in_row >= STOPPED_AFTER)
                .map(|t| (Kind::ToolStopped, t.name.clone(), None)),
        );
        list
    }
}
