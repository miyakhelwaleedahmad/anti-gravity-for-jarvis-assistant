//! A stand-in for a voice program, with a real connection.

#![allow(dead_code, reason = "each test uses its part of it")]

use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;

pub const TOKEN: &str = "a-token-for-the-test";

pub async fn until(is_so: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !is_so() {
        assert!(Instant::now() < end, "it did not happen");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

pub struct Program {
    send: UnboundedSender<Message>,
    come: UnboundedReceiver<Value>,
}

impl Program {
    pub fn raw(&self, text: &str) {
        self.send.send(Message::text(text)).unwrap();
    }

    pub fn say(&self, kind: &str, payload: Value) {
        self.raw(&json!({"type": kind, "payload": payload}).to_string());
    }

    /// The next thing it is told.
    pub async fn next(&mut self) -> Value {
        let next = tokio::time::timeout(Duration::from_secs(20), self.come.recv());
        next.await.expect("nothing came").expect("the line is closed")
    }

    /// Everything it was told until now.
    pub fn all(&mut self) -> Vec<Value> {
        std::iter::from_fn(|| self.come.try_recv().ok()).collect()
    }
}

/// Connects, and says who it is. The greeting of the port is over then.
pub async fn connect(port: u16, role: &str) -> Program {
    let (line, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}"))
        .await
        .unwrap();
    let (mut out, mut back) = line.split();
    let (send, mut orders) = unbounded_channel::<Message>();
    let (tell, come) = unbounded_channel();
    tokio::spawn(async move {
        while let Some(what) = orders.recv().await {
            if out.send(what).await.is_err() {
                return;
            }
        }
        let _ = out.close().await;
    });
    tokio::spawn(async move {
        while let Some(Ok(what)) = back.next().await {
            if let Message::Text(text) = what {
                let _ = tell.send(serde_json::from_str(&text).unwrap());
            }
        }
    });
    let mut program = Program { send, come };
    assert_eq!(program.next().await["type"], "status");
    program.say("client_ready", json!({"role": role, "token": TOKEN}));
    program
}
