//! What the recordings do not show: time, stopping, two questions at once,
//! streams that break, and models the owner chose. The servers are scripts and
//! the clock is moved by hand.

mod server;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use jarvis_base::settings::Settings;
use jarvis_models::Compatible;
use jarvis_models::fault::{Rule, Why};
use jarvis_models::providers::{Patience, Providers};
use jarvis_models::route::Category;
use jarvis_models::router::Router;
use jarvis_models::talk::{Content, Message, Provider, Request, Role};
use jarvis_models::usage::Record;
use jarvis_models::wire::Wire;
use serde_json::{Value, json};
use server::Server;
use tokio::time::Instant;

struct Pc {
    router: Router,
    server: Arc<Server>,
    data: PathBuf,
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

/// Gemini first, OpenRouter as the backup, and what a test adds.
fn pc(more: &[(&str, &str)]) -> Pc {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let data = std::env::temp_dir().join(format!("jarvis-behaviour-{}-{number}", std::process::id()));
    let mut all = vec![
        ("GEMINI_API_KEY", "gemini-key"),
        ("GEMINI_API_URL", "https://gemini/v1beta"),
        ("JARVIS_BRAIN_MODEL", "brain"),
        ("JARVIS_FAST_MODEL", "fast"),
        ("JARVIS_FALLBACK_BASE_URL", "https://router"),
        ("JARVIS_FALLBACK_API_KEY", "router-key"),
        ("JARVIS_FALLBACK_MODEL", "qwen"),
        ("ANTHROPIC_API_KEY", "claude-key"),
        ("ANTHROPIC_BASE_URL", "https://claude"),
    ];
    all.extend(more);
    let server = Arc::new(Server::default());
    let wire: Arc<dyn Wire> = server.clone();
    Pc {
        router: Router::new(Settings::of(all), &wire, &data),
        server,
        data,
    }
}

fn question(text: &str) -> Request {
    Request {
        messages: vec![Message::new(Role::User, text)],
        ..Request::default()
    }
}

fn plan(text: &str) -> Request {
    Request {
        category: Some(Category::Planning),
        ..question(text)
    }
}

fn says(text: &str) -> Value {
    json!({ "status": 200, "body": { "model": "m", "choices": [{ "finish_reason": "stop", "message": { "content": text } }], "usage": { "prompt_tokens": 1000, "completion_tokens": 100 } } })
}

fn busy(status: u16) -> Value {
    json!({ "status": status, "body": { "error": { "message": "no" } } })
}

fn pieces(texts: &[&str]) -> Vec<Value> {
    texts
        .iter()
        .map(|t| format!("data: {}\n\n", json!({ "choices": [{ "delta": { "content": t } }] })).into())
        .collect()
}

impl Pc {
    async fn ask(&self, script: Value, request: Request) -> Result<String, String> {
        self.server.script(&script);
        self.router
            .ask(request)
            .await
            .map(|r| r.content)
            .map_err(|f| f.to_string())
    }

    /// The words that were spoken, and how it ended.
    async fn hear(&self, script: Value, request: Request) -> (String, Result<(), String>) {
        self.server.script(&script);
        let mut heard = String::new();
        let done = self.router.stream(request, &mut |piece| heard.push_str(piece)).await;
        (heard, done.map_err(|f| f.to_string()))
    }

    /// Who was asked, with which model.
    fn asked(&self) -> Vec<String> {
        let one = |ask: server::Sent| {
            let host = ask
                .url
                .trim_start_matches("https://")
                .split('/')
                .next()
                .unwrap()
                .to_owned();
            match ask.body {
                Some(body) => format!("{host}:{}", body["model"].as_str().unwrap()),
                None => format!("{host}?"),
            }
        };
        self.server.sent().into_iter().map(one).collect()
    }

    fn last_record(&self) -> Record {
        self.router.usage.latest(1).remove(0)
    }
}

// ── Time ─────────────────────────────────────────────────────────────────────

#[tokio::test(start_paused = true)]
async fn a_slow_provider_is_left_for_the_backup_and_then_skipped() {
    let pc = pc(&[]);
    let slow = json!({ "after": 60_000 });
    let start = Instant::now();
    assert_eq!(
        pc.ask(json!([slow, says("backup")]), question("1")).await.unwrap(),
        "backup"
    );
    assert_eq!(start.elapsed(), Duration::from_secs(10), "one wait, not three");
    assert_eq!(pc.asked(), ["gemini:brain", "router:qwen"]);
    assert_eq!(
        pc.router.status.health().detail,
        "Gemini failed (timeout); answered by fallback provider (0s ago)"
    );

    let start = Instant::now();
    assert_eq!(pc.ask(json!([says("backup")]), question("2")).await.unwrap(), "backup");
    assert_eq!(
        (start.elapsed(), pc.asked()),
        (Duration::ZERO, vec!["router:qwen".into()])
    );

    tokio::time::advance(Duration::from_secs(181)).await;
    assert_eq!(pc.ask(json!([says("gemini")]), question("3")).await.unwrap(), "gemini");
    assert_eq!(pc.router.status.health().state, jarvis_models::status::State::Online);
}

#[tokio::test(start_paused = true)]
async fn without_a_backup_a_slow_provider_is_still_asked() {
    let pc = pc(&[
        ("JARVIS_FALLBACK_API_KEY", ""),
        ("JARVIS_FALLBACK_BASE_URL", "https://api.openai.com/v1"),
    ]);
    let slow = json!({ "after": 60_000 });
    let start = Instant::now();
    let said = pc.ask(json!([slow, slow, slow]), question("1")).await.unwrap_err();
    assert_eq!(
        said,
        "[LLM:gemini] All 3 attempts failed. Last error: LLM_TIMEOUT after 10000ms"
    );
    assert_eq!(
        start.elapsed(),
        Duration::from_secs(30),
        "nobody else can answer, so it is tried again"
    );
    pc.ask(json!([says("here")]), question("2")).await.unwrap();
}

/// The owner's PC, 2026-12-29: Gemini was slow once, the backup had no credit, and
/// JARVIS had no model for three minutes.
#[tokio::test(start_paused = true)]
async fn a_backup_that_refuses_leaves_the_slow_one_to_answer() {
    let pc = pc(&[]);
    let slow = json!({ "after": 60_000 });
    // It is not known yet that the backup has no credit.
    let start = Instant::now();
    assert!(pc.ask(json!([slow, busy(402)]), question("1")).await.is_err());
    assert_eq!(start.elapsed(), Duration::from_secs(10));
    pc.asked();
    // Now it is: nobody waits for it, and Gemini is asked although it was slow.
    assert_eq!(pc.ask(json!([says("here")]), question("2")).await.unwrap(), "here");
    assert_eq!(pc.asked(), ["gemini:brain"]);
    assert!(!pc.last_record().fallback_used);
    // There may be credit again after ten minutes.
    tokio::time::advance(Duration::from_secs(601)).await;
    assert_eq!(
        pc.ask(json!([slow, says("backup")]), question("3")).await.unwrap(),
        "backup"
    );
}

#[tokio::test(start_paused = true)]
async fn when_the_backup_fails_the_slow_one_is_asked_after_all() {
    let pc = pc(&[]);
    pc.ask(json!([{ "after": 60_000 }, says("backup")]), question("1"))
        .await
        .unwrap();
    pc.asked();
    assert_eq!(
        pc.ask(json!([busy(500), says("here")]), question("2")).await.unwrap(),
        "here"
    );
    assert_eq!(pc.asked(), ["router:qwen", "gemini:brain"]);
    let record = pc.last_record();
    assert!(record.provider == "gemini" && !record.fallback_used, "it is no backup");
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_stops_in_the_middle_is_too_slow() {
    let pc = pc(&[]);
    let half = json!({ "status": 200, "pieces": ["{\"choices\":", null] });
    assert_eq!(
        pc.ask(json!([half, says("backup")]), question("q")).await.unwrap(),
        "backup"
    );
}

#[tokio::test(start_paused = true)]
async fn the_backup_is_not_waited_for_for_ever() {
    let pc = pc(&[]);
    let said = pc
        .ask(json!([busy(401), { "after": 60_000 }]), question("q"))
        .await
        .unwrap_err();
    assert_eq!(said, "timeout of 10000ms exceeded");
    assert_eq!(
        pc.asked(),
        ["gemini:brain", "router:qwen"],
        "a refused key is not tried again"
    );
}

#[tokio::test(start_paused = true)]
async fn the_owners_time_limit_ends_a_kind_of_work() {
    let pc = pc(&[
        ("JARVIS_MODEL_PLANNING", "smart"),
        ("JARVIS_MODEL_PLANNING_TIMEOUT_MS", "2000"),
    ]);
    let start = Instant::now();
    assert_eq!(
        pc.ask(json!([{ "after": 9_000 }, says("backup")]), plan("q"))
            .await
            .unwrap(),
        "backup"
    );
    assert_eq!(start.elapsed(), Duration::from_secs(2));
    assert_eq!(
        pc.asked(),
        ["gemini:smart", "router:qwen"],
        "it is asked nothing more, with any model"
    );

    // The time for one kind of work holds for all providers together.
    pc.server
        .script(&json!([{ "after": 2_500, "status": 503 }, { "after": 1_000 }]));
    let fault = pc
        .router
        .ask_for(Category::Intent, question("yes or no?"))
        .await
        .unwrap_err();
    assert_eq!(
        (fault.rule, fault.message()),
        (Some(Rule::TimeLimit), "intent call timed out after 3000 ms")
    );
}

#[tokio::test(start_paused = true)]
async fn background_work_waits_for_the_owner() {
    let pc = pc(&[]);
    pc.router.turn.talk(true);
    let start = Instant::now();
    let background = Request {
        background: true,
        ..question("research")
    };
    assert_eq!(pc.ask(json!([says("a")]), question("the owner's")).await.unwrap(), "a");
    assert_eq!(start.elapsed(), Duration::ZERO);
    assert_eq!(pc.ask(json!([says("b")]), background).await.unwrap(), "b");
    assert_eq!(start.elapsed(), Duration::from_secs(20));

    // A provider the owner's talk does not use has a quota of its own.
    let pc = self::pc(&[("JARVIS_MODEL_PLANNING", "anthropic:opus")]);
    pc.router.turn.talk(true);
    let start = Instant::now();
    let background = Request {
        background: true,
        ..plan("research")
    };
    let known = json!({ "status": 200, "body": { "id": "opus" } });
    let answer = json!({ "status": 200, "body": { "content": [{ "type": "text", "text": "c" }] } });
    assert_eq!(pc.ask(json!([known, answer]), background).await.unwrap(), "c");
    assert_eq!(start.elapsed(), Duration::ZERO);
}

// ── Stopping, and two at once ────────────────────────────────────────────────

#[tokio::test(start_paused = true)]
async fn what_is_stopped_is_asked_of_nobody_else() {
    let pc = pc(&[]);
    pc.server.script(&json!([{ "after": 5_000 }, says("never")]));
    let request = question("q");
    let stop = request.stop.clone();
    let (reply, ()) = tokio::join!(pc.router.ask(request), async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        stop.stop("the owner said stop");
    });
    let fault = reply.unwrap_err();
    assert_eq!((fault.why, fault.message()), (Why::Aborted, "the owner said stop"));
    assert_eq!(pc.asked(), ["gemini:brain"]);
    assert_eq!(
        pc.router.status.health().state,
        jarvis_models::status::State::Unknown,
        "no failure of Gemini"
    );
}

#[tokio::test(start_paused = true)]
async fn the_same_question_twice_is_asked_once() {
    let pc = pc(&[]);
    let slow = json!([{ "after": 3_000, "status": 200, "body": says("one")["body"] }]);
    pc.server.script(&slow);
    let first = question("q");
    let stop = first.stop.clone();
    let (first, second, ()) = tokio::join!(pc.router.ask(first), pc.router.ask(question("q")), async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        stop.stop("the first one goes");
    });
    assert_eq!(first.unwrap_err().why, Why::Aborted);
    assert_eq!(second.unwrap().content, "one", "the other one still gets the answer");
    assert_eq!(pc.asked().len(), 1);

    assert_eq!(pc.ask(json!([]), question("q")).await.unwrap(), "one");
    assert!(pc.asked().is_empty(), "within a minute it is remembered");
    let longer = Request {
        max_tokens: Some(50),
        ..question("q")
    };
    assert_eq!(
        pc.ask(json!([says("short")]), longer).await.unwrap(),
        "short",
        "another length is another question"
    );
    tokio::time::advance(Duration::from_secs(61)).await;
    assert_eq!(pc.ask(json!([says("two")]), question("q")).await.unwrap(), "two");
}

#[tokio::test(start_paused = true)]
async fn one_that_gives_up_early_is_not_shared_with_one_that_does_not() {
    let settings = Settings::of([("GEMINI_API_KEY", "k")]);
    let server = Arc::new(Server::default());
    let gemini = Compatible::new(Providers::of(&settings), Patience::of(&settings), server.clone());
    server.script(&json!([{ "after": 60_000 }, { "after": 60_000 }, says("second try")]));
    let early = Request {
        backup_follows: true,
        ..question("q")
    };
    let (early, patient) = tokio::join!(gemini.ask(early), gemini.ask(question("q")));
    assert_eq!(early.unwrap_err().why, Why::Timeout);
    assert_eq!(patient.unwrap().content, "second try");
}

// ── Too many requests ────────────────────────────────────────────────────────

#[tokio::test(start_paused = true)]
async fn no_quota_means_the_fast_model_until_there_is_some() {
    let pc = pc(&[]);
    let long = "Quota exceeded for metric: requests per day, limit: 20\nPlease retry in 1h2m3.5s. * more";
    let none = json!({ "status": 429, "body": [{ "error": { "message": long } }] });
    assert_eq!(
        pc.ask(json!([none, says("fast")]), question("1")).await.unwrap(),
        "fast"
    );
    assert_eq!(pc.asked(), ["gemini:brain", "gemini:fast"]);
    tokio::time::advance(Duration::from_secs(3_700)).await;
    assert_eq!(pc.ask(json!([says("fast")]), question("2")).await.unwrap(), "fast");
    assert_eq!(pc.asked(), ["gemini:fast"], "for an hour nobody tries the other");
    tokio::time::advance(Duration::from_secs(30)).await;
    pc.ask(json!([says("brain")]), question("3")).await.unwrap();
    assert_eq!(pc.asked(), ["gemini:brain"]);

    // Twice in a row: nobody asks for a minute, and the backup answers.
    pc.ask(json!([busy(429), busy(429), says("backup")]), question("4"))
        .await
        .unwrap();
    assert_eq!(pc.asked(), ["gemini:brain", "gemini:fast", "router:qwen"]);
    pc.ask(json!([says("backup")]), question("5")).await.unwrap();
    assert_eq!(pc.asked(), ["router:qwen"]);
    tokio::time::advance(Duration::from_secs(61)).await;
    pc.ask(json!([says("brain")]), question("6")).await.unwrap();
    assert_eq!(pc.asked(), ["gemini:brain"]);
}

// ── In pieces ────────────────────────────────────────────────────────────────

#[tokio::test(start_paused = true)]
async fn a_reply_comes_in_pieces_with_its_counts() {
    let pc = pc(&[("JARVIS_MODEL_PRICES", r#"{"brain":{"input":4,"output":20}}"#)]);
    let mut all = pieces(&["Good ", "morning, sir."]);
    all.push(
        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":1000,\"completion_tokens\":50}}\ndata: [DONE]\n".into(),
    );
    let request = Request {
        model: Some("brain".into()),
        category: Some(Category::Conversation),
        trace: Some("t1".into()),
        ..question("hello")
    };
    let (heard, done) = pc.hear(json!([{ "pieces": all }]), request).await;
    assert_eq!((heard.as_str(), done), ("Good morning, sir.", Ok(())));
    let sent = pc.server.sent();
    assert_eq!(sent[0].body.as_ref().unwrap()["stream_options"]["include_usage"], true);
    let record = pc.last_record();
    assert_eq!((record.prompt_tokens, record.completion_tokens), (Some(1000), Some(50)));
    assert_eq!(
        (record.estimated_cost_usd, record.streamed, record.ok),
        (Some(0.005), true, true)
    );
    assert_eq!(
        (record.category.as_str(), record.correlation_id.as_deref()),
        ("conversation", Some("t1"))
    );
}

#[tokio::test(start_paused = true)]
async fn a_stream_that_breaks_is_begun_again_only_before_the_first_word() {
    let pc = pc(&[]);
    let mut silent = pieces(&["Half a"]);
    silent.push(Value::Null);
    let (heard, done) = pc.hear(json!([{ "pieces": silent }]), question("1")).await;
    assert_eq!(heard, "Half a");
    assert_eq!(done.unwrap_err(), "the stream sent nothing for 60000 ms");
    assert_eq!(pc.asked().len(), 1, "what was spoken is not begun again");
    tokio::time::advance(Duration::from_secs(181)).await;

    let (heard, _) = pc
        .hear(json!([busy(401), busy(401), says("the backup")]), question("2"))
        .await;
    assert_eq!(heard, "the backup");
    assert_eq!(pc.asked(), ["gemini:brain", "gemini:brain", "router:qwen"]);

    // A server that does not know the counts is asked without them.
    let refused = json!({ "status": 400, "body": { "error": { "message": "unknown field stream_options" } } });
    let (heard, _) = pc
        .hear(json!([refused, { "pieces": pieces(&["ok"]) }]), question("3"))
        .await;
    assert_eq!(heard, "ok");
    let options = |ask: &server::Sent| ask.body.as_ref().unwrap().get("stream_options").is_some();
    assert_eq!(pc.server.sent().iter().map(options).collect::<Vec<_>>(), [true, false]);
}

#[tokio::test(start_paused = true)]
async fn silence_ends_a_route_with_a_limit_of_its_own() {
    let settings = [
        ("JARVIS_MODEL_CONVERSATION", "anthropic:opus"),
        ("JARVIS_MODEL_CONVERSATION_TIMEOUT_MS", "4000"),
    ];
    let pc = pc(&settings);
    let talk = Request {
        category: Some(Category::Conversation),
        ..question("hello")
    };
    let known = json!({ "status": 200, "body": { "id": "opus-20270101" } });
    let start = Instant::now();
    let (heard, done) = pc
        .hear(
            json!([known, { "pieces": [null] }, { "pieces": pieces(&["Gemini"]) }]),
            talk,
        )
        .await;
    assert_eq!((heard.as_str(), done), ("Gemini", Ok(())));
    assert_eq!(start.elapsed(), Duration::from_secs(4));
    assert_eq!(pc.asked(), ["claude?", "claude:opus", "gemini:brain"]);
    let health = pc.router.status.health().detail;
    assert_eq!(health, "Claude failed; answered by Gemini (0s ago)");
}

// ── Models the owner chose ───────────────────────────────────────────────────

#[tokio::test(start_paused = true)]
async fn a_strict_route_is_answered_by_its_model_or_by_nobody() {
    let pc = pc(&[
        ("JARVIS_MODEL_CODING", "anthropic:opus"),
        ("JARVIS_MODEL_REVIEW", "smart"),
    ]);
    let known = json!({ "status": 200, "body": { "id": "opus-20270101" } });
    let answer = |model: &str| json!({ "status": 200, "body": { "model": model, "stop_reason": "end_turn", "content": [{ "type": "text", "text": "code" }] } });
    let code = |text: &str| Request {
        category: Some(Category::Coding),
        ..question(text)
    };
    // Under its full name, too.
    assert_eq!(
        pc.ask(json!([known, answer("opus-20270101")]), code("1"))
            .await
            .unwrap(),
        "code"
    );
    let sent = pc.server.sent();
    assert!(sent[1].header("anthropic-beta").is_none() && sent[1].body.as_ref().unwrap().get("fallbacks").is_none());

    let said = pc.ask(json!([answer("haiku")]), code("2")).await.unwrap_err();
    assert_eq!(
        said,
        "JARVIS_MODEL_CODING (anthropic, model opus) failed; this route is strict, so no other model answered: model \
         identity not confirmed: anthropic answered with haiku, not opus"
    );
    pc.server.script(&json!([busy(400), says("never")]));
    let fault = pc.router.ask(code("3")).await.unwrap_err();
    assert_eq!(
        (fault.rule, fault.status, fault.why),
        (Some(Rule::Strict), Some(400), Why::BadRequest)
    );

    // A name without a provider is the first provider's, and exact: no fast model.
    pc.server.sent();
    let review = Request {
        category: Some(Category::Review),
        ..question("is it right?")
    };
    pc.ask(json!([busy(429), says("never")]), review.clone())
        .await
        .unwrap_err();
    assert_eq!(pc.asked(), ["gemini:smart"]);
    // It is not spoken in pieces: first it must be certain who wrote it.
    let mut good = says("yes");
    good["body"]["model"] = "models/Smart".into();
    let (heard, done) = pc.hear(json!([good]), review).await;
    assert_eq!((heard.as_str(), done), ("yes", Ok(())));
}

#[tokio::test(start_paused = true)]
async fn another_route_falls_back_and_nobody_is_asked_twice() {
    let pc = pc(&[("JARVIS_MODEL_PLANNING", "gemini:smart")]);
    // The model is the matter: the same provider may answer with its usual one.
    assert_eq!(
        pc.ask(json!([busy(404), says("usual")]), plan("1")).await.unwrap(),
        "usual"
    );
    assert_eq!(pc.asked(), ["gemini:smart", "gemini:brain"]);
    // The provider is the matter: it is not asked again.
    assert_eq!(
        pc.ask(json!([busy(401), says("backup")]), plan("2")).await.unwrap(),
        "backup"
    );
    assert_eq!(pc.asked(), ["gemini:smart", "router:qwen"]);
    let record = pc.last_record();
    assert!(record.fallback_used && record.provider == "openai");
    let said = pc.ask(json!([busy(401), busy(402)]), plan("3")).await.unwrap_err();
    assert_eq!(
        said,
        "JARVIS_MODEL_PLANNING: every eligible provider failed (gemini:smart, openai); last error: Request failed with \
         status code 402"
    );

    let helper = Request {
        agent: Some("test_runner_worker".into()),
        route_as: Some("coding_agent".into()),
        ..plan("4")
    };
    let pc = self::pc(&[("JARVIS_MODEL_AGENT_CODING_AGENT", "gemini:smart")]);
    let said = pc.ask(json!([says("x")]), helper).await.unwrap_err();
    assert!(
        said.contains("JARVIS_MODEL_AGENT_CODING_AGENT") && said.contains("answered with m, not smart"),
        "{said}"
    );
}

#[tokio::test(start_paused = true)]
async fn claude_first_and_gemini_after_it() {
    let pc = pc(&[
        ("JARVIS_LLM_PROVIDER", "anthropic"),
        ("JARVIS_ANTHROPIC_BRAIN_MODEL", "claude-big"),
        ("JARVIS_ANTHROPIC_FAST_MODEL", "claude-small"),
        ("JARVIS_FALLBACK_API_KEY", ""),
        ("JARVIS_FALLBACK_BASE_URL", "https://api.openai.com/v1"),
    ]);
    let known = json!({ "status": 200, "body": { "id": "claude-small" } });
    let asks = Request {
        model: Some("fast".into()),
        ..question("q")
    };
    // Overloaded: tried again as Claude's library does, then Gemini with its own model.
    let start = Instant::now();
    let script = json!([known, busy(529), { "status": 503, "wait": 7, "body": {} }, busy(529), says("gemini")]);
    assert_eq!(pc.ask(script, asks.clone()).await.unwrap(), "gemini");
    assert_eq!(start.elapsed(), Duration::from_millis(7_500));
    assert_eq!(
        pc.asked(),
        [
            "claude?",
            "claude:claude-small",
            "claude:claude-small",
            "claude:claude-small",
            "gemini:fast"
        ]
    );
    let start = Instant::now();
    let script = json!([busy(529), busy(529), busy(529), says("gemini")]);
    pc.ask(
        script,
        Request {
            max_tokens: Some(8),
            ..asks.clone()
        },
    )
    .await
    .unwrap();
    assert_eq!((start.elapsed(), pc.asked().len()), (Duration::from_millis(1_500), 4));
    // The server says that trying again is useless.
    pc.ask(
        json!([{ "status": 500, "again": false, "body": {} }, says("gemini 2")]),
        Request {
            max_tokens: Some(9),
            ..asks
        },
    )
    .await
    .unwrap();
    assert_eq!(pc.asked(), ["claude:claude-small", "gemini:fast"]);
}

#[tokio::test(start_paused = true)]
async fn claude_speaks_in_pieces_and_may_decline() {
    let pc = pc(&[("JARVIS_MODEL_CONVERSATION", "anthropic:opus")]);
    let talk = |text: &str| Request {
        category: Some(Category::Conversation),
        ..question(text)
    };
    let event = |value: Value| Value::from(format!("event: x\ndata: {value}\n\n"));
    let start = event(json!({ "type": "message_start", "message": { "usage": { "input_tokens": 11 } } }));
    let word =
        |text: &str| event(json!({ "type": "content_block_delta", "delta": { "type": "text_delta", "text": text } }));
    let end = |why: &str| {
        event(
            json!({ "type": "message_delta", "delta": { "stop_reason": why, "stop_details": { "category": "cyber" } }, "usage": { "output_tokens": 5 } }),
        )
    };
    let known = json!({ "status": 200, "body": { "id": "opus" } });
    let script = json!([known, { "pieces": [start, word("Hello"), word(", sir."), end("end_turn"), event(json!({ "type": "message_stop" }))] }]);
    let (heard, done) = pc.hear(script, talk("1")).await;
    assert_eq!((heard.as_str(), done), ("Hello, sir.", Ok(())));
    let record = pc.last_record();
    assert_eq!((record.prompt_tokens, record.completion_tokens), (Some(11), Some(5)));

    let script = json!([{ "pieces": [start, end("refusal")] }, { "pieces": pieces(&["Gemini says it"]) }]);
    let (heard, done) = pc.hear(script, talk("2")).await;
    assert_eq!((heard.as_str(), done), ("Gemini says it", Ok(())));

    // After some words nothing is begun again, whether it declines or breaks off.
    let (heard, done) = pc
        .hear(json!([{ "pieces": [start, word("I can"), end("refusal")] }]), talk("3"))
        .await;
    assert_eq!((heard.as_str(), done), ("I can", Ok(())));
    pc.server.sent();
    let (heard, done) = pc
        .hear(
            json!([{ "pieces": [start, word("I can"), null] }, says("never")]),
            talk("4"),
        )
        .await;
    assert_eq!((heard.as_str(), done.is_err(), pc.asked().len()), ("I can", true, 1));
}

// ── What is sent, and what is kept ───────────────────────────────────────────

#[tokio::test(start_paused = true)]
async fn no_key_leaves_in_a_question_and_none_is_written_down() {
    let pc = pc(&[]);
    let key = format!("sk-{}", "aB3".repeat(16));
    let mut request = question(&format!("my key is {key}"));
    let mut parts = Message::new(Role::User, "");
    parts.content = Content::Parts(vec![json!({ "type": "text", "text": format!("again {key}") })]);
    request.messages.push(parts);
    let error = json!({ "status": 400, "body": { "error": { "message": format!("bad {key}") } } });
    pc.ask(json!([error, error]), request).await.unwrap_err();
    for sent in pc.server.sent() {
        assert!(!sent.body.unwrap().to_string().contains(&key));
    }
    let written = std::fs::read_to_string(pc.data.join("usage/model_usage.jsonl")).unwrap();
    assert!(!written.contains(&key) && !written.contains("my key is") && written.lines().count() == 2);
}

#[tokio::test(start_paused = true)]
async fn a_part_nobody_can_send_is_refused_and_not_left_out() {
    let pc = pc(&[]);
    let mut request = question("");
    request.messages[0].content = Content::Parts(vec![json!({ "type": "document" }), json!({ "text": "x" })]);
    let said = pc.ask(json!([]), request).await.unwrap_err();
    assert_eq!(
        said,
        "Provider \"openai\" cannot take this request: its adapter sends no \"document\", \"(untyped)\" part."
    );
    assert!(pc.asked().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_records_outlive_a_restart() {
    let pc = pc(&[]);
    pc.ask(json!([says("a")]), plan("1")).await.unwrap();
    pc.ask(json!([busy(401), busy(401)]), question("2")).await.unwrap_err();
    let file = pc.data.join("usage/model_usage.jsonl");
    let mut text = std::fs::read_to_string(&file).unwrap();
    text.push_str("{\"torn\n");
    std::fs::write(&file, text).unwrap();
    let wire: Arc<dyn Wire> = pc.server.clone();
    let again = Router::new(Settings::of([("GEMINI_API_KEY", "k")]), &wire, &pc.data);
    let sums = again.usage.summary();
    assert_eq!(
        (
            sums["planning"].calls,
            sums["planning"].prompt_tokens,
            sums["planning"].unknown_token_calls
        ),
        (1, 1000, 0)
    );
    assert_eq!((sums["unspecified"].calls, sums["unspecified"].failed), (2, 2));

    // Two megabytes, then a new file; ten old ones stay.
    for n in 0..11 {
        std::fs::write(pc.data.join(format!("usage/model_usage-{n:013}-0000.jsonl")), "").unwrap();
    }
    std::fs::write(&file, format!("{}\n", "x".repeat(2 * 1024 * 1024 + 1))).unwrap();
    again.usage.note(Record {
        provider: "gemini".into(),
        model: "m".into(),
        at: "now".into(),
        ..Record::default()
    });
    assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), 1);
    assert_eq!(std::fs::read_dir(pc.data.join("usage")).unwrap().count(), 11);

    let off = Router::new(Settings::of([("JARVIS_USAGE_LEDGER", "off")]), &wire, &pc.data);
    assert!(off.usage.latest(9).is_empty());
}
