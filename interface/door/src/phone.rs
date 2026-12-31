//! The door for the owner's phone (`docs/implementation/JARVIS_PHONE_PLAN.md`):
//! 127.0.0.1, a port of its own, and Tailscale hands it on inside the owner's
//! own network. Closed until the owner writes `JARVIS_PHONE=on`.
//!
//! Three locks. Tailscale names the owner on each request, and names nobody on
//! one that came from the open internet. The phone was paired at the PC with a
//! code that holds for two minutes. Every order is signed with the phone's key,
//! is not older than a minute and counts once (`jarvis_guard::remote`).
//!
//! The phone sees JARVIS's state, the talk and the goals, and can stop him.
//! It can do nothing else here: no other address leads to a tool.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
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
use jarvis_guard::remote::{Device, OLDEST, Request as Order, Wants, decide, is_switched_on};
use jarvis_health::Time;
use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::House;
use crate::keys::{is_same, secret};
use crate::live::{self, Live};
use crate::server::{LARGE, line, no, read, sent, told};

/// A code for pairing holds so long, in milliseconds.
pub const CODE_HOLDS: i64 = 2 * 60_000;
/// After so many wrong ones it is worth nothing.
const WRONG: u8 = 5;
const PHONES: usize = 5;
/// The last lines of the talk, and so much of each.
const LINES: usize = 40;
const LONG: usize = 2_000;
const GOALS: usize = 20;

/// WebAssembly may run; nothing comes from anywhere else.
const POLICY: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; connect-src 'self'; \
                      img-src 'self'; manifest-src 'self'; form-action 'none'; frame-ancestors 'none'; base-uri 'none'";
const PAGE: &str = include_str!("../../phone/page/index.html");
const STYLE: &str = include_str!("../../phone/page/phone.css");
const ICON: &[u8] = include_bytes!("../../phone/page/icon.png");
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
    code: Mutex<Option<Code>>,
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
        Ok(Self {
            file,
            now,
            all: Mutex::new(all),
            code: Mutex::default(),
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
        let mut all = lock(&self.all);
        let count = std::mem::take(&mut *all).len();
        self.keep(&all).map(|()| count)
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

    fn pair(&self, name: &str, key: &str, owner: &str) -> std::io::Result<String> {
        let mut all = lock(&self.all);
        let phone = Phone {
            id: secret(),
            name: name.to_owned(),
            key: key.to_owned(),
            owner: fingerprint(owner),
            paired_at: (self.now)(),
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
    port: u16,
    opened: u64,
    used: Mutex<Used>,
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
            return self.pair(&asked, owner);
        }
        // What there is; anything else is no address here, signed or not.
        let wants = match path {
            "/api/state" | "/api/talk" | "/api/goals" => Wants::Status,
            "/api/stop" => Wants::Stop,
            _ => return no(StatusCode::NOT_FOUND, "Not found."),
        };
        if let Err((known, why)) = self.may(headers, host, path, &body, owner, wants) {
            let why = json!({"error": why, "known": known, "now": self.at()});
            return told(StatusCode::UNAUTHORIZED, why);
        }
        self.wish(path, &asked).await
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
                    "background_color": "#071019", "theme_color": "#071019",
                    "icons": [{"src": "/icon.png", "sizes": "512x512", "type": "image/png"}],
                });
                ("application/manifest+json", Body::from(about.to_string()))
            }
            "/api/time" => return told(StatusCode::OK, json!({"now": self.at()})),
            _ => return no(StatusCode::NOT_FOUND, "Not found."),
        };
        sent(StatusCode::OK, kind, POLICY, body)
    }

    fn pair(&self, asked: &Value, owner: &str) -> Response {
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
        match self.phones.pair(name, key, owner) {
            Ok(id) => {
                tracing::info!("a phone was paired: {name}");
                told(StatusCode::OK, json!({"id": id}))
            }
            Err(e) => {
                tracing::error!("the phone could not be paired: {e}");
                no(StatusCode::INTERNAL_SERVER_ERROR, "The PC could not keep the phone.")
            }
        }
    }

    /// Whether this order counts. If not: whether the phone is known, and why.
    fn may(
        &self,
        headers: &HeaderMap,
        host: &str,
        path: &str,
        body: &[u8],
        owner: &str,
        wants: Wants,
    ) -> Result<(), (bool, String)> {
        let id = line(headers, "x-phone");
        let once = Some(line(headers, "x-once")).filter(|once| (16..=64).contains(&once.len()));
        let once = once.unwrap_or_default();
        let sent_at: u64 = line(headers, "x-sent").parse().unwrap_or(u64::MAX);
        let owner = fingerprint(owner);
        let known = self.phones.known();
        let phone = known.iter().find(|phone| phone.id == id && phone.owner == owner);
        let holds = phone.is_some_and(|phone| {
            let key = STANDARD.decode(&phone.key).unwrap_or_default();
            let signature = STANDARD.decode(line(headers, "x-signature")).unwrap_or_default();
            let words = signed(host, path, sent_at, once, body);
            UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, key)
                .verify(words.as_bytes(), &signature)
                .is_ok()
        });
        let of = |phone: &Phone| Device {
            fingerprint: fingerprint(&phone.key),
            ..Device::default()
        };
        let devices: HashMap<String, Device> = phone.iter().map(|phone| (phone.id.clone(), of(phone))).collect();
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
        };
        let now = self.at();
        // What was used before this start is not known any more.
        if phone.is_some() && sent_at < self.opened {
            return Err((true, "The request is from before this start.".into()));
        }
        let mut used = lock(&self.used);
        let Used { all, order: came } = &mut *used;
        let was = all.len();
        let decided = decide(&order, &devices, all, now, self.is_on);
        if all.len() > was {
            came.push_back((now, order.once));
        }
        used.drop_old(now);
        decided.map(|_| ()).map_err(|why| {
            tracing::warn!("the door for the phone refused {path}: {why}");
            (phone.is_some(), why)
        })
    }

    async fn wish(&self, path: &str, asked: &Value) -> Response {
        let view = async |name: &str| match self.house.view(name).await {
            Some(Ok(data)) => Ok(data),
            _ => Err(no(StatusCode::SERVICE_UNAVAILABLE, "JARVIS is still starting.")),
        };
        match path {
            "/api/state" => {
                let after = asked["after"].as_u64().unwrap_or_default();
                let wait = Duration::from_millis(asked["wait"].as_u64().unwrap_or_default()).min(live::HOLD);
                match self.live.ask(after, wait).await {
                    Some(status) => told(StatusCode::OK, json!(status)),
                    None => no(StatusCode::TOO_MANY_REQUESTS, "Too many windows are waiting."),
                }
            }
            "/api/talk" => match view("conversation").await {
                Ok(mut data) => {
                    let all = data["messages"].as_array_mut().map(std::mem::take).unwrap_or_default();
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
