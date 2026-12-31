//! Every sentence the tests of the brain in TypeScript know, held against
//! tests/recordings/words.jsonl.

use std::collections::BTreeSet;
use std::path::Path;

use jarvis_core::honesty::{claims_completion, is_terminal_command, requested_action};
use jarvis_core::words::browser::{self, Browser};
use jarvis_core::words::delegation::Clock;
use jarvis_core::words::offline::Offline;
use jarvis_core::words::route::Myself;
use jarvis_core::words::tools::Around;
use jarvis_core::words::{camera, commands, creative, delegation, input, liking, offline, route, tools};
use jarvis_guard::question::{Heard, heard};
use serde_json::{Map, Value, json};

/// What depends on JARVIS's state, as it was at the recording.
struct Then {
    can_do: String,
    who: String,
    tools: String,
}

impl Myself for Then {
    fn how_i_am(&self) -> String {
        "Ready, sir. I have not checked everything yet.".into()
    }
    fn what_i_can_do(&self, named: bool) -> String {
        if named { self.who.clone() } else { self.can_do.clone() }
    }
    fn my_tools(&self) -> String {
        self.tools.clone()
    }
}

/// 2026-12-28T12:00Z, the day of the recordings.
fn clock() -> Clock {
    Clock {
        now_ms: 1_798_459_200_000,
        zone: "UTC".into(),
    }
}

fn judge(p: &str, me: &Then) -> Map<String, Value> {
    let clean = input::normal(p);
    let clock = clock();
    let found = route::route(p, false, &clock, me);
    let around = Around {
        has: &|_| true,
        face_known: false,
        task_browser: None,
        default_browser: Browser::Jarvis,
        last_said: None,
    };
    let (face, known) = (camera::face(p, false), camera::face(p, true));
    let offline = offline::offline(p, false).map(|plan| match plan {
        Offline::Use(tool) => json!(tool),
        _ => json!("says it"),
    });
    let fit = delegation::fit(&clean);
    let memory = liking::detect(p);
    let letters: String = clean
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c.is_whitespace())
        .collect();
    let Value::Object(all) = json!({
        "clean": (clean != p).then_some(&clean),
        "busy": found.as_ref().map(route::Route::while_busy),
        "route": found,
        "tools": tools::offered(p, &around).join(" "),
        "heavy": tools::needs_long_context(p),
        "app": tools::one_app(p),
        "photo": camera::asks_for_photo(p),
        "look": camera::look(p),
        "face": face,
        "faceKnown": (known != face).then_some(known),
        "offline": offline,
        "delegate": fit.delegate.then_some(&fit),
        "goal": delegation::is_about_a_goal(&clean),
        "goalRequest": delegation::goal(p, &clock),
        "creative": creative::creative(p, &[], clock.now_ms),
        "asksBack": input::asks_back(p),
        "noWords": input::has_no_words(p),
        "notFollowUp": input::not_for_me(p),
        "fullControl": input::is_full_control(&letters),
        "unfinished": input::is_unfinished(p),
        "terminal": is_terminal_command(p),
        "action": requested_action(p),
        "claimsDone": claims_completion(p),
        "browser": browser::named_in(p),
        "selfHeal": commands::self_heal(p),
        "model": commands::model(p),
        "memory": (!memory.is_nothing()).then_some(&memory),
        "approval": match heard(p) { Heard::Yes => Some("approve"), Heard::No => Some("deny"), Heard::Other => None },
    }) else {
        unreachable!()
    };
    all.into_iter()
        .filter(|(_, v)| !v.is_null() && *v != json!(false))
        .map(|(k, v)| (k, plain(v)))
        .collect()
}

/// Clock times are written as `<time>` in the recordings.
fn plain(value: Value) -> Value {
    match value {
        Value::String(text) => {
            jarvis_base::replaced!(&text, r"\b\d{1,2}:\d{2}(?::\d{2})?(?: ?[AP]M)?\b", "g", "<time>").into()
        }
        Value::Array(all) => all.into_iter().map(plain).collect(),
        Value::Object(all) => all.into_iter().map(|(k, v)| (k, plain(v))).collect(),
        // JavaScript knows one kind of number: 1 and 1.0 are the same.
        Value::Number(n) => n.as_f64().map_or(Value::Null, |n| json!(n)),
        other => other,
    }
}

#[test]
fn every_sentence_is_understood_as_before() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/recordings/words.jsonl");
    let lines: Vec<Value> = std::fs::read_to_string(file)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(lines.len() > 3_900, "only {} sentences", lines.len());
    let reply = |sentence: &str| {
        let case = lines.iter().find(|case| case["in"] == sentence);
        case.map_or_else(String::new, |case| {
            case["out"]["route"]["reply"].as_str().unwrap().to_owned()
        })
    };
    let me = Then {
        can_do: reply("what can you do"),
        who: reply("who are you"),
        tools: reply("list your tools"),
    };
    let mut wrong = Vec::new();
    for case in &lines {
        let sentence = case["in"].as_str().unwrap();
        // On purpose: a model said "Goodbye, sir!", and JARVIS went on.
        if ["exit", "quit"].contains(&sentence) {
            continue;
        }
        let (now, before) = (judge(sentence, &me), plain(case["out"].clone()));
        let before = before.as_object().unwrap();
        for field in now.keys().chain(before.keys()).collect::<BTreeSet<_>>() {
            let (now, before) = (now.get(field), before.get(field));
            if now != before {
                let shown = |v: Option<&Value>| v.map_or("nothing".into(), Value::to_string);
                wrong.push(format!(
                    "{field}: {sentence:?}\n  before {}\n  now    {}",
                    shown(before),
                    shown(now)
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} answers differ:\n{}",
        wrong.len(),
        wrong.iter().take(60).cloned().collect::<Vec<_>>().join("\n")
    );
}

/// The owner's PC, 2026-12-29: only "minimise the" was heard, and Chrome went down.
#[test]
fn a_command_without_its_thing_is_asked_about() {
    let me = Then {
        can_do: String::new(),
        who: String::new(),
        tools: String::new(),
    };
    let routed = |text: &str| route::route(&input::normal(text), false, &clock(), &me);
    for (heard, said) in [
        ("minimise The", "Minimise what, sir? I only heard \"minimise the\"."),
        ("delete my", "Delete what, sir? I only heard \"delete my\"."),
        ("Switch to the", "Switch to what, sir? I only heard \"switch to the\"."),
    ] {
        let found = routed(heard).unwrap();
        assert_eq!((found.kind, found.reply.as_str()), ("simple_reply", said));
        assert!(found.target.is_none(), "nothing is done");
    }
    for whole in ["minimise the notepad", "delete the file", "what is the", "play the"] {
        assert!(routed(whole).is_none(), "{whole}");
    }
    for close in ["close notepad", "close the notepad", "let's close the Notepad"] {
        let found = routed(close).unwrap();
        assert_eq!(
            (found.kind, found.target.as_deref()),
            ("close_app", Some("notepad")),
            "{close}"
        );
    }
}

/// Typed at the console it ends JARVIS before it comes here; by voice nothing does.
#[test]
fn a_spoken_exit_gets_a_true_answer() {
    let me = Then {
        can_do: String::new(),
        who: String::new(),
        tools: String::new(),
    };
    let routed = |text: &str| route::route(&input::normal(text), false, &clock(), &me);
    for leave in [
        "exit",
        "quit",
        "Exit.",
        "close Jarvis",
        "exit Jarvis",
        "shut down Jarvis",
        "quit the program",
    ] {
        let found = routed(leave).unwrap();
        assert!(
            found.reply.starts_with("I can't close myself by voice, sir."),
            "{leave}: {found:?}"
        );
    }
    for other in [
        "exit notepad",
        "quit chrome",
        "shut down the computer",
        "how do I exit vim",
    ] {
        let said = routed(other).map(|found| found.reply).unwrap_or_default();
        assert!(!said.contains("close myself"), "{other}: {said}");
    }
}
