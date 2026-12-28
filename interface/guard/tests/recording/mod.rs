//! Reads a recording of the old brain and holds the guard against it.

use std::path::PathBuf;

use jarvis_base::pattern::Pattern;
use serde_json::Value;

/// Clock times are written as `<time>` in a recording.
fn plain(value: &Value, clock: &Pattern) -> Value {
    match value {
        Value::String(s) => clock.replace(s, "<time>").into(),
        Value::Array(list) => list.iter().map(|v| plain(v, clock)).collect(),
        Value::Object(fields) => fields.iter().map(|(k, v)| (k.clone(), plain(v, clock))).collect(),
        other => other.clone(),
    }
}

/// `now` gives the answers of today, by the names of the recording. What is
/// `false`, `null` or not there means the same: the recording leaves it out.
pub fn hold(file: &str, least: usize, now: impl Fn(&Value) -> Value) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/recordings")
        .join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let clock = Pattern::fixed(r"\b\d{1,2}:\d{2}(?::\d{2})?(?: ?[AP]M)?\b", "g");
    let (mut cases, mut different) = (0, Vec::new());
    for line in text.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        cases += 1;
        let now = now(&case["in"]);
        for (name, now) in now.as_object().unwrap() {
            let quiet = |v: &Value| {
                if *v == Value::Bool(false) {
                    Value::Null
                } else {
                    v.clone()
                }
            };
            let (now, was) = (&plain(now, &clock), &case["out"][name]);
            if quiet(now) != quiet(was) {
                different.push(format!("{name} of {}\n   was {was}\n   now {now}", case["in"]));
            }
        }
    }
    assert!(cases >= least, "only {cases} cases were read");
    assert!(
        different.is_empty(),
        "{} answers of {cases} cases differ:\n{}",
        different.len(),
        different[..different.len().min(12)].join("\n")
    );
}
