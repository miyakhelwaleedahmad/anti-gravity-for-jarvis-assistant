//! Settings, held against tests/recordings/settings.jsonl and `.env.example`.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use jarvis_base::numbers::{leading_whole, number};
use jarvis_base::pattern::Pattern;
use jarvis_base::settings::{KNOWN, Settings, known, read_env_file};
use serde_json::{Value, json};

fn file(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// As the recording writes a number.
fn said(n: f64) -> Value {
    if n.is_nan() {
        json!("NaN")
    } else if n.is_infinite() {
        json!(if n > 0.0 { "Infinity" } else { "-Infinity" })
    } else if n.fract() == 0.0 && n.abs() < 1e15 {
        json!(n as i64)
    } else {
        json!(n)
    }
}

#[test]
fn files_numbers_and_switches_are_read_as_before() {
    let mut cases = 0;
    for line in file("tests/recordings/settings.jsonl").lines() {
        cases += 1;
        let case: Value = serde_json::from_str(line).unwrap();
        let (input, out) = (&case["in"], &case["out"]);
        if let Some(text) = input["file"].as_str() {
            let read: BTreeMap<_, _> = read_env_file(text).into_iter().collect();
            assert_eq!(json!(read), *out, "{input}");
            continue;
        }
        let value = input["value"].as_str().unwrap();
        let s = Settings::of([("X", value)]);
        // 1e20 is written without its last digits by both, in different ways.
        if value.len() < 20 {
            assert_eq!(said(number(value)), out["number"], "{input}");
            assert_eq!(said(leading_whole(value).unwrap_or(f64::NAN)), out["whole"], "{input}");
        }
        let now = json!({
            "followUp": said(s.amount("X", 15.0).round().min(120.0)),
            "vision": s.not_off("X"), "mind": s.not_off("X"), "jev": s.is_true("X"), "tts": s.is_on("X"),
            "jevTimeout": s.whole("X", 4_000, 100, 60_000),
        });
        for (name, now) in now.as_object().unwrap() {
            assert_eq!(*now, out[name], "{name} of {input}");
        }
    }
    assert!(cases > 80, "only {cases} cases were read");
}

#[test]
fn every_setting_of_the_example_file_is_known() {
    let names = Pattern::fixed(r"^#? ?([A-Z][A-Z0-9_]+)=", "gm");
    let example = file(".env.example");
    let names: HashSet<&str> = names.all(&example).map(|hit| hit.group(1).unwrap()).collect();
    assert!(names.len() > 140, "only {} settings were found", names.len());
    let unknown: Vec<_> = names.iter().filter(|n| known(n).is_none()).collect();
    assert!(unknown.is_empty(), "not in settings.rs: {unknown:?}");
}

#[test]
fn what_sounds_like_a_key_is_kept_secret() {
    let sounds = Pattern::fixed(r"(?:API_?KEY|_TOKEN|PASSWORD|SECRET)$", "");
    for k in KNOWN {
        assert_eq!(k.secret, sounds.hits(k.name), "{}", k.name);
    }
    let mut names: Vec<_> = KNOWN.iter().map(|k| k.name).collect();
    names.dedup();
    assert_eq!(names.len(), KNOWN.len(), "a name stands there twice");
}

#[test]
fn a_typing_mistake_is_found_by_its_name_and_no_value_is_shown() {
    let s = Settings::of([
        ("JARVIS_FAST_MODLE", "x"),
        ("JARVIS_MODEL_AGENT_QA_AGENT", "y"),
        ("GEMINI_API_KEY", " hunter22 "),
        ("GROQ_API_KEY", " "),
    ]);
    assert_eq!(s.unknown(), ["JARVIS_FAST_MODLE"]);
    assert_eq!(s.keys_set(), ["GEMINI_API_KEY"]);
    assert_eq!(s.secret("GEMINI_API_KEY").reveal(), "hunter22");
    assert!(!format!("{s:?} {:?}", s.secret("GEMINI_API_KEY")).contains("hunter22"));
}
