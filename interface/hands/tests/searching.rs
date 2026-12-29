//! Pages for the owner's eyes and pages read without a window, as in
//! tests/recordings/searching.jsonl. Obscura is the stand-in of today's tests
//! (tests/fixtures/fakeObscuraMcp.mjs, in Node), the everyday Chrome a small script.

mod desk;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use desk::{Desk, args, recorded};
use jarvis_base::pattern::Pattern;
use jarvis_base::settings::Settings;
use jarvis_core::words::alike::alike;
use jarvis_core::words::browser::Browser as Which;
use jarvis_guard::Who;
use jarvis_guard::question::Source;
use jarvis_hands::browser::Browser;
use jarvis_hands::browser::choice::Choice;
use jarvis_hands::browser::everyday::{Everyday, problem};
use jarvis_hands::browser::search::{SearchTool, SettingsTool, What, address, hosts, names, site};
use jarvis_hands::browser::youtube::{Video, best};
use jarvis_hands::obscura::Obscura;
use jarvis_hands::obscura::process::{ALLOWED, Limits, Process, Program};
use jarvis_hands::obscura::tools::{GROUPS, ObscuraTool};
use jarvis_tools::{Look, Tool};
use serde_json::{Value, json};

const YOUTUBE: &str = "https://www.youtube.com";

fn fixture(name: &str) -> String {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    tests.join(name).to_str().unwrap().to_owned()
}

fn stand_in(desk: &Desk) -> Program {
    let control = desk.work.join("obscura.json").to_str().unwrap().to_owned();
    Program {
        file: "node".into(),
        args: vec![fixture("fakeObscuraMcp.mjs"), control, "mcp".into()],
    }
}

fn quick() -> Limits {
    Limits {
        to_answer: Duration::from_millis(700),
        crashes: 1_000,
        ..Limits::default()
    }
}

struct Place {
    desk: Desk,
    choice: Arc<Choice>,
    browser: Arc<Browser>,
    obscura: Arc<Obscura>,
}

impl Place {
    fn new(name: &str, limits: Limits) -> Self {
        let desk = Desk::new(name);
        let choice = Arc::new(Choice::new(&desk.data()));
        let settings = Settings::of([("JARVIS_CHROME_PATH", "/nowhere")]);
        let browser = Arc::new(Browser::new(&settings, &desk.data(), &desk.work, choice.clone()));
        let obscura = Arc::new(Obscura::new(Process::new(Ok(stand_in(&desk)), limits)));
        Self {
            desk,
            choice,
            browser,
            obscura,
        }
    }

    fn behaves(&self, how: &Value) {
        let how = if how.is_null() { json!({}) } else { how.clone() };
        self.desk.put("obscura.json", &how.to_string());
    }

    /// What Obscura was asked since the last time.
    fn sent(&self) -> Value {
        let file = self.desk.work.join("obscura.json.log");
        let log = std::fs::read_to_string(&file).unwrap_or_default();
        let _ = std::fs::remove_file(file);
        let lines = log.lines().map(|line| serde_json::from_str::<Value>(line).unwrap());
        lines
            .filter(|line| line["msg"]["method"] == "tools/call")
            .map(|line| json!([line["msg"]["params"]["name"], line["msg"]["params"]["arguments"]]))
            .collect()
    }

    fn tool(&self, name: &str, everyday: Everyday) -> Arc<dyn Tool> {
        if let Some(group) = GROUPS.iter().find(|group| group.name == name) {
            return Arc::new(ObscuraTool {
                obscura: self.obscura.clone(),
                choice: self.choice.clone(),
                group,
                pictures: self.desk.data().join("screenshots"),
            });
        }
        Arc::new(SearchTool {
            browser: self.browser.clone(),
            obscura: self.obscura.clone(),
            everyday: Arc::new(everyday),
            what: match name {
                "site_search" => What::Site,
                "youtube_search" => What::YouTube,
                _ => What::Play,
            },
            to_read: Duration::from_millis(500),
        })
    }

    async fn does(&self, tool: &Arc<dyn Tool>, given: &Value, who: &Who) -> Value {
        // The guard's own rules are looked at elsewhere.
        let given = args(given);
        let work = self
            .desk
            .let_through("data_tools", &given, who, &Default::default())
            .await
            .unwrap();
        match tool.clone().run(work).await {
            Ok(text) => {
                let looked = tool.look(&given, &text).await;
                let data: Value = serde_json::from_str(&text).unwrap();
                if let (Some(look), Some(status)) = (looked, data["check"]["status"].as_str()) {
                    let is = match look.unwrap() {
                        Look::Verified(_) => "verified",
                        Look::Failed(_) => "failed",
                        Look::Unverifiable(_) => "unverifiable",
                    };
                    assert_eq!(is, status);
                }
                data
            }
            Err(why) => json!({ "threw": why }),
        }
    }
}

fn who(step: &Value) -> Who {
    if step["agent"] == true {
        return Who {
            request: Some("find tea".into()),
            source: Some(Source::Voice),
            agent: Some("Research Agent › Browser Worker".into()),
            ..Who::default()
        };
    }
    if step.get("say").is_some_and(Value::is_null) {
        return Who::default();
    }
    Who {
        request: Some(step["say"].as_str().unwrap_or("use obscura for this").into()),
        source: Some(Source::Voice),
        ..Who::default()
    }
}

/// As the recording writes it: this folder and the time by name, data in one order.
fn tidy(desk: &Desk, value: &Value) -> Value {
    match value {
        Value::String(text) => {
            let work = desk.work.to_str().unwrap();
            let text = text.replace(work, "<work>").replace(&work.replace('\\', "/"), "<work>");
            let text = Pattern::fixed(r"obscura-[\dTZ-]+\.png", "g").replace(&text, "obscura-<when>.png");
            // The folders of Windows as those of the recording, one sign after the other.
            let folder = Pattern::fixed(r"(<work>(?:/[\w.<>-]+)*)\\+(?=\w)", "g");
            let text = (0..5).fold(text, |text, _| folder.replace(&text, "$1/"));
            // Data in a line of a text: its fields in one order.
            let lines = text.split('\n').map(|line| {
                let at = line.find('{').unwrap_or(line.len());
                match serde_json::from_str::<Value>(&line[at..]) {
                    Ok(data) => format!("{}{data}", &line[..at]),
                    Err(_) => line.to_owned(),
                }
            });
            json!(lines.collect::<Vec<_>>().join("\n"))
        }
        Value::Array(list) => list.iter().map(|one| tidy(desk, one)).collect(),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, one)| (name.clone(), tidy(desk, one)))
            .collect(),
        other => other.clone(),
    }
}

/// Where the Rust side answers something else on purpose.
fn on_purpose(input: &Value, was: &mut Value) {
    let text = was.to_string();
    // The owner hears what happened, and not the mark that JARVIS puts on it for itself.
    if input["tool"] == "site_search" && text.contains("TIMEOUT (outcome unknown)") {
        let why = "Obscura stopped while it was doing browser_navigate, so JARVIS does not know whether it happened; it was \
                   not tried again.";
        was["got"]["obscura"]["why"] = why.into();
        let short = &why[..120];
        let spoken = format!(
            "I opened the GitHub search for \"tea\" in your everyday Chrome, sir. I could not read the results myself: \
             {short}."
        );
        was["got"]["spoken"] = spoken.clone().into();
        was["got"]["message"] = spoken.into();
    }
    // JavaScript has a "constructor" everywhere.
    if input["args"]["site"] == "constructor" {
        let known = "google, bing, duckduckgo, wikipedia, github, amazon, reddit, stackoverflow, youtube";
        let why = format!("JARVIS has no search address for \"constructor\". Known sites: {known}.");
        was["got"] = json!({"success": false, "action": "search", "error": why});
    }
    if let Some(text) = was["got"]["text"]
        .as_str()
        .filter(|text| text.starts_with("your everyday"))
    {
        was["got"]["text"] = text.replacen('y', "Y", 1).into();
    }
}

fn where_it_differs(at: &str, was: &Value, now: &Value) -> String {
    if let (Value::Object(a), Value::Object(b)) = (was, now) {
        let mut names: Vec<&String> = a.keys().chain(b.keys()).collect();
        names.sort();
        names.dedup();
        let each = names
            .into_iter()
            .map(|name| where_it_differs(&format!("{at}.{name}"), &was[name], &now[name]));
        return each.collect();
    }
    if was == now {
        return String::new();
    }
    format!("\n  {at} was {was}\n  {at} now {now}")
}

fn differences(all: Vec<(Value, Value, Value)>) {
    let seen = all.len();
    let wrong: Vec<String> = all
        .into_iter()
        .filter(|(_, was, now)| was != now)
        .map(|(input, was, now)| {
            let input: String = input.to_string().chars().take(300).collect();
            format!("{input}{}", where_it_differs("", &was, &now))
        })
        .collect();
    assert!(wrong.is_empty(), "{} of {seen}:\n{}", wrong.len(), wrong.join("\n"));
}

fn cases(is_it: impl Fn(&Value) -> bool) -> Vec<(Value, Value)> {
    let all = recorded("searching.jsonl").into_iter();
    all.map(|mut line| (line["in"].take(), line["out"].take()))
        .filter(|(input, _)| is_it(input))
        .collect()
}

fn is_obscura(input: &Value) -> bool {
    input["tool"].as_str().is_some_and(|tool| tool.starts_with("obscura_"))
}

async fn steps(place: &Place, cases: Vec<(Value, Value)>, everyday: impl Fn(&str) -> Everyday) {
    let mut all = Vec::new();
    for (input, mut was) in cases {
        place.behaves(&input["fake"]);
        if input["again"] == true {
            place.obscura.process.stop().await;
        }
        let task = (input["task"] == "obscura").then_some(Which::Obscura);
        place.choice.goes_on_in(task);
        let usual = input["usual"].as_str().unwrap_or("everyday");
        let settings = json!({"browser": {"default": usual}}).to_string();
        place.desk.put("data/models/model-selection.json", &settings);
        let tool = place.tool(
            input["tool"].as_str().unwrap(),
            everyday(input["chrome"].as_str().unwrap_or("works")),
        );
        let got = place.does(&tool, &input["args"], &who(&input)).await;
        if got.to_string().contains("did not finish reading") {
            // It goes on by itself: until its end nobody else has a turn.
            drop(place.obscura.process.turn().await);
        }
        let opened = place.desk.work.join("opened.txt");
        let lines = std::fs::read_to_string(&opened).unwrap_or_default();
        let _ = std::fs::remove_file(opened);
        let now = json!({
            "got": got, "sent": place.sent(), "opened": lines.lines().collect::<Vec<_>>(), "now": place.choice.task(),
        });
        on_purpose(&input, &mut was);
        all.push((input, tidy(&place.desk, &was), tidy(&place.desk, &now)));
    }
    place.obscura.process.stop().await;
    differences(all);
}

#[tokio::test]
async fn obscura_is_used_as_before() {
    let place = Place::new("obscura", quick());
    let cases = cases(is_obscura);
    assert_eq!(cases.len(), 102);
    let everyday = |_: &str| Everyday::new(&Settings::default());
    // Only silence is a matter of 0.7 s. The largest picture needs longer on a busy PC.
    let is_large = |(input, _): &(Value, Value)| input["fake"].to_string().contains("bytes:11534336");
    let (large, usual): (Vec<_>, Vec<_>) = cases.into_iter().partition(is_large);
    assert_eq!(large.len(), 1);
    steps(&place, usual, everyday).await;
    let patient = Limits {
        to_answer: Duration::from_secs(20),
        ..quick()
    };
    steps(&Place::new("obscura-large", patient), large, everyday).await;
}

/// The everyday Chrome is a script here, so that it is seen what it was asked.
#[cfg(unix)]
#[tokio::test]
async fn a_search_is_shown_and_read_apart_as_before() {
    use std::os::unix::fs::PermissionsExt;
    let place = Place::new("shown", quick());
    let work = place.desk.work.clone();
    for (name, end) in [
        ("works", "exit 0"),
        ("code 3", "exit 3"),
        ("stays", "sleep 5"),
        ("broken", ""),
    ] {
        let program = work.join(format!("chrome {name}"));
        let text = format!(
            "#!/bin/sh\necho \"$1\" >> '{}/opened.txt'\n{end}\n",
            work.to_str().unwrap()
        );
        std::fs::write(&program, text).unwrap();
        let mode = if name == "broken" { 0o644 } else { 0o755 };
        std::fs::set_permissions(program, PermissionsExt::from_mode(mode)).unwrap();
    }
    let mut cases = cases(|input| input["tool"].is_string() && !is_obscura(input));
    assert_eq!(cases.len(), 30);
    for (input, was) in &mut cases {
        if input["chrome"] == "broken" {
            was["got"]["error"] = "Chrome could not be started: Permission denied (os error 13)".into();
        }
    }
    let everyday = |how: &str| {
        let program = work.join(format!("chrome {how}"));
        let mut everyday = Everyday::new(&Settings::of([("JARVIS_CHROME_PATH", program.to_str().unwrap())]));
        everyday.to_hand_over = Duration::from_millis(if how == "stays" { 200 } else { 5_000 });
        everyday
    };
    steps(&place, cases, everyday).await;
}

#[test]
fn addresses_names_and_the_best_video_are_as_before() {
    let hosts = hosts(YOUTUBE);
    let all = cases(|input| input["tool"].is_null() && input.get("settings").is_none());
    assert_eq!(all.len(), 45);
    let all = all.into_iter().map(|(input, was)| {
        let text = |name: &str| input[name].as_str().unwrap_or_default();
        let now = if input == "hosts" {
            json!(hosts)
        } else if input["shown"].is_string() {
            json!(problem(text("shown"), &hosts))
        } else if input["site"].is_string() {
            json!(site(text("site")).and_then(|site| address(site, text("query"), YOUTUBE)))
        } else if input["links"].is_string() {
            json!(names(text("key"), &format!("{}\nNo links found.", text("links"))))
        } else if input["best"].is_string() {
            let videos: Vec<Video> = serde_json::from_value(input["results"].clone()).unwrap();
            let (index, why) = best(text("best"), &videos);
            json!({"index": index, "why": why})
        } else {
            let how = alike(input["alike"][0].as_str().unwrap(), input["alike"][1].as_str().unwrap());
            assert!((how - was.as_f64().unwrap()).abs() < 1e-12, "{input}: {how}");
            was.clone()
        };
        (input, was, now)
    });
    differences(all.collect());
}

#[tokio::test]
async fn the_usual_browser_is_chosen_as_before() {
    let place = Place::new("usual", quick());
    let desk = &place.desk;
    for file in ["tools/obscura", "tools/other.exe", "dir/obscura/x"] {
        desk.put(file, "");
    }
    let cases = cases(|input| input.get("settings").is_some());
    assert_eq!(cases.len(), 70);
    let file = desk.data().join("models/model-selection.json");
    let mut all = Vec::new();
    for (input, mut was) in cases {
        match input["settings"].as_str() {
            Some(text) => desk.put("data/models/model-selection.json", text),
            None => drop(std::fs::remove_file(&file)),
        }
        place.choice.goes_on_in(Some(Which::Obscura));
        let program = input["obscura"].as_str().unwrap_or_default();
        let program = program.replace("<work>", desk.work.to_str().unwrap());
        let settings = Settings::of([("JARVIS_OBSCURA_PATH", program.as_str())]);
        let obscura = Arc::new(Obscura::new(Process::new(Program::of(&settings), quick())));
        let tool: Arc<dyn Tool> = Arc::new(SettingsTool {
            browser: place.browser.clone(),
            obscura,
        });
        let got = place.does(&tool, &input["args"], &who(&input)).await;
        if got["threw"].is_string() {
            all.push((input, tidy(desk, &was["got"]), tidy(desk, &got)));
            continue;
        }
        let look = match tool
            .look(&args(&input["args"]), &got.to_string())
            .await
            .unwrap()
            .unwrap()
        {
            Look::Verified(what) => what,
            Look::Failed(what) => panic!("{input}: {what}: {got}"),
            Look::Unverifiable(_) => String::new(),
        };
        assert_eq!(
            look.is_empty(),
            got["changed"] != true && got["ok"] != true || input["args"]["action"] != "set"
        );
        let after = std::fs::read_to_string(&file).ok();
        let mut after = after.map_or(Value::Null, |text| serde_json::from_str(&text).unwrap_or(json!(text)));
        if let Some(at) = after.get_mut("browser").and_then(|browser| browser.get_mut("at")) {
            *at = "<when>".into();
        }
        let now = json!({"got": got, "after": after, "now": place.choice.task()});
        on_purpose(&input, &mut was);
        all.push((input, tidy(desk, &was), tidy(desk, &now)));
    }
    differences(all);
}

#[test]
fn the_reviewed_tools_are_those_of_obscura() {
    let theirs: Value =
        serde_json::from_str(&std::fs::read_to_string(fixture("obscura-v0.2.9-tools.json")).unwrap()).unwrap();
    let theirs = theirs["tools"].as_array().unwrap();
    assert_eq!((ALLOWED.len(), theirs.len()), (22, 38));
    for ours in ALLOWED.iter() {
        let one = theirs.iter().find(|one| one["name"] == *ours.name).unwrap();
        assert_eq!(one["inputSchema"], ours.schema, "{}", ours.name);
    }
}

async fn turn_error(process: &Process) -> String {
    process
        .turn()
        .await
        .err()
        .map(|trouble| trouble.why)
        .unwrap_or_default()
}

#[tokio::test]
async fn obscura_ends_when_nobody_needs_it_and_stays_off_when_it_keeps_stopping() {
    let place = Place::new(
        "rests",
        Limits {
            idle: Duration::from_millis(300),
            to_answer: Duration::from_secs(5),
            within: Duration::from_secs(3),
            ..Limits::default()
        },
    );
    let process = place.obscura.process.clone();
    place.behaves(&Value::Null);
    let count = || place.obscura.call("browser_count", args(&json!({"selector": "a"})));
    assert_eq!(process.is_running(), None);
    let (one, two) = tokio::join!(count(), count());
    assert!(one.is_good() && two.is_good());
    let first = process.is_running().expect("it runs");
    // It is used again before the time is over: the same one.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(count().await.is_good());
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(process.is_running(), Some(first));
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert_eq!(process.is_running(), None);
    // It got the names of places and no key, and heard that its input ended.
    let log = std::fs::read_to_string(place.desk.work.join("obscura.json.log")).unwrap();
    let begun: Value = serde_json::from_str(log.lines().next().unwrap()).unwrap();
    let env: Vec<&str> = begun["env"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(env.contains(&"PATH") || env.contains(&"Path"), "{env:?}");
    assert!(!env.iter().any(|name| name.starts_with("CARGO")), "{env:?}");
    assert!(log.contains("\"type\":\"eof\"") && !log.contains("browser_close"));

    // Three times it stops, and then it is left alone for a while.
    place.behaves(&json!({"tools": {"browser_count": "crash"}}));
    for _ in 0..3 {
        assert!(count().await.text.contains("Obscura stopped while it was doing"));
        assert_eq!(process.is_running(), None);
    }
    let said = count().await;
    let why = "Obscura stopped 3 times in 0 minutes, so JARVIS keeps it off for about 1 more minute; it was not \
               started again.";
    assert_eq!((said.how.word(), said.text.as_str()), ("failed", why));
    tokio::time::sleep(Duration::from_secs(3)).await;
    place.behaves(&Value::Null);
    assert!(count().await.is_good());
    process.stop().await;
}

#[tokio::test]
async fn what_goes_wrong_with_obscura_is_told() {
    let place = Place::new(
        "wrong",
        Limits {
            to_start: Duration::from_millis(400),
            to_answer: Duration::from_secs(5),
            crashes: 2,
            ..Limits::default()
        },
    );
    let process = place.obscura.process.clone();
    place.behaves(&json!({"noInit": true}));
    assert_eq!(
        turn_error(&process).await,
        "Obscura did not start within 0.4 s, so JARVIS stopped it."
    );
    assert_eq!(process.is_running(), None);
    // One that never starts is left alone for a while too.
    turn_error(&process).await;
    let why = turn_error(&process).await;
    assert!(
        why.starts_with("Obscura stopped 2 times") && why.ends_with("it was not started again."),
        "{why}"
    );

    let place = Place::new(
        "wrong-2",
        Limits {
            crashes: 1_000,
            ..Limits::default()
        },
    );
    let process = place.obscura.process.clone();
    // An answer that is none. Nobody knows what happened.
    place.behaves(&json!({"tools": {"browser_count": "badresult"}}));
    let said = place
        .obscura
        .call("browser_count", args(&json!({"selector": "a"})))
        .await;
    assert_eq!(said.how.word(), "unknown");
    assert!(
        said.text.contains("could not read Obscura's answer to browser_count"),
        "{}",
        said.text
    );
    // It gave up, and the page before is still there: that is not the page that was asked for.
    let open = async |url: &str| place.obscura.call("browser_navigate", args(&json!({"url": url}))).await;
    assert!(open("https://example.com/a").await.is_good());
    place.behaves(&json!({"tools": {"browser_navigate": "deadline-blank"}}));
    let said = open("https://example.com/b").await;
    assert_eq!(
        (said.how.word(), said.text.as_str()),
        (
            "failed",
            "The page did not open: Obscura gave up after 30 s, and it shows https://example.com/a."
        )
    );
    // It ended while nobody asked it anything: a new one is started.
    place.behaves(&Value::Null);
    let turn = process.turn().await.unwrap();
    drop(turn);
    let first = process.is_running().unwrap();
    end(first);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let said = place
        .obscura
        .call("browser_count", args(&json!({"selector": "a"})))
        .await;
    assert!(said.is_good(), "{}", said.text);
    assert_ne!(process.is_running(), Some(first));
    // Whoever has the turn cannot send what was not reviewed.
    let mut turn = process.turn().await.unwrap();
    for name in [
        "browser_evaluate",
        "browser_click",
        "web_search",
        "browser_teleport",
        "obscura_count",
    ] {
        let no = turn.call(name, &json!({}), None).await.unwrap_err();
        assert!(
            !no.is_unknown && no.why.contains("is not on JARVIS's Obscura allow-list"),
            "{}",
            no.why
        );
    }
    drop(turn);
    // One that does not go when its input ends is ended.
    place.behaves(&json!({"ignoreEof": true}));
    let last = process.is_running().unwrap();
    process.stop().await;
    assert!(process.is_running().is_none() && !runs(last));
    // A program that is not there, without the folder it was looked for in.
    let gone = Process::new(
        Ok(Program {
            file: "/home/ada/tools/obscura".into(),
            args: vec!["mcp".into()],
        }),
        quick(),
    );
    let why = turn_error(&gone).await;
    assert!(
        why.starts_with("Obscura could not start: ") && !why.contains("ada"),
        "{why}"
    );
    let not_set = Process::new(Program::of(&Settings::default()), quick());
    not_set.read_ahead().await;
    assert!(
        turn_error(&not_set)
            .await
            .starts_with("Obscura is not set up: set JARVIS_OBSCURA_PATH")
    );
}

/// Ends a program of this test.
fn end(process: u32) {
    let number = process.to_string();
    let (program, args) = if cfg!(windows) {
        ("taskkill", vec!["/F", "/PID", &number])
    } else {
        ("kill", vec!["-9", number.as_str()])
    };
    assert!(
        std::process::Command::new(program)
            .args(args)
            .status()
            .unwrap()
            .success()
    );
}

fn runs(process: u32) -> bool {
    if cfg!(windows) {
        let list = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {process}")])
            .output();
        return String::from_utf8_lossy(&list.unwrap().stdout).contains(&process.to_string());
    }
    Path::new(&format!("/proc/{process}/cmdline")).exists()
        && !std::fs::read(format!("/proc/{process}/cmdline"))
            .unwrap_or_default()
            .is_empty()
}

#[cfg(unix)]
#[tokio::test]
async fn an_agent_shows_the_owner_no_page_and_chrome_gets_no_key() {
    use std::os::unix::fs::PermissionsExt;
    let place = Place::new("agents", quick());
    let program = place.desk.work.join("chrome");
    std::fs::write(&program, "#!/bin/sh\nenv > \"$0.env\"\n").unwrap();
    std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
    let everyday = || Everyday::new(&Settings::of([("JARVIS_CHROME_PATH", program.to_str().unwrap())]));
    let env = place.desk.work.join("chrome.env");
    for (tool, given) in [
        ("site_search", json!({"site": "github", "query": "tea"})),
        ("youtube_search", json!({"query": "tea"})),
    ] {
        let said = place
            .does(&place.tool(tool, everyday()), &given, &who(&json!({"agent": true})))
            .await;
        let why = said["error"].as_str().unwrap();
        assert!(
            why.starts_with("Your everyday Chrome is the browser for this"),
            "{said}"
        );
        assert!(!env.exists() && place.sent() == json!([]));
    }
    // Only what JARVIS built itself, also when it is asked past the search.
    let no = everyday()
        .show("https://evil.example/", &hosts(YOUTUBE))
        .await
        .unwrap_err();
    assert!(
        no.starts_with("Not opened: evil.example is not one of the sites"),
        "{no}"
    );
    assert!(!env.exists());
    everyday().show("https://github.com/x", &hosts(YOUTUBE)).await.unwrap();
    let env = std::fs::read_to_string(env).unwrap();
    assert!(env.contains("PATH=") && !env.contains("CARGO_MANIFEST_DIR"), "{env}");
    // A settings file that is something else stays as it is.
    place.desk.put("data/models/model-selection.json", "[1]");
    let why = place.choice.save_usual(Which::Jarvis, "voice", "now").unwrap_err();
    assert!(why.ends_with("could not be read, so it was left as it is"), "{why}");
}

#[test]
fn a_folder_of_this_pc_is_not_told() {
    use jarvis_hands::obscura::process::without_folders;
    for (said, told) in [
        (
            r"spawn C:\Users\Ada Lovelace\Tools\obscura.exe ENOENT",
            "spawn obscura.exe ENOENT",
        ),
        (r"at \\nas\ada\x\obscura.exe: no", "at obscura.exe: no"),
        ("cannot read /home/ada/x/page.html, sir", "cannot read page.html, sir"),
        (
            "and/or https://a.example/b/c/d stay",
            "and/or https://a.example/b/c/d stay",
        ),
    ] {
        assert_eq!(without_folders(said).trim_end_matches(','), told);
    }
}
