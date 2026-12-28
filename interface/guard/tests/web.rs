//! Addresses, apps and labels, held against addresses.jsonl and labels.jsonl.

mod recording;

use jarvis_guard::apps::{Answer, Rule, only_windows, resolve, rule};
use jarvis_guard::web::{Raise, is_named, is_private, label, opening, problem, whole};
use serde_json::{Value, json};

fn raised(raise: Raise) -> Value {
    raise.map_or_else(
        || json!({"level": 0}),
        |(level, why)| json!({"level": level, "why": why}),
    )
}

#[test]
fn every_address_and_app_is_judged_as_before() {
    let site = Some("open github.com and example.com for me");
    let other = Some("what is the weather");
    recording::hold("addresses.jsonl", 365, |input| {
        let raw = input.as_str().unwrap();
        let resolved = resolve(raw);
        let (allowed, why, asks) = match resolved.answer {
            Answer::Opens => (true, None, false),
            Answer::Asks(why) => (false, Some(why), true),
            Answer::Refused(why) => (false, Some(why), false),
        };
        let mut as_before =
            json!({"allowed": allowed, "requestedTarget": resolved.asked, "resolvedTarget": resolved.open});
        if let Some(why) = why {
            as_before["reason"] = why.into();
        }
        if asks {
            as_before["requiresApproval"] = true.into();
        }
        let nav = |request, agent| raised(opening(raw, request, agent, |_| false));
        json!({
            "url": whole(raw), "problem": problem(raw, false), "blankAllowed": problem(raw, true),
            "private": is_private(raw), "named": is_named(raw, site),
            "unasked": nav(None, false), "owner": nav(site, false), "other": nav(other, false), "agent": nav(site, true),
            "servedByJarvis": raised(opening(raw, other, false, |_| true)),
            "windowsOnly": only_windows(&resolved.open),
            "resolved": as_before,
            "rule": match rule(raw) {
                Rule::Open(open) => json!({"rule": "open", "open": open}),
                Rule::Ask { powerful, why } => json!({"rule": "ask", "powerful": powerful, "reason": why}),
                Rule::Refuse(why) => json!({"rule": "refuse", "reason": why}),
            },
        })
    });
}

#[test]
fn every_label_is_judged_as_before() {
    recording::hold("labels.jsonl", 213, |input| {
        let now = raised(label(input.as_str().unwrap()));
        json!({"level": now["level"], "why": now["why"]})
    });
}
