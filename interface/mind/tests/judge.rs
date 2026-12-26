//! What may be said, from what was observed.

use jarvis_mind::facts::{Facts, Part, PartId, Proof, Standing, State, Tool};
use jarvis_mind::judge::Mind;

const NOW: u64 = 2_000_000_000_000;
const HOUR: u64 = 3600 * 1000;

fn part(state: State) -> Part {
    Part {
        id: PartId::Voice,
        state,
        blocked: false,
        key_missing: false,
        last_ok: None,
    }
}

fn tool(ok: u64, failed: u64, in_row: u64) -> Tool {
    Tool {
        name: "open_app".into(),
        off: false,
        ok,
        failed,
        failures_in_row: in_row,
        last_ok_at: (ok > 0).then_some(NOW - HOUR),
    }
}

fn facts(boot: &str, parts: Vec<Part>, tools: Vec<Tool>) -> Facts {
    Facts {
        v: 1,
        boot: boot.into(),
        rev: 1,
        now: NOW,
        parts,
        tools,
        goals: vec![],
        issues: vec![],
        changes: vec![],
    }
}

fn of_part(p: Part) -> Standing {
    Mind::default().picture(&facts("a", vec![p], vec![])).parts[0].standing
}

fn of_tool(t: Tool) -> Standing {
    Mind::default().picture(&facts("a", vec![], vec![t])).tools[0].standing
}

#[test]
fn a_part_is_what_was_seen_and_never_better() {
    assert_eq!(of_part(part(State::Unknown)), Standing::NeverTried);
    assert_eq!(of_part(part(State::Healthy)), Standing::Works);
    assert_eq!(of_part(part(State::Stale)), Standing::WorkedBefore);
    assert_eq!(of_part(part(State::Degraded)), Standing::Fails);
    assert_eq!(of_part(part(State::Failing)), Standing::Fails);
}

#[test]
fn a_missing_key_or_program_comes_before_what_worked_earlier() {
    let blocked = Part {
        blocked: true,
        ..part(State::Healthy)
    };
    let no_key = Part {
        key_missing: true,
        ..part(State::Unknown)
    };
    assert_eq!(of_part(blocked), Standing::Blocked);
    assert_eq!(of_part(no_key), Standing::Blocked);
}

#[test]
fn a_tool_that_was_never_used_is_not_called_good_or_bad() {
    assert_eq!(of_tool(tool(0, 0, 0)), Standing::NeverTried);
}

#[test]
fn one_failure_is_not_yet_a_broken_tool() {
    assert_eq!(of_tool(tool(5, 0, 0)), Standing::Works);
    assert_eq!(of_tool(tool(5, 1, 1)), Standing::WorkedBefore);
    assert_eq!(of_tool(tool(5, 2, 2)), Standing::Fails);
    assert_eq!(of_tool(tool(6, 2, 0)), Standing::Works);
    // It never worked: then one is enough.
    assert_eq!(of_tool(tool(0, 1, 1)), Standing::Fails);
}

#[test]
fn old_proof_is_old() {
    let old = Tool {
        last_ok_at: Some(NOW - 25 * HOUR),
        ..tool(3, 0, 0)
    };
    assert_eq!(of_tool(old), Standing::WorkedBefore);
}

#[test]
fn what_cannot_run_here_is_off_whatever_was_counted() {
    let off = Tool {
        off: true,
        ..tool(3, 0, 0)
    };
    assert_eq!(of_tool(off), Standing::Off);
}

#[test]
fn counts_go_on_when_jarvis_restarts() {
    let mut mind = Mind::default();
    let voice = Part {
        last_ok: Some(true),
        ..part(State::Healthy)
    };
    mind.picture(&facts("a", vec![voice.clone()], vec![tool(1, 0, 0)]));
    let p = mind.picture(&facts("a", vec![voice], vec![tool(3, 1, 0)]));
    assert_eq!(
        (p.tools[0].ok, p.tools[0].failed),
        (3, 1),
        "the same run is not counted twice"
    );

    let p = mind.picture(&facts("b", vec![part(State::Unknown)], vec![tool(0, 0, 0)]));
    assert_eq!((p.tools[0].ok, p.tools[0].failed), (3, 1));
    assert_eq!(p.tools[0].standing, Standing::Works, "it worked an hour ago");
    assert_eq!(p.parts[0].standing, Standing::WorkedBefore, "not seen in this run");

    let p = mind.picture(&facts("b", vec![], vec![tool(2, 0, 0)]));
    assert_eq!((p.tools[0].ok, p.tools[0].failed), (5, 1));
    let p = mind.picture(&facts("c", vec![], vec![tool(0, 0, 0)]));
    assert_eq!((p.tools[0].ok, p.tools[0].failed), (5, 1));
}

#[test]
fn a_tool_that_only_ever_failed_still_fails_after_a_restart() {
    let mut mind = Mind::default();
    mind.picture(&facts("a", vec![], vec![tool(0, 2, 2)]));
    let p = mind.picture(&facts("b", vec![], vec![tool(0, 0, 0)]));
    assert_eq!(p.tools[0].standing, Standing::Fails);
}

#[test]
fn failures_go_on_over_a_restart_until_it_works_again() {
    let mut mind = Mind::default();
    mind.picture(&facts("a", vec![], vec![tool(5, 3, 3)]));
    let none = Tool {
        last_ok_at: None,
        ..tool(0, 0, 0)
    };
    let p = mind.picture(&facts("b", vec![], vec![none]));
    assert_eq!(
        p.tools[0].standing,
        Standing::Fails,
        "it failed three times and was not tried since"
    );
    let p = mind.picture(&facts("b", vec![], vec![tool(1, 0, 0)]));
    assert_eq!(p.tools[0].standing, Standing::Works);
    let p = mind.picture(&facts("c", vec![], vec![tool(0, 1, 1)]));
    assert_eq!(
        p.tools[0].standing,
        Standing::WorkedBefore,
        "one failure after it worked"
    );
}

#[test]
fn proof_is_counted_and_a_few_good_results_are_little() {
    let of = |t: Tool| Mind::default().picture(&facts("a", vec![], vec![t])).tools[0].proof;
    assert_eq!(of(tool(0, 0, 0)), Proof::None);
    assert_eq!(of(tool(0, 9, 9)), Proof::None);
    assert_eq!(of(tool(1, 0, 0)), Proof::Little);
    assert_eq!(of(tool(4, 0, 0)), Proof::Little);
    assert_eq!(of(tool(5, 0, 0)), Proof::Enough);
    assert_eq!(of(tool(9, 1, 0)), Proof::Enough);
    assert_eq!(of(tool(8, 1, 0)), Proof::Little, "not nine of ten");
    assert_eq!(of(tool(100, 2, 2)), Proof::Little, "it fails just now");
}
