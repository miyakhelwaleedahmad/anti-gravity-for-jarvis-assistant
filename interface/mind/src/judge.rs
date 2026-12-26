//! From what was observed to what may be said. Fixed rules, no model, and no
//! percentage: only counted results.

use std::collections::{HashMap, HashSet};

use crate::facts::{Facts, Part, PartId, PartPicture, Picture, Standing, State, Tool, ToolPicture, VERSION};

/// A tool that worked longer ago than this "worked before".
const FRESH_MS: u64 = 24 * 3600 * 1000;

#[derive(Clone, Copy, Default)]
struct Count {
    ok: u64,
    failed: u64,
}

#[derive(Default)]
struct Kept {
    /// From JARVIS's earlier runs.
    before: Count,
    this_run: Count,
    last_ok_at: Option<u64>,
}

/// What is remembered while this program runs, also when JARVIS restarts.
#[derive(Default)]
pub struct Mind {
    boot: String,
    tools: HashMap<String, Kept>,
    worked: HashSet<PartId>,
}

impl Mind {
    pub fn picture(&mut self, facts: &Facts) -> Picture {
        if self.boot != facts.boot {
            self.boot.clone_from(&facts.boot);
            for kept in self.tools.values_mut() {
                kept.before.ok += kept.this_run.ok;
                kept.before.failed += kept.this_run.failed;
                kept.this_run = Count::default();
            }
        }
        Picture {
            v: VERSION,
            boot: facts.boot.clone(),
            parts: facts.parts.iter().map(|p| self.part(p)).collect(),
            tools: facts.tools.iter().map(|t| self.tool(t, facts.now)).collect(),
        }
    }

    fn part(&mut self, p: &Part) -> PartPicture {
        if p.last_ok == Some(true) {
            self.worked.insert(p.id);
        }
        let standing = match p.state {
            _ if p.blocked || p.key_missing => Standing::Blocked,
            State::Failing | State::Degraded => Standing::Fails,
            State::Healthy => Standing::Works,
            State::Stale => Standing::WorkedBefore,
            State::Unknown if self.worked.contains(&p.id) => Standing::WorkedBefore,
            State::Unknown => Standing::NeverTried,
        };
        PartPicture { id: p.id, standing }
    }

    fn tool(&mut self, t: &Tool, now: u64) -> ToolPicture {
        let kept = self.tools.entry(t.name.clone()).or_default();
        kept.this_run = Count {
            ok: t.ok,
            failed: t.failed,
        };
        kept.last_ok_at = t.last_ok_at.or(kept.last_ok_at);
        let ok = kept.before.ok + t.ok;
        let failed = kept.before.failed + t.failed;
        let fresh = kept.last_ok_at.is_some_and(|at| now.saturating_sub(at) <= FRESH_MS);
        let standing = match t.failures_in_row {
            _ if t.off => Standing::Off,
            // One failure of a tool that has worked is no proof that it is broken.
            1 if ok > 0 => Standing::WorkedBefore,
            1.. => Standing::Fails,
            0 if ok > 0 && fresh => Standing::Works,
            0 if ok > 0 => Standing::WorkedBefore,
            // It failed in an earlier run, and was not tried since.
            0 if failed > 0 => Standing::Fails,
            0 => Standing::NeverTried,
        };
        ToolPicture {
            name: t.name.clone(),
            standing,
            ok,
            failed,
        }
    }
}
