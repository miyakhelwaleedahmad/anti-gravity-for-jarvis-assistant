//! When JARVIS could speak first, and when it had better not.

use jarvis_mind::attention::{Attention, Kind, Reply, Suggestion};
use jarvis_mind::eyes::{Owner, Scene, Told};
use jarvis_mind::facts::{Facts, Goal, Picture, Tool};
use jarvis_mind::judge::Mind;

const NOW: u64 = 2_000_000_000_000;
const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;

fn goal(id: &str) -> Goal {
    Goal {
        id: id.into(),
        due_at: None,
        needs_you: false,
        at: NOW - HOUR,
        ended: false,
    }
}

fn due(id: &str, at: u64) -> Goal {
    Goal {
        due_at: Some(at),
        ..goal(id)
    }
}

fn tool(ok: u64, in_row: u64) -> Tool {
    Tool {
        name: "web_search".into(),
        off: false,
        ok,
        failed: in_row,
        failures_in_row: in_row,
        last_ok_at: (ok > 0).then_some(NOW - HOUR),
    }
}

fn told(owner: Owner, minutes: u64) -> Told {
    Told {
        scene: Scene {
            v: 1,
            app: Some("Code".into()),
            private: false,
            owner,
            full_screen: false,
        },
        app_seconds: minutes * 60,
        owner_seconds: minutes * 60,
    }
}

struct Day {
    attention: Attention,
    mind: Mind,
}

impl Day {
    fn new() -> Self {
        Self {
            attention: Attention::default(),
            mind: Mind::default(),
        }
    }
    fn at(&mut self, now: u64, goals: Vec<Goal>, tools: Vec<Tool>, told: Option<&Told>) -> Option<Suggestion> {
        let facts = Facts {
            v: 1,
            boot: "a".into(),
            rev: 1,
            now,
            parts: vec![],
            tools,
            goals,
            issues: vec![],
            changes: vec![],
        };
        let picture: Picture = self.mind.picture(&facts);
        self.attention.next(&facts, &picture, told)
    }
    fn about(&mut self, now: u64, goals: Vec<Goal>, tools: Vec<Tool>) -> Option<(Kind, String)> {
        self.at(now, goals, tools, Some(&told(Owner::Here, 30)))
            .map(|s| (s.kind, s.about))
    }
}

#[test]
fn a_goal_that_is_due_soon_or_just_over() {
    let of = |at: u64| Day::new().about(NOW, vec![due("g", at)], vec![]);
    assert_eq!(of(NOW + 59 * MINUTE), Some((Kind::GoalDue, "g".into())));
    assert_eq!(of(NOW - HOUR), Some((Kind::GoalDue, "g".into())));
    assert_eq!(of(NOW + 2 * HOUR), None, "there is time");
    assert_eq!(of(NOW - 7 * HOUR), None, "old news");
}

#[test]
fn what_waits_for_the_owner_after_a_while_and_what_ended_never() {
    let waits = |at| Goal {
        needs_you: true,
        at,
        ..goal("g")
    };
    assert_eq!(Day::new().about(NOW, vec![waits(NOW - 5 * MINUTE)], vec![]), None);
    assert_eq!(
        Day::new().about(NOW, vec![waits(NOW - 11 * MINUTE)], vec![]),
        Some((Kind::GoalNeedsYou, "g".into()))
    );
    let over = Goal {
        ended: true,
        ..due("g", NOW)
    };
    assert_eq!(Day::new().about(NOW, vec![over], vec![]), None);
}

#[test]
fn only_when_the_owner_is_there_settled_and_watches_nothing() {
    let goals = || vec![due("g", NOW + MINUTE)];
    let full = Told {
        scene: Scene {
            full_screen: true,
            ..told(Owner::Here, 30).scene
        },
        ..told(Owner::Here, 30)
    };
    let switching = Told {
        app_seconds: 3,
        ..told(Owner::Here, 30)
    };
    let sitting_down = Told {
        owner_seconds: 5,
        ..told(Owner::Here, 30)
    };
    for t in [
        None,
        Some(&told(Owner::Away, 30)),
        Some(&told(Owner::Locked, 30)),
        Some(&full),
        Some(&switching),
        Some(&sitting_down),
    ] {
        assert_eq!(Day::new().at(NOW, goals(), vec![], t), None, "{t:?}");
    }
    assert!(
        Day::new()
            .at(NOW, goals(), vec![], Some(&told(Owner::Here, 1)))
            .is_some()
    );
}

#[test]
fn a_tool_that_worked_and_stopped_is_said_once_until_it_works_again() {
    let mut day = Day::new();
    assert_eq!(
        day.about(NOW, vec![], vec![tool(0, 9)]),
        None,
        "it never worked: no news"
    );
    let mut day2 = Day::new();
    assert_eq!(day2.about(NOW, vec![], vec![tool(5, 2)]), None);
    let s = day2
        .at(NOW, vec![], vec![tool(5, 3)], Some(&told(Owner::Here, 30)))
        .unwrap();
    assert_eq!((s.kind, s.about.as_str()), (Kind::ToolStopped, "web_search"));
    day2.attention.answered(&s, Reply::Taken, NOW);
    assert_eq!(
        day2.about(NOW + 72 * HOUR, vec![], vec![tool(5, 9)]),
        None,
        "not again and again"
    );
    assert_eq!(day2.about(NOW + 73 * HOUR, vec![], vec![tool(6, 0)]), None);
    assert!(
        day2.about(NOW + 74 * HOUR, vec![], vec![tool(6, 3)]).is_some(),
        "it stopped anew"
    );
}

#[test]
fn what_ended_while_the_owner_was_away() {
    let ended = |at| Goal {
        ended: true,
        at,
        ..goal("g")
    };
    let mut day = Day::new();
    let left = NOW - 5 * MINUTE;
    // Away for five minutes, then locked; back after 40 minutes.
    assert_eq!(day.at(NOW, vec![], vec![], Some(&told(Owner::Away, 5))), None);
    assert_eq!(
        day.at(NOW + 10 * MINUTE, vec![], vec![], Some(&told(Owner::Locked, 1))),
        None
    );
    let back = NOW + 35 * MINUTE;
    let goals = || vec![ended(NOW + 20 * MINUTE)];
    let just = Told {
        owner_seconds: 2,
        ..told(Owner::Here, 0)
    };
    assert_eq!(day.at(back, goals(), vec![], Some(&just)), None, "let them sit down");
    let s = day
        .at(back + MINUTE, goals(), vec![], Some(&told(Owner::Here, 1)))
        .unwrap();
    assert_eq!((s.kind, s.since), (Kind::WhileAway, Some(left)));
    // Nothing ended meanwhile, or a short absence: nothing to say.
    for (minutes, goals) in [(40, vec![ended(NOW - HOUR)]), (10, goals())] {
        let mut day = Day::new();
        day.at(NOW, vec![], vec![], Some(&told(Owner::Away, 5)));
        let at = left + minutes * MINUTE;
        assert_eq!(
            day.at(at, goals, vec![], Some(&told(Owner::Here, 1))),
            None,
            "{minutes}"
        );
    }
}

#[test]
fn the_most_urgent_first_and_jarviss_answer_counts() {
    let goals = || {
        vec![
            Goal {
                needs_you: true,
                ..goal("waits")
            },
            due("later", NOW + 50 * MINUTE),
            due("sooner", NOW + 10 * MINUTE),
        ]
    };
    let mut day = Day::new();
    let here = told(Owner::Here, 30);
    let first = day.at(NOW, goals(), vec![], Some(&here)).unwrap();
    assert_eq!(first.about, "sooner");
    day.attention.answered(&first, Reply::NotThis, NOW);
    let second = day.at(NOW, goals(), vec![], Some(&here)).unwrap();
    assert_eq!(second.about, "later", "another subject at once");
    day.attention.answered(&second, Reply::Later, NOW);
    assert_eq!(day.at(NOW + 4 * MINUTE, goals(), vec![], Some(&here)), None);
    let third = day.at(NOW + 5 * MINUTE, goals(), vec![], Some(&here)).unwrap();
    assert_eq!(third.about, "later");
    day.attention.answered(&third, Reply::Taken, NOW + 5 * MINUTE);
    assert_eq!(day.at(NOW + 49 * MINUTE, goals(), vec![], Some(&here)), None, "rare");
    assert_eq!(
        day.at(NOW + 51 * MINUTE, goals(), vec![], Some(&here)).unwrap().about,
        "waits"
    );
    day.attention.answered(&third, Reply::Never, NOW);
    assert_eq!(day.at(NOW + 500 * HOUR, goals(), vec![], Some(&here)), None);
}
