//! Which problems belong together, held against tests/recordings/related.jsonl:
//! 60 mixes of problems, each looked at from every one of them.

use std::path::Path;

use jarvis_health::problems::Problem;
use jarvis_health::relations::{causes, related};
use serde_json::{Value, json};

#[test]
fn as_todays_brain_links_them() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/recordings/related.jsonl");
    let text = std::fs::read_to_string(file).unwrap();
    let mut mixes = 0;
    for line in text.lines() {
        let one: Value = serde_json::from_str(line).unwrap();
        let issues: Vec<Problem> = serde_json::from_value(one["in"].clone()).unwrap();
        let linked: Vec<Value> = issues.iter().map(|issue| json!(related(issue, &issues))).collect();
        // Only the first of the two repairs started anything again.
        let restarted = |id: &str| {
            let first = id == "run-1";
            first.then(|| (id.to_owned(), "2026-12-28T11:00:00.000Z".into(), "RESOLVED".into()))
        };
        let found = json!({"related": linked, "causes": causes(&issues, 3, &restarted)});
        assert_eq!(found, one["out"], "mix {mixes}");
        mixes += 1;
    }
    assert_eq!(mixes, 60);
}
