//! What is worth a repair, and whether a repair helped.

use jarvis_mind::facts::{Change, Facts, Issue, IssueKind};
use jarvis_mind::improve::{Outcome, Why, advice};

const NOW: u64 = 2_000_000_000_000;
const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

fn issue(id: &str, hours_ago: &[u64]) -> Issue {
    Issue {
        id: id.into(),
        kind: IssueKind::Runtime,
        came_back: 0,
        lately: hours_ago.iter().map(|h| NOW - h * HOUR).collect(),
    }
}

fn facts(issues: Vec<Issue>, changes: Vec<Change>) -> Facts {
    Facts {
        v: 1,
        boot: "a".into(),
        rev: 1,
        now: NOW,
        parts: vec![],
        tools: vec![],
        goals: vec![],
        issues,
        changes,
    }
}

fn why(i: Issue) -> Option<Why> {
    advice(&facts(vec![i], vec![])).propose.first().map(|p| p.why)
}

fn result(days: u64, before: u64, after: u64, worked: Option<u64>) -> Outcome {
    let c = Change {
        issue: "iss-a".into(),
        at: NOW - days * DAY,
        before,
        after,
        worked,
    };
    advice(&facts(vec![], vec![c])).judged[0].result
}

#[test]
fn what_happens_again_and_again_is_worth_a_repair() {
    assert_eq!(why(issue("a", &[1, 2, 30, 50, 80])), Some(Why::Often));
    assert_eq!(why(issue("a", &[1, 2, 3, 4])), None, "four times are few");
    assert_eq!(why(issue("a", &[1, 1, 1, 2, 2])), None, "one bad hour");
    assert_eq!(why(issue("a", &[1; 12])), Some(Why::Often), "a very bad hour");
    assert_eq!(
        why(issue("a", &[200, 210, 220, 230, 240, 250])),
        None,
        "over for a week"
    );
}

#[test]
fn what_grows_or_came_back_is_told_sooner() {
    assert_eq!(why(issue("a", &[1, 5, 30, 40, 200])), Some(Why::Growing));
    let mut back = issue("a", &[1, 5]);
    back.came_back = 1;
    assert_eq!(why(back.clone()), Some(Why::CameBack));
    back.lately.pop();
    assert_eq!(why(back), None, "once may be chance");
}

#[test]
fn a_refusal_and_a_service_outside_are_no_faults_of_jarvis() {
    for kind in [IssueKind::Permission, IssueKind::External] {
        let mut i = issue("a", &[1, 2, 30, 50, 80]);
        i.kind = kind;
        assert_eq!(why(i), None);
    }
}

#[test]
fn the_most_important_comes_first() {
    let mut back = issue("back", &[1, 5]);
    back.came_back = 1;
    let list = advice(&facts(
        vec![
            issue("few", &[1, 2, 30, 50, 80]),
            issue("many", &[1, 2, 3, 30, 50, 80, 90]),
            back,
        ],
        vec![],
    ));
    let ids: Vec<_> = list.propose.iter().map(|p| p.issue.as_str()).collect();
    assert_eq!(ids, ["back", "many", "few"]);
}

#[test]
fn a_repair_is_judged_after_a_week_of_use() {
    assert_eq!(result(2, 10, 0, Some(20)), Outcome::TooEarly);
    assert_eq!(result(8, 10, 0, Some(20)), Outcome::Helped);
    assert_eq!(result(8, 10, 0, Some(2)), Outcome::TooEarly, "its tool was not used");
    assert_eq!(result(8, 10, 0, None), Outcome::Helped, "not a tool's problem");
    assert_eq!(result(14, 10, 2, Some(9)), Outcome::Some);
    assert_eq!(result(14, 10, 6, Some(9)), Outcome::NoHelp);
    assert_eq!(result(1, 5, 5, None), Outcome::NoHelp, "bad news needs no week");
    assert_eq!(result(1, 0, 1, None), Outcome::TooEarly);
}

#[test]
fn a_repair_that_is_watched_is_not_proposed_again_until_it_did_not_help() {
    let i = issue("iss-a", &[1, 2, 30, 50, 80]);
    let change = |after| Change {
        issue: "iss-a".into(),
        at: NOW - 4 * DAY,
        before: 6,
        after,
        worked: None,
    };
    assert!(advice(&facts(vec![i.clone()], vec![change(2)])).propose.is_empty());
    assert_eq!(advice(&facts(vec![i], vec![change(6)])).propose.len(), 1);
}
