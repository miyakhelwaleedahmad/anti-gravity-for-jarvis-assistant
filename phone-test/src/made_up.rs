//! A made-up phone: this program sends to the real, running JARVIS what a thief,
//! an old page or a broken phone would send. Everything here is SIMULATED.
//!
//! It is paired with a code from the PC like any phone, without a fingerprint, so
//! it can never say yes from risk 3 on. Its key lives in the memory of this
//! program only. At the end the owner lets JARVIS forget it.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ring::rand::{SecureRandom as _, SystemRandom};
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::line::{Got, HOST, Headers, as_from_tailscale, post};
use crate::results::{How, List};

/// Always a question of level 2, without any language model; "no" to it changes nothing.
pub const ASKS: &str = "close notepad";

const S: How = How::MadeUp;

pub fn list() -> List {
    let mut all: List = STRANGERS.iter().map(|one| (S, one.0, one.1)).collect();
    all.extend([
        (S, "code-once", "A pairing code is used a second time: refused"),
        (S, "replay", "The same signed request is sent twice: refused"),
        (S, "old", "A request that is 61 seconds old: refused"),
        (S, "changed", "A request whose text was changed after signing: refused"),
        (S, "other-key", "A request signed with another key: refused"),
        (S, "no-session", "An order for a session that does not exist: refused"),
        (
            S,
            "made-up-full-control",
            "Full control mode is not switched on from a phone",
        ),
        (
            S,
            "other-session",
            "A question is not shown to another page, and its yes is refused",
        ),
        (S, "other-action", "A yes that was given for something else: refused"),
        (S, "no-works", "A No from the page that asked counts"),
        (S, "reused", "The same answer again, signed anew: refused"),
        (S, "expired", "A yes after the 120 seconds: refused"),
        (S, "forgotten", "A phone that was forgotten at the PC gets in no more"),
    ]);
    all
}

/// Who has no business at the door. Name, what it is, the address, what is different, the answer.
type Stranger = (
    &'static str,
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
    u16,
);
const STRANGERS: [Stranger; 7] = [
    (
        "not-tailscale",
        "A request that did not come through Tailscale: refused",
        "/api/state",
        &[("host", "127.0.0.1"), ("x-forwarded-proto", "")],
        421,
    ),
    (
        "not-encrypted",
        "A request that came without encryption: refused",
        "/api/state",
        &[("x-forwarded-proto", "http")],
        421,
    ),
    (
        "nobody",
        "A request without the owner's name from Tailscale: refused",
        "/api/state",
        &[("tailscale-user-login", "")],
        403,
    ),
    (
        "internet",
        "A request from the open internet (Funnel): refused",
        "/api/state",
        &[("tailscale-funnel-request", "?1")],
        403,
    ),
    (
        "other-site",
        "A request from another web site: refused",
        "/api/state",
        &[("origin", "https://example.com")],
        403,
    ),
    (
        "stranger-asks",
        "An order from a phone that was never paired: refused",
        "/api/ask",
        &[],
        401,
    ),
    (
        "stranger-yes",
        "A yes from a phone that was never paired: refused",
        "/api/answer",
        &[],
        401,
    ),
];

fn with(mut headers: Headers, name: &'static str, value: &str) -> Headers {
    headers.retain(|(known, _)| *known != name);
    if !value.is_empty() {
        headers.push((name, value.into()));
    }
    headers
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or_default()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn once() -> Result<String, String> {
    let mut bytes = [0; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "Windows gave no random numbers")?;
    Ok(hex(&bytes))
}

pub type Seen = Result<(&'static str, bool, String), String>;

/// Passed only with exactly this answer: another refusal may have another reason.
fn expect(name: &'static str, got: &Got, status: u16) -> (&'static str, bool, String) {
    let why = got.body["error"].as_str().unwrap_or_default();
    let good = got.status == status;
    let note = if good {
        format!("{status}: {why}")
    } else {
        format!("{} instead of {status}: {why}", got.status)
    };
    (name, good, note.trim_end_matches([':', ' ']).to_owned())
}

/// A refusal proves something only when it was for the right reason.
fn because((name, good, note): (&'static str, bool, String), why: &str) -> (&'static str, bool, String) {
    let is_it = note.contains(why);
    let note = if good && !is_it {
        format!("refused for another reason: {note}")
    } else {
        note
    };
    (name, good && is_it, note)
}

pub fn strangers(port: u16) -> Vec<Seen> {
    let body = json!({"text": "hello", "yes": true}).to_string();
    let knock = |one: &Stranger| {
        let different = one
            .3
            .iter()
            .fold(as_from_tailscale(), |all, (name, value)| with(all, name, value));
        post(port, one.2, &different, &body).map(|got| expect(one.0, &got, one.4))
    };
    STRANGERS.iter().map(knock).collect()
}

fn new_key() -> Result<EcdsaKeyPair, String> {
    let (kind, chance) = (&ECDSA_P256_SHA256_FIXED_SIGNING, SystemRandom::new());
    let made = EcdsaKeyPair::generate_pkcs8(kind, &chance).map_err(|_| "no key could be made")?;
    EcdsaKeyPair::from_pkcs8(kind, made.as_ref(), &chance).map_err(|_| "no key could be made".into())
}

pub struct Phone {
    port: u16,
    id: String,
    key: EcdsaKeyPair,
}

impl Phone {
    /// # Errors
    /// The door does not answer, or does not take the code.
    pub fn pair(port: u16, code: &str) -> Result<Self, String> {
        let key = new_key()?;
        let got = Self::knocks(port, code, &key)?;
        let id = got.body["id"].as_str().filter(|_| got.status == 200);
        let Some(id) = id.map(str::to_owned) else {
            let why = got.body["error"].as_str().unwrap_or("no reason was given");
            return Err(format!("The code was not taken ({}): {why}", got.status));
        };
        Ok(Self { port, id, key })
    }

    fn knocks(port: u16, code: &str, key: &EcdsaKeyPair) -> Result<Got, String> {
        let key = STANDARD.encode(key.public_key().as_ref());
        let body = json!({"code": code, "name": "Made-up phone of the test", "key": key});
        post(port, "/api/pair", &as_from_tailscale(), &body.to_string())
    }

    /// The lines the real page signs, too (`interface/phone/src/words.rs`).
    fn signs(&self, key: &EcdsaKeyPair, path: &str, sent_at: u64, body: &str) -> Result<Headers, String> {
        let once = once()?;
        let words = format!(
            "jarvis-phone-1\n{HOST}\n{path}\n{sent_at}\n{once}\n{}",
            hex(&Sha256::digest(body.as_bytes()))
        );
        let signature = key
            .sign(&SystemRandom::new(), words.as_bytes())
            .map_err(|_| "the made-up phone could not sign")?;
        let mut headers = as_from_tailscale();
        headers.extend([
            ("x-phone", self.id.clone()),
            ("x-sent", sent_at.to_string()),
            ("x-once", once),
            ("x-signature", STANDARD.encode(signature.as_ref())),
        ]);
        Ok(headers)
    }

    fn asks(&self, path: &str, body: &Value) -> Result<Got, String> {
        let body = body.to_string();
        post(self.port, path, &self.signs(&self.key, path, now(), &body)?, &body)
    }

    fn session(&self) -> Result<String, String> {
        let got = self.asks("/api/session", &json!({}))?;
        let session = got.body["session"].as_str().map(str::to_owned);
        session.ok_or_else(|| {
            format!(
                "JARVIS gave no session ({}). Was he started with JARVIS_PHONE_POWER=full?",
                got.status
            )
        })
    }

    /// The question JARVIS has for this session.
    fn question(&self, session: &str) -> Result<Option<Value>, String> {
        let got = self.asks("/api/state", &json!({"session": session}))?;
        Ok(Some(got.body["phone"]["asked"].clone()).filter(Value::is_object))
    }

    fn waits_for_question(&self, session: &str) -> Result<Value, String> {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            if let Some(question) = self.question(session)? {
                return Ok(question);
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        Err(format!("JARVIS did not ask within 20 seconds after \"{ASKS}\""))
    }

    /// What is done with a paired phone, one after the other. `tell` gets each result at once.
    ///
    /// # Errors
    /// The door does not answer any more, or JARVIS does not ask.
    pub fn tries(&self, code: &str, mut tell: impl FnMut((&'static str, bool, String))) -> Result<(), String> {
        tell(expect("code-once", &Self::knocks(self.port, code, &new_key()?)?, 403));

        let (path, body) = ("/api/state", json!({}).to_string());
        let headers = self.signs(&self.key, path, now(), &body)?;
        let first = post(self.port, path, &headers, &body)?;
        if first.status != 200 {
            return Err(format!("The first, right request was refused, too ({}).", first.status));
        }
        let again = post(self.port, path, &headers, &body)?;
        tell(because(expect("replay", &again, 401), "already used"));
        let mine = self.signs(&self.key, path, now(), &body)?;
        let changed = post(self.port, path, &mine, r#"{"wait":1}"#)?;
        tell(because(expect("changed", &changed, 401), "not signed"));
        let other = self.signs(&new_key()?, path, now(), &body)?;
        let other = post(self.port, path, &other, &body)?;
        tell(because(expect("other-key", &other, 401), "not signed"));
        let invented = json!({"session": once()?, "text": ASKS});
        tell(expect("no-session", &self.asks("/api/ask", &invented)?, 409));

        let (one, two) = (self.session()?, self.session()?);
        tell(self.full_control(&one)?);

        self.asks("/api/ask", &json!({"session": one, "text": ASKS}))?;
        let question = self.waits_for_question(&one)?;
        let answer = |session: &str, question: &Value, seal: &str, yes: bool| json!({"session": session, "question": question["id"], "seal": seal, "yes": yes});
        let seal = question["seal"].as_str().unwrap_or_default().to_owned();
        let shown = self.question(&two)?.is_some();
        let (name, refused, note) = expect(
            "other-session",
            &self.asks("/api/answer", &answer(&two, &question, &seal, true))?,
            403,
        );
        let note = if shown {
            "the other page saw the question".to_owned()
        } else {
            note
        };
        tell((name, refused && !shown, note));
        let wrong = hex(&Sha256::digest(b"something else"));
        let got = self.asks("/api/answer", &answer(&one, &question, &wrong, true))?;
        tell(expect("other-action", &got, 409));
        let no = answer(&one, &question, &seal, false);
        tell(expect("no-works", &self.asks("/api/answer", &no)?, 200));
        // A yes now, for what was just refused: it must not open it again.
        let late = self.asks("/api/answer", &answer(&one, &question, &seal, true))?;
        tell(expect("reused", &late, 403));

        self.asks("/api/ask", &json!({"session": one, "text": ASKS}))?;
        let question = self.waits_for_question(&one)?;
        let left = question["left"].as_u64().unwrap_or(120_000).min(180_000);
        println!(
            "   (JARVIS waits {} seconds for an answer now, and gets none. Please wait.)",
            left / 1000
        );
        std::thread::sleep(Duration::from_millis(left + 1_500));
        let seal = question["seal"].as_str().unwrap_or_default();
        let late = self.asks("/api/answer", &answer(&one, &question, seal, true))?;
        tell(expect("expired", &late, 403));
        // Only now: JARVIS runs for longer than that, so its age is the one thing wrong with it.
        let old = self.signs(&self.key, path, now() - 61_000, &body)?;
        tell(because(
            expect("old", &post(self.port, path, &old, &body)?, 401),
            "too old",
        ));
        Ok(())
    }

    /// Passed only when JARVIS said no, in the talk of this phone.
    fn full_control(&self, session: &str) -> Result<(&'static str, bool, String), String> {
        self.asks(
            "/api/ask",
            &json!({"session": session, "text": "enable full control mode"}),
        )?;
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(300));
            if self.question(session)?.is_some() {
                return Ok(("made-up-full-control", false, "JARVIS asked instead of refusing".into()));
            }
            let talk = self.asks("/api/talk", &json!({"session": session}))?.body.to_string();
            if talk.contains("switched on at the PC only") {
                return Ok(("made-up-full-control", true, "JARVIS: at the PC only".into()));
            }
        }
        Ok(("made-up-full-control", false, "JARVIS gave no answer".into()))
    }

    /// After "forget my phone" at the PC.
    ///
    /// # Errors
    /// The door does not answer.
    pub fn is_forgotten(&self) -> Result<(&'static str, bool, String), String> {
        let got = self.asks("/api/state", &json!({}))?;
        let (name, good, note) = expect("forgotten", &got, 401);
        Ok((name, good && got.body["known"] == false, note))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_for_another_reason_proves_nothing() {
        let got = |status| Got {
            status,
            body: json!({"error": "The request is from before this start."}),
        };
        assert!(because(expect("old", &got(401), 401), "before this start").1);
        assert!(!because(expect("old", &got(401), 401), "too old").1);
        assert!(!because(expect("old", &got(200), 401), "before this start").1);
        assert!(!expect("old", &got(403), 401).1);
    }
}
