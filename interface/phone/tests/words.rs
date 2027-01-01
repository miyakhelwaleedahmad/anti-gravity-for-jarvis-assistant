//! What the page says and decides, without a browser.

use jarvis_phone::words::{Goal, Question, Status, Trouble, doing, elsewhere, how, left, mood, pause, unhex};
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
