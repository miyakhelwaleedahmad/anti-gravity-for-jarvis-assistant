//! From what was observed to what may be said. Fixed rules, no model, and no
//! percentage: only counted results.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::facts::{Facts, Part, PartId, PartPicture, Picture, Proof, Standing, State, Tool, ToolPicture, VERSION};

/// A tool that worked longer ago than this "worked before".
const FRESH_MS: u64 = 24 * 3600 * 1000;
/// So many successes, and at least nine of ten, are enough proof.
const ENOUGH: u64 = 5;

fn proof(ok: u64, failed: u64, failures_in_row: u64) -> Proof {
    if ok == 0 {
        Proof::None
    } else if ok >= ENOUGH && failures_in_row < 2 && failed.saturating_mul(9) <= ok {
        Proof::Enough
    } else {
        Proof::Little
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Count {
    ok: u64,
    failed: u64,
    failures_in_row: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Kept {
    /// From JARVIS's earlier runs.
    before: Count,
    this_run: Count,
    last_ok_at: Option<u64>,
}

/// What is remembered, also when JARVIS or this program restarts (`keep.rs`):
/// names of tools and parts, numbers and times.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mind {
    boot: String,
    tools: BTreeMap<String, Kept>,
    worked: BTreeSet<PartId>,
}

impl Kept {
    fn total(&self) -> Count {
        let Self { before, this_run, .. } = self;
        Count {
            ok: before.ok.saturating_add(this_run.ok),
            failed: before.failed.saturating_add(this_run.failed),
            // Failures go on over a restart until the tool works again.
            failures_in_row: if this_run.ok > 0 {
                this_run.failures_in_row
            } else {
                before.failures_in_row.saturating_add(this_run.failures_in_row)
            },
        }
    }
}

impl Mind {
    pub fn picture(&mut self, facts: &Facts) -> Picture {
        if self.boot != facts.boot {
            self.boot.clone_from(&facts.boot);
            for kept in self.tools.values_mut() {
                kept.before = kept.total();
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
            failures_in_row: t.failures_in_row,
        };
        kept.last_ok_at = t.last_ok_at.or(kept.last_ok_at);
        let Count {
            ok,
            failed,
            failures_in_row,
        } = kept.total();
        let fresh = kept.last_ok_at.is_some_and(|at| now.saturating_sub(at) <= FRESH_MS);
        let standing = match failures_in_row {
            _ if t.off => Standing::Off,
            // One failure of a tool that has worked is no proof that it is broken.
            1 if ok > 0 => Standing::WorkedBefore,
            1.. => Standing::Fails,
            0 if ok > 0 && fresh => Standing::Works,
            0 if ok > 0 => Standing::WorkedBefore,
            0 => Standing::NeverTried,
        };
        ToolPicture {
            name: t.name.clone(),
            standing,
            ok,
            failed,
            failures_in_row,
            proof: proof(ok, failed, failures_in_row),
        }
    }
}
