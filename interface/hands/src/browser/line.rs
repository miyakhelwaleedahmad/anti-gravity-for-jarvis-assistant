//! Speaking to Chrome: its small web server for the tabs, and a line to one of
//! them (the DevTools protocol, `perception/cdpClient.ts`). Only on this PC. The
//! commands are fixed; nothing here takes a script from a model.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use jarvis_base::Url;
use jarvis_base::text::first;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::ports::{Quiet, ask};

const HERE: &str = "127.0.0.1";
const MOST: usize = 8 * 1024 * 1024;
/// A picture of a large page.
const MOST_FROM_A_TAB: usize = 64 * 1024 * 1024;
const TO_LIST: Duration = Duration::from_secs(2);
const TO_CHANGE: Duration = Duration::from_secs(3);
const TO_CONNECT: Duration = Duration::from_secs(3);

/// Why something in Chrome was not done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Nobody answers there. With the network's own words.
    NotThere {
        why: String,
        network: String,
    },
    /// Chrome took the question and said nothing: it is busy. That is not "not running",
    /// and what it was asked for may have happened.
    Silent(String),
    /// It is not clear which tab is meant: a question for the owner.
    Which(String),
    Said(String),
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotThere { why, .. } | Self::Silent(why) | Self::Which(why) | Self::Said(why) => write!(f, "{why}"),
        }
    }
}

impl From<String> for Fault {
    fn from(why: String) -> Self {
        Self::Said(why)
    }
}

impl From<&str> for Fault {
    fn from(why: &str) -> Self {
        Self::Said(why.to_owned())
    }
}

pub type Done<T> = Result<T, Fault>;

/// Something Chrome shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Target {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub url: String,
    #[serde(rename = "webSocketDebuggerUrl")]
    line: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Version {
    #[serde(rename = "Browser")]
    pub browser: String,
    #[serde(rename = "Protocol-Version")]
    pub protocol: String,
    #[serde(rename = "webSocketDebuggerUrl")]
    line: Option<String>,
}

impl Version {
    /// "/devtools/browser/…", another one for each run of a Chrome.
    pub fn path(&self) -> String {
        let url = self.line.as_deref().and_then(|line| Url::parse(line).ok());
        url.map(|url| url.path().to_owned()).unwrap_or_default()
    }
}

/// Chrome's port, and what to say when nobody answers there.
#[derive(Clone, Debug)]
pub struct Port {
    pub port: u16,
    pub not_there: String,
}

/// A part of an address, with every sign that means something in one written as a number.
pub fn escaped(text: &str) -> String {
    let mut all = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            all.push(char::from(byte));
        } else {
            all.push_str(&format!("%{byte:02X}"));
        }
    }
    all
}

impl Port {
    /// `change`: what Chrome may have done when it does not answer ("opened").
    async fn ask(&self, method: &str, path: &str, limit: Duration, change: Option<&str>) -> Done<(u16, String)> {
        match ask(self.port, method, path, limit, MOST).await {
            Ok(answered) => Ok((answered.status, answered.body)),
            Err(Quiet::Refused(network)) => Err(Fault::NotThere {
                why: self.not_there.clone(),
                network: first(&network, 120).to_owned(),
            }),
            Err(Quiet::Late) => {
                let seconds = limit.as_secs_f64();
                Err(Fault::Silent(match change {
                    Some(change) => format!(
                        "Chrome did not answer within {seconds} s (it may be busy), so JARVIS does not know whether the \
                         tab {change}; it was not tried again."
                    ),
                    None => format!("Chrome did not answer within {seconds} s (it may be busy)."),
                }))
            }
        }
    }

    async fn read<T: for<'d> Deserialize<'d>>(&self, path: &str) -> Done<T> {
        let (status, body) = self.ask("GET", path, TO_LIST, None).await?;
        if status != 200 {
            return Err(format!("DevTools {path} answered {status}").into());
        }
        serde_json::from_str(&body).map_err(|e| format!("DevTools {path} could not be read: {e}").into())
    }

    pub async fn version(&self) -> Done<Version> {
        self.read("/json/version").await
    }

    /// The open tabs, the one used last first.
    pub async fn pages(&self) -> Done<Vec<Target>> {
        let mut all: Vec<Target> = self.read("/json/list").await?;
        all.retain(|one| one.kind == "page");
        Ok(all)
    }

    pub async fn page(&self, id: &str) -> Done<Option<Target>> {
        Ok(self.pages().await?.into_iter().find(|page| page.id == id))
    }

    pub async fn open(&self, url: &str) -> Done<Target> {
        let path = format!("/json/new?{}", escaped(url));
        let (status, body) = self.ask("PUT", &path, TO_CHANGE, Some("opened")).await?;
        if status != 200 {
            return Err(format!("Chrome did not open a tab ({status}).").into());
        }
        serde_json::from_str(&body).map_err(|e| format!("Chrome's answer to a new tab could not be read: {e}").into())
    }

    pub async fn bring_forward(&self, id: &str) -> Done<()> {
        let path = format!("/json/activate/{}", escaped(id));
        let (status, _) = self.ask("GET", &path, TO_CHANGE, Some("came to the front")).await?;
        if status == 200 {
            Ok(())
        } else {
            Err(format!("Chrome did not bring the tab forward ({status}).").into())
        }
    }

    pub async fn close(&self, id: &str) -> Done<()> {
        let path = format!("/json/close/{}", escaped(id));
        let (status, _) = self.ask("GET", &path, TO_CHANGE, Some("closed")).await?;
        if status == 200 {
            Ok(())
        } else {
            Err(format!("Chrome did not close the tab ({status}).").into())
        }
    }

    pub async fn line_to(&self, tab: &Target) -> Done<Line> {
        self.connect(tab.line.as_deref(), &format!("tab {}", tab.id), "/devtools/")
            .await
    }

    /// To Chrome itself, and not to a tab.
    pub async fn line_to_chrome(&self) -> Done<Line> {
        let version = self.version().await?;
        self.connect(version.line.as_deref(), "the browser", "/devtools/browser/")
            .await
    }

    async fn connect(&self, address: Option<&str>, name: &str, begins: &str) -> Done<Line> {
        let Some(url) = address.and_then(|address| Url::parse(address).ok()) else {
            return Err(format!("{name} has no DevTools address.").into());
        };
        let is_here = matches!(url.host_str(), Some(HERE | "localhost")) && url.port() == Some(self.port);
        if url.scheme() != "ws" || !is_here || !url.path().starts_with(begins) {
            let host = url.host_str().unwrap_or_default();
            return Err(format!("Refused a DevTools address that is not this PC's ({host}).").into());
        }
        let connect = async {
            let stream = TcpStream::connect((HERE, self.port)).await.map_err(|e| e.to_string())?;
            let mut config = WebSocketConfig::default();
            config.max_message_size = Some(MOST_FROM_A_TAB);
            config.max_frame_size = Some(MOST_FROM_A_TAB);
            let made = tokio_tungstenite::client_async_with_config(url.as_str(), stream, Some(config)).await;
            made.map(|(line, _)| line).map_err(|e| e.to_string())
        };
        match timeout(TO_CONNECT, Box::pin(connect)).await {
            Ok(Ok(line)) => Ok(Line::over(line)),
            Ok(Err(why)) => Err(format!("Could not open {name}: {why}").into()),
            Err(_) => Err(format!("{name} did not answer in {} ms.", TO_CONNECT.as_millis()).into()),
        }
    }
}

type Answer = oneshot::Sender<Result<Value, String>>;

#[derive(Default)]
struct Shared {
    waiting: Mutex<HashMap<u64, Answer>>,
    /// What Chrome told without being asked: its name, and what it says.
    told: Mutex<Vec<(String, Value)>>,
    over: Mutex<Option<&'static str>>,
}

impl Shared {
    fn hear(&self, text: &str) {
        let Ok(mut said) = serde_json::from_str::<Value>(text) else {
            return;
        };
        let Some(id) = said["id"].as_u64() else {
            if let Some(name) = said["method"].as_str() {
                let name = name.to_owned();
                let mut told = self.told.lock().unwrap_or_else(PoisonError::into_inner);
                told.push((name, said["params"].take()));
            }
            return;
        };
        let waits = self.waiting.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
        if let Some(waits) = waits {
            let answer = match said.get("error") {
                Some(e) => Err(format!("DevTools: {}", e["message"].as_str().unwrap_or("error"))),
                None => Ok(said["result"].take()),
            };
            let _ = waits.send(answer);
        }
    }

    fn end(&self, why: &'static str) {
        *self.over.lock().unwrap_or_else(PoisonError::into_inner) = Some(why);
        let waiting = std::mem::take(&mut *self.waiting.lock().unwrap_or_else(PoisonError::into_inner));
        for waits in waiting.into_values() {
            let _ = waits.send(Err(format!("DevTools: {why}")));
        }
    }
}

/// A line to one tab. It ends when it is dropped.
pub struct Line {
    next: AtomicU64,
    out: mpsc::UnboundedSender<String>,
    shared: Arc<Shared>,
    carrier: JoinHandle<()>,
}

impl Drop for Line {
    fn drop(&mut self) {
        self.carrier.abort();
    }
}

impl Line {
    fn over(mut line: tokio_tungstenite::WebSocketStream<TcpStream>) -> Self {
        let (out, mut to_send) = mpsc::unbounded_channel::<String>();
        let shared = Arc::new(Shared::default());
        let heard = Arc::clone(&shared);
        let carrier = tokio::spawn(async move {
            let why = loop {
                tokio::select! {
                    text = to_send.recv() => {
                        let Some(text) = text else { break "closed" };
                        if line.send(Message::text(text)).await.is_err() {
                            break "the connection failed";
                        }
                    }
                    said = line.next() => match said {
                        Some(Ok(Message::Text(text))) => heard.hear(&text),
                        Some(Ok(Message::Close(_))) | None => break "the tab closed the connection",
                        Some(Ok(_)) => {}
                        Some(Err(_)) => break "the connection failed",
                    },
                }
            };
            heard.end(why);
        });
        Self {
            next: AtomicU64::new(1),
            out,
            shared,
            carrier,
        }
    }

    /// Tells Chrome to do something. The answer can be waited for later.
    fn begin(&self, method: &str, params: &Value) -> Result<(u64, oneshot::Receiver<Result<Value, String>>), String> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tell, answer) = oneshot::channel();
        {
            // In this order: a line that ends now tells those that wait.
            let mut waiting = self.shared.waiting.lock().unwrap_or_else(PoisonError::into_inner);
            if self
                .shared
                .over
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_some()
            {
                return Err("The tab connection is closed.".into());
            }
            waiting.insert(id, tell);
        }
        let _ = self
            .out
            .send(json!({"id": id, "method": method, "params": params}).to_string());
        Ok((id, answer))
    }

    /// # Errors
    /// Chrome said no, or nothing within `limit`.
    pub async fn send(&self, method: &str, params: Value, limit: Duration) -> Result<Value, String> {
        let (id, answer) = self.begin(method, &params)?;
        match timeout(limit, answer).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err("DevTools: closed".into()),
            Err(_) => {
                let mut waiting = self.shared.waiting.lock().unwrap_or_else(PoisonError::into_inner);
                waiting.remove(&id);
                Err(format!("{method} took longer than {} ms.", limit.as_millis()))
            }
        }
    }

    /// The same, but it ends as soon as `seen` holds: a page that asks something
    /// in a dialog keeps the answer back until somebody answers it.
    ///
    /// # Errors
    /// As with `send`.
    pub async fn send_unless(
        &self,
        method: &str,
        params: Value,
        limit: Duration,
        seen: impl Fn() -> bool,
    ) -> Result<(), String> {
        let (_, answer) = self.begin(method, &params)?;
        let look = async {
            while !seen() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        tokio::select! {
            answer = timeout(limit, answer) => match answer {
                Ok(Ok(answer)) => answer.map(drop),
                Ok(Err(_)) => Err("DevTools: closed".into()),
                Err(_) => Err(format!("{method} took longer than {} ms.", limit.as_millis())),
            },
            () = look => Ok(()),
        }
    }

    /// What Chrome told by itself under this name.
    pub fn told(&self, name: &str) -> Vec<Value> {
        let told = self.shared.told.lock().unwrap_or_else(PoisonError::into_inner);
        told.iter()
            .filter(|(known, _)| known == name)
            .map(|(_, said)| said.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_address_in_an_address_keeps_its_signs() {
        assert_eq!(
            super::escaped("https://a.b/c?d=e f&g=é#h"),
            "https%3A%2F%2Fa.b%2Fc%3Fd%3De%20f%26g%3D%C3%A9%23h"
        );
    }
}
