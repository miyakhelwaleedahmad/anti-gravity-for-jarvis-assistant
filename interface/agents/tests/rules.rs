//! Who may do what, when a helper is worth it, and the limits: held against
//! tests/recordings/agents.jsonl.

mod bench;

use bench::{Place, recorded};
use jarvis_agents::limits::Limits;
use jarvis_agents::roles::{SPECIALISTS, role};
use jarvis_agents::scope::{MOST_RISK, Scope, Wish, for_helper, may, of_jarvis};
use jarvis_agents::split::{Around, Other, Part, decide};
use jarvis_base::settings::Settings;
use jarvis_core::words::alike::alike;
use jarvis_core::words::delegation::specialist;
use jarvis_guard::Who;
use jarvis_guard::risk::Args;
use serde::Deserialize;
use serde_json::{Value, json};

fn same(now: &Value, was: &Value, about: &Value) {
    if now != was {
        let short = |value: &Value| value.to_string().chars().take(1_500).collect::<String>();
        panic!("{about}\n was {}\n now {}", short(was), short(now));
    }
}

fn args(tool: &Value) -> Args {
    let mut args = json!({
        "target": "notepad", "path": "notes.txt", "url": "https://example.com", "command": "git status",
    });
    if tool["action"].is_string() {
        args["action"] = tool["action"].clone();
    }
    match args {
        Value::Object(args) => args,
        _ => unreachable!(),
    }
}

/// The names in one order: the list is the same, and nobody asks for its order.
fn sorted(mut scope: Value) -> Value {
    if let Some(tools) = scope["tools"].as_array_mut() {
        tools.sort_by_key(Value::to_string);
    }
    scope
}

fn around(given: &Value) -> Around {
    let texts = |name: &str| -> Vec<String> {
        let all = given[name].as_array().into_iter().flatten();
        all.map(|one| one.as_str().unwrap().to_owned()).collect()
    };
    let n = |name: &str| given[name].as_u64().unwrap();
    let others = |name: &str| -> Vec<Other> {
        let all = given[name].as_array().into_iter().flatten();
        all.map(|one| Other {
            task: one["taskId"].as_str().unwrap().into(),
            role: one["role"].as_str().unwrap().into(),
            description: one["description"]
                .as_str()
                .or(one["data"]["taskDescription"].as_str())
                .unwrap()
                .into(),
        })
        .collect()
    };
    Around {
        own_task: given["ownTask"].as_str().unwrap().into(),
        own_capabilities: texts("ownCapabilities"),
        can_spawn: given["canSpawn"] == true,
        child_slots_left: n("childSlotsLeft") as usize,
        global_slots_left: n("globalSlotsLeft") as usize,
        concurrency: n("concurrency") as usize,
        llm_calls_left: n("llmCallsLeft"),
        tool_calls_left: n("toolCallsLeft"),
        allowed_child_roles: texts("allowedChildRoles"),
        known_roles: texts("knownRoles"),
        active: others("activeTasks"),
        finished: others("finishedResults"),
    }
}

#[test]
fn everybody_may_do_what_they_could_before() {
    let place = Place::new("rules");
    let registry = place.registry();
    let of_jarvis = of_jarvis(&registry);
    let scope = |name: &str| {
        let role = role(name).unwrap();
        for_helper(&of_jarvis, &role.scope(), None, &Wish::default(), true, &registry)
    };
    let usual = json!({
        "ownTask": "compare three laptops", "ownCapabilities": ["web"], "canSpawn": true, "childSlotsLeft": 5,
        "globalSlotsLeft": 20, "concurrency": 4, "llmCallsLeft": 40, "toolCallsLeft": 120,
        "allowedChildRoles": ["web_researcher", "reader"], "knownRoles": ["web_researcher", "reader", "coder"],
        "activeTasks": [], "finishedResults": [],
    });
    let mut seen = 0;
    for (input, was) in recorded("agents.jsonl") {
        seen += 1;
        if input == "what JARVIS may hand down" {
            same(&sorted(json!(of_jarvis)), &sorted(was), &input);
        } else if let Some(name) = input["role"].as_str() {
            let one = role(name).unwrap();
            let mut now = json!(one);
            let (gets, too_much) = scope(name);
            now["canSpawn"] = one.can_spawn().into();
            now["gets"] = json!({"scope": gets, "escalations": too_much});
            now["version"] = "1.0.0".into();
            same(&now, &was, &input);
        } else if let Some(tool) = input["tool"].as_str() {
            let args = args(&input);
            let checks: Vec<(String, String)> = SPECIALISTS
                .iter()
                .map(|one| {
                    let judge = || registry.risk(tool, &args, &Who::default());
                    let may = may(&scope(one.role).0, tool, &args, judge);
                    let said = may.map_or_else(|(_, why)| why, |risk| format!("may, risk {risk}"));
                    (one.role.to_owned(), said)
                })
                .collect();
            let all_same = checks.iter().all(|(_, said)| *said == checks[0].1);
            let now = if all_same {
                json!(checks[0].1)
            } else {
                checks.into_iter().map(|(role, said)| (role, json!(said))).collect()
            };
            same(&now, &was, &input);
        } else if input["childOf"].is_string() {
            let parent = scope(input["childOf"].as_str().unwrap()).0;
            let role = Scope {
                max_risk: MOST_RISK,
                can_spawn: true,
                ..of_jarvis.clone()
            };
            let allowed = input["wants"].get("allowedTools");
            let allowed: Option<Vec<String>> = allowed.map(|all| Vec::deserialize(all).unwrap());
            let wish = input["wants"].get("requested").cloned().unwrap_or(json!({}));
            let wish = Wish::deserialize(wish).unwrap();
            let (scope, too_much) = for_helper(&parent, &role, allowed.as_deref(), &wish, true, &registry);
            let now = json!({"scope": sorted(json!(scope)), "escalations": too_much});
            let was = json!({"scope": sorted(was["scope"].clone()), "escalations": was["escalations"]});
            same(&now, &was, &input);
        } else if input["split"].is_string() {
            let mut given = usual.clone();
            for (name, value) in input["given"].as_object().into_iter().flatten() {
                given[name] = value.clone();
            }
            let parts: Vec<Part> = Vec::deserialize(&input["subtasks"]).unwrap();
            same(&json!(decide(&parts, &around(&given))), &was, &input);
        } else if input["limits"].is_object() {
            let set = input["limits"].as_object().unwrap().iter();
            let set = Settings::of(set.map(|(name, value)| (name.as_str(), value.as_str().unwrap())));
            let (limits, warnings) = Limits::of(&set);
            let mut now = json!(limits);
            now["warnings"] = json!(warnings);
            same(&now, &was, &input);
        } else if let Some(task) = input["whoFor"].as_str() {
            same(&json!(specialist(task)), &was, &input);
        } else {
            let two = |i: usize| input["alike"][i].as_str().unwrap();
            let now = (alike(two(0), two(1)) * 1e6).round() / 1e6;
            assert!((now - was.as_f64().unwrap()).abs() < 1e-9, "{input}: {now}");
        }
    }
    assert_eq!(seen, 287);
}
