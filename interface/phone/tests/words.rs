//! What the page says and decides, without a browser.

use jarvis_phone::words::{Goal, Status, Trouble, doing, how, pause};
use serde_json::{from_value, json};

fn now(value: serde_json::Value) -> String {
    doing(&from_value::<Status>(value).unwrap())
}

#[test]
fn the_state_in_plain_words() {
    assert_eq!(now(json!({"state": "IDLE"})), "ready");
    assert_eq!(now(json!({"state": "IDLE", "speaking": true})), "speaking");
    assert_eq!(now(json!({"state": "EXECUTING"})), "working");
    assert_eq!(now(json!({"state": "INTERRUPTED"})), "stopped");
    // What a later JARVIS may be doing.
    assert_eq!(now(json!({"state": "DANCING", "new": 1})), "working");
    let asks =
        json!({"state": "EXECUTING", "speaking": true, "approval": {"action": "files.delete", "target": "a.txt"}});
    assert_eq!(now(asks), "needs your yes at the PC: files.delete a.txt");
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
    assert_eq!(Trouble::of(502, "<html>"), Trouble::NoJarvis);
    assert_eq!(of(401, json!({"known": false, "now": 5})), Trouble::Unknown);
    assert_eq!(of(401, json!({"known": true, "now": 5})), Trouble::Clock(5));
    assert_eq!(of(403, json!({"error": "No."})), Trouble::Refused("No.".into()));
    assert_eq!(Trouble::of(500, "?"), Trouble::Refused("The PC refused it.".into()));
    assert_eq!(
        [0, 1, 3, 4, 5, 99].map(pause),
        [1_000, 2_000, 8_000, 15_000, 15_000, 15_000]
    );
}
