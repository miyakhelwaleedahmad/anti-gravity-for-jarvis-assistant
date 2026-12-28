//! Keys and passwords, held against tests/recordings/secrets.jsonl.

use jarvis_base::secrets::{redact_value, redaction};
use jarvis_base::untrusted::{USUAL_LENGTH, untrusted};
use serde_json::{Value, json};

/// The recording keeps a text with a key in pieces, so that no whole key is in
/// a file: `["key is AI", "za", ["aB3", 35]]`.
fn whole(value: &Value) -> Value {
    let repeated = |v: &Value| {
        Some((
            v.get(0)?.as_str()?.to_owned(),
            usize::try_from(v.get(1)?.as_u64()?).ok()?,
        ))
    };
    match value {
        Value::Array(pieces) if pieces.iter().all(|p| p.is_string() || repeated(p).is_some()) => {
            let mut text = String::new();
            for piece in pieces {
                match repeated(piece) {
                    Some((what, length)) => text.extend(what.chars().cycle().take(length)),
                    None => text.push_str(piece.as_str().unwrap()),
                }
            }
            json!(text)
        }
        Value::Array(list) => list.iter().map(whole).collect(),
        Value::Object(fields) => fields.iter().map(|(k, v)| (k.clone(), whole(v))).collect(),
        other => other.clone(),
    }
}

#[test]
fn every_text_is_redacted_as_before() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/recordings/secrets.jsonl");
    let recording = std::fs::read_to_string(path).unwrap();
    let mut cases = 0;
    for line in recording.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let input = &case["in"];
        let now = if let Some(deep) = input.get("deep") {
            redact_value(whole(deep))
        } else if let (Some(source), Some(text)) = (input["source"].as_str(), input["text"].as_str()) {
            json!(untrusted(source, text, USUAL_LENGTH))
        } else {
            let done = redaction(whole(input).as_str().unwrap());
            json!({"text": done.text, "count": done.count, "kinds": done.kinds, "has": done.count > 0})
        };
        assert_eq!(now, case["out"], "{}", case["in"]);
        cases += 1;
    }
    assert!(cases >= 54, "only {cases} cases were read");
}
