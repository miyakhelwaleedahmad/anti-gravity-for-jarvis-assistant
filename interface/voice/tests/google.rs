//! Google's place is taken by a small server on this PC, over a real connection.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jarvis_base::secrets::Secret;
use jarvis_voice::ears::{GOOGLE, Text, Understands, WHISPER};
use jarvis_voice::google::{Fault, Google};
use jarvis_voice::hearing::Hearing;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

const KEY: &str = "a-made-up-key-for-the-test";
const LIMIT: Duration = Duration::from_secs(5);

#[derive(Clone)]
enum Does {
    Answers(u16, &'static str),
    /// Hangs up when it has the whole request.
    Breaks,
    /// Keeps the line, and says nothing.
    Waits,
    /// The head of an answer, and then nothing more.
    Stops,
    SendsAway,
}

type Asked = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// Does one after the other, one for each request. The last one stays.
async fn stand_in(does: &[Does]) -> (String, Asked) {
    let line = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}/speech-api/v2/recognize", line.local_addr().unwrap());
    let (asked, does) = (Asked::default(), does.to_vec());
    let to = asked.clone();
    tokio::spawn(async move {
        loop {
            let (mut who, _) = line.accept().await.unwrap();
            let (to, does) = (to.clone(), does.clone());
            tokio::spawn(async move {
                while let Some(request) = read(&mut who).await {
                    let number = {
                        let mut all = to.lock().unwrap();
                        all.push(request);
                        all.len() - 1
                    };
                    let (number, text, more) = match does[number.min(does.len() - 1)] {
                        Does::Breaks => return,
                        Does::Waits => return std::future::pending().await,
                        Does::Answers(number, text) => (number, text, ""),
                        Does::Stops => (200, "{\"resu", "x"),
                        Does::SendsAway => (302, "", "location: http://127.0.0.1:1/\r\n"),
                    };
                    let long = text.len() + if more == "x" { 50 } else { 0 };
                    let more = if more == "x" { "" } else { more };
                    let answer = format!("HTTP/1.1 {number} X\r\n{more}content-length: {long}\r\n\r\n{text}");
                    who.write_all(answer.as_bytes()).await.unwrap();
                }
            });
        }
    });
    (at, asked)
}

async fn read(who: &mut tokio::net::TcpStream) -> Option<(String, Vec<u8>)> {
    let mut all = vec![];
    loop {
        if let Some(head) = all.windows(4).position(|four| four == b"\r\n\r\n") {
            let words = String::from_utf8(all[..head].to_vec()).unwrap();
            let long = words
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "))
                .unwrap();
            if all.len() == head + 4 + long.parse::<usize>().unwrap() {
                return Some((words, all.split_off(head + 4)));
            }
        }
        if who.read_buf(&mut all).await.ok()? == 0 {
            return None;
        }
    }
}

fn google(at: &str, limit: Duration) -> Google {
    Google::at(at, &Secret::new(KEY), limit).unwrap()
}

fn sound() -> Vec<i16> {
    (0..16_000)
        .map(|i| ((f64::from(i) / 7.0).sin() * 3_000.0) as i16)
        .collect()
}

const GOOD: Does = Does::Answers(
    200,
    "{\"result\":[]}\n{\"result\":[{\"alternative\":[{\"transcript\":\"hey Jarvis close Notepad\"}],\"final\":true}]}\n",
);

#[tokio::test]
async fn it_asks_as_the_python_program_does() {
    let (at, asked) = stand_in(&[GOOD]).await;
    let google = google(&at, LIMIT);
    assert_eq!(google.write_down(&sound()).await.unwrap(), "hey Jarvis close Notepad");
    let (head, body) = asked.lock().unwrap()[0].clone();
    let first = format!("POST /speech-api/v2/recognize?client=chromium&lang=en-US&key={KEY}&pFilter=0 HTTP/1.1");
    assert_eq!(head.lines().next().unwrap(), first);
    assert!(head.contains("content-type: audio/x-flac; rate=16000"), "{head}");
    assert!(body == jarvis_voice::flac::flac(&sound()));
}

#[tokio::test]
async fn silence_is_not_sent_and_nothing_understood_is_no_fault() {
    let (at, asked) = stand_in(&[Does::Answers(200, "{\"result\":[]}\n")]).await;
    let google = google(&at, LIMIT);
    assert_eq!(google.write_down(&[]).await.unwrap(), "");
    assert!(asked.lock().unwrap().is_empty());
    assert_eq!(google.write_down(&sound()).await.unwrap(), "");
}

#[tokio::test]
async fn a_broken_connection_is_tried_once_more() {
    let (at, asked) = stand_in(&[Does::Breaks, GOOD]).await;
    let text = google(&at, LIMIT).write_down(&sound()).await;
    assert_eq!(text.unwrap(), "hey Jarvis close Notepad");
    assert_eq!(asked.lock().unwrap().len(), 2);

    let (at, asked) = stand_in(&[Does::Breaks]).await;
    let why = google(&at, LIMIT).write_down(&sound()).await.unwrap_err();
    assert!(matches!(why, Fault::NoWay(_)), "{why}");
    assert!(!format!("{why} {why:?}").contains(KEY), "{why}");
    assert_eq!(asked.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn nobody_there_is_told_soon() {
    let (at, _) = stand_in(&[GOOD]).await;
    let nobody = format!("http://127.0.0.1:1{}", at.split_at(at.find("/speech").unwrap()).1);
    let begun = Instant::now();
    let why = google(&nobody, Duration::from_secs(60))
        .write_down(&sound())
        .await
        .unwrap_err();
    assert!(matches!(why, Fault::NoWay(_)), "{why}");
    assert!(!format!("{why} {why:?}").contains(KEY), "{why}");
    assert!(begun.elapsed() < Duration::from_secs(30));
}

#[tokio::test]
async fn nobody_waits_longer_than_the_limit() {
    let short = Duration::from_millis(400);
    for does in [Does::Waits, Does::Stops] {
        let (at, _) = stand_in(&[does]).await;
        let begun = Instant::now();
        let why = google(&at, short).write_down(&sound()).await.unwrap_err();
        assert_eq!(why, Fault::TooLate(short));
        assert!(begun.elapsed() < Duration::from_secs(4));
    }
}

#[tokio::test]
async fn a_refusal_is_told_and_not_asked_again() {
    for (does, number) in [
        (Does::Answers(403, "no"), 403),
        (Does::Answers(500, ""), 500),
        // Wherever it is sent, the sound does not go there.
        (Does::SendsAway, 302),
    ] {
        let (at, asked) = stand_in(&[does]).await;
        let why = google(&at, LIMIT).write_down(&sound()).await.unwrap_err();
        assert_eq!(why, Fault::Refused(number));
        assert_eq!(asked.lock().unwrap().len(), 1);
    }
}

struct Whispers;

impl Understands for Whispers {
    fn understand(&self, _: &[i16]) -> Text {
        Text {
            words: "what Whisper hears".into(),
            by: WHISPER,
        }
    }
}

/// Asks it as `ears::listen` does, and says who answered and what.
async fn hears(hearing: &Arc<Hearing>) -> (&'static str, String) {
    let hearing = hearing.clone();
    let text = tokio::task::spawn_blocking(move || hearing.understand(&sound()));
    let text = text.await.unwrap();
    (text.by, text.words)
}

const BY_GOOGLE: (&str, &str) = (GOOGLE, "hey Jarvis close Notepad");
const BY_WHISPER: (&str, &str) = (WHISPER, "what Whisper hears");

fn with<'a>(text: &'a (&'static str, String)) -> (&'static str, &'a str) {
    (text.0, &text.1)
}

#[tokio::test]
async fn whisper_helps_only_when_google_cannot() {
    let no = Does::Answers(500, "");
    let nothing = Does::Answers(200, "{\"result\":[]}\n");
    let (at, asked) = stand_in(&[GOOD, nothing, no.clone(), GOOD, no.clone(), no, GOOD]).await;
    let loaded = Arc::new(Mutex::new(0));
    let loads = loaded.clone();
    let second = move || {
        *loads.lock().unwrap() += 1;
        Ok(Box::new(Whispers) as Box<dyn Understands>)
    };
    let rests = Duration::from_millis(600);
    let hearing = Arc::new(Hearing::new(google(&at, LIMIT), Box::new(second), rests));
    assert_eq!(with(&hears(&hearing).await), BY_GOOGLE);
    // That nobody understands it is an answer, too.
    assert_eq!(with(&hears(&hearing).await), (GOOGLE, ""));
    assert_eq!(*loaded.lock().unwrap(), 0, "no memory is taken while Google answers");
    // One failure is no reason to leave Google alone.
    assert_eq!(with(&hears(&hearing).await), BY_WHISPER);
    assert_eq!(with(&hears(&hearing).await), BY_GOOGLE);
    // Two in a row are.
    for _ in 0..5 {
        assert_eq!(with(&hears(&hearing).await), BY_WHISPER);
    }
    assert_eq!(asked.lock().unwrap().len(), 6);
    tokio::time::sleep(rests).await;
    assert_eq!(with(&hears(&hearing).await), BY_GOOGLE);
    assert_eq!(*loaded.lock().unwrap(), 1);
}

#[tokio::test]
async fn a_whisper_that_did_not_load_is_tried_again_later() {
    let (at, _) = stand_in(&[Does::Answers(500, "")]).await;
    let tries = Arc::new(Mutex::new(0));
    let all = tries.clone();
    let second = move || {
        *all.lock().unwrap() += 1;
        if *all.lock().unwrap() == 1 {
            return Err("no memory left".into());
        }
        Ok(Box::new(Whispers) as Box<dyn Understands>)
    };
    let rests = Duration::from_millis(400);
    let hearing = Arc::new(Hearing::new(google(&at, LIMIT), Box::new(second), rests));
    for _ in 0..3 {
        assert_eq!(with(&hears(&hearing).await), (WHISPER, ""));
    }
    assert_eq!(*tries.lock().unwrap(), 1, "not with every phrase");
    tokio::time::sleep(rests).await;
    assert_eq!(with(&hears(&hearing).await), BY_WHISPER);
}

#[tokio::test]
async fn without_both_nothing_is_heard_and_nothing_breaks() {
    let (at, _) = stand_in(&[Does::Answers(403, "")]).await;
    let none = || Err("no model on this PC".into());
    let hearing = Arc::new(Hearing::new(google(&at, LIMIT), Box::new(none), Duration::ZERO));
    for _ in 0..3 {
        assert_eq!(with(&hears(&hearing).await), (WHISPER, ""));
    }
}
