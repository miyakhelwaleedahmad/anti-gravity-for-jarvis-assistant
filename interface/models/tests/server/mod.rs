//! A provider's server as a script: its answers in order, and what was sent.
#![allow(dead_code, reason = "each test uses a part of it")]

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use futures_util::stream::{self, StreamExt};
use jarvis_models::talk::Later;
use jarvis_models::wire::{Answer, Ask, Wire, WireFault};
use serde_json::{Value, json};

#[derive(Default)]
pub struct Server {
    script: Mutex<VecDeque<Value>>,
    sent: Mutex<Vec<Sent>>,
}

#[derive(Debug)]
pub struct Sent {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<Value>,
}

impl Sent {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, value)| value.as_str())
    }
}

impl Server {
    /// Each answer: `status` and `body` (JSON), or `pieces` (texts of a
    /// stream; `null`: silence from there on), `after` (milliseconds before
    /// it answers), `broken` (the connection fails), `wait` (retry-after).
    pub fn script(&self, answers: &Value) {
        *self.script.lock().unwrap() = answers.as_array().unwrap().iter().cloned().collect();
    }

    /// What was sent since the last look.
    pub fn sent(&self) -> Vec<Sent> {
        std::mem::take(&mut *self.sent.lock().unwrap())
    }
}

impl Wire for Server {
    fn send(&self, ask: Ask) -> Later<'_, Result<Answer, WireFault>> {
        self.sent.lock().unwrap().push(Sent {
            url: ask.url,
            headers: ask.headers,
            body: ask.body,
        });
        let next = self.script.lock().unwrap().pop_front();
        let next =
            next.unwrap_or_else(|| json!({ "status": 500, "body": { "error": { "message": "the script is over" } } }));
        Box::pin(async move {
            if let Some(ms) = next["after"].as_u64() {
                tokio::time::sleep(Duration::from_millis(ms)).await;
            }
            if let Some(how) = next["broken"].as_str() {
                return Err(WireFault(how.to_owned()));
            }
            let body = match next["pieces"].as_array() {
                None => stream::iter([Ok(next["body"].to_string().into_bytes())]).boxed(),
                Some(pieces) => {
                    let ends = !pieces.contains(&Value::Null);
                    let texts: Vec<_> = pieces
                        .iter()
                        .filter_map(|p| p.as_str())
                        .map(|p| Ok(p.as_bytes().to_vec()))
                        .collect();
                    let texts = stream::iter(texts);
                    if ends {
                        texts.boxed()
                    } else {
                        texts.chain(stream::pending()).boxed()
                    }
                }
            };
            Ok(Answer {
                head: Vec::new(),
                status: next["status"].as_u64().unwrap_or(200) as u16,
                wait: next["wait"].as_f64().map(Duration::from_secs_f64),
                try_again: next["again"].as_bool(),
                body,
            })
        })
    }
}
