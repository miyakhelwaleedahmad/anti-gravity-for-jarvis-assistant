//! The door for the phone, called as Tailscale calls it: every lock on its own.

mod bench;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use bench::{Got, Jarvis, NOON, asked, call};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_door::live::Live;
use jarvis_door::phone::{CODE_HOLDS, PhoneDoor, Phones, signed};
use jarvis_health::Time;
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _};
use serde_json::{Value, json};

const HOST: &str = "home-pc.example.ts.net";

struct Pc {
    jarvis: Arc<Jarvis>,
    phones: Arc<Phones>,
    door: Arc<PhoneDoor>,
    data: PathBuf,
    now: Time,
    _stop: Stop,
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

async fn pc_with(settings: &[(&str, &str)]) -> Pc {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let count = COUNT.fetch_add(1, Ordering::SeqCst);
    let data = std::env::temp_dir().join(format!("jarvis-phone-{}-{count}", std::process::id()));
    let jarvis = Arc::new(Jarvis::default());
    jarvis.clock.store(NOON, Ordering::SeqCst);
    *jarvis.state.lock().unwrap() = ("IDLE".into(), false);
    let at = jarvis.clone();
    let now: Time = Arc::new(move || at.clock.load(Ordering::SeqCst));
    let live = Arc::new(Live::new(jarvis.clone(), now.clone()));
    let phones = Arc::new(Phones::open(&data, now.clone()).unwrap());
    let stop = Stop::new();
    let settings = Settings::of(settings.iter().copied());
    let door = PhoneDoor::open(0, jarvis.clone(), live, phones.clone(), now.clone(), &settings, &stop);
    let (door, _) = door.await.unwrap();
    Pc {
        jarvis,
        phones,
        door,
        data,
        now,
        _stop: stop,
    }
}

async fn pc() -> Pc {
    pc_with(&[("JARVIS_PHONE", "on")]).await
}

/// What Tailscale adds.
fn through_tailscale() -> Vec<(&'static str, String)> {
    vec![
        ("host", HOST.into()),
        ("x-forwarded-proto", "https".into()),
        ("tailscale-user-login", "owner@example.com".into()),
        ("content-type", "application/json".into()),
        ("origin", format!("https://{HOST}")),
    ]
}

fn with(mut headers: Vec<(&'static str, String)>, name: &'static str, value: &str) -> Vec<(&'static str, String)> {
    headers.retain(|(known, _)| *known != name);
    if !value.is_empty() {
        headers.push((name, value.into()));
    }
    headers
}

struct Phone {
    id: String,
    key: EcdsaKeyPair,
}

fn new_key() -> EcdsaKeyPair {
    let (kind, chance) = (&ECDSA_P256_SHA256_FIXED_SIGNING, SystemRandom::new());
    let made = EcdsaKeyPair::generate_pkcs8(kind, &chance).unwrap();
    EcdsaKeyPair::from_pkcs8(kind, made.as_ref(), &chance).unwrap()
}

impl Pc {
    async fn post(&self, path: &str, headers: &[(&str, String)], body: &Value) -> Got {
        call(self.door.port(), "POST", path, headers, Some(&body.to_string())).await
    }

    async fn pair_with(&self, code: &str, key: &EcdsaKeyPair) -> Got {
        let key = STANDARD.encode(key.public_key().as_ref());
        let body = json!({"code": code, "name": "My phone", "key": key});
        self.post("/api/pair", &through_tailscale(), &body).await
    }

    async fn pair(&self) -> Phone {
        let key = new_key();
        let got = self.pair_with(&self.phones.code(), &key).await;
        assert_eq!(got.status, 200, "{got:?}");
        let id = got.json()["id"].as_str().unwrap().to_owned();
        Phone { id, key }
    }

    fn at(&self) -> u64 {
        u64::try_from((self.now)()).unwrap()
    }
}

impl Phone {
    fn signs(&self, path: &str, sent_at: u64, once: &str, body: &Value) -> Vec<(&'static str, String)> {
        let words = signed(HOST, path, sent_at, once, body.to_string().as_bytes());
        let signature = self.key.sign(&SystemRandom::new(), words.as_bytes()).unwrap();
        let mut headers = through_tailscale();
        headers.extend([
            ("x-phone", self.id.clone()),
            ("x-sent", sent_at.to_string()),
            ("x-once", once.to_owned()),
            ("x-signature", STANDARD.encode(signature.as_ref())),
        ]);
        headers
    }

    async fn asks(&self, pc: &Pc, path: &str, once: &str, body: Value) -> Got {
        pc.post(path, &self.signs(path, pc.at(), once, &body), &body).await
    }
}

/// Another one each time, and long enough.
fn once() -> String {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    format!("{:032}", COUNT.fetch_add(1, Ordering::SeqCst))
}

#[tokio::test]
async fn a_paired_phone_sees_and_stops_and_nothing_else() {
    let pc = pc().await;
    let phone = pc.pair().await;
    *pc.jarvis.question.lock().unwrap() = Some(asked("apr_1"));
    let state = phone.asks(&pc, "/api/state", &once(), json!({})).await;
    assert_eq!((state.status, state.json()["state"].clone()), (200, json!("IDLE")));
    assert_eq!(state.json()["approval"]["action"], "files.delete");

    let talk = phone.asks(&pc, "/api/talk", &once(), json!({})).await.json();
    let lines = talk["messages"].as_array().unwrap();
    assert_eq!((lines.len(), lines[39]["id"].clone()), (40, json!("m49")));
    assert!(lines[39]["text"].as_str().unwrap().chars().count() == 2_001 && !talk.to_string().contains("xxx"));
    let again = phone.asks(&pc, "/api/talk", &once(), json!({"last": "m49"})).await;
    assert_eq!(again.json(), json!({"same": true}));

    let goals = phone.asks(&pc, "/api/goals", &once(), json!({})).await.json();
    assert_eq!(goals["goals"].as_array().unwrap().len(), 20);
    assert!(goals["goals"][0]["title"] == "a goal" && goals["goals"][0].get("tasks").is_none());

    assert_eq!(phone.asks(&pc, "/api/stop", &once(), json!({})).await.status, 202);
    assert_eq!(*pc.jarvis.said.lock().unwrap(), ["stop"]);

    // No other address leads anywhere, however well it is signed.
    for path in [
        "/api/message",
        "/api/action",
        "/api/shutdown",
        "/api/login",
        "/api/view",
        "/api/status",
        "/api/approve",
        "/api/mind/facts",
        "/api/stop/",
        "/",
    ] {
        let got = phone
            .asks(&pc, path, &once(), json!({"text": "delete it", "sure": true}))
            .await;
        assert_eq!(got.status, 404, "{path}");
    }
    assert_eq!(pc.jarvis.said.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn an_order_that_is_not_the_phones_own_does_nothing() {
    let pc = pc().await;
    let (phone, body, path) = (pc.pair().await, json!({}), "/api/stop");
    let good = |once: &str| phone.signs(path, pc.at(), once, &body);
    let id = once();
    assert_eq!(pc.post(path, &good(&id), &body).await.status, 202);
    let before = pc.jarvis.said.lock().unwrap().len();

    let stranger = Phone {
        id: phone.id.clone(),
        key: new_key(),
    };
    let unknown = Phone {
        id: "nobody".into(),
        key: new_key(),
    };
    let mut bad = vec![
        ("the same once more", good(&id)),
        ("another key", stranger.signs(path, pc.at(), &once(), &body)),
        ("never paired", unknown.signs(path, pc.at(), &once(), &body)),
        (
            "signed for another address",
            phone.signs("/api/state", pc.at(), &once(), &body),
        ),
        ("another body", phone.signs(path, pc.at(), &once(), &json!({"a": 1}))),
        ("too old", phone.signs(path, pc.at() - 61_000, &once(), &body)),
        ("from the future", phone.signs(path, pc.at() + 61_000, &once(), &body)),
        (
            "an owner's name that is another",
            with(good(&once()), "tailscale-user-login", "guest@example.com"),
        ),
        ("a number that is too short", phone.signs(path, pc.at(), "1", &body)),
        ("no number", phone.signs(path, pc.at(), "", &body)),
    ];
    for name in ["x-phone", "x-sent", "x-once", "x-signature"] {
        bad.push((name, with(good(&once()), name, "")));
    }
    for (what, headers) in bad {
        let got = pc.post(path, &headers, &body).await;
        assert_eq!(got.status, 401, "{what}: {got:?}");
        assert!(got.json()["now"].is_u64(), "the phone can set its clock");
        let is_known = !["never paired", "an owner's name that is another", "x-phone"].contains(&what);
        assert_eq!(got.json()["known"], is_known, "{what}");
    }
    assert_eq!(pc.jarvis.said.lock().unwrap().len(), before);
}

#[tokio::test]
async fn only_the_owners_own_network_gets_in() {
    let pc = pc().await;
    let (phone, path) = (pc.pair().await, "/api/stop");
    let good = || phone.signs(path, pc.at(), &once(), &json!({}));
    let port = pc.door.port();
    for (what, status, headers) in [
        (
            "a program on this PC",
            421,
            with(good(), "host", &format!("127.0.0.1:{port}")),
        ),
        (
            "a site with a name of its own",
            421,
            with(good(), "host", "evil.example.com"),
        ),
        ("a name that only looks so", 421, with(good(), "host", ".ts.net")),
        ("no safe line", 421, with(good(), "x-forwarded-proto", "http")),
        ("no owner", 403, with(good(), "tailscale-user-login", "")),
        ("from Funnel", 403, with(good(), "tailscale-funnel-request", "?1")),
        ("another site", 403, with(good(), "origin", "https://evil.example.com")),
        ("no JSON", 415, with(good(), "content-type", "text/plain")),
    ] {
        assert_eq!(pc.post(path, &headers, &json!({})).await.status, status, "{what}");
        if status != 415 && what != "another site" {
            // Not even the page.
            assert_eq!(call(port, "GET", "/", &headers, None).await.status, status, "{what}");
        }
    }
    let large = json!({"a": "x".repeat(20_000)});
    assert!([413, 400].contains(&pc.post(path, &good(), &large).await.status));
    assert!(pc.jarvis.said.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_code_opens_once_for_two_minutes_and_not_by_trying() {
    let pc = pc().await;
    let try_code = async |code: String| pc.pair_with(&code, &new_key()).await.status;
    let wrong = |code: &str| {
        if code == "000000" {
            "000001".to_owned()
        } else {
            "000000".to_owned()
        }
    };
    assert_eq!(try_code("000000".into()).await, 403, "nobody asked for a code");
    let code = pc.phones.code();
    assert!(code.len() == 6 && code.chars().all(|sign| sign.is_ascii_digit()));
    assert_eq!(try_code(code.clone()).await, 200);
    assert_eq!(try_code(code).await, 403, "a second time");
    let old = pc.phones.code();
    pc.jarvis.clock.fetch_add(CODE_HOLDS + 1, Ordering::SeqCst);
    assert_eq!(try_code(old).await, 403, "too late");
    let (first, second) = (pc.phones.code(), pc.phones.code());
    if first != second {
        assert_eq!(try_code(first).await, 403, "the one before");
    }
    let guessed = pc.phones.code();
    for _ in 0..5 {
        assert_eq!(try_code(wrong(&guessed)).await, 403);
    }
    assert_eq!(try_code(guessed).await, 403, "after five wrong ones");
    let bad = json!({"code": pc.phones.code(), "name": "x", "key": "AAAA"});
    assert_eq!(pc.post("/api/pair", &through_tailscale(), &bad).await.status, 400);
    assert_eq!(pc.phones.names(), ["My phone"]);
}

#[tokio::test]
async fn a_forgotten_phone_is_locked_out_and_a_known_one_stays_known() {
    let pc = pc().await;
    let (one, two) = (pc.pair().await, pc.pair().await);
    // After a new start the same phones are there. Neither a key nor a name of the owner is in the file.
    let again = Phones::open(&pc.data, pc.now.clone()).unwrap();
    assert_eq!(again.names().len(), 2);
    let file = std::fs::read_to_string(pc.data.join("security/phones.json")).unwrap();
    assert!(!file.contains("example.com"), "{file}");
    for phone in [&one, &two] {
        assert_eq!(phone.asks(&pc, "/api/state", &once(), json!({})).await.status, 200);
    }
    let waits = pc.phones.code();
    assert_eq!(pc.phones.forget().unwrap(), 2);
    for phone in [&one, &two] {
        let got = phone.asks(&pc, "/api/stop", &once(), json!({})).await;
        assert_eq!((got.status, got.json()["known"].clone()), (401, json!(false)));
    }
    assert_eq!(pc.pair_with(&waits, &new_key()).await.status, 403);
    assert!(Phones::open(&pc.data, pc.now.clone()).unwrap().names().is_empty());
    assert!(pc.jarvis.said.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_file_that_is_damaged_is_not_touched() {
    let pc = pc().await;
    pc.pair().await;
    let file = pc.data.join("security/phones.json");
    std::fs::write(&file, "[{").unwrap();
    assert!(Phones::open(&pc.data, pc.now.clone()).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "[{");
}

#[tokio::test]
async fn without_the_owners_setting_nothing_counts() {
    for settings in [&[][..], &[("JARVIS_PHONE", "off")]] {
        let pc = pc_with(settings).await;
        assert_eq!(pc.pair_with(&pc.phones.code(), &new_key()).await.status, 403);
        let phone = Phone {
            id: "a".into(),
            key: new_key(),
        };
        assert_eq!(phone.asks(&pc, "/api/stop", &once(), json!({})).await.status, 401);
        assert!(pc.jarvis.said.lock().unwrap().is_empty() && pc.phones.names().is_empty());
    }
}

#[tokio::test]
async fn the_page_is_there_and_loads_nothing_from_elsewhere() {
    let pc = pc().await;
    let files = [
        ("/", "text/html"),
        ("/phone.css", "text/css"),
        ("/jarvis_phone.js", "text/javascript"),
        ("/icon.png", ""),
        ("/phone.webmanifest", "application/manifest+json"),
    ];
    for (path, kind) in files.into_iter().filter(|(path, _)| *path != "/icon.png") {
        let got = call(pc.door.port(), "GET", path, &through_tailscale(), None).await;
        assert_eq!(got.status, 200, "{path}");
        assert!(got.header("content-type").unwrap().starts_with(kind), "{path}");
        let policy = got.header("content-security-policy").unwrap();
        assert!(policy.starts_with("default-src 'none'") && !policy.contains("unsafe-inline"));
        assert!(!got.body.contains("https://"), "{path}");
    }
    let time = call(pc.door.port(), "GET", "/api/time", &through_tailscale(), None).await;
    assert_eq!(time.json()["now"], json!(NOON));
    assert_eq!(
        call(pc.door.port(), "GET", "/api/state", &through_tailscale(), None)
            .await
            .status,
        404
    );
}

/// The page and the door must agree on every letter that is signed.
#[test]
fn the_page_signs_the_same_words() {
    for body in ["", "{}", "{\"after\":7,\"wait\":10000}", "ü"] {
        assert_eq!(
            signed(HOST, "/api/state", 7, "abc", body.as_bytes()),
            jarvis_phone::words::signed(HOST, "/api/state", 7, "abc", body.as_bytes())
        );
    }
}
