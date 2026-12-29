//! What the specialists do with a task, from the first plan to the report: held
//! against tests/recordings/delegated.jsonl.

mod bench;

use std::collections::BTreeMap;

use bench::{Place, Script, noon, recorded};
use jarvis_agents::crew::{Answer, Order};
use jarvis_agents::limits::Spent;
use jarvis_agents::told::{report, report_of_check, speech};
use jarvis_agents::{Crew, roles};
use jarvis_base::pattern::Pattern;
use jarvis_base::settings::Settings;
use jarvis_core::words::delegation::specialist;
use serde_json::{Value, json};

/// Without what is another one each time.
fn plain(text: &str, root: &str) -> String {
    let mut text = text.replace(root, "<root>");
    for (rule, with) in [
        (r"task-[0-9a-f-]{36}", "<task>"),
        (r"\(\d+ s,", "(0 s,"),
        (r"\d{4}-\d\d-\d\dT[\d:.]+Z", "<when>"),
        (r"retrieved \d{4}-\d\d-\d\d \d\d:\d\d UTC", "retrieved <when>"),
        // The old one said "(task …).. Findings".
        (r"\)\.\. Findings", "). Findings"),
        (r#""src-[0-9a-f]{8}""#, r#""<source>""#),
    ] {
        text = Pattern::fixed(rule, "g").replace(&text, with);
    }
    text
}

fn tidy(value: &Value, root: &str) -> Value {
    round(&serde_json::from_str(&plain(&value.to_string(), root)).unwrap())
}

/// Numbers as they are recorded: six digits, and a whole one without a point.
fn round(value: &Value) -> Value {
    match value {
        Value::Number(n) => {
            let n = (n.as_f64().unwrap() * 1e6).round() / 1e6;
            if n.fract() == 0.0 { json!(n as i64) } else { json!(n) }
        }
        Value::Array(all) => all.iter().map(round).collect(),
        Value::Object(all) => all.iter().map(|(name, one)| (name.clone(), round(one))).collect(),
        other => other.clone(),
    }
}

fn sorted(all: impl IntoIterator<Item = Value>) -> Value {
    let mut all: Vec<Value> = all.into_iter().collect();
    all.sort_by_key(Value::to_string);
    Value::Array(all)
}

fn findings(answer: &Answer) -> Value {
    let title = |id: &String| {
        answer
            .sources
            .iter()
            .find(|one| one.id == *id)
            .map(|one| one.title.clone())
    };
    sorted(answer.findings.iter().map(|one| {
        json!({
            "text": one.text, "sure": one.confidence, "tags": one.tags,
            "from": one.source_ids.iter().map(title).collect::<Vec<_>>(),
        })
    }))
}

/// How the models were asked.
fn asks(script: &Script) -> Value {
    let asks = script.asks.lock().unwrap();
    sorted(asks.iter().map(|ask| {
        let system = ask.messages[0].content.text();
        let last = ask.messages.last().unwrap();
        let names: Vec<&Value> = ask.tools.iter().map(|tool| &tool["function"]["name"]).collect();
        let mut told = json!({
            "model": ask.model, "role": ask.agent, "category": ask.category, "most": ask.max_tokens, "tools": names,
            "system": system, "turns": ask.messages.len(),
            "last": {"role": last.role, "content": last.content.text()},
        });
        if let Some(role) = &ask.route_as {
            told["routeAs"] = role.clone().into();
        }
        told
    }))
}

async fn does(step: &Value) -> Value {
    let place = Place::new("delegated");
    let script = Script::new(place.registry(), step.clone());
    let mut settings = vec![
        ("JARVIS_AGENT_ARCHIVE", "0"),
        ("JARVIS_AGENT_MODEL", "agent-model"),
        ("JARVIS_FAST_MODEL", "fast-model"),
        ("JARVIS_LLM_PROVIDER", "gemini"),
    ];
    let more = step["env"].as_object().into_iter().flatten();
    settings.extend(more.map(|(name, value)| (name.as_str(), value.as_str().unwrap())));
    let crew = Crew::new(Settings::of(settings), script.clone(), &place.0, noon());
    crew.equip(script.clone());
    let say = step["say"].as_str().unwrap();
    let who = step["who"].as_str().unwrap_or_else(|| specialist(say));
    let budget = step["budget"].as_object().map(|set| {
        let of = |name: &str| set.get(name).map_or(u64::MAX, |n| n.as_u64().unwrap());
        Spent {
            llm_calls: of("llmCalls"),
            tool_calls: of("toolCalls"),
            tokens: of("tokens"),
        }
    });
    let order = Order {
        request: say.into(),
        specialist: who.into(),
        budget,
        ..Order::default()
    };
    let begun = crew.begin(order).unwrap();
    let root = begun.root.clone();
    let answer = begun.answer().await;
    let mut events: BTreeMap<&str, u64> = BTreeMap::new();
    for event in crew
        .recent(500)
        .iter()
        .filter(|event| event.kind != "AGENT_STATE_CHANGED")
    {
        *events.entry(event.kind).or_default() += 1;
    }
    let needs = crew.needs_check(&answer);
    let checked = if needs { crew.check(&answer, say).await } else { None };
    let mut shown = report(&answer);
    if needs {
        shown = format!("{shown}\n{}", report_of_check(checked.as_ref()));
    }
    let done = &answer.specialist;
    let mut data = done.data.clone();
    data.remove("taskDescription");
    let (tree, made, left) = crew
        .look(&root, |run| {
            let made = run
                .tasks
                .iter()
                .filter(|task| task.parent_agent_id.as_deref() == Some(who));
            let made = made.map(|task| {
                json!({
                    "name": run.name(&task.agent_id), "role": task.role, "status": task.status, "reason": task.reason,
                })
            });
            (run.tree(), made.collect::<Vec<_>>(), run.left_to_do())
        })
        .unwrap();
    let sources = answer.sources.iter().map(|one| {
        let url = (!one.url.is_empty()).then_some(&one.url);
        json!({"title": one.title, "url": url, "kind": one.kind, "quality": one.quality})
    });
    let conflicts = answer.conflicts.iter().map(|one| {
        let resolution = one.resolution.as_ref();
        json!({
            "subject": one.subject, "attribute": one.attribute, "status": one.status,
            "value": resolution.map(|one| &one.value), "reason": resolution.map(|one| &one.reason),
        })
    });
    let calls = script.calls.lock().unwrap().clone();
    tidy(
        &json!({
            "who": who, "status": answer.status, "answer": answer.answer, "confidence": answer.confidence,
            "limitations": answer.limitations, "next": answer.recommended_next_actions, "error": done.error,
            "usage": done.usage, "truncated": done.truncated, "data": data, "findings": findings(&answer),
            "sources": sorted(sources), "conflicts": conflicts.collect::<Vec<_>>(), "tree": tree, "made": made,
            "left": left, "calls": sorted(calls), "asks": asks(&script), "events": events, "report": shown,
            "speech": speech(&answer, checked.as_ref()),
            "checked": checked.map(|one| json!({"verdict": one.verdict, "checks": one.checks})),
        }),
        &root,
    )
}

/// The first place where two answers are not the same.
fn differs(at: &str, was: &Value, now: &Value) -> Option<String> {
    match (was, now) {
        (Value::Object(a), Value::Object(b)) => {
            let names = a.keys().chain(b.keys().filter(|name| !a.contains_key(*name)));
            names.into_iter().find_map(|name| {
                let (was, now) = (a.get(name).unwrap_or(&Value::Null), b.get(name).unwrap_or(&Value::Null));
                differs(&format!("{at}.{name}"), was, now)
            })
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            (0..a.len()).find_map(|i| differs(&format!("{at}[{i}]"), &a[i], &b[i]))
        }
        _ if was == now => None,
        _ => Some(format!("{at}\n    was {was}\n    now {now}")),
    }
}

/// The recording's own shape, where it keeps rules only once.
fn as_recorded(was: &Value, whole: &mut Vec<String>) -> Value {
    let mut was = tidy(was, "<root>");
    let is_whole = |system: &str| system.chars().count() != 200;
    let of = |ask: &Value| ask["system"].as_str().unwrap().to_owned();
    let new = was["asks"].as_array().into_iter().flatten().map(of);
    whole.extend(new.filter(|system| is_whole(system)));
    for ask in was["asks"].as_array_mut().into_iter().flatten() {
        let system = of(ask);
        if !is_whole(&system) {
            let known = whole.iter().find(|known| known.starts_with(&system));
            ask["system"] = known.expect("the rules were told before").clone().into();
        }
    }
    // Which source of the board it was, was never asked for.
    for name in ["ranked", "candidates"] {
        for one in was["data"][name].as_array_mut().into_iter().flatten() {
            one.as_object_mut().unwrap().remove("sourceId");
        }
    }
    let asks = was["asks"].as_array().cloned().unwrap_or_default();
    was["asks"] = sorted(asks);
    was["calls"] = sorted(was["calls"].as_array().cloned().unwrap_or_default());
    was["findings"] = sorted(was["findings"].as_array().cloned().unwrap_or_default());
    was["sources"] = sorted(was["sources"].as_array().cloned().unwrap_or_default());
    was
}

#[tokio::test]
async fn a_task_comes_to_the_same_as_before() {
    let mut rules = Vec::new();
    let only: Option<usize> = std::env::var("ONLY").ok().and_then(|n| n.parse().ok());
    let mut wrong = Vec::new();
    let all = recorded("delegated.jsonl");
    assert_eq!(all.len(), 70);
    for (n, (step, was)) in all.iter().enumerate() {
        let mut was = as_recorded(was, &mut rules);
        // On purpose: this one stopped at the limit of its steps, and the old brain
        // said that it had finished.
        if was["speech"]
            .as_str()
            .is_some_and(|said| said.contains("Stopped after the step limit"))
        {
            let report = was["report"].as_str().unwrap();
            assert!(report.contains("confidence 0.50"));
            was["report"] = report.replace("confidence 0.50", "confidence 0.30").into();
            was["confidence"] = json!(0.3);
            was["speech"] = "Sir, the Browser Agent stopped before it was done, because it reached the limit of its \
                             steps. What it has so far is in the console."
                .into();
        }
        if only.is_some_and(|only| only != n) {
            continue;
        }
        let now = does(step).await;
        if let Some(what) = differs("", &was, &now) {
            wrong.push(format!("{n} {}: {what}", step["say"]));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {}:\n{}",
        wrong.len(),
        all.len(),
        wrong
            .iter()
            .map(|one| one.chars().take(1_400).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert_eq!(roles::SPECIALISTS.len(), 7);
}
