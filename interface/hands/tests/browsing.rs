//! JARVIS in a real Chrome: the same steps as in tests/recordings/browsing.jsonl,
//! on the same pages. Without a Chrome on this PC there is nothing to test.

mod desk;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use desk::{Desk, args, recorded};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_guard::Who;
use jarvis_hands::browser::Browser;
use jarvis_hands::browser::choice::Choice;
use jarvis_hands::browser::line::{Port, Target};
use jarvis_hands::browser::tools::{BrowserTool, What};
use jarvis_tools::{Look, Tool};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

const WHERE: [&str; 6] = [
    "/opt/pw-browsers/chromium",
    "/usr/bin/google-chrome",
    "/usr/bin/google-chrome-stable",
    "/usr/bin/chromium",
    r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
];

fn a_chrome() -> Option<String> {
    let named = std::env::var("JARVIS_TEST_CHROME").ok();
    let mut places = named.into_iter().chain(WHERE.map(str::to_owned));
    let found = places.find(|place| Path::new(place).exists());
    if found.is_none() {
        println!("There is no Chrome on this PC: nothing was tested.");
    }
    found
}

/// The pages of the recording, on a port of this PC.
async fn site(pages: Value) -> String {
    let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", door.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut line, _)) = door.accept().await {
            let pages = pages.clone();
            tokio::spawn(async move {
                let mut asked = [0; 4096];
                let n = line.read(&mut asked).await.unwrap_or(0);
                let asked = String::from_utf8_lossy(&asked[..n]).into_owned();
                let path = asked.split(' ').nth(1).unwrap_or_default();
                let path = path.split('?').next().unwrap_or_default();
                let html = "text/html; charset=utf-8";
                let answer = |status: &str, kind: &str, more: &str, body: &str| {
                    let long = body.len();
                    format!(
                        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {long}\r\n{more}Connection: close\r\n\r\n{body}"
                    )
                };
                let answer = match (path, pages[path].as_str()) {
                    (_, Some(page)) if page.starts_with("=> ") => {
                        answer("302 Found", html, &format!("Location: {}\r\n", &page[3..]), "")
                    }
                    ("/report.txt", _) => {
                        let file = "Content-Disposition: attachment; filename=\"report.txt\"\r\n";
                        answer("200 OK", "text/plain", file, "quarterly numbers")
                    }
                    (_, Some(page)) => answer("200 OK", html, "", page),
                    _ => answer("404 Not Found", html, "", ""),
                };
                let _ = line.write_all(answer.as_bytes()).await;
            });
        }
    });
    base
}

struct Place {
    desk: Desk,
    browser: Arc<Browser>,
}

const TOOLS: [(&str, What); 15] = [
    ("browser_state", What::State),
    ("browser_read_page", What::ReadPage),
    ("browser_page_structure", What::Structure),
    ("get_browser_tabs", What::Tabs),
    ("is_tab_open", What::IsOpen),
    ("browser_navigate", What::Navigate),
    ("browser_tab", What::Tab),
    ("browser_click", What::Click),
    ("browser_type", What::Type),
    ("browser_select", What::Select),
    ("browser_scroll", What::Scroll),
    ("browser_screenshot", What::Screenshot),
    ("browser_download", What::Download),
    ("browser_upload", What::Upload),
    ("control_browser", What::Control),
];

impl Place {
    fn new(name: &str) -> Option<Self> {
        let chrome = a_chrome()?;
        let desk = Desk::new(name);
        let work = desk.work.to_str().unwrap().to_owned();
        let settings = Settings::of([
            ("JARVIS_CHROME_PATH", chrome.as_str()),
            ("JARVIS_CHROME_PROFILE", &format!("{work}/profile")),
            ("JARVIS_DOWNLOAD_DIR", &format!("{work}/downloads")),
        ]);
        let choice = Arc::new(Choice::new(&desk.data()));
        let mut browser = Browser::new(&settings, &desk.data(), &desk.work, choice);
        let more = [
            "--headless=new",
            "--no-sandbox",
            "--disable-gpu",
            "--no-proxy-server",
            // Names of the internet that lead to this PC.
            "--host-resolver-rules=MAP *.example 127.0.0.1",
            "--window-size=1000,800",
        ];
        browser.chrome.more = more.map(str::to_owned).to_vec();
        Some(Self {
            desk,
            browser: Arc::new(browser),
        })
    }

    fn tool(&self, name: &str) -> Arc<dyn Tool> {
        let what = TOOLS.iter().find(|(known, _)| *known == name).unwrap().1;
        Arc::new(BrowserTool {
            browser: self.browser.clone(),
            what,
        })
    }

    /// As the tool gets it when the guard let it through, for this asker.
    async fn does_for(&self, name: &str, given: &Value, who: &Who) -> String {
        let (tool, given) = (self.tool(name), args(given));
        let work = self
            .desk
            .let_through("data_tools", &given, who, &Stop::new())
            .await
            .unwrap();
        let said = tool
            .clone()
            .run(work)
            .await
            .unwrap_or_else(|why| format!("threw: {why}"));
        // The look afterwards tells what the action saw.
        let report: Value = serde_json::from_str(&said).unwrap_or_default();
        let look = tool.look(&given, &said).await;
        if report["check"].is_object() {
            let good = report["check"]["status"] == "verified";
            assert_eq!(matches!(look, Some(Ok(Look::Verified(_)))), good, "{name}: {said}");
        }
        said
    }

    async fn does(&self, name: &str, given: &Value) -> String {
        self.does_for(name, given, &Who::default()).await
    }

    async fn page(&self, ends: &str) -> Target {
        let at = self.browser.chrome.checked().await.unwrap();
        let pages = at.pages().await.unwrap();
        pages.into_iter().find(|page| page.url.ends_with(ends)).unwrap()
    }

    /// The test's own eyes in a page.
    async fn sees(&self, page: &str, script: &str) -> Value {
        let at = self.browser.chrome.checked().await.unwrap();
        let line = at.line_to(&self.page(page).await).await.unwrap();
        let given = json!({"expression": script, "returnByValue": true});
        let mut said = line
            .send("Runtime.evaluate", given, Duration::from_secs(3))
            .await
            .unwrap();
        said["result"]["value"].take()
    }
}

/// An answer as data, without what is different each time.
fn plain(desk: &Desk, site: &str, said: &str) -> Value {
    let work = desk.work.to_str().unwrap();
    let slashed = work.replace('\\', "/");
    let mut text = said
        .replace(&work.replace('\\', "\\\\"), "<work>")
        .replace(work, "<work>")
        .replace(&slashed, "<work>")
        .replace(site, "<site>")
        .replace(site.trim_start_matches("http://"), "<site>");
    // The folders of Windows as those of the recording, one sign after the other.
    let folder = jarvis_base::pattern::Pattern::fixed(r"(<work>(?:/[\w.<>() -]+)*)\\+", "g");
    for _ in 0..4 {
        text = folder.replace(&text, "$1/");
    }
    text = jarvis_base::pattern::Pattern::fixed(r"(<work>(?:/[\w.<>() -]+)*)//+", "g").replace(&text, "$1/");
    for (rule, with) in [
        (r"\b[0-9A-F]{32}\b", "<tab>"),
        (r#""ref": "e\d+""#, r#""ref": "<ref>""#),
        (r#""windowId": \d+"#, r#""windowId": 1"#),
        (r#""browser": "[^"]*""#, r#""browser": "<browser>""#),
        (r#""protocol": "[^"]*""#, r#""protocol": "1.3""#),
        (r"browser-[\dTZ-]+\.png", "browser-<when>.png"),
        (r"\d+ KB image", "n KB image"),
        (
            r"\d+ pixels from the top \(it was \d+\)",
            "n pixels from the top (it was n)",
        ),
        (r#""durationMs": \d+"#, r#""durationMs": 0"#),
        (r"\(\d+ updates?\)", "(n updates)"),
        // A page that could not load: Chrome shows the title before it for a moment, then the address.
        (r#""target": "127\.0\.0\.1(:1)?""#, r#""target": "Long""#),
    ] {
        text = jarvis_base::pattern::Pattern::fixed(rule, "g").replace(&text, with);
    }
    let begins = "<untrusted_context source=\"web-page\">\n";
    if let Some(framed) = text.strip_prefix(begins) {
        let framed = framed.strip_suffix("\n</untrusted_context>").unwrap();
        return json!({ "framed": serde_json::from_str::<Value>(framed).unwrap() });
    }
    let mut value = serde_json::from_str(&text).unwrap_or(Value::String(text));
    if value["permissionLevel"].is_number() {
        // The old brain told what it saw in a line of its own.
        value.as_object_mut().unwrap().remove("check");
    }
    value
}

fn the_same(was: &Value) -> Value {
    let text = match was {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    // A password that a form put into an address is not told any more.
    let text = text.replace("pw=hunter2", "pw=[hidden]");
    let begins = "<untrusted_context source=\"web-page\">\n";
    match text.strip_prefix(begins) {
        Some(framed) => {
            let framed = framed.strip_suffix("\n</untrusted_context>").unwrap();
            json!({ "framed": serde_json::from_str::<Value>(framed).unwrap() })
        }
        None => serde_json::from_str(&text).unwrap_or(Value::String(text)),
    }
}

/// The name of an element in the last look: `{"list": "buttons", "text": "Send"}`.
fn name_of(built: &Value, wanted: &Value) -> String {
    let list = wanted["list"].as_str().unwrap();
    let mut all: Vec<&Value> = built[list].as_array().unwrap().iter().collect();
    if list == "fields" {
        let forms = built["forms"].as_array().unwrap().iter();
        all.extend(forms.flat_map(|form| form["fields"].as_array().unwrap()));
    }
    let is_it = |one: &&&Value| {
        ["text", "label", "caption"]
            .iter()
            .any(|part| one[part] == wanted["text"])
    };
    all.iter()
        .find(is_it)
        .map_or("none", |one| one["ref"].as_str().unwrap())
        .to_owned()
}

/// Chrome says yes first, and closes the tab then.
async fn closed(at: &Port, tab: &str) {
    at.close(tab).await.unwrap();
    while at.page(tab).await.unwrap().is_some() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn chrome_is_worked_with_as_before() {
    let Some(place) = Place::new("browsing") else { return };
    let mut steps = recorded("browsing.jsonl").into_iter();
    let site = site(steps.next().unwrap()["out"].clone()).await;
    place.desk.put("cv.txt", "my cv");
    place.desk.put(".env", "KEY=1");
    // Chrome begins with an empty tab. The recording began with the shop.
    let at = place.browser.chrome.ensure().await.unwrap();
    let blank = at.pages().await.unwrap().remove(0);
    place.browser.new_tab(&format!("{site}/app")).await.unwrap();
    closed(&at, &blank.id).await;

    let (mut built, mut seen, mut wrong) = (Value::Null, 0, Vec::new());
    for step in steps {
        seen += 1;
        let input = &step["in"];
        // Chrome's list of tabs names a new page by its address until it has read the title.
        for _ in 0..10 {
            let named = |page: &Target| !page.title.starts_with(site.trim_start_matches("http://"));
            if at.pages().await.unwrap().iter().all(named) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let got = if let Some(tool) = input["tool"].as_str() {
            let mut given: Value =
                serde_json::from_str(&input["args"].to_string().replace("<site>", &site)).unwrap_or_default();
            given = place.desk.here(&given);
            if given["ref"].is_object() {
                given["ref"] = name_of(&built, &given["ref"]).into();
            }
            plain(&place.desk, &site, &place.does(tool, &given).await)
        } else if let Some(tab) = input["look"].as_str() {
            let given = if tab.is_empty() {
                json!({})
            } else {
                json!({ "tab": tab })
            };
            let said = place.does("browser_page_structure", &given).await;
            built = serde_json::from_str(said.split_once('\n').unwrap().1.rsplit_once('\n').unwrap().0).unwrap();
            plain(&place.desk, &site, &said)
        } else if let Some(file) = input["file"].as_str() {
            json!(std::fs::read_to_string(place.desk.work.join("downloads").join(file)).ok())
        } else if input["page"] == "close" {
            // Nobody answers a dialog of this Chrome.
            let path = input["js"].as_str().unwrap();
            let asks = place.page(path).await;
            at.open(&format!("{site}{path}")).await.unwrap();
            at.close(&asks.id).await.unwrap();
            tokio::time::sleep(Duration::from_millis(800)).await;
            Value::Null
        } else {
            place
                .sees(input["page"].as_str().unwrap(), input["js"].as_str().unwrap())
                .await
        };
        let was = the_same(&step["out"]);
        if got != was {
            wrong.push(format!("{input}\n  was {was}\n  now {got}"));
        }
    }
    place
        .browser
        .chrome
        .close(&place.browser.chrome.running().await.unwrap().unwrap())
        .await
        .unwrap();
    assert!(wrong.is_empty(), "{} of {seen}:\n{}", wrong.len(), wrong.join("\n"));
    assert_eq!(seen, 100);
}

fn asks(words: &str) -> Who {
    Who {
        request: Some(words.into()),
        ..Who::default()
    }
}

#[tokio::test]
async fn jarvis_uses_only_its_own_chrome_and_says_so() {
    let Some(place) = Place::new("own-chrome") else { return };
    let site = site(json!({"/youtube": "<title>GitHub</title>", "/a": "<title>One</title>"})).await;
    // Nothing runs: said, and nothing is started for looking.
    let said = place.does("get_browser_tabs", &json!({})).await;
    let said: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(
        said["spoken"],
        "My Chrome is not running, sir, so I can't see its tabs."
    );
    assert!(said["error"].as_str().unwrap().contains("so its tabs cannot be read"));
    let said = place.does("browser_navigate", &json!({"action": "reload"})).await;
    assert!(said.contains("so no tab was changed"), "{said}");
    let said = place.does("control_browser", &json!({"action": "close_browser"})).await;
    assert!(said.contains("JARVIS never closes your own Chrome."));
    assert!(place.browser.chrome.running().await.unwrap().is_none() && !place.browser.chrome.profile.exists());

    // The everyday Chrome is the one for a request that names none, and JARVIS cannot act there.
    let given = json!({"action": "new", "url": format!("{site}/a")});
    let said = place.does_for("browser_tab", &given, &asks("open the page")).await;
    assert!(
        said.contains("Your everyday Chrome is the browser for this, sir"),
        "{said}"
    );
    let said = place
        .does_for(
            "is_tab_open",
            &json!({"tabNameOrUrl": "x"}),
            &asks("is x open in obscura"),
        )
        .await;
    assert!(
        said.contains("\"spoken\":\"Obscura is the browser for this, sir"),
        "{said}"
    );
    assert!(!place.browser.chrome.profile.exists());

    // Two at once start one Chrome.
    let first = asks("open the page in JARVIS Chrome");
    let again = json!({"action": "new", "url": format!("{site}/youtube")});
    let (one, two) = tokio::join!(
        place.does_for("browser_tab", &given, &first),
        place.does_for("browser_tab", &again, &first)
    );
    assert!(
        one.contains("a new tab shows") && two.contains("a new tab shows"),
        "{one} {two}"
    );
    let running = place.browser.chrome.running().await.unwrap().unwrap();
    // It goes on in the browser of the task, and the saved one comes after that.
    place
        .browser
        .choice
        .goes_on_in(Some(jarvis_core::words::browser::Browser::Jarvis));
    let said = place
        .does_for("is_tab_open", &json!({"tabNameOrUrl": "github"}), &asks("is it open"))
        .await;
    assert_eq!(said, "true");
    place.browser.choice.goes_on_in(None);
    place.desk.put(
        "data/models/model-selection.json",
        r#"{"browser": {"default": "jarvis"}, "selections": {}}"#,
    );
    let said = place
        .does_for("is_tab_open", &json!({"tabNameOrUrl": "github"}), &asks("is it open"))
        .await;
    assert_eq!(said, "true");

    // A sensitive tab is asked about, and a no closes nothing. "youtube" stands only in its address.
    let asked = || std::mem::take(&mut *place.desk.owner.asked.lock().unwrap());
    asked();
    *place.desk.owner.yes.lock().unwrap() = false;
    let close = json!({"action": "close", "tab": "youtube"});
    let said = place.does("browser_tab", &close).await;
    assert!(said.contains("Action cancelled by user."), "{said}");
    let shown = asked().join("\n");
    assert!(shown.contains("Close sensitive tab: \"GitHub\""), "{shown}");
    // The whole Chrome only after a yes, with what is open in it.
    let said = place.does("control_browser", &json!({"action": "close_browser"})).await;
    assert!(said.contains("was not closed: not approved."), "{said}");
    assert!(asked().join("\n").contains("3 tabs"));
    assert!(place.browser.chrome.running().await.unwrap().is_some());
    *place.desk.owner.yes.lock().unwrap() = true;
    let said = place.does("browser_tab", &close).await;
    assert!(said.contains("the tab is gone"), "{said}");
    let said = place.does("control_browser", &json!({"action": "close_browser"})).await;
    assert!(said.contains("Closed JARVIS's Chrome (2 tabs"), "{said}");
    assert!(place.browser.chrome.running().await.unwrap().is_none());
    // Its port was left in the profile, and does not count.
    assert!(place.browser.chrome.close(&running).await.unwrap());
}

#[tokio::test]
async fn the_last_tab_leaves_an_empty_one_and_chrome_goes_on() {
    let Some(place) = Place::new("last-tab") else { return };
    let site = site(json!({"/a": "<title>One</title>", "/b": "<title>Two</title>"})).await;
    place.browser.new_tab(&format!("{site}/a")).await.unwrap();
    let at = place.browser.chrome.checked().await.unwrap();
    closed(&at, &place.page("blank").await.id).await;
    place.browser.new_tab(&format!("{site}/b")).await.unwrap();
    // Both at once: neither may be the one that ends Chrome.
    let (one, two) = (
        json!({"action": "close", "tab": "One"}),
        json!({"action": "close", "tab": "Two"}),
    );
    let (one, two) = tokio::join!(place.does("browser_tab", &one), place.does("browser_tab", &two));
    assert!(
        one.contains("the tab is gone") && two.contains("the tab is gone"),
        "{one} {two}"
    );
    let pages = at.pages().await.unwrap();
    assert_eq!((pages.len(), pages[0].url.as_str()), (1, "about:blank"));
    let chrome = place.browser.chrome.running().await.unwrap().unwrap();
    assert!(place.browser.chrome.close(&chrome).await.unwrap());
}

#[tokio::test]
async fn a_page_that_sends_jarvis_home_is_left() {
    let Some(place) = Place::new("sent-home") else { return };
    let target = site(json!({"/router": "<title>Router</title>", "/other": "<title>Other</title>"})).await;
    let port = target.rsplit(':').next().unwrap();
    let shop =
        site(json!({"/home": format!("=> {target}/router"), "/on": format!("=> http://b.example:{port}/other")})).await;
    let shop = shop.replace("127.0.0.1", "a.example");
    let said = place
        .does(
            "browser_navigate",
            &json!({"action": "go", "url": format!("{shop}/home")}),
        )
        .await;
    let said: Value = serde_json::from_str(&said).unwrap();
    let evidence = said["check"]["evidence"].as_str().unwrap_or_else(|| panic!("{said}"));
    assert!(
        evidence.starts_with("the site sent the tab on to a local network address"),
        "{evidence}"
    );
    assert_eq!(
        (&said["check"]["status"], &said["page"]["url"]),
        (&json!("failed"), &json!("about:blank"))
    );
    let at = place.browser.chrome.checked().await.unwrap();
    assert_eq!(at.pages().await.unwrap()[0].url, "about:blank");
    // To another place of the internet it is followed, and said.
    let said = place
        .does(
            "browser_navigate",
            &json!({"action": "go", "url": format!("{shop}/on")}),
        )
        .await;
    assert!(said.contains("(the site sent it on to another address)"), "{said}");
    // A server that is not there.
    let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gone = format!("http://gone.example:{}/", closes(door).await);
    let said = place
        .does("browser_navigate", &json!({"action": "go", "url": gone}))
        .await;
    assert!(said.contains("net::ERR_CONNECTION_REFUSED"), "{said}");
    let said = place.does("browser_tab", &json!({"action": "new", "url": gone})).await;
    assert!(said.contains("(the tab shows an error page)"), "{said}");
    // What a diagnosis hears of it.
    let tabs = jarvis_hands::diagnose::Tabs::open(&*place.browser).await.unwrap();
    assert!(
        tabs.iter()
            .any(|tab| tab.error.as_deref() == Some("ERR_CONNECTION_REFUSED")),
        "{tabs:?}"
    );
    let chrome = place.browser.chrome.running().await.unwrap().unwrap();
    assert!(place.browser.chrome.close(&chrome).await.unwrap());
}

/// The port of a server that ends. A program that another test starts just now can hold it for a moment.
async fn closes(door: tokio::net::TcpListener) -> u16 {
    let port = door.local_addr().unwrap().port();
    drop(door);
    while jarvis_hands::ports::is_open(port).await {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    port
}

/// Settings with this one changed, and a Chrome that is not there.
fn chrome_with(desk: &Desk, name: &str, value: &str) -> Browser {
    let profile = desk.work.join("profile");
    let settings = Settings::of([
        ("JARVIS_CHROME_PATH", "/nowhere/chrome"),
        ("JARVIS_CHROME_PROFILE", profile.to_str().unwrap()),
        (name, value),
    ]);
    Browser::new(&settings, &desk.data(), &desk.work, Arc::new(Choice::new(&desk.data())))
}

#[tokio::test]
async fn why_there_is_no_chrome_is_told() {
    let desk = Desk::new("no-chrome");
    let why = |browser: Browser| async move { browser.chrome.ensure().await.unwrap_err().to_string() };
    let said = why(chrome_with(&desk, "X", "")).await;
    assert!(said.starts_with("Chrome was not found on this PC."), "{said}");
    let said = why(chrome_with(&desk, "JARVIS_CHROME_AUTOSTART", "off")).await;
    assert!(
        said.contains("JARVIS_CHROME_AUTOSTART is off, so JARVIS does not start it"),
        "{said}"
    );
    // A program that ends at once, with a port of an old run in the profile.
    desk.put("profile/DevToolsActivePort", "1\n/devtools/browser/old");
    let this = std::env::current_exe().unwrap();
    let mut browser = chrome_with(&desk, "JARVIS_CHROME_PATH", this.to_str().unwrap());
    assert!(browser.chrome.running().await.unwrap().is_none());
    browser.chrome.more = vec!["--help".into()];
    let said = why(browser).await;
    assert!(said.contains("without opening its debugging port"), "{said}");

    // It gets none of JARVIS's keys.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let program = desk.work.join("chrome.sh");
        desk.put("chrome.sh", "#!/bin/sh\nenv > \"$0.env\"\nexit 3\n");
        std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
        let mut said = "Text file busy".to_owned();
        // Another test that starts a program at this moment can still hold the new file.
        while said.contains("Text file busy") {
            said = why(chrome_with(&desk, "JARVIS_CHROME_PATH", program.to_str().unwrap())).await;
        }
        assert!(said.starts_with("Chrome exited with code 3 without opening"), "{said}");
        // Cargo gives the test something that is not on the list of a program's settings.
        let env = std::fs::read_to_string(desk.work.join("chrome.sh.env")).unwrap();
        assert!(env.contains("PATH=") && !env.contains("CARGO_MANIFEST_DIR"), "{env}");
    }

    // One that takes the question and says nothing is busy, and not gone: no other one is started.
    let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = door.local_addr().unwrap().port().to_string();
    let busy = chrome_with(&desk, "JARVIS_CDP_PORT", &port);
    let said = busy.chrome.ensure().await.unwrap_err().to_string();
    assert_eq!(said, "Chrome did not answer within 2 s (it may be busy).");
    closes(door).await;
    let said = busy.chrome.ensure().await.unwrap_err().to_string();
    assert!(
        said.starts_with(&format!("Nothing answers on Chrome's debugging port {port}.")),
        "{said}"
    );
}

/// Something that says it is a Chrome, with these answers.
async fn like_chrome(answers: impl Fn(u16, &str) -> Value + Clone + Send + 'static) -> u16 {
    let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = door.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut line, _)) = door.accept().await {
            let mut asked = [0; 4096];
            let n = line.read(&mut asked).await.unwrap_or(0);
            let asked = String::from_utf8_lossy(&asked[..n]).into_owned();
            let body = answers(port, asked.split(' ').nth(1).unwrap_or_default()).to_string();
            let long = body.len();
            let answer = format!("HTTP/1.1 200 OK\r\nContent-Length: {long}\r\nConnection: close\r\n\r\n{body}");
            let _ = line.write_all(answer.as_bytes()).await;
        }
    });
    port
}

#[tokio::test]
async fn another_browser_on_its_port_is_left_alone() {
    let desk = Desk::new("not-chrome");
    let port = like_chrome(|port, _| {
        json!({"Browser": "Edge", "webSocketDebuggerUrl": format!("ws://127.0.0.1:{port}/devtools/browser/theirs")})
    })
    .await;
    // JARVIS's Chrome had this port, and ended.
    let browser = chrome_with(&desk, "X", "");
    desk.put("profile/DevToolsActivePort", &format!("{port}\n/devtools/browser/ours"));
    assert!(browser.chrome.running().await.unwrap().is_none());
    assert!(browser.chrome.checked().await.is_err());
    desk.put(
        "profile/DevToolsActivePort",
        &format!("{port}\n/devtools/browser/theirs"),
    );
    let theirs = browser.chrome.running().await.unwrap().unwrap();
    // The same port, and another run by the time it is closed.
    let runs = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let port = like_chrome(move |port, _| {
        let run = runs.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        json!({"webSocketDebuggerUrl": format!("ws://127.0.0.1:{port}/devtools/browser/{run}")})
    })
    .await;
    assert_ne!(port, theirs.at.port);
    desk.put("profile/DevToolsActivePort", &format!("{port}\n/devtools/browser/0"));
    let ours = browser.chrome.running().await.unwrap().unwrap();
    let said = browser.chrome.close(&ours).await.unwrap_err().to_string();
    assert!(
        said.ends_with("now answers for another browser, which was not closed."),
        "{said}"
    );
}

#[tokio::test]
async fn a_line_goes_only_to_this_pc() {
    for (address, host) in [
        ("ws://evil.example:PORT/devtools/page/1", "evil.example"),
        ("ws://127.0.0.1:1/devtools/page/1", "127.0.0.1"),
        ("http://127.0.0.1:PORT/devtools/page/1", "127.0.0.1"),
        ("ws://127.0.0.1:PORT/other/page/1", "127.0.0.1"),
    ] {
        let port = like_chrome(move |port, _| {
            let line = address.replace("PORT", &port.to_string());
            json!([{"id": "1", "type": "page", "url": "https://a.example/", "webSocketDebuggerUrl": line}])
        })
        .await;
        let at = Port {
            port,
            not_there: String::new(),
        };
        let page = at.pages().await.unwrap().remove(0);
        let why = at.line_to(&page).await.err().unwrap().to_string();
        assert_eq!(
            why,
            format!("Refused a DevTools address that is not this PC's ({host}).")
        );
    }
}
