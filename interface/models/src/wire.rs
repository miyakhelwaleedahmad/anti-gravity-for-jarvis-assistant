//! The way out to a provider's server. Tests put a script in its place.

use std::fmt;
use std::time::Duration;

use futures_util::stream::{BoxStream, StreamExt};
use serde_json::Value;

use crate::fault::{ModelFault, Why};
use crate::talk::Later;

/// Holds a key in its headers, so it cannot be printed.
pub struct Ask {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    /// Sent as JSON. `None`: only read.
    pub body: Option<Value>,
}

pub struct Answer {
    pub status: u16,
    /// How long the server wants to be left alone.
    pub wait: Option<Duration>,
    /// The server's own word on trying again.
    pub try_again: Option<bool>,
    /// What else stands before the body, with small letters.
    pub head: Vec<(String, String)>,
    pub body: BoxStream<'static, Result<Vec<u8>, WireFault>>,
}

/// Nothing came back, or not all of it.
#[derive(Clone, Debug)]
pub struct WireFault(pub String);

impl fmt::Display for WireFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "fetch failed: {}", self.0)
    }
}

impl From<WireFault> for ModelFault {
    fn from(fault: WireFault) -> Self {
        Self::of(Why::Network, fault.to_string())
    }
}

impl Answer {
    pub fn is_good(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// A line that stands before the body, by its name in small letters.
    pub fn head(&self, name: &str) -> Option<&str> {
        self.head
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, value)| value.as_str())
    }

    pub async fn whole(mut self) -> Result<Vec<u8>, WireFault> {
        let mut all = Vec::new();
        while let Some(piece) = self.body.next().await {
            all.extend(piece?);
        }
        Ok(all)
    }

    pub async fn json(self) -> Result<Value, ModelFault> {
        let bytes = self.whole().await?;
        serde_json::from_slice(&bytes)
            .map_err(|e| ModelFault::of(Why::BadResponse, format!("the answer is no JSON: {e}")))
    }
}

pub trait Wire: Send + Sync {
    /// The answer as soon as its head is here. Its time limit is the caller's.
    fn send(&self, ask: Ask) -> Later<'_, Result<Answer, WireFault>>;
}

/// The real one.
pub struct Internet(reqwest::Client);

impl Internet {
    /// # Errors
    /// When this PC's encryption cannot be used.
    pub fn new() -> Result<Self, ModelFault> {
        #[cfg(not(windows))]
        #[allow(
            deprecated,
            reason = "for the development machine only; Windows uses its own encryption"
        )]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder().user_agent("jarvis").build();
        client.map(Self).map_err(|e| ModelFault::of(Why::Network, told(&e)))
    }
}

/// The whole chain of reasons, without the address: a key may stand in one.
fn told(e: &reqwest::Error) -> String {
    let mut words = Vec::new();
    let mut next = std::error::Error::source(e);
    while let Some(reason) = next {
        words.push(reason.to_string());
        next = reason.source();
    }
    if words.is_empty() {
        "the server could not be reached".into()
    } else {
        words.join(": ")
    }
}

impl Wire for Internet {
    fn send(&self, ask: Ask) -> Later<'_, Result<Answer, WireFault>> {
        Box::pin(async move {
            let fault = |e: reqwest::Error| WireFault(told(&e));
            let mut request = match &ask.body {
                Some(_) => self.0.post(&ask.url),
                None => self.0.get(&ask.url),
            };
            for (name, value) in ask.headers {
                request = request.header(name, value);
            }
            if let Some(body) = ask.body {
                request = request
                    .header("content-type", "application/json")
                    .body(body.to_string());
            }
            let response = request.send().await.map_err(fault)?;
            let header = |name: &str| response.headers().get(name)?.to_str().ok().map(str::to_owned);
            let number = |name: &str| header(name)?.parse::<f64>().ok().filter(|n| *n >= 0.0 && *n < 1e6);
            let wait = number("retry-after-ms")
                .map(|ms| ms / 1000.0)
                .or_else(|| number("retry-after"));
            let head = response.headers().iter();
            let head =
                head.filter_map(|(name, value)| Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned())));
            Ok(Answer {
                head: head.collect(),
                status: response.status().as_u16(),
                wait: wait.map(Duration::from_secs_f64),
                try_again: header("x-should-retry").and_then(|v| v.parse().ok()),
                body: response
                    .bytes_stream()
                    .map(move |piece| piece.map(|b| b.to_vec()).map_err(fault))
                    .boxed(),
            })
        })
    }
}

/// The `data:` lines of a reply that comes in pieces.
pub(crate) struct Lines {
    body: BoxStream<'static, Result<Vec<u8>, WireFault>>,
    rest: Vec<u8>,
}

impl Lines {
    pub fn new(answer: Answer) -> Self {
        Self {
            body: answer.body,
            rest: Vec::new(),
        }
    }

    /// The next one that is JSON; `None` at the end. A server that says nothing
    /// for `limit` is given up.
    pub async fn next(&mut self, limit: Duration) -> Result<Option<Value>, ModelFault> {
        loop {
            while let Some(end) = self.rest.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.rest.drain(..=end).collect();
                let line = String::from_utf8_lossy(&line);
                let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                    continue;
                };
                if data == "[DONE]" {
                    return Ok(None);
                }
                if let Ok(value) = serde_json::from_str(data) {
                    return Ok(Some(value));
                }
            }
            match tokio::time::timeout(limit, self.body.next()).await {
                Err(_) => {
                    let ms = limit.as_millis();
                    return Err(ModelFault::of(
                        Why::Timeout,
                        format!("the stream sent nothing for {ms} ms"),
                    ));
                }
                Ok(None) => return Ok(None),
                Ok(Some(piece)) => self.rest.extend(piece?),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::stream;

    fn lines(pieces: &[&str]) -> Lines {
        let pieces: Vec<_> = pieces.iter().map(|p| Ok(p.as_bytes().to_vec())).collect();
        Lines::new(Answer {
            head: Vec::new(),
            status: 200,
            wait: None,
            try_again: None,
            body: stream::iter(pieces).boxed(),
        })
    }

    #[tokio::test]
    async fn lines_are_put_together_from_pieces() {
        let hour = Duration::from_secs(3600);
        let mut l = lines(&[
            "data: {\"a\"",
            ":\"é",
            "\"}\r\n: a note\ndata: {broken\n\ndata:{\"b\":2}\nda",
            "ta: [DONE]\ndata: 3\n",
        ]);
        assert_eq!(l.next(hour).await.unwrap().unwrap()["a"], "é");
        assert_eq!(l.next(hour).await.unwrap().unwrap()["b"], 2);
        assert!(l.next(hour).await.unwrap().is_none());
        assert!(
            lines(&["data: 1"]).next(hour).await.unwrap().is_none(),
            "a torn end is no line"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn silence_ends_it() {
        let mut l = Lines::new(Answer {
            head: Vec::new(),
            status: 200,
            wait: None,
            try_again: None,
            body: stream::pending().boxed(),
        });
        let fault = l.next(Duration::from_secs(60)).await.unwrap_err();
        assert_eq!(
            (fault.why, fault.message()),
            (Why::Timeout, "the stream sent nothing for 60000 ms")
        );
    }
}
