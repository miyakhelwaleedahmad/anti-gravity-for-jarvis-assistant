//! Jev's yes and no: how sure it is, and that JARVIS never waits long for it or
//! asks it in vain.

mod server;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use jarvis_base::settings::Settings;
use jarvis_models::jev::{Jev, YesNo};
use jarvis_models::usage::Usage;
use serde_json::{Value, json};
use server::Server;

struct Bench {
    server: Arc<Server>,
    usage: Arc<Usage>,
    jev: Option<Jev>,
}

fn bench(name: &str, more: &[(&str, &str)]) -> Bench {
    let mut settings = vec![("JARVIS_JEV_ENABLED", "true"), ("JARVIS_JEV_API_KEY", "a-secret-key")];
    settings.extend(more);
    let settings = Settings::of(settings);
    let place = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("jev-{name}-{}", std::process::id()));
    let (server, usage) = (Arc::new(Server::default()), Arc::new(Usage::new(&place, &settings)));
    let jev = Jev::of(&settings, server.clone(), usage.clone());
    Bench { server, usage, jev }
}

fn question() -> YesNo {
    YesNo {
        state: json!({"evidence": "the key is gsk_abcdefghijklmnopqrstuvwxyz0123"}),
        instructions: "Is it so?",
        yes: "It is.",
        no: "It is not.",
    }
}

fn says(met: Value) -> Value {
    json!({"status": 200, "body": {"model": "typesafe/jev-1.13", "answers": {"met": met},
        "usage": {"input_tokens": 40, "output_tokens": 2}}})
}

impl Bench {
    async fn decide(&self) -> Result<Option<f64>, &'static str> {
        self.jev.as_ref().unwrap().decide(&question()).await
    }
}

#[test]
fn it_is_there_only_when_the_owner_wants_it() {
    assert!(bench("on", &[]).jev.is_some());
    assert!(bench("off", &[("JARVIS_JEV_ENABLED", "1")]).jev.is_none());
    // The owner's own model for reviews comes first.
    assert!(bench("own", &[("JARVIS_MODEL_REVIEW", "gemini:x")]).jev.is_none());
}

#[tokio::test]
async fn how_sure_it_is_and_what_it_was_sent() {
    let bench = bench("sure", &[]);
    bench.server.script(&json!([
        says(json!({"type": "noul", "noul": 0.9})),
        says(json!({"type": "refusal"}))
    ]));
    assert_eq!(bench.decide().await, Ok(Some(0.9)));
    assert_eq!(bench.decide().await, Ok(None));
    let sent = bench.server.sent();
    assert_eq!(sent[0].url, "https://openrouter.ai/api/alpha/decisions");
    assert_eq!(sent[0].header("Authorization"), Some("Bearer a-secret-key"));
    let body = sent[0].body.as_ref().unwrap();
    assert_eq!(
        (&body["model"], &body["provider"]),
        (&json!("typesafe/jev-1.13"), &json!({"zdr": true}))
    );
    assert_eq!(
        body["questions"]["met"]["criteria"],
        json!({"true": "It is.", "false": "It is not."})
    );
    assert_eq!(body["state"]["evidence"], "the key is [REDACTED:groq-key]");
    let noted = &bench.usage.latest(2)[0];
    assert!(noted.ok && noted.provider == "openrouter-decisions" && noted.prompt_tokens == Some(40));

    let kept = self::bench(
        "kept",
        &[
            ("JARVIS_JEV_ZDR", "false"),
            ("JARVIS_JEV_BASE_URL", "http://127.0.0.1:1/"),
        ],
    );
    kept.server.script(&json!([says(json!({"type": "noul", "noul": 0}))]));
    assert_eq!(kept.decide().await, Ok(Some(0.0)));
    let sent = kept.server.sent();
    assert_eq!(sent[0].url, "http://127.0.0.1:1/alpha/decisions");
    assert!(sent[0].body.as_ref().unwrap().get("provider").is_none());
}

#[tokio::test(start_paused = true)]
async fn what_is_no_answer_has_a_name() {
    let answers = |status: u64| json!({"status": status, "body": {"error": {"message": "no a-secret-key"}}});
    let mut wrong = says(json!({"type": "noul", "noul": 0.5}));
    wrong["body"]["usage"] = Value::Null;
    for (answer, word) in [
        (answers(400), "invalid_request"),
        (answers(413), "too_large"),
        (answers(500), "server"),
        (answers(503), "busy"),
        (answers(429), "rate_limit"),
        (json!({"broken": "no net"}), "network"),
        (json!({"after": 60_000, "status": 200, "body": {}}), "timeout"),
        (json!({"status": 200, "pieces": ["{"]}), "invalid_answer"),
        (says(json!({"type": "noul", "noul": 1.5})), "invalid_answer"),
        (says(json!({"type": "choice", "choice": "x"})), "invalid_answer"),
        (wrong, "invalid_answer"),
    ] {
        let bench = bench("bad", &[]);
        bench
            .server
            .script(&json!([answer, says(json!({"type": "noul", "noul": 1}))]));
        assert_eq!(bench.decide().await, Err(word));
        let noted = bench.usage.latest(1)[0].clone();
        assert!(
            !noted.ok && noted.error.as_ref().unwrap().starts_with(word),
            "{noted:?}"
        );
        assert!(!noted.error.unwrap().contains("a-secret-key"));
        // Next time it may work.
        assert_eq!(bench.decide().await, Ok(Some(1.0)), "{word}");
    }
}

#[tokio::test(start_paused = true)]
async fn it_is_not_asked_in_vain() {
    for (status, word) in [(401, "auth"), (402, "payment"), (404, "not_found")] {
        let bench = bench("vain", &[]);
        bench.server.script(&json!([{"status": status, "body": {}}]));
        assert_eq!(bench.decide().await, Err(word));
        assert_eq!(bench.decide().await, Err("paused"));
        assert_eq!(bench.server.sent().len(), 1);
    }
    // Too many requests, twice: a pause.
    let busy = bench("busy", &[]);
    busy.server
        .script(&json!([{"status": 429, "body": {}}, {"status": 429, "body": {}}]));
    assert_eq!(busy.decide().await, Err("rate_limit"));
    assert_eq!(busy.decide().await, Err("rate_limit"));
    assert_eq!(busy.decide().await, Err("breaker_open"));
    // The owner's limit for an hour.
    let few = bench("few", &[("JARVIS_JEV_MAX_CALLS_PER_HOUR", "2")]);
    let yes = says(json!({"type": "noul", "noul": 1}));
    few.server.script(&json!([yes, yes, yes]));
    assert_eq!(few.decide().await, Ok(Some(1.0)));
    tokio::time::advance(Duration::from_secs(1_800)).await;
    assert_eq!(few.decide().await, Ok(Some(1.0)));
    assert_eq!(few.decide().await, Err("limit"));
    tokio::time::advance(Duration::from_secs(1_800)).await;
    assert_eq!(few.decide().await, Ok(Some(1.0)));
    // Without a key nothing is sent.
    let keyless = bench("keyless", &[("JARVIS_JEV_API_KEY", "")]);
    assert_eq!(keyless.decide().await, Err("no_key"));
    assert!(keyless.server.sent().is_empty());
}
