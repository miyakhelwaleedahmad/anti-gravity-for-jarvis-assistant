//! Sentences whose meaning depends on the moment (tests/recordings/moments.jsonl).

use std::path::Path;

use jarvis_core::honesty::{claims_action, claims_completion};
use jarvis_core::words::browser::{self, Browser};
use jarvis_core::words::commands::self_heal;
use jarvis_core::words::creative::{Line, feeling};
use jarvis_core::words::delegation::{Clock, Schedule, schedule};
use jarvis_core::words::input;
use jarvis_core::words::offline::{Offline, offline};
use jarvis_core::words::route::{Myself, preference_words, route};
use jarvis_core::words::tools::{Around, offered};
use serde_json::{Value, json};

struct Nobody;
impl Myself for Nobody {
    fn how_i_am(&self) -> String {
        String::new()
    }
    fn what_i_can_do(&self, _: bool) -> String {
        String::new()
    }
    fn my_tools(&self) -> String {
        String::new()
    }
}

const NOW: i64 = 1_798_459_200_000;
const MINUTE: i64 = 60_000;

fn clock(zone: &str) -> Clock {
    Clock {
        now_ms: NOW,
        zone: zone.into(),
    }
}

fn browser_of(name: &Value) -> Option<Browser> {
    serde_json::from_value(name.clone()).unwrap()
}

fn tools(said: &str, around: &Around<'_>) -> Value {
    offered(said, around).join(" ").into()
}

const AROUND: Around<'_> = Around {
    has: &|_| true,
    face_known: false,
    task_browser: None,
    default_browser: Browser::Everyday,
    last_said: None,
};

#[test]
fn the_moment_counts_as_before() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/recordings/moments.jsonl");
    let (mut cases, mut wrong) = (0, Vec::new());
    for line in std::fs::read_to_string(file).unwrap().lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        cases += 1;
        let (now, before) = (judge(&case["in"]), &case["out"]);
        // On purpose: the old brain took 2 March for it, without a word.
        if case["in"]["schedule"] == "2027-02-30T09:00" {
            assert_eq!(now, "\"2027-02-30T09:00\" is not a date I can read");
            continue;
        }
        if now != *before {
            wrong.push(format!("{}\n  before {before}\n  now    {now}", case["in"]));
        }
    }
    assert!(cases >= 374, "only {cases} cases were read");
    assert!(
        wrong.is_empty(),
        "{} answers differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

fn judge(case: &Value) -> Value {
    let text = |field: &str| case[field].as_str();
    if let Some(said) = text("afterShallITryAgain") {
        json!(route(said, true, &clock("UTC"), &Nobody))
    } else if let Some(before) = text("jarvisSaid") {
        tools(
            text("said").unwrap(),
            &Around {
                last_said: Some(before),
                ..AROUND
            },
        )
    } else if case.get("usualBrowser").is_some() {
        tools(
            text("said").unwrap(),
            &Around {
                default_browser: browser_of(&case["usualBrowser"]).unwrap(),
                task_browser: browser_of(&case["browserNow"]),
                ..AROUND
            },
        )
    } else if let Some(word) = text("browserWord") {
        json!(browser::from_word(word))
    } else if let Some(asked) = text("mood") {
        mood(asked, case)
    } else if let Some(said) = text("faceKnownAndNoModel") {
        match offline(said, true) {
            Some(Offline::Use(tool)) => json!(tool),
            other => json!(other),
        }
    } else if let Some(when) = text("schedule") {
        // A date without a zone was recorded in UTC, the rest in the owner's zone.
        let zone = if when.contains('-') { "UTC" } else { "Asia/Karachi" };
        match schedule(when, &clock(zone)) {
            Err(why) => why.replace("18:00", "<time>").into(),
            Ok(Schedule::Daily {
                time,
                timezone,
                weekdays,
            }) => {
                let mut out = json!({ "type": "daily", "time": time.replace(':', "."), "timezone": timezone });
                if let Some(days) = weekdays {
                    out["weekdays"] = json!(days);
                }
                out
            }
            Ok(Schedule::Once { at }) if when.starts_with("in") => {
                json!({ "type": "once", "minutesFromNow": (at - NOW) / MINUTE })
            }
            Ok(other) => json!(other),
        }
    } else if let Some(said) = text("route") {
        json!(route(said, false, &clock("UTC"), &Nobody))
    } else if let Some(said) = text("selfHeal") {
        json!(self_heal(said))
    } else if let Some(said) = text("fullControl") {
        input::is_full_control(said).into()
    } else if let Some(reply) = text("reply") {
        json!({
            "closed": claims_action(reply, "close"), "opened": claims_action(reply, "open"),
            "done": claims_completion(reply),
        })
    } else if let Some(before) = text("heard") {
        let then = text("thenHeard").unwrap();
        json!({
            "joined": input::joined(before, then), "gathered": input::gathered(before, then),
            "cleaned": input::piece(then),
        })
    } else {
        preference_words(text("preference").unwrap()).into()
    }
}

fn mood(asked: &str, case: &Value) -> Value {
    let line = |by_owner, text: &str, minutes: i64| Line {
        by_owner,
        text: text.into(),
        at: NOW - minutes * MINUTE,
    };
    let recent = match (case["ownerSaid"].as_str(), case["talk"].as_str()) {
        (Some(said), _) => vec![line(true, said, 5)],
        (_, Some(talk)) if talk.contains("21 minutes") => vec![line(true, "I am so sad", 21)],
        (_, Some(_)) => {
            vec![
                line(true, "I am so sad", 19),
                line(false, "I am bored", 2),
                line(true, "open chrome", 1),
            ]
        }
        _ => Vec::new(),
    };
    feeling(asked, &recent, NOW).map_or(
        Value::Null,
        |feeling| json!({ "kinds": feeling.kinds, "guidance": feeling.guidance, "said": feeling.said }),
    )
}

/// The day is written without a zero in front, on the owner's own clock.
#[test]
fn the_date_is_the_owners() {
    let says = |zone: &str| {
        let clock = Clock {
            now_ms: 1_799_182_800_000, // 2027-01-05T21:00Z
            zone: zone.into(),
        };
        route("what is the date", false, &clock, &Nobody).unwrap().reply
    };
    assert_eq!(says("UTC"), "Today is Tuesday, January 5, 2027, sir.");
    assert_eq!(says("Asia/Karachi"), "Today is Wednesday, January 6, 2027, sir.");
}
