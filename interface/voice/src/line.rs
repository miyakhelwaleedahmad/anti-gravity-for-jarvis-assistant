//! Where the voice programs connect, on this PC only (`bridge/nodeBridge.ts`).
//! A program says the token first; a page in a browser never gets in.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use jarvis_base::secrets::Secret;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::Instant;
use tokio_tungstenite::accept_hdr_async_with_config;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};

/// An order for a program that is away waits so long.
const ORDER_HOLDS: Duration = Duration::from_secs(30);
/// A program that connects says who it is within this time.
const SAYS_WHO: Duration = Duration::from_secs(10);
const LONGEST_TOKEN: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Hearing,
    Speaking,
    WakeWord,
    Eyes,
}

impl Role {
    pub const ALL: [Self; 4] = [Self::Hearing, Self::Speaking, Self::WakeWord, Self::Eyes];

    /// As the program calls itself.
    pub fn name(self) -> &'static str {
        match self {
            Self::Hearing => "stt",
            Self::Speaking => "tts",
            Self::WakeWord => "wakeword",
            Self::Eyes => "vision",
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|role| role.name() == name)
    }
}

/// Who is told what the programs do, in the order it happens.
pub trait Hears: Send + Sync {
    fn came(&self, role: Role);
    fn left(&self, role: Role);
    fn told(&self, role: Role, kind: &str, what: &Value);
}

struct Program {
    number: u64,
    send: UnboundedSender<Message>,
}

#[derive(Default)]
struct Inner {
    programs: HashMap<Role, Program>,
    /// Orders for programs that are away.
    waiting: Vec<(Role, Value, Instant)>,
    counted: u64,
}

pub struct Line {
    inner: Mutex<Inner>,
    token: Secret,
    /// The owner said that no token is needed.
    is_open: bool,
    origins: Vec<String>,
    largest: usize,
    pub at: SocketAddr,
}

impl Line {
    /// # Errors
    /// There is no token, or the address is not on this PC.
    pub fn new(settings: &Settings) -> Result<Self, String> {
        let host = settings.text("BRIDGE_HOST").unwrap_or("127.0.0.1");
        let host = if host == "localhost" { "127.0.0.1" } else { host };
        let host: IpAddr = match host.parse() {
            Ok(host @ (IpAddr::V4(_) | IpAddr::V6(_))) if IpAddr::is_loopback(&host) => host,
            _ => return Err(format!("the voice programs connect on this PC only, and not on {host}")),
        };
        let token = settings.secret("JARVIS_BRIDGE_TOKEN");
        let is_open = settings.is_true("JARVIS_BRIDGE_DEV_MODE");
        if token.is_empty() && !is_open {
            return Err("JARVIS_BRIDGE_TOKEN is not set in .env, and the voice programs need it".into());
        }
        let origins = settings.text("JARVIS_BRIDGE_ALLOWED_ORIGINS").unwrap_or_default();
        let largest = settings.amount("JARVIS_BRIDGE_MAX_PAYLOAD_MB", 16.0);
        let largest = if largest > 0.0 { largest } else { 16.0 };
        Ok(Self {
            inner: Mutex::default(),
            token,
            is_open,
            origins: origins
                .split(',')
                .map(str::trim)
                .filter(|o| !o.is_empty())
                .map(str::to_owned)
                .collect(),
            largest: (largest * 1024.0 * 1024.0) as usize,
            at: SocketAddr::new(host, settings.whole("BRIDGE_PORT", 9_000, 0, 65_535) as u16),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_here(&self, role: Role) -> bool {
        self.lock()
            .programs
            .get(&role)
            .is_some_and(|program| !program.send.is_closed())
    }

    /// The names of the programs that are connected.
    pub fn here(&self) -> Vec<String> {
        let here = Role::ALL.into_iter().filter(|role| self.is_here(*role));
        here.map(|role| role.name().to_owned()).collect()
    }

    /// Whether the program was there to get it.
    pub fn send(&self, role: Role, what: &Value) -> bool {
        let inner = self.lock();
        let program = inner.programs.get(&role);
        program.is_some_and(|program| program.send.send(Message::text(what.to_string())).is_ok())
    }

    /// An order. One that says what holds right now is lost when nobody hears
    /// it; every other one waits for the program.
    pub fn order(&self, role: Role, action: &str, seconds: Option<u64>) {
        let mut what = json!({"type": "command", "payload": {"action": action}});
        if let Some(seconds) = seconds {
            what["payload"]["duration"] = seconds.into();
        }
        let holds_now = role == Role::WakeWord && ["pause", "resume", "context_active"].contains(&action);
        if !self.send(role, &what) && !holds_now {
            tracing::info!("{} is not there: \"{action}\" waits for it", role.name());
            self.lock().waiting.push((role, what, Instant::now()));
        }
    }

    fn is_known(&self, first: &Value) -> bool {
        if self.is_open {
            return true;
        }
        let given = first["payload"]["token"].as_str().or(first["token"].as_str());
        let Some(given) = given.filter(|given| !given.is_empty() && given.len() <= LONGEST_TOKEN) else {
            return false;
        };
        // As sums, so the time says nothing about the token.
        Sha256::digest(given) == Sha256::digest(self.token.reveal())
    }

    /// Takes the voice programs in, until JARVIS stops.
    pub async fn listen(self: Arc<Self>, port: TcpListener, hears: Arc<dyn Hears>, stop: Stop) {
        while let Ok(came) = stop.unless(port.accept()).await {
            match came {
                Ok((wire, _)) => {
                    let (line, hears, stop) = (self.clone(), hears.clone(), stop.clone());
                    tokio::spawn(async move { line.talk(wire, &*hears, &stop).await });
                }
                Err(e) => {
                    tracing::warn!("a voice program could not connect: {e}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    }

    #[allow(clippy::result_large_err, reason = "the kind of answer the network part asks for")]
    async fn talk(&self, wire: TcpStream, hears: &dyn Hears, stop: &Stop) {
        let check = |request: &Request, response: Response| {
            let from = request.headers().get("origin").map(|from| from.to_str().unwrap_or("?"));
            match from.filter(|from| !from.is_empty() && !self.origins.iter().any(|known| known == from)) {
                None => Ok(response),
                Some(from) => {
                    let from: String = from.chars().take(80).collect();
                    tracing::warn!("a web page ({from}) tried to talk to JARVIS's voice line and was refused");
                    let mut no = ErrorResponse::new(None);
                    *no.status_mut() = StatusCode::UNAUTHORIZED;
                    Err(no)
                }
            }
        };
        let _ = wire.set_nodelay(true);
        let config = WebSocketConfig::default()
            .max_message_size(Some(self.largest))
            .max_frame_size(Some(self.largest));
        let hello = accept_hdr_async_with_config(wire, check, Some(config));
        let Ok(Ok(wire)) = tokio::time::timeout(SAYS_WHO, hello).await else {
            return;
        };
        let (mut out, mut come) = wire.split();
        let (send, orders): (_, UnboundedReceiver<Message>) = unbounded_channel();
        let writes = async {
            let mut orders = orders;
            while let Some(what) = orders.recv().await {
                let is_last = matches!(what, Message::Close(_));
                if out.send(what).await.is_err() || is_last {
                    break;
                }
            }
            let _ = out.close().await;
        };
        let hello = json!({"type": "status", "payload": {"status": "connected", "server": "Jarvis NodeBridge"}});
        let _ = send.send(Message::text(hello.to_string()));

        let mut me: Option<(Role, u64)> = None;
        let mut is_known = false;
        let reads = async {
            loop {
                let next = async {
                    if is_known {
                        return come.next().await;
                    }
                    tokio::time::timeout(SAYS_WHO, come.next()).await.unwrap_or_default()
                };
                let text = match stop.unless(next).await {
                    Ok(Some(Ok(Message::Text(text)))) => text.as_str().to_owned(),
                    Ok(Some(Ok(Message::Binary(bytes)))) => String::from_utf8_lossy(&bytes).into_owned(),
                    Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => continue,
                    _ => break,
                };
                let Ok(what) = serde_json::from_str::<Value>(&text) else {
                    tracing::warn!("a voice program sent something that is no message");
                    if is_known { continue } else { break }
                };
                let kind = what["type"].as_str().unwrap_or_default();
                if !is_known {
                    if kind != "client_ready" || !self.is_known(&what) {
                        tracing::warn!("a program without the right token was refused");
                        refuse(&send);
                        break;
                    }
                    is_known = true;
                }
                if kind == "client_ready" {
                    let name = what["payload"]["role"].as_str().or(what["role"].as_str());
                    let Some(role) = name.and_then(Role::named) else {
                        tracing::warn!("a program of a kind nobody knows connected");
                        continue;
                    };
                    me = Some((role, self.enter(role, send.clone())));
                    tracing::info!("{} is connected", role.name());
                    // First what is older: a stop must not end the words that come after it.
                    self.hand_over(role);
                    hears.came(role);
                } else if let Some((role, _)) = me {
                    hears.told(role, kind, &what["payload"]);
                }
            }
            drop(send);
            if let Some((role, number)) = me {
                let mut inner = self.lock();
                // A newer one of the same kind may be there already.
                let was_it = inner
                    .programs
                    .get(&role)
                    .is_some_and(|program| program.number == number);
                if was_it {
                    inner.programs.remove(&role);
                }
                drop(inner);
                if was_it {
                    tracing::info!("{} is gone", role.name());
                    hears.left(role);
                }
            }
        };
        tokio::join!(writes, reads);
    }

    fn enter(&self, role: Role, send: UnboundedSender<Message>) -> u64 {
        let mut inner = self.lock();
        inner.counted += 1;
        let number = inner.counted;
        inner.programs.insert(role, Program { number, send });
        number
    }

    /// What waited for a program, if it is not too old.
    fn hand_over(&self, role: Role) {
        let mut inner = self.lock();
        let (mine, others) = std::mem::take(&mut inner.waiting)
            .into_iter()
            .partition(|(of, ..)| *of == role);
        inner.waiting = others;
        drop(inner);
        let mine: Vec<(Role, Value, Instant)> = mine;
        for (_, what, _) in mine.iter().filter(|(.., since)| since.elapsed() <= ORDER_HOLDS) {
            self.send(role, what);
        }
    }
}

fn refuse(send: &UnboundedSender<Message>) {
    const WHY: &str = "Authentication required";
    let _ = send.send(Message::text(
        json!({"type": "error", "payload": {"error": WHY}}).to_string(),
    ));
    let _ = send.send(Message::Close(Some(CloseFrame {
        code: CloseCode::Policy,
        reason: WHY.into(),
    })));
}
