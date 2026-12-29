//! JARVIS's hands on a PC that is made up here: windows, apps, programs, the
//! keyboard, the mouse and files, held against tests/recordings/steering.jsonl.
//! The PC does nothing; it keeps what it was told.

mod desk;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use desk::{Desk, args, recorded};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_guard::Who;
use jarvis_guard::question::Undo;
use jarvis_guard::risk::{PageElement, Seen, WindowElement};
use jarvis_hands::browser::Browser;
use jarvis_hands::browser::choice::Choice;
use jarvis_hands::browser::everyday::Everyday;
use jarvis_hands::eyes::online::Online;
use jarvis_hands::eyes::{Camera, Ended, Eyes, LookTool, Word};
use jarvis_hands::looks::ThisPc;
use jarvis_hands::steer::app::ControlApp;
use jarvis_hands::steer::apps::{self, By, Plan};
use jarvis_hands::steer::elements::{UiAction, UiElements, WindowRefs};
use jarvis_hands::steer::file::ControlFile;
use jarvis_hands::steer::input::{ControlKeyboard, ControlMouse};
use jarvis_hands::steer::open::OpenApp;
use jarvis_hands::steer::picture::{Clipboard, Screenshot};
use jarvis_hands::steer::process::ControlProcess;
use jarvis_hands::steer::system::ControlSystem;
use jarvis_hands::steer::window::ControlWindow;
use jarvis_hands::steer::{Desktop, Hand, Start};
use jarvis_models::talk::Later;
use jarvis_models::usage::Usage;
use jarvis_pc::desk::{Act, State, Window, handle, name};
use jarvis_pc::elements::{Did, Element, Inside, Known};
use jarvis_pc::input::Key;
use jarvis_pc::picture::Of;
use jarvis_pc::programs::Program;
use jarvis_pc::{NotRead, Read};
use jarvis_tools::{Look, Tool, Work};
use serde_json::{Value, json};

/// How the made-up PC is.
#[derive(Clone, Default)]
struct Is {
    /// The one in front is the first, or this one.
    front: usize,
    windows: Vec<Window>,
    /// Windows says nothing about its windows.
    silent: bool,
    /// "not read", "refused", "stays", "does not start"
    programs: String,
    running: Vec<Program>,
    /// What was closed stays, or is only hidden.
    stays: bool,
    hides: bool,
    state: State,
    launcher: Option<Result<Option<i32>, String>>,
    copied: Option<String>,
    inside: Inside,
    did: Did,
    picture: Vec<u8>,
}

#[derive(Default)]
struct Made {
    is: Mutex<Is>,
    told: Mutex<Vec<String>>,
}

fn refused<T>(why: &str) -> Read<T> {
    Err(NotRead::Refused(why.into()))
}

impl Made {
    fn hears(&self, what: impl Into<String>) {
        self.told.lock().unwrap().push(what.into());
    }
    fn is(&self) -> Is {
        self.is.lock().unwrap().clone()
    }
    fn set(&self, change: impl FnOnce(&mut Is)) {
        change(&mut self.is.lock().unwrap());
    }
    fn heard(&self) -> Vec<String> {
        std::mem::take(&mut self.told.lock().unwrap())
    }
}

impl Desktop for Made {
    fn windows(&self) -> Read<Vec<Window>> {
        let is = self.is();
        if is.silent {
            refused("Windows did not answer")
        } else {
            Ok(is.windows)
        }
    }
    fn in_front(&self) -> Read<Option<Window>> {
        let is = self.is();
        if is.silent {
            refused("Windows did not answer")
        } else {
            Ok(is.windows.get(is.front).cloned())
        }
    }
    fn state(&self, one: u64) -> Read<State> {
        let is = self.is();
        if is.silent {
            return refused("Windows did not answer");
        }
        let exists = is.windows.iter().any(|window| window.handle == one);
        Ok(State {
            exists,
            visible: exists && !is.hides,
            ..is.state
        })
    }
    fn act(&self, one: u64, act: Act) -> Read<()> {
        self.hears(match act {
            Act::Focus => format!("focus {}", name(one)),
            Act::Close => format!("close {}", name(one)),
            Act::Minimize => format!("minimize {}", name(one)),
            Act::Maximize => format!("maximize {}", name(one)),
            Act::Move { x, y } => format!("move {} to {x}, {y}", name(one)),
            Act::Size { width, height } => format!("size {} {width} x {height}", name(one)),
        });
        self.set(|is| {
            if act == Act::Close && !is.stays && !is.hides {
                is.windows.retain(|window| window.handle != one);
            }
        });
        Ok(())
    }
    fn programs(&self) -> Read<Vec<Program>> {
        let is = self.is();
        if is.programs == "not read" {
            refused("no answer")
        } else {
            Ok(is.running)
        }
    }
    fn end(&self, process: u32, name: &str) -> Read<bool> {
        self.hears(format!("end {process}"));
        assert!(
            self.is()
                .running
                .iter()
                .any(|one| one.process == process && one.name == name)
        );
        match self.is().programs.as_str() {
            "refused" => refused("Access is denied"),
            "stays" => Ok(false),
            _ => {
                self.set(|is| is.running.retain(|one| one.process != process));
                Ok(true)
            }
        }
    }
    fn service(&self, name: &str, run: bool) -> Read<()> {
        self.hears(format!("service {name} {run}"));
        if name == "locked" {
            refused("Access is denied")
        } else {
            Ok(())
        }
    }
    fn hand(&self, hand: &Hand) -> Read<()> {
        if *hand == Hand::Go(9_999, 0) {
            return refused("There is no place 9999, 0 on a screen.");
        }
        self.hears(format!("{hand:?}"));
        Ok(())
    }
    fn sign(&self, sign: char) -> Option<Vec<Key>> {
        (sign == '?').then(|| vec![Key(0x10), Key(0xBF)])
    }
    fn copied(&self) -> Read<Option<String>> {
        Ok(self.is().copied)
    }
    fn copy(&self, text: &str) -> Read<()> {
        self.set(|is| {
            if !is.stays {
                is.copied = Some(text.replace('\n', "\r\n"));
            }
        });
        Ok(())
    }
    fn picture(&self, of: Of, file: &Path) -> Read<(u32, u32)> {
        self.hears(format!("{of:?}"));
        std::fs::write(file, self.is().picture)?;
        Ok((800, 600))
    }
    fn inside(&self, window: Option<u64>) -> Read<Inside> {
        self.hears(format!("inside {window:?}"));
        Ok(self.is().inside)
    }
    fn touch(&self, known: &Known, act: &jarvis_pc::elements::Act) -> Read<Did> {
        self.hears(format!("{} {}: {act:?}", known.kind, known.id));
        Ok(self.is().did)
    }
    fn start<'a>(&'a self, what: Start<'a>) -> Later<'a, Result<Option<i32>, String>> {
        self.hears(match what {
            Start::Open(what) => format!("open {what}"),
            Start::Program(name) => format!("start {name}"),
        });
        let launcher = self.is().launcher.unwrap_or(Ok(Some(0)));
        Box::pin(async move { launcher })
    }
}

/// JARVIS in front of it.
struct Place {
    desk: Desk,
    pc: Arc<Made>,
    refs: Arc<WindowRefs>,
    choice: Arc<Choice>,
}

impl Place {
    fn new(name: &str) -> Self {
        Self::with(name, "ask")
    }

    fn with(name: &str, policy: &str) -> Self {
        let desk = Desk::with(name, Settings::of([("JARVIS_LEVEL2_POLICY", policy)]));
        std::fs::create_dir_all(desk.work.join("home")).unwrap();
        let choice = Arc::new(Choice::new(&desk.data()));
        Self {
            desk,
            pc: Arc::default(),
            refs: Arc::default(),
            choice,
        }
    }

    /// `chrome`: what stands in for the owner's.
    fn tool(&self, name: &str, chrome: &str) -> Arc<dyn Tool> {
        let desktop: Arc<dyn Desktop> = self.pc.clone();
        let settings = Settings::of([("JARVIS_CHROME_PATH", chrome), ("JARVIS_CHROME_AUTOSTART", "off")]);
        let browser = Browser::new(&settings, &self.desk.data(), &self.desk.work, self.choice.clone());
        let browser = Arc::new(browser);
        let refs = self.refs.clone();
        match name {
            "control_app" => Arc::new(ControlApp { desktop, browser }),
            "control_window" => Arc::new(ControlWindow(desktop)),
            "control_keyboard" => Arc::new(ControlKeyboard(desktop)),
            "control_mouse" => Arc::new(ControlMouse(desktop)),
            "control_process" => Arc::new(ControlProcess(desktop)),
            "control_system" => Arc::new(ControlSystem {
                desktop,
                pc: Arc::new(ThisPc),
            }),
            "control_file" => Arc::new(ControlFile),
            "open_app" => Arc::new(OpenApp {
                desktop,
                browser,
                everyday: Arc::new(Everyday::new(&settings)),
            }),
            "ui_elements" => Arc::new(UiElements { desktop, refs }),
            "ui_action" => Arc::new(UiAction { desktop, refs }),
            "screenshot" => Arc::new(Screenshot {
                desktop,
                folder: self.desk.data().join("screenshots"),
            }),
            "clipboard" => Arc::new(Clipboard(desktop)),
            other => panic!("no tool {other}"),
        }
    }

    /// The call as it reaches the tool when nobody was asked before: its own questions are seen too.
    async fn past_the_guard(&self, tool: &str, given: &Value, who: &Who) -> Value {
        let (given, stop) = (args(given), Stop::new());
        let work = self.desk.let_through("data_tools", &given, who, &stop).await;
        did(&self.tool(tool, "/nowhere"), work.unwrap()).await
    }

    async fn does(&self, tool: &str, given: Value) -> Value {
        let who = Who::default();
        let got = self.past_the_guard(tool, &given, &who).await;
        got.as_str()
            .map_or(got.clone(), |text| serde_json::from_str(text).unwrap())
    }

    async fn looks(&self, tool: &str, given: Value, output: &Value) -> Look {
        let tool = self.tool(tool, "/nowhere");
        tool.look(&args(&given), &output.to_string()).await.unwrap().unwrap()
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.desk.owner.asked.lock().unwrap())
    }

    fn says(&self, yes: bool) {
        *self.desk.owner.yes.lock().unwrap() = yes;
    }
}

async fn did(tool: &Arc<dyn Tool>, work: Work) -> Value {
    match tool.clone().run(work).await {
        Ok(text) => json!(text),
        Err(why) => json!({ "threw": why }),
    }
}

/// The desktops of the recording, by name.
fn windows(name: &str) -> Vec<Window> {
    let all = recorded("steering.jsonl").into_iter();
    let Some(one) = all.into_iter().find(|case| case["in"] == json!({ "desk": name })) else {
        return Vec::new();
    };
    let of = |one: &Value| Window {
        process: one["pid"].as_u64().unwrap() as u32,
        program: one["name"].as_str().unwrap().into(),
        title: one["windowTitle"].as_str().unwrap().into(),
        handle: one["hwnd"].as_str().and_then(handle).unwrap_or(0),
    };
    one["out"].as_array().unwrap().iter().map(of).collect()
}

fn running() -> Vec<Program> {
    let names = [
        "notepad",
        "notepad++",
        "chrome",
        "lsass",
        "svchost",
        "Code",
        "Antigravity",
        "MsMpEng",
    ];
    let of = |(process, name): (u32, &&str)| Program {
        name: (*name).into(),
        process,
        worked: 1.5,
        memory: 4096,
    };
    (101..).zip(&names).map(of).collect()
}

#[test]
fn a_name_means_the_same_windows_as_before() {
    let mut seen = 0;
    for case in recorded("steering.jsonl") {
        let (input, was) = (&case["in"], &case["out"]);
        let Some(on) = input["on"].as_str() else { continue };
        seen += 1;
        let all = windows(on);
        let handles = |all: &[Window]| -> Value {
            let shown = |one: &Window| {
                if one.handle == 0 {
                    Value::Null
                } else {
                    json!(one.name())
                }
            };
            all.iter().map(shown).collect()
        };
        let target = input["name"].as_str().unwrap();
        let (by, found) = apps::matching(target, &all);
        let by = match by {
            By::Program => "program",
            By::Partial => "partial",
            By::Title => "title",
            By::Nothing => "none",
        };
        let plan = match apps::to_close(target, &all) {
            Plan::Nothing => json!({"kind": "none"}),
            Plan::Browser(name) => json!({"kind": "browser", "browser": name}),
            Plan::Page(name) => json!({"kind": "browser-page", "browser": name}),
            Plan::Close { windows, exact } => {
                json!({"kind": "close", "windows": handles(&windows), "exact": exact})
            }
        };
        assert_eq!(
            json!({"by": by, "windows": handles(&found), "plan": plan}),
            *was,
            "{input}"
        );
    }
    assert_eq!(seen, 180);
    // A program that is known by a part of its name, beside another one that has it too.
    let one = |program: &str| Window {
        process: 1,
        program: program.into(),
        title: "Sums".into(),
        handle: 1,
    };
    let all = [one("CalculatorOne"), one("CalculatorTwo")];
    assert_eq!(apps::matching("calc", &all).0, By::Title);
    assert_eq!(apps::matching("ator", &all).0, By::Nothing);
}

/// What the old scripts were told, in the words of the PC made up here.
fn as_told(line: &str) -> String {
    let word = |name: &str| {
        line.split(&format!("-{name} "))
            .nth(1)
            .map(|rest| rest.split(' ').next().unwrap())
    };
    match word("ActionType") {
        Some(act) => format!("{act} {}", name(handle(word("Hwnd").unwrap()).unwrap())),
        None if word("Action") == Some("press-key") => format!("{:?}", Hand::Press(vec![Key(0x5B), Key(0x41)])),
        None => line.to_owned(),
    }
}

/// What is another thing now, and on purpose. Everything else must be the same.
fn on_purpose(input: &Value, was: &mut Value) {
    let given = &input["args"];
    let (action, target) = (
        given["action"].as_str().unwrap(),
        given["target"].as_str().unwrap_or(""),
    );
    if let Some(message) = was["got"]["message"].as_str().filter(|text| text.starts_with("done: ")) {
        let did = match action {
            "focus" => "Focused",
            "minimize" => "Minimized",
            "maximize" => "Maximized",
            "move" => "Moved",
            "resize" => "Resized",
            _ => "Closed",
        };
        let told = as_told(message);
        was["got"]["message"] = json!(format!("{did} window {}", told.split(' ').nth(1).unwrap()));
    }
    match (input["tool"].as_str().unwrap(), action) {
        // The size stays when a window is moved, and the place when it is resized.
        ("control_window", "move") => was["told"] = json!(["move 0x1A to 5, -6"]),
        ("control_window", "resize") => was["told"] = json!(["size 0x1A 640 x 600"]),
        // A window of an unknown program may be a browser, also when it was named by its title.
        ("control_window", "close") if target == "Something" => {
            was["asked"] =
                json!(["Close Unknown Window: Close the window \"Something\" (its program could not be read)"]);
        }
        // Once, and not again when the start fails.
        ("control_app", "restart") if target == "notepad" => {
            was["told"] = json!(["close 0x1A", "open notepad.exe"]);
            was["got"]["error"] = json!("Failed to open \"notepad\": nothing is started in a recording");
        }
        ("control_process", _) if input["programs"] == "stays" => {
            was["got"]["error"] = json!("notepad (PID: 101) is still running after it was ended.");
        }
        ("control_system", "restart_jarvis") => {
            was["got"]["error"] = json!("JARVIS cannot start itself again yet. Close it and start it again, sir.");
            was["asked"] = json!([]);
        }
        ("control_file", _) => {
            let path = given["path"].as_str().unwrap();
            let error = was["got"]["error"].as_str().unwrap_or_default().to_owned();
            if error.contains("ENOENT") && action != "read" || action == "delete_folder" && path.ends_with("none") {
                // Nobody is asked about what is not there, and it is not "deleted".
                was["got"]["success"] = json!(false);
                was["got"]["message"] = json!("");
                was["got"]["error"] = json!(format!("{path} does not exist."));
                was["asked"] = json!([]);
            } else if error.contains("EISDIR") {
                was["got"]["error"] = json!("Error reading file: it is a folder");
            }
        }
        _ => {}
    }
}

#[tokio::test(start_paused = true)]
async fn the_hands_do_the_same_as_before() {
    let place = Place::new("steering");
    std::fs::create_dir_all(place.desk.work.join("box")).unwrap();
    let mut seen = 0;
    for case in recorded("steering.jsonl") {
        let (input, mut was) = (&case["in"], case["out"].clone());
        let Some(tool) = input["tool"].as_str() else { continue };
        // Windows gives every window a handle.
        if input["args"]["target"] == "paint" && input["desk"] == "shell" {
            continue;
        }
        seen += 1;
        place.pc.set(|is| {
            *is = Is {
                front: input["front"].as_u64().unwrap_or(0) as usize,
                windows: windows(input["desk"].as_str().unwrap()),
                silent: input["desk"] == "notread",
                programs: input["programs"].as_str().unwrap_or_default().into(),
                running: running(),
                ..Is::default()
            };
            is.launcher = match input["programs"].as_str() {
                Some("does not start") => Some(Err("no such program".into())),
                _ if tool == "control_app" => Some(Err("nothing is started in a recording".into())),
                _ => None,
            };
        });
        place.says(input["no"] != true);
        let given = place.desk.here(&input["args"]);
        let got = place.past_the_guard(tool, &given, &Who::default()).await;
        let mut got = place.desk.tidy(&got);
        if let Some(fields) = got.as_object_mut() {
            fields.remove("durationMs");
            fields.remove("permissionLevel");
            if let Some(check) = fields.remove("check") {
                assert_eq!(check["status"], "verified", "{input}: {check}");
            }
            if tool == "control_file" && given["path"] == json!(place.desk.here(&json!("<work>/box/none.txt"))) {
                let why = fields["error"].as_str().unwrap();
                assert!(
                    why.starts_with("Error reading file: ") && why.contains("os error 2"),
                    "{why}"
                );
                fields.insert("error".into(), was["got"]["error"].clone());
            }
        }
        on_purpose(input, &mut was);
        let told = was["told"].as_array().unwrap().iter();
        let told: Vec<String> = told.map(|line| as_told(line.as_str().unwrap())).collect();
        assert_eq!(got, place.desk.tidy(&was["got"]), "{input}");
        assert_eq!(place.pc.heard(), told, "{input}");
        let asked = place.asked();
        let before = was["asked"].as_array().unwrap();
        assert_eq!(asked.len(), before.len(), "{input}: {asked:#?}");
        for (shown, before) in asked.iter().zip(before) {
            let (title, what) = before.as_str().unwrap().split_once(": ").unwrap();
            let shown = shown
                .replace('\\', "/")
                .replace(&place.desk.work.to_str().unwrap().replace('\\', "/"), "<work>");
            assert!(shown.contains(title), "{input}: {shown}");
            assert!(shown.contains(&what.replace('\\', "/")), "{input}: {what} in {shown}");
        }
    }
    assert_eq!(seen, 168);
}

#[tokio::test]
async fn an_app_or_a_page_is_opened_as_before() {
    let place = Place::new("opening");
    // The owner's Chrome writes down what it was given, and ends as it is told.
    let chrome = place.desk.work.join("chrome.exe");
    let given_to_it = place.desk.work.join("chrome.exe.given");
    place.desk.put(
        "chrome.exe",
        "#!/bin/sh\necho \"$@\" > \"$0.given\"\nexit $(cat \"$0.code\")\n",
    );
    #[cfg(unix)]
    std::fs::set_permissions(&chrome, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let mut seen = 0;
    for case in recorded("steering.jsonl") {
        let (input, was) = (&case["in"], &case["out"]);
        let Some(given) = input.get("open_app") else { continue };
        let mut before = place.desk.tidy(&was["got"]);
        let to_chrome = before["method"] == "everyday-chrome";
        if to_chrome && !cfg!(unix) {
            continue;
        }
        seen += 1;
        let how = input["how"].as_str().unwrap_or("code 0");
        let code = how.strip_prefix("code ").map(|code| code.parse::<i32>().unwrap());
        place
            .pc
            .set(|is| is.launcher = Some(code.map(Some).ok_or("no such program".into())));
        place.desk.put("chrome.exe.code", &code.unwrap_or(0).to_string());
        place.desk.put(
            "data/models/model-selection.json",
            &json!({"browser": {"default": input["usual"].as_str().unwrap_or("everyday")}}).to_string(),
        );
        place.choice.goes_on_in(None);
        place.says(input["no"] != true);
        let who = Who {
            request: Some(input["say"].as_str().unwrap_or("open it").into()),
            ..Who::default()
        };
        let (given, stop) = (args(given), Stop::new());
        let work = place.desk.let_through("data_tools", &given, &who, &stop).await.unwrap();
        let got = did(&place.tool("open_app", chrome.to_str().unwrap()), work).await;
        let got = place.desk.tidy(&got);
        if let Some(fields) = before.as_object_mut() {
            fields.remove("platform");
            if to_chrome && fields.contains_key("error") {
                let why = "Chrome's launcher exited with code 2, so the page may not have opened.";
                fields.insert("error".into(), json!(why));
            }
            if how == "broken" {
                fields.insert("error".into(), json!("no such program"));
            }
        }
        assert_eq!(got, before, "{input}");
        // What was started, and with what.
        let told = place.pc.heard();
        let was_told = was["told"].as_array().unwrap();
        if to_chrome {
            assert!(told.is_empty(), "{told:?}");
            let line = std::fs::read_to_string(&given_to_it).unwrap();
            assert_eq!(line.trim(), was_told[0][1].as_str().unwrap_or(""), "{input}");
        } else if let Some(line) = was_told.first() {
            assert_eq!(told, [format!("open {}", line[4].as_str().unwrap())], "{input}");
        } else {
            let tried = how == "broken";
            assert_eq!(told.len(), usize::from(tried), "{input}: {told:?}");
        }
        assert_eq!(place.asked().len(), was["asked"].as_array().unwrap().len(), "{input}");
        assert_eq!(json!(place.choice.task()), was["now"], "{input}");
    }
    assert_eq!(seen, if cfg!(unix) { 31 } else { 24 });
    // In JARVIS's own Chrome when that one is meant; here there is none, and nothing is opened elsewhere.
    let who = Who {
        request: Some("open youtube in jarvis chrome".into()),
        ..Who::default()
    };
    let got = place
        .past_the_guard("open_app", &json!({"target": "youtube"}), &who)
        .await;
    let got: Value = serde_json::from_str(got.as_str().unwrap()).unwrap();
    assert_eq!(
        (&got["success"], &got["method"]),
        (&json!(false), &json!("jarvis-chrome")),
        "{got}"
    );
    assert!(place.pc.heard().is_empty());
    let got = place
        .does("control_app", json!({"action": "open", "target": "gmail"}))
        .await;
    assert_eq!(got["success"], false, "{got}");
    assert!(place.pc.heard().is_empty());
}

#[tokio::test(start_paused = true)]
async fn what_cannot_be_done_is_said_and_not_tried() {
    let place = Place::new("cannot");
    let app = |action: &str, target: &str| json!({"action": action, "target": target});
    let window = |program: &str, title: &str| Window {
        process: 5,
        program: program.into(),
        title: title.into(),
        handle: 5,
    };
    place.pc.set(|is| {
        with_all(is, "usual");
        is.windows.push(window("wordpad", "evil.bat"));
        is.windows.push(window("conhost", "Windows PowerShell"));
    });
    let fails = async |tool: &str, given: Value, why: &str| {
        let got = place.does(tool, given.clone()).await;
        let error = got["error"].as_str().unwrap_or_default();
        assert!(got["success"] == false && error.contains(why), "{given}: {got}");
        assert!(place.pc.heard().is_empty(), "{given}");
    };
    // Nothing is closed that could not be opened again.
    fails("control_app", app("restart", "evil.bat"), "Refused by safety policy").await;
    // Chrome is JARVIS's own, which does not run here and may not start.
    fails("control_app", app("open", "chrome"), "Chrome").await;
    fails("control_process", app("kill", ""), "No process found matching").await;
    let size = json!({"action": "resize", "target": "notepad", "width": 0});
    fails("control_window", size, "needs a width and a height above 0").await;
    let place_named = json!({"action": "move", "target": "notepad", "x": "left"});
    fails("control_window", place_named, "\"left\" is no number for x").await;
    place.asked();
    // A terminal by its title.
    let got = place.does("control_window", app("close", "windows powershell")).await;
    assert_eq!((&got["success"], place.asked().len()), (&json!(true), 1), "{got}");
    place.pc.heard();
    place.pc.set(|is| is.launcher = Some(Ok(Some(1))));
    let got = place.does("control_app", app("open", "notepad")).await;
    let why = "The launcher (cmd.exe) exited with code 1, so notepad may not have opened.";
    assert_eq!(got["error"], why);
}

/// As the registry runs it: with the guard in front.
async fn guarded(place: &Place, tool: &str, given: Value, request: &str) -> (Value, Vec<String>) {
    let who = Who {
        request: Some(request.into()),
        ..Who::default()
    };
    let (about, given) = (jarvis_tools::about::catalogue().unwrap(), args(&given));
    let about = about.iter().find(|about| about.name == tool).unwrap();
    let (risk, stop) = (about.risk_of(&given), Stop::new());
    let call = jarvis_guard::Call {
        tool,
        args: &given,
        risk,
        floor: about.floor,
        effect: about.effect_of(&given),
        undo: Undo::Unknown,
    };
    let permit = place
        .desk
        .guard
        .permit(call, &who, &Looked(place.refs.clone()), &stop)
        .await;
    let got = match permit {
        Err(why) => json!({ "refused": why.what() }),
        Ok(permit) => {
            let work = Work::of(permit.open(tool, &given).unwrap(), who, stop, place.desk.guard.clone());
            did(&place.tool(tool, "/nowhere"), work).await
        }
    };
    let got = got
        .as_str()
        .map_or(got.clone(), |text| serde_json::from_str(text).unwrap());
    (got, place.asked())
}

/// What the guard is told of the windows.
struct Looked(Arc<WindowRefs>);

impl Seen for Looked {
    fn page_element(&self, _: &str) -> Option<PageElement> {
        None
    }
    fn window_element(&self, name: &str) -> Option<WindowElement> {
        self.0.for_the_guard(name)
    }
    fn served(&self, _: u16) -> bool {
        false
    }
    fn is_own_server(&self, _: u64) -> bool {
        false
    }
    fn push_target(&self, _: &str) -> String {
        String::new()
    }
    fn scripts(&self, _: &str) -> jarvis_guard::projects::Scripts {
        jarvis_guard::projects::Scripts::new()
    }
    fn script_ran(&self, _: &str, _: &str) -> bool {
        false
    }
}

fn with_all(is: &mut Is, desk: &str) {
    *is = Is {
        windows: windows(desk),
        running: running(),
        ..Is::default()
    };
}

#[tokio::test(start_paused = true)]
async fn the_owner_is_asked_what_is_not_known_yet_and_not_twice() {
    // The owner lets everyday things run.
    let place = Place::with("rule", "trust");
    let close = |target: &str| json!({"action": "close", "target": target});
    for (desk, target, asked) in [
        ("usual", "notepad", None),
        // Two windows of just that program.
        ("many", "notepad", None),
        ("many", "note", Some("Close 3 windows matching note")),
        ("plus", "notepad", Some("Close 1 window matching notepad")),
        // JARVIS may run in it.
        ("many", "terminal", Some("Close app: terminal (WindowsTerminal)")),
    ] {
        place.pc.set(|is| with_all(is, desk));
        let (got, shown) = guarded(&place, "control_app", close(target), "close it").await;
        assert_eq!(got["success"], true, "{got}");
        assert_eq!(shown.len(), usize::from(asked.is_some()), "{target}: {shown:#?}");
        assert!(asked.is_none_or(|asked| shown[0].contains(asked)), "{shown:#?}");
    }
    // The owner's yes to the call is one to its own question, too, when that says nothing new.
    let place = Place::new("yes");
    let window = |action: &str, target: &str| json!({"action": action, "target": target});
    for (front, given, n) in [
        (0, window("close", "0x1A"), 1),
        // All the tabs of a browser, and what JARVIS may run in: the call did not say so.
        (1, window("close_current", ""), 2),
        (1, window("close_current", "chrome"), 2),
        (4, window("close", "0x4E"), 2),
        (4, window("close", "code"), 2),
    ] {
        place.pc.set(|is| {
            with_all(is, "usual");
            is.front = front;
        });
        let (got, shown) = guarded(&place, "control_window", given, "close it").await;
        assert_eq!((&got["success"], shown.len()), (&json!(true), n), "{got}: {shown:#?}");
    }
    place.pc.heard();
    for (target, n) in [("notepad", 1), ("101", 1), ("note", 2)] {
        place.pc.set(|is| with_all(is, "none"));
        let kill = json!({"action": "kill", "target": target});
        let (got, shown) = guarded(&place, "control_process", kill, "end it").await;
        assert_eq!(
            got["message"].as_str().unwrap().matches("(PID: 101)").count(),
            1,
            "{got}"
        );
        assert_eq!(shown.len(), n, "{target}: {shown:#?}");
    }
    place.pc.heard();
    // And a no is a no.
    place.says(false);
    let kill = json!({"action": "kill", "target": "notepad"});
    let (got, _) = guarded(&place, "control_process", kill, "end it").await;
    assert!(got["refused"].is_string() && place.pc.heard().is_empty(), "{got}");
}

#[tokio::test(start_paused = true)]
async fn whether_it_worked_is_looked_at() {
    let place = Place::new("looks");
    let good = |text: &str| Look::Verified(text.into());
    let bad = |text: &str| Look::Failed(text.into());
    let app = |action: &str, target: &str| json!({"action": action, "target": target});
    let run = async |tool: &str, given: Value, change: &dyn Fn(&mut Is)| {
        place.pc.set(change);
        let got = place.does(tool, given.clone()).await;
        assert_eq!(got["success"], true, "{got}");
        place.looks(tool, given, &got).await
    };
    let usual = |is: &mut Is| with_all(is, "usual");
    let many = |is: &mut Is| with_all(is, "many");
    let stays = |is: &mut Is| {
        with_all(is, "usual");
        is.stays = true;
    };
    let hides = |is: &mut Is| {
        with_all(is, "usual");
        is.hides = true;
    };
    const HIDDEN: &str = "the window is no longer shown; the program may still run in the background";
    const OPEN: &str = "the window is still open; it may be asking whether to save";
    assert_eq!(
        run("control_window", app("close", "notepad"), &usual).await,
        good("the window is gone")
    );
    assert_eq!(run("control_window", app("close", "0x1A"), &hides).await, good(HIDDEN));
    assert_eq!(run("control_window", app("close", "notepad"), &stays).await, bad(OPEN));
    assert_eq!(
        run("control_window", app("close_current", ""), &usual).await,
        good("the window is gone")
    );
    assert_eq!(
        run("control_app", app("close", "notepad"), &usual).await,
        good("the window is gone")
    );
    assert_eq!(
        run("control_app", app("close", "notepad"), &many).await,
        good("the 2 windows are gone")
    );
    assert_eq!(run("control_app", app("close", "notepad"), &hides).await, good(HIDDEN));
    let open = "a window of notepad is still open; it may be asking whether to save";
    assert_eq!(run("control_app", app("close", "notepad"), &stays).await, bad(open));
    // A result that names no window, or another one.
    let said = |message: &str| json!({"success": true, "message": message});
    for (tool, given, message, why) in [
        (
            "control_window",
            app("close", "notepad"),
            "Done.",
            "the result named no window, so nothing shows it was done",
        ),
        (
            "control_window",
            app("close", "0x1A"),
            "Closed window 0x99",
            "it acted on window 0x99, not on 0x1A, the window asked for",
        ),
        (
            "control_app",
            app("close", "notepad"),
            "Done.",
            "the close named no window, so nothing shows it was done",
        ),
    ] {
        assert_eq!(place.looks(tool, given, &said(message)).await, bad(why));
    }
    // The window in front is closed, whatever else was named.
    let got = place
        .looks(
            "control_window",
            app("close_current", "0x1A"),
            &said("Closed window 0x99"),
        )
        .await;
    assert_eq!(got, good("the window is gone"));
    let shown = json!({"success": true, "method": "everyday-chrome", "resolvedTarget": "chrome.exe"});
    let look = place.looks("open_app", json!({"target": "chrome"}), &shown).await;
    assert!(matches!(look, Look::Unverifiable(_)));
    place.pc.set(|is| is.silent = true);
    let why = "whether the window closed could not be read: Windows did not answer";
    let got = place
        .looks("control_window", app("close", "0x99"), &said("Closed window 0x99"))
        .await;
    assert_eq!(got, bad(why));
    let why = "whether the windows closed could not be read: Windows did not answer";
    let got = place
        .looks("control_app", app("close", "x"), &said("Closed 1 (windows 0x99)."))
        .await;
    assert_eq!(got, bad(why));

    let front = |is: &mut Is| {
        with_all(is, "usual");
        is.state = State {
            in_front: true,
            minimized: true,
            maximized: true,
            ..State::default()
        };
    };
    for (action, yes, no) in [
        ("focus", "the window is in front", "another window is in front"),
        ("minimize", "the window is minimised", "the window is not minimised"),
        ("maximize", "the window is maximised", "the window is not maximised"),
    ] {
        assert_eq!(run("control_window", app(action, "notepad"), &front).await, good(yes));
        assert_eq!(run("control_window", app(action, "notepad"), &usual).await, bad(no));
    }
    let moved = run("control_window", app("move", "notepad"), &usual).await;
    assert!(matches!(moved, Look::Unverifiable(_)));

    // An app: its window, or its program.
    assert_eq!(
        run("control_app", app("open", "notepad"), &usual).await,
        good("notepad is running")
    );
    let calculator = |is: &mut Is| {
        with_all(is, "none");
        is.running[0].name = "calc".into();
    };
    assert_eq!(
        run("control_app", app("open", "calculator"), &calculator).await,
        good("calculator is running")
    );
    let none = |is: &mut Is| *is = Is::default();
    assert_eq!(
        run("control_app", app("restart", "notepad"), &none).await,
        bad("notepad is not running")
    );
    assert_eq!(
        run("open_app", json!({"target": "notepad"}), &usual).await,
        good("notepad is running")
    );
    assert_eq!(
        run("open_app", json!({"target": "notepad"}), &none).await,
        bad("notepad is not running")
    );
    for (given, why) in [
        (
            json!({"target": "settings"}),
            "a web page or a Windows page opened, which is not checked",
        ),
        (json!({"target": "notepad", "dryRun": true}), "a dry run opens nothing"),
    ] {
        assert_eq!(run("open_app", given, &none).await, Look::Unverifiable(why.into()));
    }
    assert_eq!(
        run("control_app", app("focus", "notepad"), &usual).await,
        good("notepad is in front")
    );
    let other = |is: &mut Is| {
        with_all(is, "usual");
        is.front = 3;
    };
    assert_eq!(
        run("control_app", app("focus", "notepad"), &other).await,
        bad("ApplicationFrameHost is in front")
    );
    // A page in JARVIS's Chrome, which does not run here.
    let shown = said("Opened \"gmail\" in JARVIS's Chrome (port 9, tab AB12).");
    let look = place.looks("control_app", app("open", "gmail"), &shown).await;
    assert_eq!(look, bad("JARVIS's Chrome does not answer on port 9"));
    let shown = json!({"success": true, "method": "jarvis-chrome", "port": 9, "tabId": "AB12"});
    let look = place.looks("open_app", json!({"target": "gmail"}), &shown).await;
    assert_eq!(look, bad("JARVIS's Chrome does not answer on port 9"));
}

#[tokio::test(start_paused = true)]
async fn the_notifications_open_and_close_by_a_key() {
    let place = Place::new("panel");
    let panel = |is: &mut Is| {
        is.windows = vec![Window {
            process: 7,
            program: "ShellExperienceHost".into(),
            title: "Action center".into(),
            handle: 7,
        }];
    };
    let app = |action: &str| json!({"action": action, "target": "my notifications"});
    let keys = format!("{:?}", Hand::Press(vec![Key(0x5B), Key(0x41)]));
    place.pc.set(|is| with_all(is, "usual"));
    let opened = place.does("control_app", app("open")).await;
    assert_eq!(
        opened["message"],
        "I opened the notifications on the right of the screen."
    );
    assert_eq!(place.pc.heard(), [keys.as_str()]);
    // Another window is in front: said, and never as a failure, or the key would be pressed again.
    let look = place.looks("control_app", app("open"), &opened).await;
    let front = "the window in front is \"Untitled - Notepad\"";
    assert_eq!(look, Look::Unverifiable(front.into()));
    place.pc.set(panel);
    let look = place.looks("control_app", app("open"), &opened).await;
    assert_eq!(
        look,
        Look::Verified("the notifications are open on the right of the screen".into())
    );
    let again = place.does("control_app", app("open")).await;
    assert_eq!(
        again["message"],
        "The notifications are already open on the right of the screen."
    );
    assert!(place.pc.heard().is_empty());
    let closed = place.does("control_app", app("close")).await;
    assert_eq!(closed["message"], "I closed the notifications.");
    assert_eq!(place.pc.heard(), [keys.as_str()]);
    place.pc.set(|is| with_all(is, "usual"));
    let look = place.looks("control_app", app("close"), &closed).await;
    assert_eq!(look, Look::Verified("the notifications are closed".into()));
    // Not read is not "not open".
    place.pc.set(|is| is.silent = true);
    let got = place.does("control_app", app("close")).await;
    assert_eq!(
        got["error"],
        "The window in front could not be read: Windows did not answer"
    );
    let look = place.looks("control_app", app("open"), &opened).await;
    assert_eq!(
        look,
        Look::Unverifiable("which window is in front could not be read".into())
    );
}

#[tokio::test]
async fn keys_and_the_mouse_do_what_was_said_and_nothing_unknown() {
    let place = Place::new("keys");
    let hot = |keys: &[&str]| json!({"action": "press_hotkey", "keys": keys});
    let press = |all: &[&[u16]]| -> Vec<String> {
        let one = |keys: &&[u16]| format!("{:?}", Hand::Press(keys.iter().copied().map(Key).collect()));
        all.iter().map(one).collect()
    };
    for (keys, pressed, asks) in [
        (&["ctrl", "c"][..], press(&[&[0x11, 0x43]]), false),
        (&["c", "ctrl"], press(&[&[0x11, 0x43]]), false),
        (&["win"], press(&[&[0x5B]]), true),
        (&["alt", "tab"], press(&[&[0x12, 0x09]]), false),
        (&["ctrl", "?"], press(&[&[0x11, 0x10, 0xBF]]), false),
        // One after the other, and not both at once.
        (&["ctrl", "a", "delete"], press(&[&[0x11, 0x41], &[0x11, 0x2E]]), true),
        // However it is written.
        (&["Control", " W "], press(&[&[0x11, 0x57]]), true),
        (&["F4", "alt"], press(&[&[0x12, 0x73]]), true),
        (&["alt", "shift", "f4"], press(&[&[0x12, 0x10, 0x73]]), true),
        (&["ctrl", "f4"], press(&[&[0x11, 0x73]]), true),
        (&["windows", "r"], press(&[&[0x5B, 0x52]]), true),
        (&["shift", "ctrl", "Escape"], press(&[&[0x10, 0x11, 0x1B]]), true),
        (&["shift", "del"], press(&[&[0x10, 0x2E]]), true),
    ] {
        let got = place.does("control_keyboard", hot(keys)).await;
        assert_eq!(
            (&got["success"], &got["target"]),
            (&json!(true), &json!(keys.join("+"))),
            "{got}"
        );
        assert_eq!(place.pc.heard(), pressed, "{keys:?}");
        assert_eq!(place.asked().len(), usize::from(asks), "{keys:?}");
    }
    let fails = async |tool: &str, given: Value, why: &str| {
        let got = place.does(tool, given.clone()).await;
        assert_eq!(
            (&got["success"], &got["error"]),
            (&json!(false), &json!(why)),
            "{given}"
        );
        assert!(place.pc.heard().is_empty() && place.asked().is_empty());
    };
    fails(
        "control_keyboard",
        hot(&["ctrl", "banana"]),
        "I don't know a key \"banana\".",
    )
    .await;
    fails("control_keyboard", hot(&[]), "Say which keys to press.").await;
    let key = |key: &str| json!({"action": "press_key", "key": key});
    fails("control_keyboard", key("ctrl+w"), "I don't know a key \"ctrl+w\".").await;
    fails("control_keyboard", key("?x"), "I don't know a key \"?x\".").await;
    fails(
        "control_keyboard",
        json!({"action": "type"}),
        "There is no text to type.",
    )
    .await;
    let got = place.does("control_keyboard", key("Page Down")).await;
    assert_eq!(
        (got["message"].as_str(), place.pc.heard()),
        (Some("Pressed key Page Down"), press(&[&[0x22]]))
    );
    let text = " Grüße (50%) {x}\n";
    let got = place
        .does("control_keyboard", json!({"action": "type", "text": text}))
        .await;
    assert_eq!(got["target"], "keyboard");
    assert_eq!(place.pc.heard(), [format!("{:?}", Hand::Write(text.into()))]);

    let hands = |all: &[Hand]| -> Vec<String> { all.iter().map(|one| format!("{one:?}")).collect() };
    use jarvis_pc::input::Button::{Left, Right};
    for (given, about, did, told) in [
        (
            json!({"action": "move", "x": 5, "y": -6}),
            "5,-6",
            "Moved the mouse to 5, -6",
            vec![Hand::Go(5, -6)],
        ),
        (
            json!({"action": "click", "x": "7", "y": 8.4}),
            "7,8",
            "Clicked at 7, 8",
            vec![Hand::Go(7, 8), Hand::Click(Left)],
        ),
        (
            json!({"action": "right_click", "x": 7, "y": 8}),
            "7,8",
            "Right-clicked at 7, 8",
            vec![Hand::Go(7, 8), Hand::Click(Right)],
        ),
        (
            json!({"action": "double_click", "x": 7, "y": 8}),
            "7,8",
            "Double-clicked at 7, 8",
            vec![Hand::Go(7, 8), Hand::Click(Left), Hand::Click(Left)],
        ),
        (
            json!({"action": "drag", "fromX": 1, "fromY": 2, "toX": 3, "toY": 4}),
            "1,2->3,4",
            "Dragged from 1, 2 to 3, 4",
            vec![Hand::Drag((1, 2), (3, 4))],
        ),
        (
            json!({"action": "scroll", "amount": -3}),
            "-3",
            "Scrolled the mouse by -3",
            vec![Hand::Wheel(-360)],
        ),
        (
            json!({"action": "scroll", "amount": 240}),
            "240",
            "Scrolled the mouse by 240",
            vec![Hand::Wheel(240)],
        ),
    ] {
        let got = place.does("control_mouse", given.clone()).await;
        assert_eq!(
            (&got["target"], &got["message"]),
            (&json!(about), &json!(did)),
            "{given}: {got}"
        );
        assert_eq!(place.pc.heard(), hands(&told), "{given}");
    }
    let click = |x: Value| json!({"action": "click", "x": x, "y": 0});
    fails("control_mouse", click(json!("left")), "\"left\" is no number for x.").await;
    fails(
        "control_mouse",
        click(json!(9_999)),
        "There is no place 9999, 0 on a screen.",
    )
    .await;
    let why = "Say how far to scroll: more than 0 is up, less is down.";
    fails("control_mouse", json!({"action": "scroll"}), why).await;
    let got = place.does("control_mouse", json!({"action": "fly"})).await;
    assert_eq!(got["threw"], "Unknown mouse action: \"fly\"");
}

#[tokio::test]
async fn the_system_is_worked_with() {
    let place = Place::new("system");
    let system = |action: &str, target: &str| json!({"action": action, "target": target});
    let service = |action: &str, name: &str| system(&format!("{action}_service"), name);
    for (given, message, told) in [
        (
            service("start", " Spooler "),
            "Service \"Spooler\" started.",
            &["service Spooler true"][..],
        ),
        (
            service("stop", "Spooler"),
            "Service \"Spooler\" stopped.",
            &["service Spooler false"],
        ),
        (
            service("restart", "Spooler"),
            "Service \"Spooler\" restarted.",
            &["service Spooler false", "service Spooler true"],
        ),
        (
            system("settings", "WiFi"),
            "Opened system settings page: WiFi",
            &["open ms-settings:network-wifi"],
        ),
        (
            system("settings", ""),
            "Opened the settings of Windows.",
            &["open ms-settings:"],
        ),
        (
            system("settings", "magic"),
            "Opened the settings of Windows; I know no page \"magic\".",
            &["open ms-settings:"],
        ),
    ] {
        let got = place.does("control_system", given.clone()).await;
        assert_eq!(got["message"], message, "{got}");
        assert_eq!(place.pc.heard(), told, "{given}");
    }
    let got = place.does("control_system", service("restart", "locked")).await;
    assert_eq!(got["error"], "Service \"locked\" was not stopped: Access is denied");
    assert_eq!(place.pc.heard(), ["service locked false"]);
    place.asked();

    // A line for the shell: what it writes, how it ends, and a time that is up.
    let run = |line: &str| system("shell", line);
    let got = place.does("control_system", run("echo hello")).await;
    assert_eq!(
        got["message"].as_str().unwrap().replace("\r\n", "\n"),
        "Stdout:\nhello\n\n\nStderr:\n"
    );
    let got = place.does("control_system", run("echo half&& exit 3")).await;
    let why = got["error"].as_str().unwrap().replace("\r\n", "\n");
    assert_eq!(why, "The command ended with code 3.\nStdout:\nhalf\n\n\nStderr:\n");
    assert_eq!(place.asked().len(), 2);
    let got = place.does("control_system", run(" ")).await;
    assert_eq!(got["error"], "There is no command to run.");
    let (given, stop) = (
        args(&run(if cfg!(windows) {
            "ping -n 30 127.0.0.1"
        } else {
            "sleep 30"
        })),
        Stop::new(),
    );
    let work = place
        .desk
        .let_through("data_tools", &given, &Who::default(), &stop)
        .await
        .unwrap();
    let ends = stop.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        ends.stop("the time is up");
    });
    let got = did(&place.tool("control_system", ""), work).await;
    let got: Value = serde_json::from_str(got.as_str().unwrap()).unwrap();
    let why = "TIMEOUT (outcome unknown): The command was stopped after 0 s; part of it may already have run.";
    assert_eq!(got["error"], why);
    if cfg!(windows) {
        let got = place.does("control_system", system("powershell", "'a b' + 1")).await;
        assert!(got["message"].as_str().unwrap().contains("a b1"), "{got}");
        for what in ["network_status", "disk_status"] {
            let got = place.does("control_system", system(what, "")).await;
            let all: Vec<Value> = serde_json::from_str(got["message"].as_str().unwrap()).unwrap();
            assert!(!all.is_empty(), "{got}");
        }
    }
}

#[tokio::test]
async fn files_are_looked_at_before_the_owner_is_asked() {
    let place = Place::new("files");
    for (file, text) in [
        ("box/a.txt", "a"),
        ("box/in/b.txt", "b"),
        ("box/id_rsa", "key"),
        ("home/Desktop/c.txt", "c"),
    ] {
        place.desk.put(file, text);
    }
    let file = |action: &str, path: &str| place.desk.here(&json!({"action": action, "path": path}));
    let fails = async |given: Value, why: &str| {
        let got = place.does("control_file", given.clone()).await;
        let why = place.desk.here(&json!(why));
        let plain = |text: &Value| text.as_str().unwrap().replace('\\', "/");
        assert_eq!(
            (&got["success"], plain(&got["error"])),
            (&json!(false), plain(&why)),
            "{given}"
        );
        assert!(place.asked().is_empty());
    };
    fails(file("delete", "<work>/box/in"), "<work>/box/in is not a file.").await;
    fails(
        file("delete_folder", "<work>/box/a.txt"),
        "<work>/box/a.txt is not a folder.",
    )
    .await;
    fails(file("delete", "<work>/box/none"), "<work>/box/none does not exist.").await;
    let long = std::fs::File::create(place.desk.work.join("box/long.txt")).unwrap();
    long.set_len(9 << 20).unwrap();
    fails(
        file("read", "<work>/box/long.txt"),
        "Error reading file: it is larger than 8 MB",
    )
    .await;
    assert!(place.desk.work.join("box/in/b.txt").exists() && place.desk.work.join("box/a.txt").exists());
    let keys = "Error reading file: JARVIS does not read, index or send files that hold keys, tokens or passwords \
                (judged by the name).";
    fails(file("read", "<work>/box/id_rsa"), keys).await;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            place.desk.work.join("box/id_rsa"),
            place.desk.work.join("box/letter.txt"),
        )
        .unwrap();
        fails(file("read", "<work>/box/letter.txt"), keys).await;
        // A link to a folder is only the link.
        std::os::unix::fs::symlink(place.desk.work.join("box/in"), place.desk.work.join("box/link")).unwrap();
        fails(
            file("delete_folder", "<work>/box/link"),
            "<work>/box/link is not a folder.",
        )
        .await;
        std::fs::remove_file(place.desk.work.join("box/letter.txt")).unwrap();
    }
    // The owner's own Desktop, whatever a model takes for its place, and a look at what is there then.
    let given = json!({"action": "copy", "path": "Desktop/c.txt", "destination": "Desktop/d.txt"});
    let got = place.does("control_file", given.clone()).await;
    assert_eq!(
        got["check"]["evidence"], "the copy is there and c.txt is still there",
        "{got}"
    );
    assert!(place.desk.work.join("home/Desktop/d.txt").exists());
    let look = place.looks("control_file", given, &got).await;
    assert_eq!(
        look,
        Look::Verified("the copy is there and c.txt is still there".into())
    );
    let got = place.does("control_file", file("search", "B.T")).await;
    assert_eq!(got["message"], "[]");
    let got = place.does("control_file", file("search", "D.T")).await;
    let all: Vec<String> = serde_json::from_str(got["message"].as_str().unwrap()).unwrap();
    assert!(all.len() == 1 && all[0].ends_with("d.txt"), "{all:?}");
    let look = place.looks("control_file", json!({"action": "search"}), &got).await;
    assert_eq!(look, Look::Unverifiable("reading or searching changes nothing".into()));
}

#[tokio::test]
async fn a_window_is_read_and_only_what_was_seen_is_pressed() {
    let place = Place::new("elements");
    let element = |id: &str, kind: &str, name: &str| Element {
        id: id.into(),
        kind: kind.into(),
        name: name.into(),
        enabled: true,
        ..Element::default()
    };
    let password = Element {
        password: true,
        ..element("4", "Edit", "Password")
    };
    let inside = Inside {
        window: 0x1A,
        title: "Delete File".into(),
        program: "explorer".into(),
        elements: vec![
            element("1", "Text", "Delete it for good?"),
            element("2", "Button", "Yes"),
            element("3", "Edit", "Name"),
            password,
        ],
        more: true,
        problems: vec!["one part said nothing".into()],
    };
    place.pc.set(|is| {
        with_all(is, "usual");
        is.inside = inside;
    });
    for (words, window) in [
        ("", "None"),
        ("CALC", "Some(61)"),
        ("code", "Some(78)"),
        ("0x2B", "Some(43)"),
    ] {
        let got = place.does("ui_elements", json!({"window": words})).await;
        assert_eq!(got["success"], true, "{got}");
        assert_eq!(place.pc.heard(), [format!("inside {window}")], "{words}");
    }
    let got = place.does("ui_elements", json!({"window": "banana"})).await;
    assert_eq!(got["error"], "No open window matches \"banana\".");
    let got = place.does("ui_elements", json!({})).await;
    assert_eq!(
        got["window"],
        json!({"hwnd": "0x1A", "title": "Delete File", "process": "explorer"})
    );
    assert_eq!(got["problems"], json!(["one part said nothing"]));
    assert!(got["more"].is_string() && got["elements"][1].get("id").is_none());
    let name = |n: usize| got["elements"][n]["ref"].as_str().unwrap().to_owned();
    place.pc.heard();
    let act = |action: &str, name: &str, text: &str| json!({"action": action, "ref": name, "text": text});

    place.pc.set(|is| {
        is.did = Did {
            did: "invoked",
            holds: false,
            window_open: false,
        };
    });
    // It confirms a loss: the guard asks, with the words of the window.
    let (done, asked) = guarded(&place, "ui_action", act("invoke", &name(1), ""), "press yes").await;
    assert_eq!(
        done["check"]["evidence"], "the element was invoked; its window has closed",
        "{done}"
    );
    assert_eq!(done["target"], "Button \"Yes\" in Delete File (explorer)");
    assert!(asked.len() == 1 && asked[0].contains("Yes"), "{asked:#?}");
    assert_eq!(place.pc.heard(), ["Button 2: Press"]);
    let look = place.looks("ui_action", json!({}), &done).await;
    assert_eq!(
        look,
        Look::Verified("the element was invoked; its window has closed".into())
    );
    // A field that does not take it, a password, and what nobody has seen.
    let done = place.does("ui_action", act("set_value", &name(2), "x")).await;
    assert_eq!(done["check"]["status"], "failed", "{done}");
    place.pc.heard();
    let done = place.does("ui_action", act("set_value", &name(3), "x")).await;
    assert_eq!(
        done["error"],
        "JARVIS does not type passwords. Please type it yourself."
    );
    let (done, _) = guarded(&place, "ui_action", act("invoke", "u999", ""), "press it").await;
    assert!(done["refused"].is_string(), "{done}");
    let done = place.does("ui_action", act("invoke", "u999", "")).await;
    assert!(
        done["error"]
            .as_str()
            .unwrap()
            .starts_with("JARVIS has not looked at that element")
    );
    let done = place.does("ui_action", act("fly", &name(1), "")).await;
    assert_eq!(done["error"], "Unknown ui_action \"fly\".");
    let done = place
        .does("ui_action", json!({"action": "set_value", "ref": name(2)}))
        .await;
    assert_eq!(done["error"], "set_value needs the text.");
    assert!(place.pc.heard().is_empty());
}

#[tokio::test]
async fn a_picture_and_the_clipboard() {
    let place = Place::new("picture");
    for (mode, of) in [("window", "WindowInFront"), ("screen", "Screens"), ("", "Screens")] {
        place.pc.set(|is| is.picture = b"\x89PNG\r\n\x1a\nthe rest".to_vec());
        let got = place.does("screenshot", json!({"mode": mode})).await;
        assert_eq!(got["check"]["evidence"], "a 800×600 PNG of 1 KB is on disk", "{got}");
        assert!(Path::new(got["file"].as_str().unwrap()).starts_with(place.desk.data().join("screenshots")));
        assert_eq!(place.pc.heard(), [of]);
    }
    place.pc.set(|is| is.picture = b"no picture".to_vec());
    let got = place.does("screenshot", json!({})).await;
    let look = place.looks("screenshot", json!({}), &got).await;
    assert_eq!(look, Look::Failed("no picture is on disk".into()));

    let read = async || place.does("clipboard", json!({"action": "read"})).await;
    let got = read().await;
    assert_eq!((&got["text"], &got["length"]), (&json!(""), &json!(0)));
    let write = async |text: &str| place.does("clipboard", json!({"action": "write", "text": text})).await;
    let got = write(" one\ntwo ").await;
    assert_eq!(
        got["check"],
        json!({"status": "verified", "evidence": "the clipboard holds the text"})
    );
    assert_eq!(read().await["text"], " one\r\ntwo ");
    // A key that is cut in two at the end would no longer be known as one.
    let secret = format!("sk-ant-api03-{}", "a1B2".repeat(12));
    place
        .pc
        .set(|is| is.copied = Some(format!("{}{secret}", "x ".repeat(990))));
    let got = read().await;
    assert!(!got["text"].as_str().unwrap().contains("a1B2"), "{got}");
    place.pc.set(|is| is.copied = Some("y ".repeat(1_500)));
    let got = read().await;
    assert_eq!(
        (got["text"].as_str().unwrap().len(), &got["truncated"]),
        (2_000, &json!(true))
    );
    place.pc.set(|is| is.stays = true);
    assert_eq!(write("new").await["check"]["status"], "failed");
    assert_eq!(write("").await["error"], "There is no text to put on the clipboard.");
    assert_eq!(
        write(&"x".repeat(100_001)).await["error"],
        "That text is longer than 100 000 characters."
    );
}

/// The real one, with a program that only says a name and ends.
#[cfg(windows)]
#[tokio::test]
async fn a_program_is_started() {
    use jarvis_hands::steer::ThisDesktop;
    let desktop = ThisDesktop;
    assert_eq!(desktop.start(Start::Open("hostname.exe")).await, Ok(Some(0)));
    assert_eq!(desktop.start(Start::Program("hostname")).await, Ok(None));
    assert!(
        desktop
            .start(Start::Program("jarvis has no such program"))
            .await
            .is_err()
    );
}

struct InUse;

impl Camera for InUse {
    fn is_there(&self) -> bool {
        true
    }
    fn run<'a>(&'a self, _: Word, _: &'a Stop) -> Later<'a, Result<String, Ended>> {
        Box::pin(async { Ok(r#"{"answer":"problem","kind":"in_use","why":"0x80070020"}"#.into()) })
    }
}

#[tokio::test]
async fn the_camera_app_is_named_when_it_has_the_camera() {
    let place = Place::new("camera-app");
    let (desk, settings) = (&place.desk, Settings::default());
    let usage = Arc::new(Usage::new(&desk.data(), &settings));
    let online = Online::new(desk.server.clone(), usage, &settings);
    let eyes = Eyes::new(Arc::new(InUse), place.pc.clone(), online, Arc::new(|_| {}), &settings);
    let look: Arc<dyn Tool> = Arc::new(LookTool(Arc::new(eyes)));
    let asks = |trace: &str| Who {
        request: Some("what do you see".into()),
        trace: Some(trace.into()),
        ..Who::default()
    };
    let said = desk.run_for("data_tools", &look, &json!({}), &asks("1")).await;
    assert!(
        said.as_str().unwrap().contains("Another program is using the camera"),
        "{said}"
    );
    place.pc.set(|is| {
        is.windows = vec![Window {
            process: 7,
            program: "ApplicationFrameHost".into(),
            title: "Camera".into(),
            handle: 9,
        }];
    });
    let said = desk.run_for("data_tools", &look, &json!({}), &asks("2")).await;
    assert!(
        said.as_str().unwrap().contains("The Camera app is using the camera"),
        "{said}"
    );
}
