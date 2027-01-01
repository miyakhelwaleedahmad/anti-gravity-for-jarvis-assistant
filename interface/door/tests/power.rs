//! The phone with the power of the PC, through the real door and the real guard:
//! every condition of the owner of 2027-01-01 as one way that must fail. The
//! phone's lock is made up here; it signs as a real one does.

mod bench;
mod calls;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use bench::Got;
use calls::{HOST, Pc, Phone, new_key, once, pc_with, through_tailscale, with};
use jarvis_base::paths::HERE;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_door::finger::to_pair;
use jarvis_door::phone::SESSION_HOLDS;
use jarvis_guard::files::{Folders, ThisDisk};
use jarvis_guard::gate::{Decider, Front};
use jarvis_guard::permit::Permit;
use jarvis_guard::projects::Scripts;
use jarvis_guard::question::{Caller, Source, Undo};
use jarvis_guard::risk::{Args, PageElement, Seen, WindowElement};
use jarvis_guard::{Call, Guard, No, Who};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair as _};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

struct Quiet;

impl Front for Quiet {
    fn show(&self, _: &str) {}
    fn say(&self, text: &str) {
        panic!("said aloud at the PC: {text}");
    }
}

struct Nothing;

impl Seen for Nothing {
    fn page_element(&self, _: &str) -> Option<PageElement> {
        None
    }
    fn window_element(&self, _: &str) -> Option<WindowElement> {
        None
    }
    fn served(&self, _: u16) -> bool {
        false
    }
    fn is_own_server(&self, _: u64) -> bool {
        false
    }
    fn push_target(&self, _: &str) -> String {
        String::new()
    }
    fn scripts(&self, _: &str) -> Scripts {
        Scripts::new()
    }
    fn script_ran(&self, _: &str, _: &str) -> bool {
        false
    }
}

const FULL: &[(&str, &str)] = &[("JARVIS_PHONE", "on"), ("JARVIS_PHONE_POWER", "full")];
/// Present, and known to the lock.
const KNOWN: u8 = 0x05;

/// The lock of a phone: a key it uses only after the owner's finger.
struct Lock {
    key: EcdsaKeyPair,
}

impl Lock {
    fn new() -> Self {
        let (kind, chance) = (&ECDSA_P256_SHA256_ASN1_SIGNING, SystemRandom::new());
        let made = EcdsaKeyPair::generate_pkcs8(kind, &chance).unwrap();
        Self {
            key: EcdsaKeyPair::from_pkcs8(kind, made.as_ref(), &chance).unwrap(),
        }
    }

    fn client(kind: &str, origin: &str, challenge: &[u8]) -> String {
        let challenge = URL_SAFE_NO_PAD.encode(challenge);
        json!({"type": kind, "challenge": challenge, "origin": origin, "crossOrigin": false}).to_string()
    }

    fn data(host: &str, flags: u8) -> Vec<u8> {
        [&Sha256::digest(host.as_bytes())[..], &[flags, 0, 0, 0, 0]].concat()
    }

    fn made(&self, host: &str, flags: u8, challenge: &[u8]) -> Value {
        let (x, y) = self.key.public_key().as_ref()[1..].split_at(32);
        let cose = [
            &[0xa5, 1, 2, 3, 0x26, 0x20, 1, 0x21, 0x58, 0x20],
            x,
            &[0x22, 0x58, 0x20],
            y,
        ]
        .concat();
        let data = [&Self::data(host, flags | 0x40)[..], &[0; 16], &[0, 4], b"lock", &cose].concat();
        let client = Self::client("webauthn.create", &format!("https://{host}"), challenge);
        json!({"data": STANDARD.encode(data), "client": STANDARD.encode(client)})
    }

    fn signs(&self, host: &str, flags: u8, client: &str) -> Value {
        let data = Self::data(host, flags);
        let signed = [&data[..], &Sha256::digest(client.as_bytes())[..]].concat();
        let signature = self.key.sign(&SystemRandom::new(), &signed).unwrap();
        json!({
            "id": STANDARD.encode(b"lock"), "data": STANDARD.encode(data), "client": STANDARD.encode(client),
            "signature": STANDARD.encode(signature.as_ref()),
        })
    }

    /// The owner puts the finger on the phone for this question.
    fn finger(&self, question: &Value) -> Value {
        self.signs(
            HOST,
            KNOWN,
            &Self::client("webauthn.get", &format!("https://{HOST}"), &seal(question)),
        )
    }
}

fn seal(question: &Value) -> Vec<u8> {
    let text = question["seal"].as_str().unwrap();
    (0..text.len() / 2)
        .map(|n| u8::from_str_radix(&text[2 * n..2 * n + 2], 16).unwrap())
        .collect()
}

/// A PC where the phone has the full power, or not, with the real guard behind it.
async fn full(settings: &[(&str, &str)]) -> (Pc, Arc<Guard>) {
    let pc = pc_with(settings).await;
    let folder = |name: &str| pc.data.join(name).to_str().unwrap().to_owned();
    let folders = Folders {
        style: HERE,
        jarvis: folder("jarvis"),
        temp: folder("temp"),
        home: folder("home"),
    };
    let rules = Settings::of([("JARVIS_LEVEL2_POLICY", "ask")]);
    let guard = Arc::new(Guard::new(
        folders,
        Arc::new(ThisDisk),
        Arc::new(Quiet),
        &pc.data,
        &rules,
    ));
    guard.gate.has_phone(true);
    *pc.jarvis.guard.lock().unwrap() = Some(guard.clone());
    (pc, guard)
}

struct Paired {
    phone: Phone,
    lock: Lock,
    session: String,
}

impl Paired {
    async fn with(pc: &Pc, lock: bool) -> Self {
        let (key, code, hers) = (new_key(), pc.phones.code(), Lock::new());
        let public = STANDARD.encode(key.public_key().as_ref());
        let mut body = json!({"code": code, "name": "My phone", "key": public});
        if lock {
            body["finger"] = hers.made(HOST, KNOWN, &to_pair(HOST, &code, &public));
        }
        let got = pc.post("/api/pair", &through_tailscale(), &body).await;
        assert_eq!(got.status, 200, "{got:?}");
        let phone = Phone {
            id: got.json()["id"].as_str().unwrap().to_owned(),
            key,
        };
        let mut paired = Self {
            phone,
            lock: hers,
            session: String::new(),
        };
        paired.session = paired.opens(pc).await;
        paired
    }

    async fn new(pc: &Pc) -> Self {
        Self::with(pc, true).await
    }

    /// The page is opened.
    async fn opens(&self, pc: &Pc) -> String {
        let got = self.phone.asks(pc, "/api/session", &once(), json!({})).await;
        got.json()["session"].as_str().unwrap_or_default().to_owned()
    }

    async fn sees(&self, pc: &Pc) -> Value {
        let got = self
            .phone
            .asks(pc, "/api/state", &once(), json!({"session": self.session}))
            .await;
        got.json()["phone"].clone()
    }

    async fn says(&self, pc: &Pc, mut answer: Value) -> Got {
        if answer["session"].is_null() {
            answer["session"] = json!(self.session);
        }
        self.phone.asks(pc, "/api/answer", &once(), answer).await
    }

    fn yes(&self, question: &Value) -> Value {
        json!({
            "question": question["id"], "seal": question["seal"], "yes": true, "code": question["code"],
            "finger": self.lock.finger(question),
        })
    }

    /// Asks with words; JARVIS then wants to run this tool for it, and `then` is
    /// what the phone does when the question is there.
    async fn wants(&self, pc: &Pc, args: Value, risk: u8, then: impl AsyncFnOnce(Value)) -> Result<Permit, No> {
        let body = json!({"session": self.session, "text": "please do it"});
        assert_eq!(self.phone.asks(pc, "/api/ask", &once(), body).await.status, 202);
        let (_, caller) = pc.jarvis.heard.lock().unwrap().pop().unwrap();
        let guard = pc.jarvis.guard.lock().unwrap().clone().unwrap();
        let (permit, ()) = tokio::join!(runs(&guard, caller, args, risk), async {
            loop {
                tokio::time::sleep(Duration::from_millis(5)).await;
                let question = self.sees(pc).await["asked"].clone();
                if !question.is_null() {
                    break then(question).await;
                }
            }
        });
        permit
    }
}

async fn runs(guard: &Guard, caller: Caller, args: Value, risk: u8) -> Result<Permit, No> {
    let args: Args = args.as_object().unwrap().clone();
    let call = Call {
        tool: "a_tool",
        args: &args,
        risk,
        floor: 0,
        effect: "it is done",
        undo: Undo::No,
    };
    let who = Who {
        request: Some("please do it".into()),
        source: Some(Source::Phone),
        caller: Some(caller),
        ..Who::default()
    };
    guard.permit(call, &who, &Nothing, &Stop::new()).await
}

#[tokio::test]
async fn the_owner_asks_and_says_yes_from_the_phone() {
    let (pc, guard) = full(FULL).await;
    let mine = Paired::new(&pc).await;
    let sees = mine.sees(&pc).await;
    assert_eq!(
        (&sees["full"], &sees["session"], &sees["asked"]),
        (&json!(true), &json!(true), &Value::Null)
    );
    assert_eq!(sees["finger"], STANDARD.encode(b"lock"));
    for risk in [2, 3, 4] {
        let args = json!({"action": "delete", "what": "a", "how": risk});
        let asked = mine.wants(&pc, args.clone(), risk, async |question| {
            assert_eq!(
                (&question["risk"], &question["finger"]),
                (&json!(risk), &json!(risk > 2)),
                "{question}"
            );
            assert!(question["details"].as_str().unwrap().contains(r#""what":"a""#));
            assert_eq!(question["code"].is_string(), risk == 4);
            assert!(question["left"].as_u64().unwrap() > 100_000);
            let got = mine.says(&pc, mine.yes(&question)).await;
            assert_eq!(got.status, 200, "{got:?}");
        });
        let permit = asked.await.unwrap();
        assert_eq!(guard.gate.decisions(1)[0].by, Decider::Phone);
        assert!(permit.open("a_tool", args.as_object().unwrap()).is_ok());
    }
    // What was asked stands in the talk of this phone; nothing went the PC's way.
    let talk = mine.phone.asks(&pc, "/api/talk", &once(), json!({})).await.json();
    assert_eq!(
        talk["messages"].as_array().unwrap().last().unwrap()["text"],
        "please do it"
    );
    assert!(pc.jarvis.said.lock().unwrap().is_empty());
    // A no needs no finger.
    let no = mine.wants(&pc, json!({"action": "delete"}), 4, async |question| {
        let answer = json!({"question": question["id"], "seal": question["seal"], "yes": false});
        assert_eq!(mine.says(&pc, answer).await.status, 200);
    });
    assert_eq!(no.await.unwrap_err().code(), "APPROVAL_DENIED");
    // The log says who it was, with no more than the start of a name.
    let log = std::fs::read_to_string(pc.data.join("logs/security_audit.log")).unwrap();
    assert!(log.contains(r#""decidedBy":"phone""#) && log.contains(&mine.phone.id[..8]));
    assert!(!log.contains(&mine.session) && !log.contains(&mine.phone.id) && !log.contains("example.com"));
}

#[tokio::test]
async fn an_answer_that_is_changed_old_or_used_counts_for_nothing() {
    let (pc, _guard) = full(FULL).await;
    let mine = Paired::new(&pc).await;
    let mut before = None;
    let first = mine.wants(&pc, json!({"action": "delete", "what": "a"}), 3, async |question| {
        // Another seal, another question, no seal at all.
        for (name, value) in [
            ("seal", json!("00".repeat(32))),
            ("seal", Value::Null),
            ("seal", json!("é")),
            ("question", json!("apr_other")),
            ("question", Value::Null),
        ] {
            let mut answer = mine.yes(&question);
            answer[name] = value;
            let got = mine.says(&pc, answer).await;
            assert_eq!(got.status, 409, "{name}: {got:?}");
        }
        let yes = mine.yes(&question);
        assert_eq!(mine.says(&pc, yes.clone()).await.status, 200);
        // Once more, in a new order with a new signature.
        assert_ne!(mine.says(&pc, yes.clone()).await.status, 200);
        before = Some(yes);
    });
    assert!(first.await.is_ok());
    let before = before.unwrap();
    let second = mine.wants(&pc, json!({"action": "delete", "what": "b"}), 3, async |question| {
        assert_eq!(
            mine.says(&pc, before.clone()).await.status,
            403,
            "the whole answer of before"
        );
        // The finger of before, on the question of now.
        let mut mixed = mine.yes(&question);
        mixed["finger"] = before["finger"].clone();
        assert_eq!(mine.says(&pc, mixed).await.status, 403);
        // The same order, sent twice by somebody on the way.
        let answer =
            json!({"session": mine.session, "question": question["id"], "seal": question["seal"], "yes": false});
        let headers = mine.phone.signs("/api/answer", pc.at(), &once(), &answer);
        assert_eq!(pc.post("/api/answer", &headers, &answer).await.status, 200);
        assert_eq!(pc.post("/api/answer", &headers, &answer).await.status, 401);
    });
    assert!(second.await.is_err());
}

#[tokio::test]
async fn nobody_else_answers() {
    let (pc, _guard) = full(FULL).await;
    let (mine, other) = (Paired::new(&pc).await, Paired::new(&pc).await);
    let second_page = mine.opens(&pc).await;
    for (phone, session) in [(&mine, &other.session), (&other, &mine.session)] {
        let body = json!({"session": session, "text": "hello"});
        let got = phone.phone.asks(&pc, "/api/ask", &once(), body).await;
        assert_eq!(got.status, 409, "a page of another phone: {got:?}");
    }
    let done = mine.wants(&pc, json!({"action": "delete"}), 3, async |question| {
        assert!(
            other.sees(&pc).await["asked"].is_null(),
            "another phone does not see it"
        );
        for yes in [true, false] {
            // Another phone, with its own finger and its own session, or with mine.
            for session in [&other.session, &mine.session] {
                let mut answer = other.yes(&question);
                (answer["session"], answer["yes"]) = (json!(session), json!(yes));
                assert!([403, 409].contains(&other.says(&pc, answer).await.status));
            }
            // This phone, in another page of it, or in none.
            for session in [&*second_page, "", &other.session, "x"] {
                let mut answer = mine.yes(&question);
                (answer["session"], answer["yes"]) = (json!(session), json!(yes));
                let got = mine.says(&pc, answer).await;
                assert!([403, 409].contains(&got.status), "{session}: {got:?}");
            }
            // This phone under another name in Tailscale.
            let mut answer = mine.yes(&question);
            (answer["session"], answer["yes"]) = (json!(mine.session), json!(yes));
            let headers = mine.phone.signs("/api/answer", pc.at(), &once(), &answer);
            let headers = with(headers, "tailscale-user-login", "guest@example.com");
            assert_eq!(pc.post("/api/answer", &headers, &answer).await.status, 401);
        }
        assert_eq!(
            mine.says(&pc, mine.yes(&question)).await.status,
            200,
            "it was open all the time"
        );
    });
    assert!(done.await.is_ok());
}

#[tokio::test]
async fn without_the_owners_setting_it_only_looks_and_stops() {
    for settings in [
        &[("JARVIS_PHONE", "on")][..],
        &[("JARVIS_PHONE", "on"), ("JARVIS_PHONE_POWER", "on")],
    ] {
        let (pc, _guard) = full(settings).await;
        let mine = Paired::new(&pc).await;
        assert_eq!(
            (mine.session.as_str(), &mine.sees(&pc).await["full"]),
            ("", &json!(false))
        );
        for (path, body) in [
            ("/api/session", json!({})),
            ("/api/ask", json!({"text": "open notepad", "session": "x"})),
            ("/api/answer", json!({"yes": true, "session": "x"})),
        ] {
            let got = mine.phone.asks(&pc, path, &once(), body).await;
            assert_eq!(got.status, 403, "{path}: {got:?}");
        }
        assert!(pc.jarvis.heard.lock().unwrap().is_empty());
        assert_eq!(mine.phone.asks(&pc, "/api/stop", &once(), json!({})).await.status, 202);
    }
}

#[tokio::test]
async fn without_a_finger_nothing_dangerous_is_approved() {
    let (pc, _guard) = full(FULL).await;
    // Paired on a phone without a lock that knows the owner: everyday questions only.
    let without = Paired::with(&pc, false).await;
    assert!(without.sees(&pc).await["finger"].is_null());
    let small = without.wants(&pc, json!({"action": "x"}), 2, async |question| {
        let answer = json!({"question": question["id"], "seal": question["seal"], "yes": true});
        assert_eq!(without.says(&pc, answer).await.status, 200);
    });
    assert!(small.await.is_ok());
    for risk in [3, 4] {
        let big = without.wants(&pc, json!({"action": "x"}), risk, async |question| {
            for finger in [json!(null), without.lock.finger(&question)] {
                let mut answer = without.yes(&question);
                answer["finger"] = finger;
                let got = without.says(&pc, answer).await;
                assert_eq!(got.status, 403);
                assert!(got.body.contains("was paired without it"), "{got:?}");
            }
            let no = json!({"question": question["id"], "seal": question["seal"], "yes": false});
            assert_eq!(without.says(&pc, no).await.status, 200);
        });
        assert!(big.await.is_err());
    }
}

#[tokio::test]
async fn a_finger_that_is_not_the_owners_own_for_this_is_none() {
    let (pc, _guard) = full(FULL).await;
    let mine = Paired::new(&pc).await;
    let done = mine.wants(&pc, json!({"action": "x"}), 3, async |question| {
        let (right, origin) = (seal(&question), format!("https://{HOST}"));
        let good = Lock::client("webauthn.get", &origin, &right);
        let lock = &mine.lock;
        let broken = |name: &str| {
            let mut one = lock.finger(&question);
            one[name] = json!("AAAA");
            one
        };
        for (what, finger) in [
            ("none", Value::Null),
            ("it was cancelled", json!({})),
            ("only touched, not known to the lock", lock.signs(HOST, 0x01, &good)),
            ("nobody there", lock.signs(HOST, 0x04, &good)),
            ("another site", lock.signs("evil.example.com", KNOWN, &good)),
            (
                "another page",
                lock.signs(
                    HOST,
                    KNOWN,
                    &Lock::client("webauthn.get", "https://evil.example.com", &right),
                ),
            ),
            (
                "not safe",
                lock.signs(
                    HOST,
                    KNOWN,
                    &Lock::client("webauthn.get", &format!("http://{HOST}"), &right),
                ),
            ),
            (
                "for something else",
                lock.signs(HOST, KNOWN, &Lock::client("webauthn.get", &origin, &[7; 32])),
            ),
            (
                "from pairing",
                lock.signs(HOST, KNOWN, &Lock::client("webauthn.create", &origin, &right)),
            ),
            ("another lock", Lock::new().signs(HOST, KNOWN, &good)),
            ("another signature", broken("signature")),
            ("another key's number", broken("id")),
            ("other data", broken("data")),
        ] {
            let mut answer = mine.yes(&question);
            answer["finger"] = finger;
            let got = mine.says(&pc, answer).await;
            assert_eq!(got.status, 403, "{what}: {got:?}");
            assert!(got.body.contains("Nothing was approved"), "{got:?}");
        }
        assert_eq!(
            mine.says(&pc, mine.yes(&question)).await.status,
            200,
            "the right one still counts"
        );
    });
    assert!(done.await.is_ok());
}

#[tokio::test]
async fn a_critical_yes_needs_the_code_and_the_finger() {
    let (pc, _guard) = full(FULL).await;
    let mine = Paired::new(&pc).await;
    for (code, finger, status) in [
        (json!(null), true, 200),
        (json!("ZZZZZ"), true, 200),
        (json!("right"), false, 403),
    ] {
        let no = mine.wants(&pc, json!({"action": "x"}), 4, async |question| {
            let mut answer = mine.yes(&question);
            if code != "right" {
                answer["code"] = code;
            }
            if !finger {
                answer["finger"] = json!(null);
            }
            assert_eq!(mine.says(&pc, answer).await.status, status);
            let no = json!({"question": question["id"], "seal": question["seal"], "yes": false});
            mine.says(&pc, no).await;
        });
        assert_eq!(no.await.unwrap_err().code(), "APPROVAL_DENIED");
    }
}

#[tokio::test]
async fn a_session_ends_by_itself_with_a_new_start_and_with_the_phone() {
    let (pc, _guard) = full(FULL).await;
    let mine = Paired::new(&pc).await;
    let ask = async |session: &str| {
        let body = json!({"session": session, "text": "hello"});
        mine.phone.asks(&pc, "/api/ask", &once(), body).await.status
    };
    assert_eq!(ask(&mine.session).await, 202);
    for text in ["", "   ", &"x".repeat(2_001)] {
        let body = json!({"session": mine.session, "text": text});
        assert_eq!(mine.phone.asks(&pc, "/api/ask", &once(), body).await.status, 400);
    }
    pc.jarvis.clock.fetch_add(SESSION_HOLDS + 1, Ordering::SeqCst);
    assert_eq!(ask(&mine.session).await, 409);
    // At most three pages of one phone.
    let mut pages = Vec::new();
    for _ in 0..4 {
        pages.push(mine.opens(&pc).await);
    }
    let mut open = Vec::new();
    for page in &pages {
        open.push(ask(page).await);
    }
    assert_eq!(open, [409, 202, 202, 202]);
    pc.phones.forget().unwrap();
    assert_eq!(ask(&pages[3]).await, 401);
}

/// Pairing with a finger that does not fit pairs nothing, and uses the code up.
#[tokio::test]
async fn a_phone_is_paired_at_the_pc_or_not_at_all() {
    let (pc, _guard) = full(FULL).await;
    let try_it = async |flags: u8, change: fn(&str, &str) -> [u8; 32], host: &str, code: &str| {
        let (key, lock) = (new_key(), Lock::new());
        let public = STANDARD.encode(key.public_key().as_ref());
        let finger = lock.made(host, flags, &change(code, &public));
        let body = json!({"code": code, "name": "x", "key": public, "finger": finger});
        pc.post("/api/pair", &through_tailscale(), &body).await.status
    };
    let right = |code: &str, key: &str| to_pair(HOST, code, key);
    for (what, flags, change, host) in [
        ("only touched", 0x01, right as fn(&str, &str) -> [u8; 32], HOST),
        (
            "another code",
            KNOWN,
            |_: &str, key: &str| to_pair(HOST, "x", key),
            HOST,
        ),
        (
            "another phone's key",
            KNOWN,
            |code: &str, _: &str| to_pair(HOST, code, "x"),
            HOST,
        ),
        ("another site", KNOWN, right, "evil.example.com"),
    ] {
        let code = pc.phones.code();
        assert_eq!(try_it(flags, change, host, &code).await, 403, "{what}");
        assert_eq!(
            try_it(KNOWN, right, HOST, &code).await,
            403,
            "{what}: the code is used up"
        );
    }
    assert!(pc.phones.names().is_empty());
    let code = pc.phones.code();
    assert_eq!(try_it(KNOWN, right, HOST, &code).await, 200);
    // On the disk: a number and a public key. Nothing of a finger or a face.
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(pc.data.join("security/phones.json")).unwrap()).unwrap();
    let names: Vec<&String> = file[0]["finger"].as_object().unwrap().keys().collect();
    assert_eq!(names, ["id", "key"]);
}

/// The page makes the same bytes for the finger to sign as the PC checks.
#[test]
fn the_page_and_the_pc_mean_the_same_pairing() {
    let of = ("home-pc.example.ts.net", "123456", "KEY");
    assert_eq!(
        jarvis_phone::words::to_pair(of.0, of.1, of.2),
        jarvis_door::finger::to_pair(of.0, of.1, of.2)
    );
}

/// How the PC names each phone for this one.
async fn names(pc: &Pc, from: &Paired) -> Vec<Value> {
    let got = from.phone.asks(pc, "/api/phones", &once(), json!({})).await;
    assert_eq!(got.status, 200, "{got:?}");
    got.json()["phones"].as_array().unwrap().clone()
}

/// A lost phone is locked out from another one, at once, and its open question ends with no.
#[tokio::test]
async fn a_phone_forgets_another_one() {
    let (pc, guard) = full(FULL).await;
    let (mine, lost) = (Paired::new(&pc).await, Paired::new(&pc).await);
    let all = names(&pc, &mine).await;
    assert_eq!(
        (all.len(), &all[0]["mine"], &all[1]["mine"]),
        (2, &json!(true), &json!(false))
    );
    assert_eq!((&all[1]["name"], &all[1]["finger"]), (&json!("My phone"), &json!(true)));
    let text = json!(all).to_string();
    for hidden in [&lost.phone.id, &mine.phone.id, &lost.session, "example.com"] {
        assert!(!text.contains(hidden), "{text}");
    }
    for wrong in [
        json!({}),
        json!({"phone": ""}),
        json!({"phone": "0123456789abcdef"}),
        json!({"phone": lost.phone.id}),
    ] {
        assert_eq!(mine.phone.asks(&pc, "/api/forget", &once(), wrong).await.status, 404);
    }
    let asked = lost.wants(&pc, json!({"action": "delete"}), 3, async |question| {
        let body = json!({"phone": all[1]["phone"]});
        assert_eq!(mine.phone.asks(&pc, "/api/forget", &once(), body).await.status, 200);
        assert_eq!(lost.says(&pc, lost.yes(&question)).await.status, 401, "too late");
    });
    assert_eq!(asked.await.unwrap_err().code(), "APPROVAL_DENIED");
    assert_eq!(guard.gate.decisions(1)[0].by, Decider::Phone);
    for path in [
        "/api/state",
        "/api/session",
        "/api/phones",
        "/api/stop",
        "/api/power-off",
    ] {
        assert_eq!(
            lost.phone.asks(&pc, path, &once(), json!({})).await.status,
            401,
            "{path}"
        );
    }
    assert!(mine.sees(&pc).await["session"].as_bool().unwrap(), "this one goes on");
    // It is written down: a new start does not know it either.
    let kept = std::fs::read_to_string(pc.data.join("security/phones.json")).unwrap();
    assert!(kept.contains(&mine.phone.id) && !kept.contains(&lost.phone.id));
    // And this phone itself.
    let body = json!({"phone": names(&pc, &mine).await[0]["phone"]});
    assert_eq!(mine.phone.asks(&pc, "/api/forget", &once(), body).await.status, 200);
    assert_eq!(mine.phone.asks(&pc, "/api/state", &once(), json!({})).await.status, 401);
}

/// Off from any phone, for every phone, over a new start; on again only at the PC.
#[tokio::test]
async fn a_phone_switches_the_power_of_all_phones_off() {
    let (pc, guard) = full(FULL).await;
    let (mine, other) = (Paired::new(&pc).await, Paired::new(&pc).await);
    let asked = other.wants(&pc, json!({"action": "delete"}), 3, async |question| {
        assert_eq!(
            mine.phone.asks(&pc, "/api/power-off", &once(), json!({})).await.status,
            200
        );
        assert_eq!(other.says(&pc, other.yes(&question)).await.status, 403, "too late");
    });
    assert_eq!(asked.await.unwrap_err().code(), "APPROVAL_DENIED");
    for phone in [&mine, &other] {
        let sees = phone.sees(&pc).await;
        assert_eq!(
            (&sees["full"], &sees["off"], &sees["session"], &sees["asked"]),
            (&json!(false), &json!(true), &json!(false), &Value::Null)
        );
        for (path, body) in [
            ("/api/session", json!({})),
            ("/api/ask", json!({"text": "phone power on", "session": phone.session})),
            ("/api/answer", json!({"yes": true, "session": phone.session})),
        ] {
            let got = phone.phone.asks(&pc, path, &once(), body).await;
            assert_eq!(got.status, 403, "{path}: {got:?}");
        }
        assert_eq!(
            phone.phone.asks(&pc, "/api/power-on", &once(), json!({})).await.status,
            404
        );
        assert_eq!(phone.phone.asks(&pc, "/api/stop", &once(), json!({})).await.status, 202);
    }
    // The guard itself does not ask a phone any more: what still runs for one gets no yes.
    let caller = Caller {
        phone: mine.phone.id.clone(),
        session: mine.session.clone(),
        user: "owner@example.com".into(),
    };
    let late = runs(&guard, caller, json!({"action": "delete"}), 3).await;
    assert!(late.is_err());
    let again = jarvis_door::phone::Phones::open(&pc.data, pc.now.clone()).unwrap();
    assert!(again.is_off(), "over a new start");
    pc.phones.power_on().unwrap();
    assert!(mine.sees(&pc).await["full"].as_bool().unwrap());
    assert!(
        !jarvis_door::phone::Phones::open(&pc.data, pc.now.clone())
            .unwrap()
            .is_off()
    );
}

/// A page that waits for news hears it at once, and not when its ten seconds are over.
#[tokio::test]
async fn the_waiting_pages_hear_it_at_once() {
    let (pc, _guard) = full(FULL).await;
    let (mine, other) = (Paired::new(&pc).await, Paired::new(&pc).await);
    let waits = async || {
        let rev = other.phone.asks(&pc, "/api/state", &once(), json!({})).await.json()["rev"].clone();
        let body = json!({"after": rev, "wait": 10_000, "session": other.session});
        let from = std::time::Instant::now();
        let got = other.phone.asks(&pc, "/api/state", &once(), body).await;
        assert!(from.elapsed() < Duration::from_secs(5));
        got
    };
    let does = async |path: &str, body: Value| {
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(mine.phone.asks(&pc, path, &once(), body).await.status, 200);
    };
    let (got, ()) = tokio::join!(waits(), does("/api/power-off", json!({})));
    assert_eq!(got.json()["phone"]["full"], json!(false));
    let which = names(&pc, &mine).await[1]["phone"].clone();
    let (got, ()) = tokio::join!(waits(), does("/api/forget", json!({"phone": which})));
    assert_eq!((got.status, &got.json()["known"]), (401, &json!(false)));
}

/// Taking away passes the same locks as everything else.
#[tokio::test]
async fn only_a_paired_phone_takes_away() {
    let (pc, _guard) = full(FULL).await;
    let mine = Paired::new(&pc).await;
    let body = json!({"phone": names(&pc, &mine).await[0]["phone"]});
    for path in ["/api/forget", "/api/power-off"] {
        assert_eq!(
            pc.post(path, &through_tailscale(), &body).await.status,
            401,
            "nobody signed"
        );
        let stranger = Phone {
            id: mine.phone.id.clone(),
            key: new_key(),
        };
        assert_eq!(
            stranger.asks(&pc, path, &once(), body.clone()).await.status,
            401,
            "another key"
        );
        let old = mine.phone.signs(path, pc.at() - 120_000, &once(), &body);
        assert_ne!(pc.post(path, &old, &body).await.status, 200, "an old order");
        let used = once();
        assert_eq!(mine.phone.asks(&pc, "/api/state", &used, json!({})).await.status, 200);
        assert_ne!(
            mine.phone.asks(&pc, path, &used, body.clone()).await.status,
            200,
            "a used one"
        );
        let guest = with(
            mine.phone.signs(path, pc.at(), &once(), &body),
            "tailscale-user-login",
            "guest@example.com",
        );
        assert_eq!(pc.post(path, &guest, &body).await.status, 401, "another person");
    }
    assert!(!pc.phones.is_off());
    assert_eq!(names(&pc, &mine).await.len(), 1);
}
