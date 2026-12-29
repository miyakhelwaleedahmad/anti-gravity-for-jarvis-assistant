//! Questions that are held open, many at once, a login that is over, and the
//! real self-aware layer in front of the door.

mod bench;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use bench::{Bench, KEY, NOON, asked, call};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_door::{Door, Locks, keys};
use jarvis_health::ledger::State;
use jarvis_health::now::Owner;
use serde_json::{Value, json};

/// Until it is so.
async fn until(what: &str, is_so: impl Fn() -> bool) {
    for _ in 0..1_000 {
        if is_so() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("it never came: {what}");
}

fn folder(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("door-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

#[tokio::test(start_paused = true)]
async fn the_window_is_told_at_once() {
    let bench = Bench::new().await;
    let live = &bench.live;
    let hold = Duration::from_secs(10);
    let ask = |after: u64| live.ask(after, Duration::from_secs(60));
    // Nothing new: after ten seconds, however long it would wait.
    let began = tokio::time::Instant::now();
    assert_eq!(ask(1).await.unwrap().rev, 1);
    assert_eq!(began.elapsed(), hold);
    // It knows nothing yet, or something older: at once.
    assert_eq!(ask(0).await.unwrap().rev, 1);
    assert_eq!(began.elapsed(), hold);
    // A change in the middle, and a question of the guard, which tells nobody.
    let (told, ()) = tokio::join!(ask(1), async {
        tokio::time::sleep(Duration::from_secs(3)).await;
        live.changed();
    });
    assert_eq!((told.unwrap().rev, began.elapsed()), (2, hold + Duration::from_secs(3)));
    let (told, ()) = tokio::join!(ask(2), async {
        *bench.jarvis.question.lock().unwrap() = Some(asked("apr_1"));
    });
    assert_eq!(told.unwrap().rev, 3);
    // Another question right after it is new too.
    *bench.jarvis.question.lock().unwrap() = Some(asked("apr_2"));
    assert_eq!(ask(3).await.unwrap().rev, 4);
    assert_eq!(ask(4).await.unwrap().rev, 4);

    // Eight may wait, and who went away frees the place.
    let waits: Vec<_> = (0..8)
        .map(|_| {
            let live = live.clone();
            tokio::spawn(async move { live.ask(4, hold).await.map(|status| status.rev) })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(1)).await;
    assert!(ask(4).await.is_none());
    assert!(ask(1).await.is_some(), "who does not wait needs no place");
    waits[0].abort();
    tokio::time::sleep(Duration::from_millis(1)).await;
    let (ninth, ()) = tokio::join!(ask(4), async { live.changed() });
    assert_eq!(ninth.unwrap().rev, 5);
    for wait in waits.into_iter().skip(1) {
        assert_eq!(wait.await.unwrap(), Some(5));
    }
}

#[tokio::test(start_paused = true)]
async fn the_layer_is_told_what_came_together_together() {
    let bench = Bench::new().await;
    let layer = &bench.layer;
    let ask = |after: u64| layer.facts(after, Duration::from_secs(60));
    let began = tokio::time::Instant::now();
    let (told, ()) = tokio::join!(ask(1), async {
        for _ in 0..3 {
            layer.called("files", None, NOON);
            tokio::time::sleep(Duration::from_millis(90)).await;
        }
    });
    assert_eq!((told.rev, began.elapsed()), (4, Duration::from_millis(300)));
    assert_eq!(ask(4).await.rev, 4);
    assert_eq!(began.elapsed(), Duration::from_millis(10_300));
    // A voice program that went away tells nobody. It is seen within a second.
    let (told, ()) = tokio::join!(ask(4), async {
        tokio::time::sleep(Duration::from_millis(1)).await;
        *bench.jarvis.part.lock().unwrap() = (Some(State::Failing), Some("tts not connected".into()));
    });
    assert_eq!((told.rev, began.elapsed()), (5, Duration::from_millis(11_600)));
    // A new question takes the place of the one that waits.
    let (old, _) = tokio::join!(
        async {
            let told = ask(5).await;
            (told.rev, began.elapsed())
        },
        async {
            tokio::time::sleep(Duration::from_secs(2)).await;
            ask(5).await
        }
    );
    assert_eq!(old, (5, Duration::from_millis(13_600)));

    // What the layer said is forgotten when it does not say it again.
    let picture = json!({"v": 1, "boot": layer.boot, "parts": [], "tools": []});
    layer.take_picture(&picture).unwrap();
    let scene = json!({"v": 1, "app": "Code", "private": false, "owner": "here", "fullScreen": false, "appSeconds": 5});
    layer.take_scene(&scene).unwrap();
    bench.jarvis.clock.fetch_add(90_000, Ordering::SeqCst);
    assert!(layer.picture().is_some() && layer.scene().is_some());
    assert_eq!(layer.scene().unwrap().app_since, Some(NOON - 5_000));
    bench.jarvis.clock.fetch_add(1, Ordering::SeqCst);
    assert!(layer.picture().is_none() && layer.scene().is_none());
}

#[tokio::test]
async fn a_login_is_over_after_half_an_hour() {
    let bench = Bench::new().await;
    let clock = &bench.jarvis.clock;
    let minute = 60_000;
    let status = |got: bench::Got| got.status;
    for _ in 0..3 {
        clock.fetch_add(30 * minute, Ordering::SeqCst);
        assert_eq!(status(bench.owner("GET", "/api/view?name=voice", None).await), 200);
    }
    clock.fetch_add(30 * minute + 1, Ordering::SeqCst);
    assert_eq!(status(bench.owner("GET", "/api/view?name=voice", None).await), 401);
    // Five wrong tokens: a minute later the owner may try again.
    for _ in 0..5 {
        assert_eq!(status(bench.log_in("x").await), 401);
    }
    assert_eq!(status(bench.log_in(bench::TOKEN).await), 429);
    clock.fetch_add(minute, Ordering::SeqCst);
    let new = bench.log_in(bench::TOKEN).await;
    assert_eq!(new.status, 200);
    // The second proof belongs to its own login.
    let cookie = new.header("set-cookie").unwrap().split(';').next().unwrap().to_owned();
    let kind = ("content-type", "application/json".to_owned());
    let with = |csrf: String| {
        [
            bench.host(),
            ("cookie", cookie.clone()),
            kind.clone(),
            ("x-csrf-token", csrf),
        ]
    };
    let port = bench.port();
    let stop = |csrf: String| {
        let headers = with(csrf);
        async move { call(port, "POST", "/api/stop", &headers, Some("{}")).await.status }
    };
    assert_eq!(stop(bench.csrf.clone()).await, 403);
    assert_eq!(stop(new.json()["csrf"].as_str().unwrap().to_owned()).await, 202);
}

#[tokio::test]
async fn too_much_and_what_nobody_sends() {
    let bench = Bench::new().await;
    // A body that is too large is none.
    let large = json!({"text": "a".repeat(17_000)});
    let got = bench.owner("POST", "/api/message", Some(&large)).await;
    assert_eq!(
        (got.status, got.json()["error"].as_str().unwrap()),
        (400, "Type a message first.")
    );
    let large = json!({"v": 1, "boot": bench.layer.boot, "parts": [], "tools": [], "x": "a".repeat(40_000)});
    assert_eq!(bench.layer("POST", "/api/mind/picture", Some(&large)).await.status, 200);
    let large = json!({"v": 1, "boot": bench.layer.boot, "parts": [], "tools": [], "x": "a".repeat(70_000)});
    assert_eq!(bench.layer("POST", "/api/mind/picture", Some(&large)).await.status, 400);
    // A header that is no text, and no host at all.
    let odd = [bench.host(), ("cookie", "jcc_session=\u{e9}".into())];
    assert_eq!(call(bench.port(), "GET", "/api/status", &odd, None).await.status, 401);
    assert!(call(bench.port(), "GET", "/", &[], None).await.status >= 400);
    // A long answer of a tool is cut, and the fault of a tool goes through the redactor.
    let goal = json!({"action": "pause_goal", "goal": format!("gsk_{}", "a".repeat(30))});
    let got = bench.owner("POST", "/api/action", Some(&goal)).await;
    assert!(
        got.body.contains("REDACTED") && !got.body.contains("gsk_aaa"),
        "{}",
        got.body
    );
}

#[tokio::test]
async fn the_door_is_on_this_address_only() {
    let bench = Bench::new().await;
    // Another address of the same PC: whoever listens on all of them answers here too.
    let other = tokio::net::TcpStream::connect(("127.0.0.2", bench.port()));
    let other = tokio::time::timeout(Duration::from_secs(5), other).await;
    assert!(!matches!(other, Ok(Ok(_))));
}

#[tokio::test]
async fn nothing_grows_without_an_end() {
    let bench = Bench::new().await;
    bench.jarvis.long.store(5_000, Ordering::SeqCst);
    let stop = json!({"action": "stop_agents"});
    let got = bench.owner("POST", "/api/action", Some(&stop)).await.json();
    assert_eq!(got["output"].as_str().unwrap().len(), 2_000);
    let got = bench.owner("GET", "/api/view?name=broken", None).await.json();
    assert_eq!(
        (&got["ok"], got["reason"].as_str().unwrap().len()),
        (&json!(false), 200)
    );
    bench.jarvis.fails.store(true, Ordering::SeqCst);
    let got = bench.owner("GET", "/api/status", None).await.json();
    let goals = got["goals"].as_str().unwrap();
    assert_eq!(goals.len(), "unavailable: ".len() + 120, "{goals}");

    let layer = &bench.layer;
    bench.jarvis.goals.store(150, Ordering::SeqCst);
    let told = json!(layer.facts(0, Duration::ZERO).await);
    assert_eq!(told["goals"].as_array().unwrap().len(), 100);

    // A tool that works again has no failures in a row.
    let in_a_row = || async {
        let told = json!(layer.facts(0, Duration::ZERO).await);
        let tools = told["tools"].as_array().unwrap().clone();
        tools.iter().find(|tool| tool["name"] == "files").unwrap()["failuresInRow"].clone()
    };
    layer.called("files", Some("it crashed"), NOON);
    layer.called("files", Some("it crashed"), NOON);
    assert_eq!(in_a_row().await, 2);
    layer.called("files", None, NOON);
    assert_eq!(in_a_row().await, 0);

    // The same tool twice is no picture of JARVIS, and one it does not have neither.
    let tool = |name: &str| json!({"name": name, "standing": "works", "ok": 1, "failed": 0});
    let picture = |tools: Vec<Value>| json!({"v": 1, "boot": layer.boot, "parts": [], "tools": tools});
    assert!(layer.take_picture(&picture(vec![tool("files")])).is_ok());
    for wrong in [vec![tool("files"), tool("files")], vec![tool("rocket")]] {
        assert_eq!(layer.take_picture(&picture(wrong)), Err("an unknown tool"));
    }
}

#[tokio::test]
async fn the_port_is_taken_only_once_and_the_end_does_not_wait() {
    let bench = Bench::new().await;
    let locks = Locks {
        owner: "a".into(),
        layer: "b".into(),
    };
    let (jarvis, live, layer) = (bench.jarvis.clone(), bench.live.clone(), bench.layer.clone());
    let second = Door::open(bench.port(), jarvis, live, layer, locks, Arc::new(|| 0), &Stop::new()).await;
    assert!(second.is_err());
    // A window waits, and JARVIS ends all the same.
    let port = bench.port();
    let headers = [bench.host(), ("cookie", bench.cookie.clone())];
    let waits = tokio::spawn(async move { call(port, "GET", "/api/live?after=1&wait=9000", &headers, None).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let began = Instant::now();
    bench.stop.stop("the end");
    bench.serving.await.unwrap();
    assert!(began.elapsed() < Duration::from_secs(2));
    waits.abort();
}

#[test]
fn the_secrets_are_made_once_and_kept() {
    let data = folder("keys");
    let none = Settings::default();
    let first = keys::owners(&none, &data).unwrap();
    assert!(first.len() == 32 && first == keys::owners(&none, &data).unwrap());
    let layer = keys::layers(&data).unwrap();
    assert_ne!(first, layer);
    let file = data.join("security/mind_key");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), layer);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    // What today's JARVIS made is used, and an empty file is filled.
    std::fs::write(&file, " its-key \n").unwrap();
    assert_eq!(keys::layers(&data).unwrap(), "its-key");
    std::fs::write(&file, "").unwrap();
    let new = keys::layers(&data).unwrap();
    assert!(new.len() == 32 && new == keys::layers(&data).unwrap());
    let own = Settings::of([("JARVIS_CONTROL_CENTER_TOKEN", " mine ")]);
    assert_eq!(keys::owners(&own, &data).unwrap(), "mine");
    let blank = Settings::of([("JARVIS_CONTROL_CENTER_TOKEN", "  ")]);
    assert_eq!(keys::owners(&blank, &data).unwrap(), first);
    assert!(keys::is_same("a", "a") && !keys::is_same("a", "b") && !keys::is_same("", "a"));
}

/// The window itself, without a screen.
#[tokio::test]
async fn the_real_window_follows_the_new_jarvis() {
    use jarvis_interface::desk::{Desk, Sent, Urgent};
    use jarvis_interface::link::{Follower, Link, Place};

    let bench = Bench::new().await;
    let jarvis = folder("window");
    std::fs::create_dir_all(jarvis.join("data/security")).unwrap();
    std::fs::write(jarvis.join("data/security/control_center_token"), bench::TOKEN).unwrap();
    let place = Place {
        folder: Some(jarvis),
        port: bench.port(),
    };
    let window = Follower::start(place, || {});
    let live = || window.news().live.map(|(live, _)| live);
    until("a login", || window.news().link == Link::Connected && live().is_some()).await;
    *bench.jarvis.question.lock().unwrap() = Some(asked("apr_1"));
    until("the question", || live().is_some_and(|live| live.approval.is_some())).await;
    *bench.jarvis.question.lock().unwrap() = None;
    until("no question", || live().is_some_and(|live| live.approval.is_none())).await;
    // What the owner types and presses arrives.
    let desk = Desk::start(window.clone(), || {});
    desk.say("hello JARVIS".into());
    until("the message", || matches!(desk.sent(), Some(Sent::Accepted(_)))).await;
    desk.urgent(Urgent::Stop);
    let said = || bench.jarvis.said.lock().unwrap().clone();
    until("the stop", || said() == ["hello JARVIS", "stop"]).await;
    bench.stop.stop("the end");
    until("the window sees the end", || window.news().link != Link::Connected).await;
}

/// `jarvis-mind` itself, as it runs on the owner's PC.
#[tokio::test]
async fn the_real_layer_follows_the_new_jarvis() {
    use jarvis_mind::eyes::Sight;
    use jarvis_mind::talk::{End, Limits, follow};

    let bench = Bench::new().await;
    let data = folder("mind");
    std::fs::create_dir_all(data.join("security")).unwrap();
    std::fs::write(data.join("security/mind_key"), KEY).unwrap();
    let limits = Limits {
        pause: Duration::from_millis(20),
        gone: Duration::from_millis(300),
        ..Limits::default()
    };
    let port = bench.port();
    let runs = tokio::task::spawn_blocking(move || follow(&data, port, &limits, &Sight::default()));
    until("a picture", || bench.layer.picture().is_some()).await;
    let (picture, _) = bench.layer.picture().unwrap();
    let names: Vec<&str> = picture.tools.iter().map(|tool| tool.name.as_str()).collect();
    assert_eq!(names, ["files", "dev"]);
    // A tool that works is in the next picture.
    bench.layer.called("files", None, NOON);
    let has_worked = || {
        let picture = bench.layer.picture();
        picture.is_some_and(|(picture, _)| picture.tools[0].ok == 1)
    };
    until("the next picture", has_worked).await;
    let told: Value = json!(jarvis_health::picture::sentence(&bench.layer.picture().unwrap().0));
    assert_eq!(told, "Of my 2 tools, 1 has worked and 1 cannot run on this computer.");
    // The goal that needs the owner is proposed, when they are there.
    let scene = json!({"v": 1, "app": null, "private": false, "owner": "here", "fullScreen": false});
    bench.layer.take_scene(&scene).unwrap();
    assert_eq!(bench.layer.scene().unwrap().owner, Owner::Here);
    bench.stop.stop("the end");
    bench.serving.await.unwrap();
    assert_eq!(runs.await.unwrap(), End::JarvisGone);
}
