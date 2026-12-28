//! Commands, held against tests/recordings/commands.jsonl.

mod recording;

use jarvis_guard::command::{class, developer, hides, only_reads, readable, safety};
use serde_json::{Value, json};

#[test]
fn every_command_is_judged_as_before() {
    recording::hold("commands.jsonl", 520, |input| {
        let command = input.as_str().unwrap();
        let classed = class(command);
        let read = readable(command);
        json!({
            "class": {
                "riskLevel": classed.class, "reason": classed.why,
                "requiresApproval": classed.class.name() == "HIGH_RISK", "isBlocked": classed.class.name() == "CRITICAL_RISK",
            },
            "hides": hides(command),
            "readable": (read != command).then_some(read),
            "developer": developer(command).map_or_else(Value::from, |()| "allowed".into()),
            "safety": safety(command, "run it"),
            "unasked": safety(command, "hello").safe,
            "onlyReads": only_reads(command),
        })
    });
}
