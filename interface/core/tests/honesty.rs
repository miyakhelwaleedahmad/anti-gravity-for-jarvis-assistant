//! What may be said about the work, held against tests/recordings/replies.jsonl.

use std::collections::BTreeMap;
use std::path::Path;

use jarvis_core::honesty::{Outcome, Step, checked, claims_action, claims_completion, evidence};
use serde_json::{Value, json};

fn steps(list: &Value) -> Vec<Step> {
    let one = |step: &Value| {
        let text = |field: &str| step[field].as_str().unwrap_or_default().to_owned();
        let check = &step["verification"];
        Step {
            tool: text("tool"),
            outcome: match step["status"].as_str() {
                Some("done") => Outcome::Done,
                Some("failed") => Outcome::Failed,
                _ => Outcome::NotRun,
            },
            result: text("result"),
            verified: (check["status"] == "verified").then(|| check["evidence"].as_str().unwrap().to_owned()),
            acted: step["acted"] == true,
        }
    };
    list.as_array().unwrap().iter().map(one).collect()
}

#[test]
fn a_reply_says_only_what_the_steps_show() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/recordings/replies.jsonl");
    let lines: Vec<Value> = std::fs::read_to_string(file)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let mut situations: BTreeMap<String, Vec<Step>> = BTreeMap::new();
    let mut corrected: BTreeMap<(String, String, String), String> = BTreeMap::new();
    let (mut claims, mut asked) = (Vec::new(), Vec::new());
    for case in &lines {
        let (input, out) = (&case["in"], &case["out"]);
        if input["steps"].is_array() {
            let steps = steps(&input["steps"]);
            let e = evidence(&steps);
            let tools = |of: &[&Step]| of.iter().map(|s| s.tool.clone()).collect::<Vec<_>>();
            let now = json!({
                "about": out["about"],
                "sorted": {
                    "verified": tools(&e.verified), "unconfirmed": tools(&e.unconfirmed), "read": tools(&e.read),
                    "notRun": tools(&e.not_run), "failed": tools(&e.failed),
                },
                "asItComes": e.may_stream(), "toTheModel": e.note(), "inOwnWords": e.summary(),
            });
            assert_eq!(&now, out);
            situations.insert(out["about"].as_str().unwrap().into(), steps);
        } else if let Some(reply) = input["claims"].as_str() {
            let mut now = json!({ "done": claims_completion(reply) });
            for verb in ["delete", "send", "open", "close"] {
                now[verb] = claims_action(reply, verb).into();
            }
            assert_eq!(&now, out, "{reply}");
            claims.push(reply.to_owned());
        } else if let Some(reply) = input["reply"].as_str().filter(|_| input["asked"].is_string()) {
            let words = |field: &str| input[field].as_str().unwrap().to_owned();
            if !asked.contains(&words("asked")) {
                asked.push(words("asked"));
            }
            corrected.insert(
                (words("steps"), words("asked"), reply.into()),
                out.as_str().unwrap().into(),
            );
        }
    }
    assert!(situations.len() == 9 && claims.len() == 10 && asked.len() == 5 && corrected.len() > 150);
    // Every mix, also those that were left as they were: they are not in the file.
    for (situation, steps) in &situations {
        for asked in &asked {
            for claim in &claims {
                let (reply, changed) = checked(claim, &evidence(steps), asked);
                let before = corrected.get(&(situation.clone(), asked.clone(), claim.clone()));
                assert_eq!(changed.then_some(&reply), before, "{situation}; {asked}; {claim}");
            }
        }
    }
}
