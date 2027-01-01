//! The door itself: who may in, and what is asked.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::{Query, Request};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::Response;
use jarvis_base::numbers::number;
use jarvis_base::secrets::{redact, redact_value};
use jarvis_base::stop::Stop;
use jarvis_base::text::{first, length};
use jarvis_base::{found, hits};
use jarvis_core::words::input::has_no_words;
use jarvis_guard::gate::Phoned;
use jarvis_guard::question::{Caller, Question};
use jarvis_health::Time;
use jarvis_health::heal::Later;
use serde_json::{Map, Value, json};

use crate::keys::{is_same, secret};
use crate::layer::{self, Layer};
use crate::live::{self, Live};

/// Without a sign the owner must log in again after so long, in milliseconds.
const IDLE: i64 = 30 * 60_000;
pub(crate) const LARGE: usize = 16 * 1_024;
/// A picture names every tool.
const LARGE_PICTURE: usize = 64 * 1_024;
const LONG_MESSAGE: usize = 4_000;
const WRONG: usize = 5;
const WRONG_WITHIN: i64 = 60_000;

/// What came of a tool.
#[derive(Clone, Debug, Default)]
pub struct Done {
    pub success: bool,
    pub output: String,
    pub error: Option<String>,
}

/// JARVIS, as the door needs it.
pub trait House: Send + Sync {
    /// Runs one of the tools of the fixed list, through the registry.
    fn run<'a>(&'a self, tool: &'a str, args: Map<String, Value>) -> Later<'a, Done>;
    /// How the model is, for the page.
    fn model(&self) -> Value;
    /// One screen of the window. `None`: there is none with this name. `Err`: why it cannot be shown.
    fn view<'a>(&'a self, name: &'a str) -> Later<'a, Option<Result<Value, String>>>;
    /// The guard waits for an answer.
    fn is_asked(&self) -> bool;
    /// A line of the owner, as if it was typed in JARVIS's own window. It is answered by itself.
    fn hear(&self, text: String);
    /// A request of the owner from the phone. Who asked is asked and answered there.
    fn hear_from(&self, text: String, caller: Caller);
    /// The question that waits for this phone, and for how many milliseconds.
    fn asked_of(&self, caller: &Caller) -> Option<(Question, u64)>;
    /// An answer from the phone, for the guard.
    ///
    /// # Errors
    /// Why it does not count.
    fn phoned(&self, reply: &Phoned<'_>) -> Result<(), &'static str>;
    /// Whether phones have the power of the PC from now on: the guard then asks them, or not.
    fn phone_power(&self, on: bool);
    /// As Ctrl+C in JARVIS's own window.
    fn shut_down(&self);
}

/// What opens the door.
#[derive(Clone)]
pub struct Locks {
    /// The owner's token.
    pub owner: String,
    /// The layer's key.
    pub layer: String,
}

struct Session {
    csrf: String,
    seen: i64,
}

pub struct Door {
    house: Arc<dyn House>,
    live: Arc<Live>,
    layer: Arc<Layer>,
    locks: Locks,
    now: Time,
    port: u16,
    sessions: Mutex<HashMap<String, Session>>,
    wrong: Mutex<Vec<i64>>,
}

/// What a button does: its tool, and what of the body goes to it.
const BUTTONS: [&str; 8] = [
    "pause_goal",
    "resume_goal",
    "cancel_goal",
    "stop_agents",
    "disable_full_control",
    "speak_first",
    "improve",
    "enable_full_control",
];

/// A value as JavaScript writes it into a text.
fn text(value: &Value, usual: &str, most: usize) -> String {
    let text = match value {
        Value::Null => usual.to_owned(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    first(&text, most).to_owned()
}

fn button(name: &str, body: &Value) -> Option<(&'static str, Value)> {
    let goal = |action: &str| {
        let goal = text(&body["goal"], "latest", 120);
        ("goal_control", json!({"action": action, "goal": goal}))
    };
    let own = |tool: &'static str, usual: &str, long: usize| {
        let mut args = json!({ "action": text(&body["to"], usual, 20) });
        let id = text(&body["id"], "", long);
        if !id.is_empty() {
            args["id"] = json!(id);
        }
        (tool, args)
    };
    Some(match name {
        "pause_goal" => goal("pause"),
        "resume_goal" => goal("resume"),
        "cancel_goal" => goal("cancel"),
        "stop_agents" => ("cancel_agent_task", json!({"which": "all"})),
        "disable_full_control" => ("disable_full_control_session", json!({})),
        "speak_first" => own("speak_first", "status", 60),
        "improve" => own("improvements", "list", 80),
        "enable_full_control" => {
            let minutes = number(&text(&body["minutes"], "10", 40));
            #[allow(clippy::cast_possible_truncation, reason = "whole numbers only")]
            let minutes = match minutes {
                n if n.fract() == 0.0 && n.abs() < 1e9 => json!(n as i64),
                n => json!(n),
            };
            let args = json!({"action": "enable", "durationMinutes": minutes});
            ("enable_full_control_session", args)
        }
        _ => return None,
    })
}

const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; form-action \
                      'none'; frame-ancestors 'none'; base-uri 'none'";
const PAGE: &str = include_str!("../../../system/controlCenter/index.html");
const SCRIPT: &str = include_str!("../../../system/controlCenter/app.js");
const STYLE: &str = include_str!("../../../system/controlCenter/app.css");

fn answer(status: StatusCode, kind: &'static str, body: String) -> Response {
    sent(status, kind, POLICY, Body::from(body))
}

/// With what a browser is told to be careful about.
pub(crate) fn sent(status: StatusCode, kind: &'static str, policy: &'static str, body: Body) -> Response {
    let mut answer = Response::new(body);
    *answer.status_mut() = status;
    let headers = answer.headers_mut();
    for (name, value) in [
        (header::CONTENT_TYPE, kind),
        (header::CACHE_CONTROL, "no-store"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CONTENT_SECURITY_POLICY, policy),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    answer
}

/// Nothing goes out with a key in it.
pub(crate) fn told(status: StatusCode, body: Value) -> Response {
    let body = redact_value(body).to_string();
    answer(status, "application/json; charset=utf-8", body)
}

pub(crate) fn no(status: StatusCode, why: impl Into<String>) -> Response {
    told(status, json!({"error": why.into()}))
}

fn with_cookie(mut answer: Response, cookie: &str) -> Response {
    if let Ok(cookie) = HeaderValue::from_str(cookie) {
        answer.headers_mut().insert(header::SET_COOKIE, cookie);
    }
    answer
}

pub(crate) fn line<'h>(headers: &'h HeaderMap, name: &str) -> &'h str {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

/// The body, when it is an object of JSON and not too large. Nothing at all is an empty one.
pub(crate) async fn read(body: Body, most: usize) -> Value {
    let bytes = to_bytes(body, most).await.ok();
    let value = bytes.and_then(|bytes| match &bytes[..] {
        [] => Some(json!({})),
        bytes => serde_json::from_slice::<Value>(bytes).ok(),
    });
    value.filter(Value::is_object).unwrap_or(Value::Null)
}

impl Door {
    /// Opens the door on this PC and answers until `stop`. Port 0 is any free one.
    ///
    /// # Errors
    /// The port is taken.
    pub async fn open(
        port: u16,
        house: Arc<dyn House>,
        live: Arc<Live>,
        layer: Arc<Layer>,
        locks: Locks,
        now: Time,
        stop: &Stop,
    ) -> std::io::Result<(Arc<Self>, tokio::task::JoinHandle<()>)> {
        // Never anywhere else than on this PC.
        let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port))).await?;
        let port = listener.local_addr()?.port();
        let door = Arc::new(Self {
            house,
            live,
            layer,
            locks,
            now,
            port,
            sessions: Mutex::default(),
            wrong: Mutex::default(),
        });
        let (me, ends) = (door.clone(), stop.clone());
        let rooms = Router::new().fallback(move |request: Request| {
            let (me, ends) = (me.clone(), ends.clone());
            async move {
                let answer = ends.unless(me.answer(request)).await;
                answer.unwrap_or_else(|_| no(StatusCode::SERVICE_UNAVAILABLE, "JARVIS is ending."))
            }
        });
        tracing::info!("the door for the window is open on http://127.0.0.1:{port} (this PC only)");
        let stop = stop.clone();
        let serving = tokio::spawn(async move {
            // The end does not wait for a question that is held open.
            let _ = stop.unless(axum::serve(listener, rooms).into_future()).await;
        });
        Ok((door, serving))
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    fn sessions(&self) -> MutexGuard<'_, HashMap<String, Session>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One of the names of this door. Another one means that a page elsewhere calls it by a name of its own.
    fn is_here(&self, name: &str) -> bool {
        let is = |host: &str| name.strip_prefix(host) == Some(&format!(":{}", self.port));
        is("127.0.0.1") || is("localhost") || is("[::1]")
    }

    /// The session of a caller who has logged in, and its second proof.
    fn session(&self, headers: &HeaderMap) -> Option<(String, String)> {
        let cookie = found!(r"(?:^|;\s*)jcc_session=([A-Za-z0-9_-]{20,})", line(headers, "cookie"))?;
        let id = cookie.text(1).to_owned();
        let now = (self.now)();
        let mut sessions = self.sessions();
        sessions.retain(|_, session| now - session.seen <= IDLE);
        let session = sessions.get_mut(&id)?;
        session.seen = now;
        Some((id, session.csrf.clone()))
    }

    async fn answer(&self, request: Request) -> Response {
        let (head, body) = request.into_parts();
        let headers = &head.headers;
        if !self.is_here(line(headers, "host")) {
            return no(StatusCode::MISDIRECTED_REQUEST, "Wrong host.");
        }
        let path = head.uri.path();
        let is = |method: &Method| head.method == *method;
        if is(&Method::GET) {
            let page = match path {
                "/" => Some(("text/html; charset=utf-8", PAGE)),
                "/app.js" => Some(("text/javascript; charset=utf-8", SCRIPT)),
                "/app.css" => Some(("text/css; charset=utf-8", STYLE)),
                _ => None,
            };
            if let Some((kind, page)) = page {
                return answer(StatusCode::OK, kind, page.to_owned());
            }
        }
        let origin = headers.get(header::ORIGIN).map(|_| line(headers, "origin"));
        if is(&Method::POST) {
            let is_own = |origin: &str| origin.strip_prefix("http://").is_some_and(|name| self.is_here(name));
            if origin.is_some_and(|origin| !is_own(origin)) {
                return no(StatusCode::FORBIDDEN, "Requests from other sites are refused.");
            }
            let kind = line(headers, "content-type").to_lowercase();
            if !kind.starts_with("application/json") {
                return no(StatusCode::UNSUPPORTED_MEDIA_TYPE, "Send JSON.");
            }
            if path == "/api/login" {
                return self.log_in(&read(body, LARGE).await);
            }
        }
        if !path.starts_with("/api/") {
            return no(StatusCode::NOT_FOUND, "Not found.");
        }
        let asked = Query::<HashMap<String, String>>::try_from_uri(&head.uri);
        let asked = asked.map(|Query(asked)| asked).unwrap_or_default();
        if let Some(what) = path.strip_prefix("/api/mind/") {
            // A program on this PC names no origin; a web page always does.
            if origin.is_some() {
                return no(StatusCode::FORBIDDEN, "Not for web pages.");
            }
            let given = line(headers, "authorization")
                .strip_prefix("Bearer ")
                .unwrap_or_default();
            if given.is_empty() || !is_same(given, &self.locks.layer) {
                return no(StatusCode::UNAUTHORIZED, "Wrong key.");
            }
            return self.for_the_layer(&head.method, what, &asked, body).await;
        }
        let Some((id, csrf)) = self.session(headers) else {
            return no(StatusCode::UNAUTHORIZED, "Log in first.");
        };
        if is(&Method::GET) {
            match path {
                "/api/status" => return told(StatusCode::OK, self.status().await),
                "/api/live" => {
                    let (after, wait) = held(&asked, live::HOLD);
                    return match self.live.ask(after, wait).await {
                        Some(status) => told(StatusCode::OK, json!(status)),
                        None => no(StatusCode::TOO_MANY_REQUESTS, "Too many windows are waiting."),
                    };
                }
                "/api/view" => {
                    let name = asked.get("name").map(String::as_str).unwrap_or_default();
                    return match self.house.view(name).await {
                        Some(Ok(data)) => told(StatusCode::OK, json!({"ok": true, "data": data})),
                        Some(Err(why)) => told(StatusCode::OK, json!({"ok": false, "reason": first(&why, 200)})),
                        None => no(StatusCode::NOT_FOUND, "There is no such screen."),
                    };
                }
                _ => {}
            }
        }
        if !is(&Method::POST) {
            return no(StatusCode::METHOD_NOT_ALLOWED, "Not allowed.");
        }
        let given = line(headers, "x-csrf-token");
        if given.is_empty() || !is_same(given, &csrf) {
            return no(StatusCode::FORBIDDEN, "Missing or wrong CSRF token.");
        }
        self.wish(path, &id, body).await
    }

    fn log_in(&self, body: &Value) -> Response {
        let now = (self.now)();
        let mut wrong = self.wrong.lock().unwrap_or_else(PoisonError::into_inner);
        wrong.retain(|at| now - at < WRONG_WITHIN);
        if wrong.len() >= WRONG {
            return no(StatusCode::TOO_MANY_REQUESTS, "Too many wrong tokens. Wait a minute.");
        }
        let given = body["token"].as_str().unwrap_or_default();
        if given.is_empty() || !is_same(given, &self.locks.owner) {
            wrong.push(now);
            tracing::warn!("the door refused a wrong token");
            return no(StatusCode::UNAUTHORIZED, "Wrong token.");
        }
        let (id, csrf) = (secret(), secret());
        let cookie = format!(
            "jcc_session={id}; HttpOnly; SameSite=Strict; Path=/; Max-Age={}",
            IDLE / 1_000
        );
        let seen = now;
        let answer = answer(
            StatusCode::OK,
            "application/json; charset=utf-8",
            json!({ "csrf": csrf }).to_string(),
        );
        self.sessions().insert(id, Session { csrf, seen });
        tracing::info!("the owner opened the door");
        with_cookie(answer, &cookie)
    }

    async fn status(&self) -> Value {
        let ask = |tool: &'static str, args: Value| async move {
            let args = args.as_object().cloned().unwrap_or_default();
            let done = self.house.run(tool, args).await;
            if done.success {
                return done.output;
            }
            let why = done.error.unwrap_or_else(|| "failed".into());
            format!("unavailable: {}", first(&redact(&why), 120))
        };
        json!({
            "permissions": ask("get_permission_status", json!({})).await,
            "goals": ask("goal_status", json!({})).await,
            "agents": ask("agent_status", json!({"question": "summary"})).await,
            "model": self.house.model(),
            "actions": BUTTONS,
        })
    }

    async fn for_the_layer(
        &self,
        method: &Method,
        what: &str,
        asked: &HashMap<String, String>,
        body: Body,
    ) -> Response {
        let taken = |done: Result<(), String>| match done {
            Ok(()) => told(StatusCode::OK, json!({"ok": true})),
            Err(why) => no(StatusCode::BAD_REQUEST, format!("Not taken: {why}.")),
        };
        match (method.as_str(), what) {
            ("GET", "facts") => {
                let (after, wait) = held(asked, layer::HOLD);
                told(StatusCode::OK, json!(self.layer.facts(after, wait).await))
            }
            ("POST", "picture") => {
                let body = read(body, LARGE_PICTURE).await;
                taken(self.layer.take_picture(&body).map_err(str::to_owned))
            }
            ("POST", "scene") => {
                let body = read(body, LARGE_PICTURE).await;
                taken(self.layer.take_scene(&body).map_err(str::to_owned))
            }
            ("POST", "suggest") => match self.layer.suggest(&read(body, LARGE).await).await {
                Some(answer) => told(StatusCode::OK, answer.as_json()),
                None => no(StatusCode::BAD_REQUEST, "Not taken: not a subject."),
            },
            ("POST", "improve") => taken(self.layer.improve(&read(body, LARGE_PICTURE).await).await),
            _ => no(StatusCode::NOT_FOUND, "Not found."),
        }
    }

    /// Something the owner wants, from the window.
    async fn wish(&self, path: &str, id: &str, body: Body) -> Response {
        let accepted = || told(StatusCode::ACCEPTED, json!({"accepted": true}));
        let body = read(body, LARGE).await;
        match path {
            "/api/logout" => {
                self.sessions().remove(id);
                let gone = "jcc_session=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0";
                with_cookie(told(StatusCode::OK, json!({"ok": true})), gone)
            }
            // The same as a line typed in JARVIS's own window, with the same checks. It is
            // never the answer to a question of the guard.
            "/api/message" => {
                let text = jarvis_base::numbers::trim(body["text"].as_str().unwrap_or_default());
                if text.is_empty() || has_no_words(text) {
                    return no(StatusCode::BAD_REQUEST, "Type a message first.");
                }
                if length(text) > LONG_MESSAGE {
                    let why = format!("A message can have at most {LONG_MESSAGE} characters.");
                    return no(StatusCode::BAD_REQUEST, why);
                }
                if hits!("^(?:exit|quit)$", "i", text) {
                    let why = "JARVIS is not stopped from here. Type exit in its own window.";
                    return no(StatusCode::CONFLICT, why);
                }
                if self.house.is_asked() {
                    let why = "JARVIS is waiting for your approval. Answer that first.";
                    return no(StatusCode::CONFLICT, why);
                }
                tracing::info!("a message from the window ({} characters)", length(text));
                self.house.hear(text.to_owned());
                accepted()
            }
            // Also while the guard asks: the question is then withdrawn, which counts as "no".
            "/api/stop" => {
                tracing::info!("stop, from the window");
                self.house.hear("stop".into());
                accepted()
            }
            "/api/shutdown" => {
                if body["sure"] != true {
                    return no(StatusCode::BAD_REQUEST, "Not confirmed.");
                }
                tracing::info!("shut down, from the window");
                let house = self.house.clone();
                tokio::spawn(async move {
                    // The answer goes out first: the end closes this door.
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    house.shut_down();
                });
                accepted()
            }
            "/api/action" => {
                let name = body["action"].as_str().unwrap_or_default();
                let Some((tool, args)) = button(name, &body) else {
                    return no(StatusCode::FORBIDDEN, "That action is not offered here.");
                };
                tracing::info!("the button \"{name}\": {tool}, through the registry");
                let args = args.as_object().cloned().unwrap_or_default();
                let done = self.house.run(tool, args).await;
                let status = if done.success {
                    StatusCode::OK
                } else {
                    StatusCode::CONFLICT
                };
                let mut answer = json!({"success": done.success, "output": first(&done.output, 2_000)});
                if let Some(why) = done.error {
                    answer["error"] = json!(why);
                }
                told(status, answer)
            }
            _ => no(StatusCode::NOT_FOUND, "Not found."),
        }
    }
}

/// `after` and `wait` of a question that may be held open.
fn held(asked: &HashMap<String, String>, most: Duration) -> (u64, Duration) {
    let read = |name: &str| {
        let n = number(asked.get(name).map(String::as_str).unwrap_or("0"));
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "held between two bounds"
        )]
        let n = if n.is_finite() { n.clamp(0.0, 9e15) as u64 } else { 0 };
        n
    };
    (read("after"), Duration::from_millis(read("wait")).min(most))
}
