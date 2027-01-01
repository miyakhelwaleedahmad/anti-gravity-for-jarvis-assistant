//! What the page says and decides, without a browser.

use jarvis_phone::words::{
    Goal, Overview, Question, Row, Status, Trouble, at_work, doing, elsewhere, himself, how, lately, left, meters,
    mood, pause, unhex,
};
use serde_json::{from_value, json};

fn now(value: serde_json::Value) -> String {
    doing(&from_value::<Status>(value).unwrap())
}

#[test]
fn the_state_in_plain_words() {
    assert_eq!(now(json!({"state": "IDLE"})), "Ready");
    assert_eq!(now(json!({"state": "IDLE", "speaking": true})), "Speaking");
    assert_eq!(now(json!({"state": "EXECUTING"})), "Working");
    assert_eq!(now(json!({"state": "INTERRUPTED"})), "Ready");
    // What a later JARVIS may be doing.
    assert_eq!(now(json!({"state": "DANCING", "new": 1})), "Working");
}

#[test]
fn a_question_for_this_phone_and_one_for_the_pc() {
    let of = |value| from_value::<Status>(value).unwrap();
    let asked = json!({"action": "files.delete", "target": "a.txt"});
    let pc = of(json!({"state": "EXECUTING", "approval": asked, "phone": {"full": true, "asked": null}}));
    assert_eq!((doing(&pc).as_str(), mood(&pc)), ("Waiting", "yes"));
    assert_eq!(
        elsewhere(&pc).unwrap(),
        "JARVIS waits for an answer, at the PC or on the phone that asked: files.delete a.txt"
    );
    let mine = of(json!({"state": "EXECUTING", "approval": asked, "phone": {"full": true, "asked": {"id": "q"}}}));
    assert_eq!((doing(&mine).as_str(), elsewhere(&mine)), ("Needs your yes", None));
    let calm = of(json!({"state": "IDLE"}));
    assert_eq!((mood(&calm), elsewhere(&calm), calm.phone.full), ("ready", None, false));
}

#[test]
fn a_question_says_how_dangerous_it_is() {
    let asked: Question = from_value(json!({
        "id": "q", "risk": 3, "riskName": "high", "detail": null, "undo": "no", "agent": "coder", "why": "You asked.",
        "finger": true, "left": 65_999,
    }))
    .unwrap();
    assert_eq!(asked.risk(), "Risk 3 of 4, high. It cannot be undone.");
    assert_eq!(asked.why(), "Asked by coder. You asked.");
    assert!(asked.cannot(false).is_some() && asked.cannot(true).is_none());
    assert_eq!(left(asked.left), "1:05 left to answer");
    // What a later guard may say of it is not turned into a comfort.
    let unclear = Question {
        undo: "maybe".into(),
        ..asked
    };
    assert!(unclear.risk().ends_with("is not known."));
}

#[test]
fn a_goal_in_one_line() {
    let line = |value| how(&from_value::<Goal>(value).unwrap());
    let running = json!({"title": "x", "status": "IN_PROGRESS", "progress": {"percent": 40.0}, "blocked": null});
    assert_eq!(line(running), "in progress · 40 %");
    let waits = json!({"status": "waiting", "progress": null, "waitingFor": "your yes", "outcome": ""});
    assert_eq!(line(waits), "waiting · your yes");
    assert_eq!(line(json!({})), "unknown");
}

#[test]
fn why_nothing_came() {
    let of = |status, body: serde_json::Value| Trouble::of(status, &body.to_string());
    assert_eq!(unhex("00ff10"), [0, 255, 16]);
    assert_eq!(Trouble::of(502, "<html>"), Trouble::NoJarvis);
    assert_eq!(of(401, json!({"known": false, "now": 5})), Trouble::Unknown);
    assert_eq!(of(401, json!({"known": true, "now": 5})), Trouble::Clock(5));
    assert_eq!(of(409, json!({"session": false, "error": "x"})), Trouble::Session);
    // An answer that does not count is not a session that is over.
    assert_eq!(
        of(409, json!({"error": "Too late."})),
        Trouble::Refused("Too late.".into())
    );
    assert_eq!(of(403, json!({"error": "No."})), Trouble::Refused("No.".into()));
    assert_eq!(Trouble::of(500, "?"), Trouble::Refused("The PC refused it.".into()));
    assert_eq!(
        [0, 1, 3, 4, 5, 99].map(pause),
        [1_000, 2_000, 8_000, 15_000, 15_000, 15_000]
    );
}

fn overview(value: serde_json::Value) -> Overview {
    from_value(value).unwrap()
}

#[test]
fn the_numbers_of_the_pc() {
    let now = overview(json!({
        "cpu": 12.4, "memory": {"freeMb": 5_222.0, "totalMb": 12_288.0},
        "disks": [{"name": "C:", "freeGb": 118.2, "totalGb": 465.0}, {"name": "W:", "freeGb": 9.96, "totalGb": 100.0}],
    }));
    let all = meters(&now);
    let told: Vec<String> = all
        .iter()
        .map(|one| format!("{}|{}|{}|{:.0}", one.name, one.number, one.more, one.full.unwrap()))
        .collect();
    assert_eq!(
        told,
        [
            "Processor|12 %|in use|12",
            "Memory|5.1 GB|free of 12 GB|58",
            "Disk C:|118 GB|free of 465 GB|75",
            "Disk W:|10.0 GB|free of 100 GB|90",
        ]
    );
}

#[test]
fn what_the_pc_does_not_know_is_not_made_up() {
    for empty in [
        json!({}),
        json!({"cpu": null, "memory": null, "disks": null, "model": {}, "services": [], "task": null}),
        json!({"memory": {"freeMb": 0.0, "totalMb": 0.0}, "disks": []}),
    ] {
        let now = overview(empty);
        for one in meters(&now) {
            assert_eq!(
                (one.number.as_str(), one.more.as_str(), one.full),
                ("not known", "", None),
                "{one:?}"
            );
        }
        assert_eq!(meters(&now).len(), 3);
        let himself = himself(&now);
        assert!(himself.iter().all(|row| row.good.is_none()), "{himself:?}");
        assert_eq!(at_work(&now)[1].is, "not known");
        assert!(lately(&now, 0.0).is_none());
    }
}

#[test]
fn how_jarvis_is() {
    let now = overview(json!({
        "upSeconds": 11_530, "model": {"status": "degraded", "name": "gemini", "detail": "too many requests"},
        "services": [{"name": "llm", "status": "degraded"}, {"name": "wakeword", "status": "online"}, {"name": "stt", "status": "offline"}],
        "task": {"title": "find a book", "status": "running", "done": 1, "steps": 3},
        "goals": {"open": 2, "waiting": 1}, "agents": {"active": 0, "waiting": 0},
    }));
    let told = |rows: Vec<Row>| -> Vec<String> { rows.iter().map(|row| format!("{}: {}", row.name, row.is)).collect() };
    assert_eq!(
        told(himself(&now)),
        [
            "Running: for 3 h 12 min",
            "Language model: answers badly · gemini · too many requests",
            "Wake word: running",
            "Hearing: not running",
            "Speaking: not known",
        ]
    );
    assert_eq!(
        told(at_work(&now)),
        [
            "Now: find a book · running · 1 of 3 steps",
            "Agents: none",
            "Goals: 2 open, 1 waiting",
        ]
    );
    let over = overview(json!({"task": {"title": "say hello", "status": "completed", "done": 0, "steps": 0}}));
    assert_eq!(told(at_work(&over))[0], "Last task: say hello · completed");
}

#[test]
fn only_a_warning_of_the_last_hour_stands_on_the_first_screen() {
    let now = overview(json!({"alerts": [
        {"at": 1_000.0, "severity": "warning", "message": "old"}, {"at": 9_000_000.0, "severity": "warning", "message": "new"},
    ]}));
    assert_eq!(lately(&now, 9_100_000.0).unwrap().message, "new");
    assert!(lately(&now, 12_600_000.0).is_none());
}

#[test]
fn a_phone_is_told_in_one_line() {
    let now = 1_798_459_200_000.0;
    let one = |body: serde_json::Value| serde_json::from_value::<jarvis_phone::words::Known>(body).unwrap();
    let clock = |at: f64| format!("<{at}>");
    let mine = one(json!({"phone": "a", "name": "Pixel", "mine": true, "finger": true, "pairedAt": 5, "seenAt": now}));
    assert_eq!(
        jarvis_phone::words::about(&mine, now, clock),
        "this phone · with fingerprint or face · paired <5>"
    );
    assert!(jarvis_phone::words::sure(&mine).starts_with("This phone is locked out"));
    let other = one(json!({"phone": "b", "name": "Old", "pairedAt": 5, "seenAt": null}));
    assert_eq!(
        jarvis_phone::words::about(&other, now, clock),
        "not here since JARVIS started · without fingerprint · paired <5>"
    );
    assert!(jarvis_phone::words::sure(&other).contains("\"Old\""));
    let seen = |at: f64| {
        jarvis_phone::words::about(
            &jarvis_phone::words::Known {
                seen_at: Some(at),
                ..other.clone()
            },
            now,
            clock,
        )
    };
    assert!(seen(now - 1_000.0).starts_with("open now"));
    assert!(seen(now - 61_000.0).starts_with("last here at"));
}
