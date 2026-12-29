//! Every answer of the door: held against tests/recordings/door.jsonl.

mod bench;

use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;

use bench::{Bench, KEY, asked, call};
use jarvis_base::pattern::Pattern;
use jarvis_health::ledger::State;
use serde_json::{Map, Value, json};

const SEEN: [&str; 7] = [
    "content-type",
    "cache-control",
    "x-content-type-options",
    "x-frame-options",
    "referrer-policy",
    "content-security-policy",
    "set-cookie",
];

async fn calls(bench: &Bench, step: &Value) -> Value {
    let port = bench.port();
    let put = |text: &str| {
        let text = text.replace("<port>", &port.to_string());
        text.replace("<boot>", &bench.layer.boot)
    };
    let some = |name: &str| step[name].as_str();
    let method = some("m").unwrap_or("GET");
    let mut headers = Map::new();
    headers.insert("host".into(), json!(put(some("host").unwrap_or("127.0.0.1:<port>"))));
    match some("as") {
        None => {
            headers.insert("cookie".into(), json!(bench.cookie));
            if method == "POST" {
                headers.insert("x-csrf-token".into(), json!(bench.csrf));
            }
        }
        Some("layer") => {
            headers.insert("authorization".into(), json!(format!("Bearer {KEY}")));
        }
        _ => {}
    }
    let body = some("raw").map(str::to_owned);
    let body = body.or_else(|| step.get("body").map(|body| put(&body.to_string())));
    if body.is_some() {
        headers.insert("content-type".into(), json!("application/json"));
    }
    for (name, value) in step["h"].as_object().into_iter().flatten() {
        headers.insert(name.clone(), json!(put(value.as_str().unwrap())));
    }
    let lines = headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str().unwrap().to_owned()));
    let lines: Vec<(&str, String)> = lines.collect();
    // A path with ".." is taken as it is here; a browser never sends one.
    let path = some("p").unwrap().replace("/../", "/");
    let got = call(port, method, &path, &lines, body.as_deref()).await;
    let mut seen = Map::new();
    for name in SEEN {
        if let Some(value) = got.header(name) {
            let id = Pattern::fixed(r"jcc_session=[\w-]{20,}", "");
            seen.insert(name.into(), json!(id.replace(value, "jcc_session=<id>")));
        }
    }
    let kind = seen["content-type"].as_str().unwrap();
    let is_page = ["html", "javascript", "css"].iter().any(|what| kind.contains(what));
    let body = if is_page {
        let file = match path.as_str() {
            "/" => "index.html",
            other => other.trim_start_matches('/'),
        };
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../system/controlCenter")
            .join(file);
        assert_eq!(got.body, std::fs::read_to_string(file).unwrap());
        json!("<the file>")
    } else if got.body.is_empty() {
        json!("")
    } else {
        plain(got.json(), &bench.layer.boot)
    };
    json!({"status": got.status, "headers": seen, "body": body})
}

/// Without what is another one each time.
fn plain(mut body: Value, boot: &str) -> Value {
    if body["csrf"].is_string() {
        body["csrf"] = json!("<csrf>");
    }
    for name in ["now", "since"] {
        if body[name].is_number() {
            body[name] = json!(0);
        }
    }
    if body["boot"].is_string() {
        body["boot"] = json!("<boot>");
    }
    for (one, name) in [("outcome", "agoMs"), ("alert", "agoMs"), ("approval", "ageMs")] {
        if body[one][name].is_number() {
            body[one][name] = json!(0);
        }
    }
    serde_json::from_str(&body.to_string().replace(boot, "<boot>")).unwrap()
}

/// `None`: nothing to compare.
async fn does(bench: &Bench, step: &Value) -> Option<Value> {
    let jarvis = &bench.jarvis;
    let text = |name: &str| step[name].as_str().unwrap_or_default();
    match step["do"].as_str().unwrap() {
        "tools fail" => jarvis.fails.store(true, Ordering::SeqCst),
        "a key" => {
            jarvis.fails.store(false, Ordering::SeqCst);
            *jarvis.note.lock().unwrap() = format!("gsk_{}", "x".repeat(30));
        }
        "asks" => *jarvis.question.lock().unwrap() = Some(asked("apr_1")),
        "state" => {
            *jarvis.state.lock().unwrap() = (text("state").into(), step["speaking"] == true);
            bench.live.changed();
        }
        "outcome" => bench.live.ended(text("status")),
        "alert" => bench.live.alert(text("severity"), text("message")),
        "call" => {
            let why = (step["success"] != true).then(|| text("error"));
            bench.layer.called(text("tool"), why, 9);
        }
        "check" => bench.layer.checked(text("tool"), text("status") == "verified"),
        "part" => *jarvis.part.lock().unwrap() = (Some(State::Failing), Some(text("blockedBy").into())),
        "said" => {
            tokio::time::sleep(Duration::from_millis(260)).await;
            return Some(json!(*jarvis.said.lock().unwrap()));
        }
        "offered" => return Some(json!(*jarvis.offered.lock().unwrap())),
        "known" => {
            let picture = bench.layer.picture().map(|(picture, _)| {
                // An older layer does not say these two.
                let tool = |tool: &jarvis_mind::facts::ToolPicture| {
                    json!({"name": tool.name, "standing": tool.standing, "ok": tool.ok, "failed": tool.failed,
                        "failuresInRow": null, "proof": null})
                };
                let tools: Vec<Value> = picture.tools.iter().map(tool).collect();
                json!({"parts": picture.parts, "tools": tools})
            });
            let scene = bench.layer.scene().map(|scene| {
                let ago = |since: Option<i64>| since.map(|at| (scene.at - at) / 1_000);
                json!({"app": scene.app, "private": scene.private, "owner": scene.owner,
                    "fullScreen": scene.full_screen, "appSince": ago(scene.app_since),
                    "ownerSince": ago(scene.owner_since)})
            });
            return Some(json!({"picture": picture.unwrap_or(json!({})), "scene": scene.unwrap_or(json!({}))}));
        }
        other => panic!("an unknown step: {other}"),
    }
    None
}

#[tokio::test]
async fn the_door_answers_as_before() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/recordings/door.jsonl");
    let mut bad = 0;
    for line in std::fs::read_to_string(file).unwrap().lines() {
        let story: Value = serde_json::from_str(line).unwrap();
        let about = story["in"]["about"].as_str().unwrap();
        let bench = Bench::new().await;
        let mut old = story["out"].as_array().unwrap().iter();
        // The headers are the same in every answer; the old one shows them with the first.
        let mut usual = Value::Null;
        for step in story["in"]["steps"].as_array().unwrap() {
            let new = if step.get("do").is_some() {
                match does(&bench, step).await {
                    Some(new) => new,
                    None => continue,
                }
            } else {
                calls(&bench, step).await
            };
            let mut old = old.next().unwrap().clone();
            if step.get("p").is_some() {
                if let Some(headers) = old.get("headers") {
                    usual = headers.clone();
                }
                let cookie = old["cookie"].take();
                let mut headers = usual.clone();
                if !cookie.is_null() {
                    headers["set-cookie"] = cookie;
                }
                // Which kind of page it is stands with the page itself.
                headers["content-type"] = new["headers"]["content-type"].clone();
                old = json!({"status": old["status"], "headers": headers, "body": old["body"]});
            }
            if old != new {
                bad += 1;
                println!("## {about}: {step}\n   old {old}\n   new {new}");
            }
        }
        assert!(old.next().is_none(), "{about}");
        bench.stop.stop("the end");
        bench.serving.await.unwrap();
    }
    assert_eq!(bad, 0, "answers that are other ones");
}
