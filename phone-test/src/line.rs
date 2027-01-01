//! One plain HTTP request to JARVIS's door on this PC.

use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::Value;

/// A made-up name. The door must not care which one it is, only that it is of Tailscale's kind.
pub const HOST: &str = "phone-test.example.ts.net";

#[derive(Debug)]
pub struct Got {
    pub status: u16,
    pub body: Value,
}

pub type Headers = Vec<(&'static str, String)>;

/// What Tailscale writes on a request of the owner. Here it is made up: this
/// program runs on the PC itself, behind the place where Tailscale would stand.
pub fn as_from_tailscale() -> Headers {
    vec![
        ("host", HOST.into()),
        ("x-forwarded-proto", "https".into()),
        ("tailscale-user-login", "made-up@example.com".into()),
        ("origin", format!("https://{HOST}")),
    ]
}

/// # Errors
/// Nobody answers there, or not in a way that can be read.
pub fn post(port: u16, path: &str, headers: &Headers, body: &str) -> Result<Got, String> {
    let to = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let said = |e: std::io::Error| format!("the door did not answer: {e}");
    let mut line = TcpStream::connect_timeout(&to, Duration::from_secs(3)).map_err(said)?;
    line.set_read_timeout(Some(Duration::from_secs(40))).map_err(said)?;
    line.set_write_timeout(Some(Duration::from_secs(5))).map_err(said)?;
    let mut text = format!("POST {path} HTTP/1.1\r\n");
    for (name, value) in headers {
        text.push_str(&format!("{name}: {value}\r\n"));
    }
    text.push_str(&format!(
        "content-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    ));
    line.write_all(text.as_bytes()).map_err(said)?;
    let mut all = Vec::new();
    line.take(4 * 1024 * 1024).read_to_end(&mut all).map_err(said)?;
    read(&String::from_utf8_lossy(&all)).ok_or_else(|| "the answer of the door was not understood".into())
}

/// The status and the JSON of an answer that is not sent in pieces.
fn read(answer: &str) -> Option<Got> {
    let (head, body) = answer.split_once("\r\n\r\n")?;
    let status = head.split(' ').nth(1)?.parse().ok()?;
    let body = serde_json::from_str(body).unwrap_or(Value::Null);
    Some(Got { status, body })
}

/// Whether somebody listens at this address and port.
pub fn is_open(at: Ipv4Addr, port: u16) -> bool {
    TcpStream::connect_timeout(&SocketAddr::from((at, port)), Duration::from_secs(3)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn an_answer_is_read_and_nonsense_is_none() {
        let got = read("HTTP/1.1 403 Forbidden\r\na: b\r\n\r\n{\"error\":\"no\"}").unwrap();
        assert_eq!((got.status, got.body["error"].as_str()), (403, Some("no")));
        assert!(read("").is_none() && read("hello\r\n\r\n").is_none());
    }
}
