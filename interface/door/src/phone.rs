//! The door for the owner's phone (`docs/implementation/JARVIS_PHONE_PLAN.md`):
//! 127.0.0.1, a port of its own, and Tailscale hands it on inside the owner's
//! own network. Closed until the owner writes `JARVIS_PHONE=on`.
//!
//! Three locks. Tailscale names the owner on each request, and names nobody on
//! one that came from the open internet. The phone was paired at the PC with a
//! code that holds for two minutes. Every order is signed with the phone's key,
//! is not older than a minute and counts once (`jarvis_guard::remote`).
//!
//! The phone sees JARVIS's state, the talk and the goals, and can stop him. With
//! `JARVIS_PHONE_POWER=full` it can also ask for anything, and answer the
//! questions that are asked for it. Whatever it asks goes the way of a line typed
//! at the PC, through the same guard; no address here leads to a tool.
//!
//! Every paired phone can forget a phone and switch the power of all phones off: a lost one is then locked
//! out at once. Back on goes at the PC only.
//!
//! An answer counts for one question: the phone sends its seal back, and from
//! risk 3 on the owner's finger over that seal (`crate::finger`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::Response;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jarvis_base::chance::bits;
use jarvis_base::files::replace;
use jarvis_base::numbers::trim;
use jarvis_base::secrets::redact;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_base::text::{first, length};
use jarvis_guard::gate::Phoned;
use jarvis_guard::question::{Caller, Question, risk_name};
use jarvis_guard::remote::{
    Device, FINGER_FROM, OLDEST, Request as Order, Wants, allowed, has_full_power, is_switched_on, known,
};
use jarvis_health::Time;
use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::House;
use crate::finger::{self, Finger};
use crate::keys::{is_same, secret};
use crate::live::{self, Live};
use crate::server::{LARGE, line, no, read, sent, told};
use crate::talk::Lines;

/// A code for pairing holds so long, in milliseconds.
pub const CODE_HOLDS: i64 = 2 * 60_000;
/// After so many wrong ones it is worth nothing.
const WRONG: u8 = 5;
const PHONES: usize = 5;
/// The last lines of the talk, and so much of each.
const LINES: usize = 40;
const LONG: usize = 2_000;
const GOALS: usize = 20;
/// Of a warning, or of what JARVIS works on.
const NOTE: usize = 300;
/// The longest request, in signs.
const WORDS: usize = 2_000;
/// A session of the page ends when nothing was asked in it for so many milliseconds.
pub const SESSION_HOLDS: i64 = 30 * 60_000;
/// Pages that are open on one phone.
const SESSIONS: usize = 3;

/// WebAssembly may run; nothing comes from anywhere else.
const POLICY: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; connect-src 'self'; \
                      img-src 'self'; font-src 'self'; manifest-src 'self'; form-action 'none'; frame-ancestors 'none'; base-uri 'none'";
const PAGE: &str = include_str!("../../phone/page/index.html");
const STYLE: &str = include_str!("../../phone/page/phone.css");
const ICON: &[u8] = include_bytes!("../../phone/page/icon.png");
const PICTURES: [(&str, &str, &[u8]); 6] = [
    (
        "/orb-ready.webp",
        "image/webp",
        include_bytes!("../../phone/page/orb-ready.webp"),
    ),
    (
        "/orb-thinking.webp",
        "image/webp",
        include_bytes!("../../phone/page/orb-thinking.webp"),
    ),
    (
        "/orb-yes.webp",
        "image/webp",
        include_bytes!("../../phone/page/orb-yes.webp"),
    ),
    // The letters of the window on the PC.
    (
        "/michroma.ttf",
        "font/ttf",
        include_bytes!("../../fonts/Michroma-Regular.ttf"),
    ),
    (
        "/saira.ttf",
        "font/ttf",
        include_bytes!("../../fonts/SairaSemiCondensed-Regular.ttf"),
    ),
    (
        "/saira-semibold.ttf",
        "font/ttf",
        include_bytes!("../../fonts/SairaSemiCondensed-SemiBold.ttf"),
    ),
];
/// Written by `wasm-bindgen` from `interface/phone`; it is told to begin in `file`.
const LOADER: &str = include_str!("../../phone/built/jarvis_phone.js");
const PROGRAM: &[u8] = include_bytes!("../../phone/built/jarvis_phone_bg.wasm");

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// What a phone signs. The page has the same lines (`jarvis_phone::words::signed`).
pub fn signed(host: &str, path: &str, sent_at: u64, once: &str, body: &[u8]) -> String {
    let body = hex(&Sha256::digest(body));
    format!("jarvis-phone-1\n{host}\n{path}\n{sent_at}\n{once}\n{body}")
}

/// A phone that was paired. Of its key only the public half; of the owner's
/// name in Tailscale only a fingerprint.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Phone {
    id: String,
    name: String,
    key: String,
    owner: String,
    paired_at: i64,
    /// Without it this phone gives no dangerous yes. It is set while pairing and never later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    finger: Option<Finger>,
}

/// A page that is open on a phone.
struct Session {
    id: String,
    phone: String,
    seen: i64,
}

struct Code {
    text: String,
    until: i64,
    wrong: u8,
}

/// The paired phones, kept in `data/security/phones.json`.
pub struct Phones {
    file: PathBuf,
    now: Time,
    all: Mutex<Vec<Phone>>,
    /// This file is there while the power of the phones is switched off. It holds over a new start.
    off: PathBuf,
    is_off: AtomicBool,
    code: Mutex<Option<Code>>,
    /// What was asked and answered on them.
    pub lines: Lines,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Phones {
    /// # Errors
    /// The file is there and cannot be read. It is not touched.
    pub fn open(data: &Path, now: Time) -> std::io::Result<Self> {
        let file = data.join("security").join("phones.json");
        let all = match std::fs::read_to_string(&file) {
            Ok(text) => serde_json::from_str(&text)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        let off = data.join("security").join("phone-power-off.txt");
        Ok(Self {
            // When nobody can say, it is off.
            is_off: AtomicBool::new(off.try_exists().unwrap_or(true)),
            off,
            file,
            now,
            all: Mutex::new(all),
            code: Mutex::default(),
            lines: Lines::default(),
        })
    }

    /// A new code, for the owner at the PC. The one before is worth nothing.
    pub fn code(&self) -> String {
        // The rest of so large a number favours no code that anybody could use.
        let text = format!("{:06}", bits() % 1_000_000);
        *lock(&self.code) = Some(Code {
            text: text.clone(),
            until: (self.now)() + CODE_HOLDS,
            wrong: 0,
        });
        text
    }

    /// The names of the paired phones.
    pub fn names(&self) -> Vec<String> {
        lock(&self.all).iter().map(|phone| phone.name.clone()).collect()
    }

    fn keep(&self, all: &[Phone]) -> std::io::Result<()> {
        replace(&self.file, &serde_json::to_string_pretty(all)?)
    }

    /// Forgets every phone, and a code that still holds. How many there were.
    ///
    /// # Errors
    /// The disk refuses. They are forgotten until the next start all the same.
    pub fn forget(&self) -> std::io::Result<usize> {
        *lock(&self.code) = None;
        self.lines.forget();
        let mut all = lock(&self.all);
        let count = std::mem::take(&mut *all).len();
        self.keep(&all).map(|()| count)
    }

    /// Forgets one. `None`: there is none of this handle any more.
    ///
    /// # Errors
    /// The disk refuses. It is forgotten until the next start all the same.
    fn forget_one(&self, which: &str) -> std::io::Result<Option<String>> {
        let mut all = lock(&self.all);
        let Some(at) = all.iter().position(|phone| handle(&phone.id) == which) else {
            return Ok(None);
        };
        let gone = all.remove(at);
        self.lines.forget_of(&gone.id);
        self.keep(&all).map(|()| Some(gone.name))
    }

    /// The owner took the power of the PC from every phone.
    pub fn is_off(&self) -> bool {
        self.is_off.load(Ordering::SeqCst)
    }

    /// # Errors
    /// The disk refuses. It is off until the next start all the same.
    pub fn power_off(&self) -> std::io::Result<()> {
        self.is_off.store(true, Ordering::SeqCst);
        replace(
            &self.off,
            "The owner switched the power of the phones off. At the PC, type: phone power on\n",
        )
    }

    /// Only for the owner at the PC.
    ///
    /// # Errors
    /// The disk refuses. It stays off then.
    pub fn power_on(&self) -> std::io::Result<()> {
        match std::fs::remove_file(&self.off) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => self.is_off.store(false, Ordering::SeqCst),
        }
        Ok(())
    }

    /// Whether the code is the right one. It opens once.
    fn opens(&self, given: &str) -> bool {
        let mut code = lock(&self.code);
        let Some(known) = code.as_mut().filter(|code| (self.now)() <= code.until) else {
            *code = None;
            return false;
        };
        if is_same(given, &known.text) {
            *code = None;
            return true;
        }
        known.wrong += 1;
        if known.wrong >= WRONG {
            *code = None;
        }
        false
    }

    fn pair(&self, name: &str, key: &str, owner: &str, finger: Option<Finger>) -> std::io::Result<String> {
        let mut all = lock(&self.all);
        let phone = Phone {
            id: secret(),
            name: name.to_owned(),
            key: key.to_owned(),
            owner: fingerprint(owner),
            paired_at: (self.now)(),
            finger,
        };
        let mut new = all.clone();
        // The same key again is the same phone; the oldest makes room.
        new.retain(|known| known.key != phone.key);
        let more = (new.len() + 1).saturating_sub(PHONES);
        new.drain(..more);
        new.push(phone.clone());
        self.keep(&new)?;
        *all = new;
        Ok(phone.id)
    }

    fn known(&self) -> Vec<Phone> {
        lock(&self.all).clone()
    }
}

/// How one phone names another. The id itself is part of its orders and stays with it.
fn handle(id: &str) -> String {
    fingerprint(id)[..16].to_owned()
}

fn fingerprint(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

/// The orders that came in the last minutes, so that none counts twice.
#[derive(Default)]
struct Used {
    all: HashSet<String>,
    order: VecDeque<(u64, String)>,
}

impl Used {
    /// An order from a clock that is a minute ahead holds for two.
    fn drop_old(&mut self, now: u64) {
        while self
            .order
            .front()
            .is_some_and(|(at, _)| now.saturating_sub(*at) > 3 * OLDEST)
        {
            if let Some((_, once)) = self.order.pop_front() {
                self.all.remove(&once);
            }
        }
    }
}

pub struct PhoneDoor {
    house: Arc<dyn House>,
    live: Arc<Live>,
    phones: Arc<Phones>,
    now: Time,
    /// The owner's setting. Without it every order is refused, whoever opened the door.
    is_on: bool,
    /// The owner's setting gives the phones the power of the PC.
    may_be_full: bool,
    /// When each phone was here last, since JARVIS started.
    seen: Mutex<HashMap<String, i64>>,
    sessions: Mutex<Vec<Session>>,
    port: u16,
    opened: u64,
    used: Mutex<Used>,
}

/// A question of the guard as the phone shows it, with its seal. The code stands
/// in it, as in the console: it makes the owner stop and read, and is no secret.
fn shown((question, left): (Question, u64)) -> Value {
    json!({
        "id": question.id, "seal": hex(&question.seal()), "action": question.action, "target": question.target,
        "details": question.details, "why": question.why, "effect": question.effect, "risk": question.risk,
        "riskName": risk_name(question.risk), "detail": question.risk_detail, "undo": question.undo.word(),
        "agent": question.agent, "code": question.code(), "finger": question.risk >= FINGER_FROM, "left": left,
    })
}

fn unhex(text: &str) -> Vec<u8> {
    let pairs = text.as_bytes().chunks(2);
    let byte = |pair: &[u8]| {
        std::str::from_utf8(pair)
            .ok()
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
    };
    pairs.map(byte).collect::<Option<_>>().unwrap_or_default()
}

/// A name inside a Tailscale network, as the phone called it.
fn is_ours(host: &str) -> bool {
    let name = host.strip_suffix(".ts.net").unwrap_or_default();
    let is_sign = |sign: char| sign.is_ascii_alphanumeric() || sign == '-' || sign == '.';
    !name.is_empty() && name.chars().all(is_sign)
}

/// Shorter, and without a key. That comes first: half a key is not seen as one.
fn cut(value: &mut Value, name: &str, most: usize) {
    if let Some(text) = value[name].as_str() {
        let text = redact(text);
        let end = if length(&text) > most { "…" } else { "" };
        value[name] = json!(format!("{}{end}", first(&text, most)));
    }
}

/// How the PC and JARVIS are, out of the view of the window. Each field is named here, so what is
/// added to that view later does not reach the phone by itself. What is not known stays null.
fn overview(data: &Value) -> Value {
    let (meters, task) = (&data["meters"], &data["task"]);
    let steps = task["steps"].as_array();
    let done = steps.map(|all| all.iter().filter(|step| step["status"] == "done").count());
    let mut task = match task {
        Value::Null => Value::Null,
        task => json!({
            "title": task["goal"], "status": task["status"], "startedAt": task["startedAt"], "endedAt": task["endedAt"],
            "done": done, "steps": steps.map(Vec::len),
        }),
    };
    let mut model = json!({
        "status": data["model"]["status"], "name": data["model"]["name"], "detail": data["model"]["detail"],
    });
    let services = data["system"]["services"].as_array().into_iter().flatten();
    let services: Vec<Value> = services
        .map(|one| json!({"name": one["name"], "status": one["status"]}))
        .collect();
    let alerts = data["alerts"].as_array().into_iter().flatten();
    let alerts: Vec<Value> = alerts
        .map(|one| {
            let mut one = json!({"at": one["at"], "severity": one["severity"], "message": one["message"]});
            cut(&mut one, "message", NOTE);
            one
        })
        .collect();
    if !task.is_null() {
        cut(&mut task, "title", NOTE);
    }
    cut(&mut model, "detail", NOTE);
    json!({
        "at": data["system"]["at"], "cpu": meters["cpu"], "memory": meters["pc"], "disks": meters["disks"],
        "upSeconds": data["uptimeSeconds"], "status": data["system"]["status"], "services": services, "model": model,
        "task": task, "goals": data["goals"], "agents": data["agents"], "alerts": alerts,
    })
}

impl PhoneDoor {
    /// Opens the door on this PC and answers until `stop`. Port 0 is any free one.
    ///
    /// # Errors
    /// The port is taken.
    pub async fn open(
        port: u16,
        house: Arc<dyn House>,
        live: Arc<Live>,
        phones: Arc<Phones>,
        now: Time,
        settings: &Settings,
        stop: &Stop,
    ) -> std::io::Result<(Arc<Self>, tokio::task::JoinHandle<()>)> {
        // Never anywhere else than on this PC. Tailscale comes from here, too.
        let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port))).await?;
        let port = listener.local_addr()?.port();
        let opened = u64::try_from(now()).unwrap_or_default();
        let door = Arc::new(Self {
            house,
            live,
            phones,
            now,
            is_on: is_switched_on(settings),
            may_be_full: is_switched_on(settings) && has_full_power(settings),
            seen: Mutex::default(),
            sessions: Mutex::default(),
            port,
            opened,
            used: Mutex::default(),
        });
        let (me, ends) = (door.clone(), stop.clone());
        let rooms = Router::new().fallback(move |request: Request| {
            let (me, ends) = (me.clone(), ends.clone());
            async move {
                let answer = ends.unless(me.answer(request)).await;
                answer.unwrap_or_else(|_| no(StatusCode::SERVICE_UNAVAILABLE, "JARVIS is ending."))
            }
        });
        let stop = stop.clone();
        let serving = tokio::spawn(async move {
            let _ = stop.unless(axum::serve(listener, rooms).into_future()).await;
        });
        Ok((door, serving))
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    fn is_full(&self) -> bool {
        self.may_be_full && !self.phones.is_off()
    }

    fn at(&self) -> u64 {
        u64::try_from((self.now)()).unwrap_or_default()
    }

    async fn answer(&self, request: Request) -> Response {
        let (head, body) = request.into_parts();
        let (headers, path) = (&head.headers, head.uri.path());
        let host = line(headers, "host");
        if !is_ours(host) || line(headers, "x-forwarded-proto") != "https" {
            return no(StatusCode::MISDIRECTED_REQUEST, "Only through Tailscale.");
        }
        let owner = line(headers, "tailscale-user-login");
        if owner.is_empty() || headers.contains_key("tailscale-funnel-request") {
            tracing::warn!("the door for the phone refused a request without the owner's name from Tailscale");
            return no(StatusCode::FORBIDDEN, "Only from the owner's own Tailscale network.");
        }
        if head.method == Method::GET {
            return self.file(path);
        }
        if head.method != Method::POST {
            return no(StatusCode::METHOD_NOT_ALLOWED, "Not allowed.");
        }
        if headers.contains_key(header::ORIGIN) && line(headers, "origin").strip_prefix("https://") != Some(host) {
            return no(StatusCode::FORBIDDEN, "Requests from other sites are refused.");
        }
        if !line(headers, "content-type")
            .to_lowercase()
            .starts_with("application/json")
        {
            return no(StatusCode::UNSUPPORTED_MEDIA_TYPE, "Send JSON.");
        }
        let Ok(body) = axum::body::to_bytes(body, LARGE).await else {
            return no(StatusCode::PAYLOAD_TOO_LARGE, "Too large.");
        };
        let asked = read(Body::from(body.clone()), LARGE).await;
        if path == "/api/pair" {
            return self.pair(&asked, owner, host);
        }
        // What there is; anything else is no address here, signed or not.
        let wants = match path {
            "/api/state" | "/api/talk" | "/api/goals" | "/api/overview" | "/api/phones" => Wants::Status,
            "/api/stop" => Wants::Stop,
            "/api/forget" | "/api/power-off" => Wants::Less,
            "/api/session" | "/api/ask" => Wants::Ask,
            // A no is a way to stop, and as free as that.
            "/api/answer" if asked["yes"] == true => Wants::Approve,
            "/api/answer" => Wants::Stop,
            _ => return no(StatusCode::NOT_FOUND, "Not found."),
        };
        let (phone, mut order) = match self.who(headers, host, path, &body, owner, wants) {
            Ok(known) => known,
            Err((known, why)) => {
                let why = json!({"error": why, "known": known, "now": self.at()});
                return told(StatusCode::UNAUTHORIZED, why);
            }
        };
        lock(&self.seen).insert(phone.id.clone(), (self.now)());
        let caller = self.caller(&phone, asked["session"].as_str().unwrap_or_default());
        let question = caller.as_ref().and_then(|caller| self.house.asked_of(caller));
        if wants == Wants::Approve {
            // As the guard knows it, and not as the phone says.
            let seal = question.as_ref().map(|(question, _)| question.seal());
            order.risk = question.as_ref().map(|(question, _)| question.risk);
            order.finger = phone
                .finger
                .as_ref()
                .zip(seal)
                .is_some_and(|(finger, seal)| finger.holds(&asked["finger"], host, &seal));
        }
        if let Err(why) = allowed(&order, &self.device(&phone)) {
            tracing::warn!("the door for the phone refused {path}: {why}");
            let why = match wants {
                Wants::Approve if self.is_full() && order.risk.is_none() => {
                    "This question is not open any more, or it was asked somewhere else."
                }
                Wants::Approve if self.is_full() && phone.finger.is_none() => {
                    "This needs your fingerprint or face, and this phone was paired without it. Answer at the PC, or \
                     forget this phone at the PC and pair it again."
                }
                Wants::Approve if self.is_full() => "Your fingerprint or face was not confirmed. Nothing was approved.",
                _ => &why,
            };
            return no(StatusCode::FORBIDDEN, why);
        }
        match (path, caller) {
            ("/api/forget", _) => self.forget(trim(asked["phone"].as_str().unwrap_or_default())),
            ("/api/power-off", _) => self.power_off(),
            ("/api/session", _) => told(StatusCode::OK, json!({"session": self.begin(&phone)})),
            ("/api/ask" | "/api/answer", None) => told(
                StatusCode::CONFLICT,
                json!({"error": "This page was open for too long without a word. Try again.", "session": false}),
            ),
            ("/api/ask", Some(caller)) => self.ask(&asked, caller),
            ("/api/answer", Some(caller)) => self.reply(&asked, &caller, order.finger),
            (_, caller) => self.wish(path, &asked, &phone, caller.as_ref()).await,
        }
    }

    fn device(&self, phone: &Phone) -> Device {
        Device {
            fingerprint: fingerprint(&phone.key),
            full: self.is_full(),
            ..Device::default()
        }
    }

    /// Every phone, this one first.
    fn list(&self, mine: &Phone) -> Value {
        let seen = lock(&self.seen).clone();
        let mut all = self.phones.known();
        all.sort_by_key(|phone| (phone.id != mine.id, std::cmp::Reverse(phone.paired_at)));
        let all: Vec<Value> = all
            .iter()
            .map(|phone| {
                json!({
                    "phone": handle(&phone.id), "name": phone.name, "mine": phone.id == mine.id,
                    "finger": phone.finger.is_some(), "pairedAt": phone.paired_at, "seenAt": seen.get(&phone.id),
                })
            })
            .collect();
        json!({"phones": all})
    }

    /// Ends the pages of these phones. A question that waits for one of them is answered with no.
    fn end(&self, whose: impl Fn(&str) -> bool) {
        let phones = self.phones.known();
        let (gone, stay): (Vec<Session>, Vec<Session>) = {
            let mut all = lock(&self.sessions);
            let (gone, stay) = all.drain(..).partition(|one| whose(&one.phone));
            (gone, stay)
        };
        lock(&self.sessions).extend(stay);
        for one in gone {
            let Some(phone) = phones.iter().find(|phone| phone.id == one.phone) else {
                continue;
            };
            let caller = Caller {
                phone: one.phone,
                session: one.id,
                user: phone.owner.clone(),
            };
            if let Some((question, _)) = self.house.asked_of(&caller) {
                let _ = self.house.phoned(&Phoned {
                    question: &question.id,
                    seal: &question.seal(),
                    from: &caller,
                    words: "no",
                    finger: false,
                });
            }
        }
    }

    fn forget(&self, which: &str) -> Response {
        self.end(|id| handle(id) == which);
        let done = self.phones.forget_one(which);
        // Every page that waits for news hears it now.
        self.live.changed();
        match done {
            Ok(Some(name)) => {
                tracing::warn!("a phone was forgotten, from a phone: {name}");
                told(StatusCode::OK, json!({"forgotten": true}))
            }
            Ok(None) => no(StatusCode::NOT_FOUND, "This phone is not paired any more."),
            Err(e) => {
                tracing::error!("forgetting a phone could not be written down: {e}");
                let why = "This phone is locked out now, but the PC could not write it down. Say \"forget my phone\" at the PC.";
                no(StatusCode::INTERNAL_SERVER_ERROR, why)
            }
        }
    }

    fn power_off(&self) -> Response {
        // Off first: nothing new begins while what is open ends.
        let kept = self.phones.power_off();
        self.end(|_| true);
        self.house.phone_power(false);
        self.live.changed();
        tracing::warn!(
            "the power of the phones was switched off, from a phone; at the PC, \"phone power on\" gives it back"
        );
        match kept {
            Ok(()) => told(StatusCode::OK, json!({"off": true})),
            Err(e) => {
                tracing::error!("it could not be written down: {e}");
                let why = "The power is off until JARVIS starts again. The PC could not write it down.";
                no(StatusCode::INTERNAL_SERVER_ERROR, why)
            }
        }
    }

    /// A new session of the page. The oldest of this phone makes room.
    fn begin(&self, phone: &Phone) -> String {
        let (id, mut all) = (secret(), lock(&self.sessions));
        let mine = all.iter().filter(|one| one.phone == phone.id).count();
        if mine >= SESSIONS
            && let Some(oldest) = all.iter().position(|one| one.phone == phone.id)
        {
            all.remove(oldest);
        }
        all.push(Session {
            id: id.clone(),
            phone: phone.id.clone(),
            seen: (self.now)(),
        });
        id
    }

    /// Who asks, when the session is one of this phone and still open.
    fn caller(&self, phone: &Phone, session: &str) -> Option<Caller> {
        let now = (self.now)();
        let mut all = lock(&self.sessions);
        all.retain(|one| now - one.seen <= SESSION_HOLDS);
        let one = all
            .iter_mut()
            .find(|one| one.phone == phone.id && is_same(session, &one.id))?;
        one.seen = now;
        Some(Caller {
            phone: phone.id.clone(),
            session: one.id.clone(),
            user: phone.owner.clone(),
        })
    }

    fn ask(&self, asked: &Value, caller: Caller) -> Response {
        let text = trim(asked["text"].as_str().unwrap_or_default());
        if text.is_empty() || length(text) > WORDS {
            return no(
                StatusCode::BAD_REQUEST,
                format!("Write something, of at most {WORDS} signs."),
            );
        }
        tracing::info!("a request from the phone");
        self.phones.lines.asked(&caller.phone, text, (self.now)());
        self.house.hear_from(text.to_owned(), caller);
        told(StatusCode::ACCEPTED, json!({"accepted": true}))
    }

    fn reply(&self, asked: &Value, caller: &Caller, finger: bool) -> Response {
        let code = trim(asked["code"].as_str().unwrap_or_default());
        let words = match (asked["yes"] == true, code) {
            (false, _) => "no".to_owned(),
            (true, "") => "approve".to_owned(),
            (true, code) => format!("approve {code}"),
        };
        let reply = Phoned {
            question: asked["question"].as_str().unwrap_or_default(),
            seal: &unhex(asked["seal"].as_str().unwrap_or_default()),
            from: caller,
            words: &words,
            finger,
        };
        match self.house.phoned(&reply) {
            Ok(()) => told(StatusCode::OK, json!({"accepted": true})),
            Err(why) => no(StatusCode::CONFLICT, why),
        }
    }

    /// The page. There is nothing of the owner in it.
    fn file(&self, path: &str) -> Response {
        let (kind, body) = match path {
            "/" => ("text/html; charset=utf-8", Body::from(PAGE)),
            "/phone.css" => ("text/css; charset=utf-8", Body::from(STYLE)),
            "/jarvis_phone.js" => {
                let begins = format!("{LOADER}\n__wbg_init();\n");
                ("text/javascript; charset=utf-8", Body::from(begins))
            }
            "/jarvis_phone_bg.wasm" => ("application/wasm", Body::from(PROGRAM)),
            "/icon.png" => ("image/png", Body::from(ICON)),
            "/phone.webmanifest" => {
                let about = json!({
                    "name": "JARVIS", "short_name": "JARVIS", "start_url": "/", "scope": "/", "display": "standalone",
                    "background_color": "#03070d", "theme_color": "#03070d",
                    "icons": [{"src": "/icon.png", "sizes": "512x512", "type": "image/png"}],
                });
                ("application/manifest+json", Body::from(about.to_string()))
            }
            "/api/time" => return told(StatusCode::OK, json!({"now": self.at()})),
            _ => match PICTURES.iter().find(|(name, ..)| *name == path) {
                Some((_, kind, body)) => (*kind, Body::from(*body)),
                None => return no(StatusCode::NOT_FOUND, "Not found."),
            },
        };
        sent(StatusCode::OK, kind, POLICY, body)
    }

    fn pair(&self, asked: &Value, owner: &str, host: &str) -> Response {
        let word = |name: &str| trim(asked[name].as_str().unwrap_or_default());
        let (name, key) = (first(word("name"), 40), word("key"));
        let is_key = STANDARD.decode(key).is_ok_and(|key| key.len() == 65 && key[0] == 4);
        if name.is_empty() || name.chars().any(char::is_control) || !is_key {
            return no(StatusCode::BAD_REQUEST, "The phone sent no name or no key.");
        }
        if !self.is_on || !self.phones.opens(word("code")) {
            tracing::warn!("a wrong or old code for pairing a phone");
            let why = "This code is wrong or too old. Say \"pair my phone\" at the PC for a new one.";
            return no(StatusCode::FORBIDDEN, why);
        }
        // Only now: what is told before the code was used up would help to guess it.
        let finger = match &asked["finger"] {
            Value::Null => None,
            given => {
                let Some(finger) = Finger::new(given, host, &finger::to_pair(host, word("code"), key)) else {
                    let why = "The phone did not confirm your fingerprint or face. Say \"pair my phone\" at the PC once \
                               more.";
                    return no(StatusCode::FORBIDDEN, why);
                };
                Some(finger)
            }
        };
        let with = if finger.is_some() { "with" } else { "without" };
        match self.phones.pair(name, key, owner, finger) {
            Ok(id) => {
                tracing::info!("a phone was paired, {with} the owner's fingerprint or face: {name}");
                told(StatusCode::OK, json!({"id": id}))
            }
            Err(e) => {
                tracing::error!("the phone could not be paired: {e}");
                no(StatusCode::INTERNAL_SERVER_ERROR, "The PC could not keep the phone.")
            }
        }
    }

    /// The phone this order comes from. If it does not count: whether the phone is known, and why.
    fn who(
        &self,
        headers: &HeaderMap,
        host: &str,
        path: &str,
        body: &[u8],
        owner: &str,
        wants: Wants,
    ) -> Result<(Phone, Order), (bool, String)> {
        let id = line(headers, "x-phone");
        let once = Some(line(headers, "x-once")).filter(|once| (16..=64).contains(&once.len()));
        let once = once.unwrap_or_default();
        let sent_at: u64 = line(headers, "x-sent").parse().unwrap_or(u64::MAX);
        let owner = fingerprint(owner);
        let all = self.phones.known();
        let phone = all.iter().find(|phone| phone.id == id && phone.owner == owner);
        let holds = phone.is_some_and(|phone| {
            let key = STANDARD.decode(&phone.key).unwrap_or_default();
            let signature = STANDARD.decode(line(headers, "x-signature")).unwrap_or_default();
            let words = signed(host, path, sent_at, once, body);
            UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, key)
                .verify(words.as_bytes(), &signature)
                .is_ok()
        });
        let devices: HashMap<String, Device> = phone
            .iter()
            .map(|phone| (phone.id.clone(), self.device(phone)))
            .collect();
        let order = Order {
            encrypted: true,
            device: Some(id.to_owned()),
            signed_by: phone.map(|phone| fingerprint(&phone.key)),
            signature_holds: holds,
            sent_at,
            once: once.to_owned(),
            wants,
            tool: None,
            risk: None,
            finger: false,
        };
        let now = self.at();
        // What was used before this start is not known any more.
        if phone.is_some() && sent_at < self.opened {
            return Err((true, "The request is from before this start.".into()));
        }
        let mut used = lock(&self.used);
        let Used { all, order: came } = &mut *used;
        let was = all.len();
        let decided = known(&order, &devices, all, now, self.is_on).map(|_| ());
        if all.len() > was {
            came.push_back((now, order.once.clone()));
        }
        used.drop_old(now);
        match (decided, phone) {
            (Ok(()), Some(phone)) => Ok((phone.clone(), order)),
            (decided, phone) => {
                let why = decided.err().unwrap_or_default();
                tracing::warn!("the door for the phone refused {path}: {why}");
                Err((phone.is_some(), why))
            }
        }
    }

    async fn wish(&self, path: &str, asked: &Value, phone: &Phone, caller: Option<&Caller>) -> Response {
        let view = async |name: &str| match self.house.view(name).await {
            Some(Ok(data)) => Ok(data),
            _ => Err(no(StatusCode::SERVICE_UNAVAILABLE, "JARVIS is still starting.")),
        };
        match path {
            "/api/state" => {
                let after = asked["after"].as_u64().unwrap_or_default();
                let wait = Duration::from_millis(asked["wait"].as_u64().unwrap_or_default()).min(live::HOLD);
                match self.live.ask(after, wait).await {
                    // It was forgotten while it waited.
                    _ if !self.phones.known().iter().any(|one| one.id == phone.id) => told(
                        StatusCode::UNAUTHORIZED,
                        json!({"error": "Unknown device.", "known": false}),
                    ),
                    Some(status) => {
                        let mut status = json!(status);
                        status["phone"] = json!({
                            "full": self.is_full(), "finger": phone.finger.as_ref().map(Finger::id),
                            "session": caller.is_some(), "off": self.may_be_full && self.phones.is_off(),
                            "asked": caller.and_then(|caller| self.house.asked_of(caller)).map(shown),
                        });
                        told(StatusCode::OK, status)
                    }
                    None => no(StatusCode::TOO_MANY_REQUESTS, "Too many windows are waiting."),
                }
            }
            "/api/talk" => match view("conversation").await {
                Ok(mut data) => {
                    let all = data["messages"].as_array_mut().map(std::mem::take).unwrap_or_default();
                    // A note of JARVIS to himself, and nothing that was said.
                    let is_said = |line: &Value| !line["text"].as_str().is_some_and(|t| t.starts_with("[Planning]"));
                    let all = all.into_iter().filter(is_said).collect();
                    let all = self.phones.lines.with(&phone.id, all);
                    // The phone names the last line it has, and is not sent the same again.
                    let last = all.last().map(|one| &one["id"]);
                    if last.is_some_and(|id| !id.is_null() && *id == asked["last"]) {
                        return told(StatusCode::OK, json!({"same": true}));
                    }
                    let mut last: Vec<Value> = all.into_iter().rev().take(LINES).collect();
                    last.reverse();
                    last.iter_mut().for_each(|one| cut(one, "text", LONG));
                    told(StatusCode::OK, json!({"messages": last}))
                }
                Err(answer) => answer,
            },
            "/api/goals" => match view("goals").await {
                Ok(mut data) => {
                    let mut goals = data["goals"].as_array_mut().map(std::mem::take).unwrap_or_default();
                    goals.truncate(GOALS);
                    let kept = ["id", "title", "status", "progress", "waitingFor", "blocked", "outcome"];
                    let goals: Vec<Value> = goals
                        .iter()
                        .map(|goal| {
                            kept.iter()
                                .map(|name| ((*name).to_owned(), goal[*name].clone()))
                                .collect()
                        })
                        .collect();
                    told(StatusCode::OK, json!({"goals": goals}))
                }
                Err(answer) => answer,
            },
            "/api/phones" => told(StatusCode::OK, self.list(phone)),
            "/api/overview" => match view("overview").await {
                Ok(data) => told(StatusCode::OK, overview(&data)),
                Err(answer) => answer,
            },
            // Also while the guard asks: the question is then withdrawn, which counts as "no".
            "/api/stop" => {
                tracing::info!("stop, from the phone");
                self.house.hear("stop".into());
                told(StatusCode::ACCEPTED, json!({"accepted": true}))
            }
            _ => no(StatusCode::NOT_FOUND, "Not found."),
        }
    }
}
