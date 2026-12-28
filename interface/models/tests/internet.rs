//! The real way out, against a small server on this PC.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use jarvis_base::settings::Settings;
use jarvis_models::fault::Why;
use jarvis_models::router::Router;
use jarvis_models::talk::{Message, Request, Role};
use jarvis_models::wire::{Ask, Internet, Wire};
use serde_json::{Value, json};

/// Answers one request after the other with these texts, and gives back what it got.
fn server(answers: Vec<&'static str>) -> (String, std::thread::JoinHandle<Vec<(String, Value)>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let serve = std::thread::spawn(move || {
        let mut got = Vec::new();
        for answer in answers {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                reader.read_line(&mut head).unwrap();
            }
            let head = head.to_lowercase();
            let length = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .map_or(0, |n| n.parse().unwrap());
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            got.push((head, serde_json::from_slice(&body).unwrap_or_default()));
            let mut stream = stream;
            for piece in answer.split('|') {
                stream.write_all(piece.as_bytes()).unwrap();
                stream.flush().unwrap();
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        got
    });
    (address, serve)
}

const HEAD: &str = "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-type: text/event-stream\r\n\r\n";

#[tokio::test]
async fn a_reply_comes_over_the_net_in_pieces() {
    let stream: &'static str = Box::leak(
        format!("{HEAD}data: {{\"choices\":[{{\"delta\":{{\"content\":\"Guten Ta|g, süß\"}}}}]}}\n\nda|ta: [DONE]\n\n")
            .into_boxed_str(),
    );
    let wait = "HTTP/1.1 503 No\r\nconnection: close\r\nretry-after: 0.01\r\ncontent-length: 2\r\n\r\n{}";
    let (address, serve) = server(vec![wait, stream]);
    let settings = Settings::of([
        ("GEMINI_API_KEY", "k"),
        ("GEMINI_API_URL", address.as_str()),
        ("JARVIS_USAGE_LEDGER", "off"),
    ]);
    let wire: Arc<dyn Wire> = Arc::new(Internet::new().unwrap());
    let router = Router::new(settings, &wire, std::path::Path::new("nowhere"));
    let request = Request {
        messages: vec![Message::new(Role::User, "hello")],
        ..Request::default()
    };
    let mut heard = Vec::new();
    router
        .stream(request, &mut |piece| heard.push(piece.to_owned()))
        .await
        .unwrap();
    assert_eq!(heard, ["Guten Tag, süß"]);
    let got = serve.join().unwrap();
    let (head, body) = &got[1];
    assert!(head.starts_with("post /chat/completions http/1.1") && head.contains("authorization: bearer k"));
    assert_eq!(head.matches("content-type: application/json").count(), 1);
    assert_eq!(body["messages"], json!([{ "role": "user", "content": "hello" }]));
}

#[tokio::test]
async fn the_server_says_when_and_whether_to_come_back() {
    let answer = |head: &str| -> &'static str {
        Box::leak(
            format!("HTTP/1.1 429 No\r\nconnection: close\r\n{head}\r\ncontent-length: 2\r\n\r\nno").into_boxed_str(),
        )
    };
    let (address, serve) = server(vec![
        answer("retry-after-ms: 250\r\nretry-after: 9"),
        answer("retry-after: 9\r\nx-should-retry: false"),
        answer("retry-after: Wed, 21 Oct 2027 07:28:00 GMT"),
    ]);
    let internet = Internet::new().unwrap();
    let mut told = Vec::new();
    for _ in 0..3 {
        let answer = internet
            .send(Ask {
                url: address.clone(),
                headers: vec![],
                body: None,
            })
            .await
            .unwrap();
        told.push((answer.status, answer.wait.map(|w| w.as_millis()), answer.try_again));
        assert_eq!(answer.whole().await.unwrap(), b"no");
    }
    assert_eq!(
        told,
        [
            (429, Some(250), None),
            (429, Some(9_000), Some(false)),
            (429, None, None)
        ]
    );
    serve.join().unwrap();
}

#[tokio::test]
async fn nobody_there_is_told_apart_and_without_the_address() {
    let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let address = format!("http://{free}/secret-path");
    let settings = Settings::of([("GEMINI_API_KEY", "k"), ("GEMINI_API_URL", address.as_str())]);
    let wire: Arc<dyn Wire> = Arc::new(Internet::new().unwrap());
    let checked = Router::check(&settings, &wire).await;
    let fault = checked[0].result.as_ref().unwrap_err();
    assert_eq!(
        (checked.len(), checked[0].title, fault.why),
        (1, "Gemini", Why::Network)
    );
    assert!(
        fault.message().starts_with("fetch failed: ") && !fault.message().contains("secret-path"),
        "{fault}"
    );
}

#[tokio::test]
async fn the_check_reads_the_list_of_models() {
    let list = "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n{\"data\":[{\"id\":\"models/big\"},{\"id\":\"small\"}]}";
    let (address, serve) = server(vec![list, list]);
    let wire: Arc<dyn Wire> = Arc::new(Internet::new().unwrap());
    let of = |fast: &str| {
        Settings::of([
            ("GEMINI_API_KEY", "k"),
            ("GEMINI_API_URL", &address),
            ("JARVIS_BRAIN_MODEL", "big"),
            ("JARVIS_FAST_MODEL", fast),
        ])
    };
    assert_eq!(Router::check(&of("small"), &wire).await[0].result, Ok(()));
    let fault = Router::check(&of("mall"), &wire).await.remove(0).result.unwrap_err();
    assert_eq!(
        fault.message(),
        "Gemini does not offer the model \"mall\" (JARVIS_FAST_MODEL). Check the name."
    );
    assert!(serve.join().unwrap()[0].0.starts_with("get /models"));
}

/// The encryption of this system, with a real server: the one cargo gets its
/// packages from. Only at GitHub, where that server was just asked anyway.
#[tokio::test]
async fn an_encrypted_connection_works() {
    if std::env::var_os("GITHUB_ACTIONS").is_none() {
        return;
    }
    let ask = Ask {
        url: "https://index.crates.io/config.json".into(),
        headers: vec![],
        body: None,
    };
    let answer = Internet::new().unwrap().send(ask).await.unwrap();
    assert_eq!(answer.status, 200);
    assert!(answer.json().await.unwrap()["dl"].is_string());
}
