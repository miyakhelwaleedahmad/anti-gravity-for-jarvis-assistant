//! The connection against a stand-in for JARVIS's Control Center on this PC.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jarvis_interface::desk::{Desk, Sent, Urgent};
use jarvis_interface::link::{Follower, Link, Place, find_folder, is_jarvis_folder};
use jarvis_interface::screens::Act;
use jarvis_interface::settings::Settings;
use jarvis_interface::views::{Page, Screen};

const TOKEN: &str = "the-right-token-000000000000";

/// A folder of its own for one test, removed at the end.
struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let f = std::env::temp_dir().join(format!("jarvis-interface-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&f);
        std::fs::create_dir_all(f.join("system")).unwrap();
        std::fs::create_dir_all(f.join("data").join("security")).unwrap();
        Self(f)
    }
    fn jarvis(name: &str, token: Option<&str>) -> Self {
        let f = Self::new(name);
        std::fs::write(f.0.join("jarvis.ts"), "").unwrap();
        std::fs::write(f.0.join("system").join("controlCenter.ts"), "").unwrap();
        if let Some(t) = token {
            f.set_token(t);
        }
        f
    }
    fn set_token(&self, token: &str) {
        std::fs::write(
            self.0.join("data").join("security").join("control_center_token"),
            format!("{token}\n"),
        )
        .unwrap();
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
struct Script {
    /// Answers to /api/live, in order; the last one repeats, slowly.
    live: VecDeque<(u16, String)>,
    login: Option<(u16, String)>,
    /// Answers to a screen and to a message.
    view: Option<(u16, String)>,
    message: Option<(u16, String)>,
    seen: Vec<String>,
}

/// Serves the script until the test ends. Returns its port.
fn server(script: &Arc<Mutex<Script>>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let script = Arc::clone(script);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let script = Arc::clone(&script);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut stream = stream;
                loop {
                    let (mut head, mut length) = (String::new(), 0usize);
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                        if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                            length = n.trim().parse().unwrap();
                        }
                        if line == "\r\n" {
                            break;
                        }
                        head += &line;
                    }
                    let mut body = vec![0; length];
                    reader.read_exact(&mut body).unwrap();
                    let body = String::from_utf8(body).unwrap();
                    let (status, answer, slow) = {
                        let mut s = script.lock().unwrap();
                        s.seen.push(format!("{head}{body}"));
                        if head.starts_with("POST /api/login") {
                            let right = body.contains(TOKEN);
                            let normal = if right {
                                (200, r#"{"csrf":"c"}"#.to_owned())
                            } else {
                                (401, "{}".to_owned())
                            };
                            let (st, b) = s.login.clone().unwrap_or(normal);
                            (st, b, false)
                        } else if head.starts_with("GET /api/view") {
                            let (st, b) = s.view.clone().unwrap();
                            (st, b, false)
                        } else if head.starts_with("POST /api/") {
                            let (st, b) = s.message.clone().unwrap();
                            (st, b, false)
                        } else if s.live.len() > 1 {
                            let (st, b) = s.live.pop_front().unwrap();
                            (st, b, false)
                        } else {
                            let (st, b) = s.live.front().cloned().unwrap();
                            (st, b, true)
                        }
                    };
                    if slow {
                        std::thread::sleep(Duration::from_millis(80));
                    }
                    let cookie = if status == 200 {
                        "Set-Cookie: jcc_session=abc; HttpOnly; Path=/\r\n"
                    } else {
                        ""
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\n{cookie}\r\n{answer}",
                        answer.len()
                    );
                }
            });
        }
    });
    port
}

fn news(rev: u64, state: &str) -> (u16, String) {
    (
        200,
        format!(
            r#"{{"v":1,"boot":"b","rev":{rev},"state":"{state}","speaking":false,"approval":null,"outcome":null,"alert":null}}"#
        ),
    )
}

fn until(f: &Follower, what: &str, ok: impl Fn(&Follower) -> bool) {
    let end = Instant::now() + Duration::from_secs(8);
    while !ok(f) {
        assert!(Instant::now() < end, "never reached: {what}; now {:?}", f.news());
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn state(f: &Follower) -> String {
    f.news().live.map(|l| l.0.state).unwrap_or_default()
}

#[test]
fn it_logs_in_and_follows() {
    let folder = Folder::jarvis("follow", Some(TOKEN));
    let script = Arc::new(Mutex::new(Script {
        live: [news(1, "IDLE"), news(2, "PLANNING")].into(),
        ..Script::default()
    }));
    let port = server(&script);
    let f = Follower::start(
        Place {
            folder: Some(folder.0.clone()),
            port,
        },
        || {},
    );
    until(&f, "PLANNING", |f| state(f) == "PLANNING");
    assert_eq!(f.news().link, Link::Connected);
    let seen = script.lock().unwrap().seen.clone();
    let later: Vec<_> = seen.iter().filter(|s| s.starts_with("GET /api/live")).collect();
    assert!(
        later[0].contains("after=0") && later[1].contains("after=1"),
        "{later:?}"
    );
    assert!(
        later
            .iter()
            .all(|s| s.to_lowercase().contains("cookie: jcc_session=abc"))
    );
    assert!(
        later.iter().all(|s| !s.contains(TOKEN)),
        "the token is sent for the login only"
    );
    assert!(!format!("{:?}", f.news()).contains(TOKEN));
}

#[test]
fn after_a_restart_of_jarvis_it_logs_in_again() {
    let folder = Folder::jarvis("restart", Some(TOKEN));
    let live = [news(1, "IDLE"), (401, "{}".into()), news(1, "SPEAKING")];
    let script = Arc::new(Mutex::new(Script {
        live: live.into(),
        ..Script::default()
    }));
    let port = server(&script);
    let f = Follower::start(
        Place {
            folder: Some(folder.0.clone()),
            port,
        },
        || {},
    );
    until(&f, "SPEAKING", |f| state(f) == "SPEAKING");
    let logins = script
        .lock()
        .unwrap()
        .seen
        .iter()
        .filter(|s| s.starts_with("POST /api/login"))
        .count();
    assert_eq!(logins, 2);
}

#[test]
fn it_connects_when_jarvis_starts_later() {
    let folder = Folder::jarvis("later", None);
    let script = Arc::new(Mutex::new(Script {
        live: [news(1, "IDLE")].into(),
        ..Script::default()
    }));
    let port = server(&script);
    let f = Follower::start(
        Place {
            folder: Some(folder.0.clone()),
            port,
        },
        || {},
    );
    until(&f, "no token yet", |f| f.news().link == Link::NoToken);
    folder.set_token(TOKEN);
    until(&f, "connected", |f| f.news().link == Link::Connected);
}

#[test]
fn a_wrong_token_is_not_tried_again_and_again() {
    let folder = Folder::jarvis("wrong", Some("some-other-token"));
    let script = Arc::new(Mutex::new(Script {
        live: [news(1, "IDLE")].into(),
        ..Script::default()
    }));
    let port = server(&script);
    let f = Follower::start(
        Place {
            folder: Some(folder.0.clone()),
            port,
        },
        || {},
    );
    until(&f, "wrong token", |f| f.news().link == Link::WrongToken);
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        script.lock().unwrap().seen.len(),
        1,
        "more tries would lock the login for everyone"
    );
}

#[test]
fn problems_are_told_apart() {
    let folder = Folder::jarvis("kinds", Some(TOKEN));
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let place = |port| Place {
        folder: Some(folder.0.clone()),
        port,
    };
    let f = Follower::start(place(closed), || {});
    until(&f, "not running", |f| f.news().link == Link::NotRunning);
    assert!(f.news().live.is_none(), "no old state is kept");

    let bad = |login: Option<(u16, String)>, live: (u16, String)| {
        let script = Arc::new(Mutex::new(Script {
            login,
            live: [live].into(),
            ..Script::default()
        }));
        Follower::start(place(server(&script)), || {})
    };
    let f = bad(Some((429, "{}".into())), news(1, "IDLE"));
    until(&f, "locked", |f| f.news().link == Link::TooManyLogins);
    let other_version = (200, news(1, "IDLE").1.replace("\"v\":1", "\"v\":2"));
    for live in [
        (404, "{}".into()),
        (200, "<html>".into()),
        (200, "{}".into()),
        other_version,
    ] {
        let f = bad(None, live);
        until(&f, "another version", |f| f.news().link == Link::OtherVersion);
    }
    let f = Follower::start(
        Place {
            folder: None,
            port: closed,
        },
        || {},
    );
    until(&f, "no folder", |f| f.news().link == Link::NoFolder);
}

#[test]
fn naming_the_folder_connects_at_once() {
    let folder = Folder::jarvis("named", Some(TOKEN));
    let script = Arc::new(Mutex::new(Script {
        live: [news(1, "IDLE")].into(),
        ..Script::default()
    }));
    let port = server(&script);
    let f = Follower::start(Place { folder: None, port }, || {});
    until(&f, "no folder", |f| f.news().link == Link::NoFolder);
    f.set_place(Place {
        folder: Some(folder.0.clone()),
        port,
    });
    until(&f, "connected", |f| f.news().link == Link::Connected);
}

#[test]
fn the_folder_is_found_from_inside_it() {
    let folder = Folder::jarvis("find", None);
    let inside = folder.0.join("interface").join("target");
    assert_eq!(find_folder([PathBuf::from("/nowhere"), inside]), Some(folder.0.clone()));
    let other = Folder::new("other");
    assert!(!is_jarvis_folder(&other.0));
}

#[test]
fn settings_survive_a_restart_and_damage() {
    let folder = Folder::new("settings");
    let file = folder.0.join("sub").join("settings.json");
    assert_eq!(Settings::load(&file), Settings::default());
    let mine = Settings {
        jarvis_folder: Some(folder.0.clone()),
        movement: false,
        ..Settings::default()
    };
    mine.save(&file).unwrap();
    mine.save(&file).unwrap();
    assert_eq!(Settings::load(&file), mine);
    std::fs::write(&file, "{\"port\":").unwrap();
    assert_eq!(Settings::load(&file), Settings::default());
    std::fs::write(&file, "{\"port\":7000}").unwrap();
    assert_eq!(Settings::load(&file).port, 7000);
}

fn wait(what: &str, ok: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(8);
    while !ok() {
        assert!(Instant::now() < end, "never reached: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

const FACTS: &str = r#"{"ok":true,"data":{"facts":[],"factCount":3,"recentMessages":1}}"#;

#[test]
fn only_the_open_screen_is_loaded_and_old_data_goes_when_jarvis_goes() {
    let folder = Folder::jarvis("desk", Some(TOKEN));
    let script = Arc::new(Mutex::new(Script {
        live: [news(1, "IDLE")].into(),
        view: Some((200, FACTS.into())),
        ..Script::default()
    }));
    let port = server(&script);
    let f = Follower::start(
        Place {
            folder: Some(folder.0.clone()),
            port,
        },
        || {},
    );
    let desk = Desk::start(f.clone(), || {});
    until(&f, "connected", |f| f.news().link == Link::Connected);
    std::thread::sleep(Duration::from_millis(400));
    let views = || {
        script
            .lock()
            .unwrap()
            .seen
            .iter()
            .filter(|s| s.starts_with("GET /api/view"))
            .count()
    };
    assert_eq!(views(), 0, "nothing is loaded that nobody looks at");
    desk.look_at(vec![Screen::Memory]);
    wait(
        "the page",
        || matches!(desk.page(Screen::Memory).as_deref(), Some(Page::Memory(m)) if m.fact_count == 3),
    );
    assert!(
        script
            .lock()
            .unwrap()
            .seen
            .iter()
            .any(|s| s.contains("/api/view?name=memory"))
    );
    assert!(views() <= 2, "a quiet screen is not asked for again and again");

    script.lock().unwrap().live = [(503, "{}".into())].into();
    wait("old data is gone", || desk.page(Screen::Memory).is_none());
}

#[test]
fn a_message_is_sent_once_with_the_login() {
    let folder = Folder::jarvis("say", Some(TOKEN));
    let script = Arc::new(Mutex::new(Script {
        live: [news(1, "IDLE")].into(),
        message: Some((202, r#"{"accepted":true}"#.into())),
        ..Script::default()
    }));
    let port = server(&script);
    let f = Follower::start(
        Place {
            folder: Some(folder.0.clone()),
            port,
        },
        || {},
    );
    let desk = Desk::start(f.clone(), || {});
    desk.say("too early".into());
    wait("refused while not connected, or sent", || {
        desk.sent() != Some(Sent::Sending)
    });
    until(&f, "connected", |f| f.news().link == Link::Connected);
    script.lock().unwrap().seen.clear();
    desk.say("open \"notepad\"\nplease".into());
    wait("accepted", || desk.sent() == Some(Sent::Accepted(None)));
    std::thread::sleep(Duration::from_millis(300));
    let sent: Vec<String> = script
        .lock()
        .unwrap()
        .seen
        .iter()
        .filter(|s| s.starts_with("POST /api/message"))
        .cloned()
        .collect();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].to_lowercase().contains("x-csrf-token: c") && sent[0].contains("jcc_session=abc"));
    let body: serde_json::Value = serde_json::from_str(&sent[0][sent[0].find('{').unwrap()..]).unwrap();
    assert_eq!(body["text"], "open \"notepad\"\nplease");

    script.lock().unwrap().message = Some((409, r#"{"error":"JARVIS is waiting for your approval."}"#.into()));
    desk.say("hello".into());
    wait("the reason", || {
        desk.sent() == Some(Sent::Refused("JARVIS is waiting for your approval.".into()))
    });
}

#[test]
fn buttons_ask_for_exactly_what_they_say() {
    let folder = Folder::jarvis("buttons", Some(TOKEN));
    let script = Arc::new(Mutex::new(Script {
        live: [news(1, "IDLE")].into(),
        message: Some((200, r#"{"success":true,"output":"Goal paused."}"#.into())),
        ..Script::default()
    }));
    let port = server(&script);
    let f = Follower::start(
        Place {
            folder: Some(folder.0.clone()),
            port,
        },
        || {},
    );
    let desk = Desk::start(f.clone(), || {});
    until(&f, "connected", |f| f.news().link == Link::Connected);
    script.lock().unwrap().seen.clear();
    desk.act(Act::PauseGoal("g1".into()));
    wait("the answer", || {
        desk.done() == Some(Sent::Accepted(Some("Goal paused.".into())))
    });
    desk.urgent(Urgent::Stop);
    wait("stopped", || {
        desk.done() == Some(Sent::Accepted(Some("JARVIS was told to stop.".into())))
    });
    let posts: Vec<String> = script
        .lock()
        .unwrap()
        .seen
        .iter()
        .filter(|s| s.starts_with("POST"))
        .cloned()
        .collect();
    assert_eq!(posts.len(), 2, "{posts:?}");
    assert!(
        posts[0].starts_with("POST /api/action ") && posts[0].ends_with(r#"{"action":"pause_goal","goal":"g1"}"#),
        "{}",
        posts[0]
    );
    assert!(
        posts[1].starts_with("POST /api/stop ") && posts[1].ends_with("{}"),
        "{}",
        posts[1]
    );
}

#[test]
fn the_port_jarvis_names_comes_first() {
    use jarvis_interface::link::port;
    assert_eq!(port(Some("7801"), 7790), 7801);
    for odd in [None, Some(""), Some("0"), Some("abc"), Some("99999")] {
        assert_eq!(port(odd, 7790), 7790, "{odd:?}");
    }
}
