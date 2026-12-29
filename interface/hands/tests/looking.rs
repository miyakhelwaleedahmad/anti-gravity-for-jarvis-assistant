//! What the PC has and shows, project scripts, commands and the diagnosis, held
//! against tests/recordings/looking.jsonl.

mod desk;

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use desk::{Desk, args, recorded};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_guard::Who;
use jarvis_hands::command::RunCommand;
use jarvis_hands::dev::Dev;
use jarvis_hands::diagnose::{Seen, startable, telling};
use jarvis_hands::looks::{self, ActiveWindow, IsAppOpen, OpenApps, Pc, SystemInfo, SystemOverview, WindowsOverview};
use jarvis_hands::ports;
use jarvis_hands::servers::{Servers, tail};
use jarvis_pc::desk::{Window, handle};
use jarvis_pc::holders::Listener;
use jarvis_pc::machine::{Address, Counted, Disk, Machine, Memory, Processor};
use jarvis_pc::parts::{App, Device, Graphics, Kind, Screen, Service};
use jarvis_pc::{NotRead, Read};
use jarvis_tools::Tool;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

fn cases(name: &'static str) -> impl Iterator<Item = (Value, Value)> {
    let all = recorded("looking.jsonl").into_iter();
    all.filter(move |case| case["in"].get(name).is_some())
        .map(|case| (case["in"].clone(), case["out"].clone()))
}

fn of_tool(name: &'static str) -> impl Iterator<Item = (Value, Value)> {
    cases("tool").filter(move |(input, _)| input["tool"] == name)
}

fn with_projects(name: &str) -> Desk {
    let desk = Desk::new(name);
    let projects = desk.work.join("projects");
    std::fs::create_dir_all(projects.join("none")).unwrap();
    let settings = Settings::of([
        ("JARVIS_LEVEL2_POLICY", "ask"),
        ("JARVIS_PROJECT_DIRS", projects.to_str().unwrap()),
    ]);
    let desk = desk.set(settings);
    let scripts = recorded("looking.jsonl")
        .into_iter()
        .find(|case| case["in"] == "the scripts of web")
        .unwrap()["out"]
        .clone();
    desk.put("projects/web/package.json", &json!({"scripts": scripts}).to_string());
    desk.put("projects/bare/package.json", "{}");
    desk
}

/// The call as it reaches the tool when the guard let it through: so its own checks are seen too.
async fn past_the_guard(desk: &Desk, tool: &Arc<dyn Tool>, given: &Value) -> Value {
    let work = desk
        .let_through("data_tools", &args(given), &Who::default(), &Stop::new())
        .await
        .unwrap();
    match tool.clone().run(work).await {
        Ok(text) => json!(text),
        Err(why) => json!(format!("Error: {why}")),
    }
}

#[tokio::test]
async fn commands_run_and_are_refused_as_before() {
    let desk = Desk::new("command");
    let git = |given: &[&str]| {
        let mut git = std::process::Command::new("git");
        git.args(["-c", "user.name=Owner", "-c", "user.email=o@example.com"]);
        let ran = git.args(given).current_dir(&desk.work).output().unwrap();
        assert!(ran.status.success(), "{given:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "core.autocrlf", "false"]);
    desk.put(".git/info/exclude", "*\n!src/\n!src/said.txt\n");
    desk.put("src/said.txt", "one\n");
    git(&["add", "src/said.txt"]);
    git(&["commit", "-qm", "the first"]);
    desk.put("src/said.txt", "two\n");
    let tool: Arc<dyn Tool> = Arc::new(RunCommand);
    let mut seen = 0;
    for (input, was) in of_tool("run_command") {
        seen += 1;
        let given = desk.here(&input["args"]);
        let got = past_the_guard(&desk, &tool, &given).await;
        let was = was.as_str().unwrap();
        // The old one took the first sign away: "M" for " M", which is something else to git.
        let was = was.replace("Output:\nM ", "Output:\n M ");
        // One folder up is another one here.
        let outside = "is outside the project workspace.";
        if was.ends_with(outside) {
            assert!(got.as_str().unwrap().ends_with(outside), "{given}: {got}");
        } else {
            assert_eq!(desk.tidy(&got), desk.tidy(&json!(was)), "{given}");
        }
        // The guard refuses the same ones before.
        let first = desk.run("run_command", &tool, &given).await;
        let is_refused = first["refused"].is_string() || first.as_str().is_some_and(|t| t.starts_with("Error"));
        assert_eq!(is_refused, was.starts_with("Error"), "{given}: {first}");
    }
    assert_eq!(seen, 22);
}

#[tokio::test]
async fn scripts_are_worked_with_as_before() {
    let desk = with_projects("scripts");
    let servers = Arc::new(Servers::new(&desk.settings));
    let tool: Arc<dyn Tool> = Arc::new(Dev::new(servers.clone(), &desk.settings));
    let mut seen = 0;
    for (input, was) in of_tool("dev") {
        seen += 1;
        let given = desk.here(&input["args"]);
        let got = past_the_guard(&desk, &tool, &given).await;
        let mut got = desk.tidy(&got);
        if let Some(output) = got["output"].as_str() {
            // npm's own lines differ from version to version, and so does the time.
            let own: Vec<&str> = output.lines().filter(|line| !line.starts_with("> ")).collect();
            got["output"] = json!(own.join("\n"));
            let seconds = got["seconds"].take();
            let ran = format!("ran for {seconds} s");
            let evidence = got["check"]["evidence"].as_str().unwrap();
            assert!(evidence.contains(&ran), "{evidence}");
            got["check"]["evidence"] = json!(evidence.replace(&ran, "ran for 0 s"));
            got["seconds"] = json!(0);
        }
        let mut was = desk.tidy(&was);
        // Listed by name, and no longer as they stand in the file.
        if let Some(all) = was.get_mut("scripts").and_then(Value::as_array_mut) {
            all.sort_by_key(|script| script["name"].as_str().unwrap().to_owned());
        }
        assert_eq!(got, was, "{given}");
    }
    assert_eq!(seen, 22);
    let web = desk.work.join("projects").join("web");
    let web = web.to_str().unwrap();
    assert!(servers.has_run(web, "test") && !servers.has_run(web, "deploy"));
    // The time each call may take, when it is more than usual.
    let needs = |action: &str| tool.needs(&args(&json!({ "action": action })));
    assert_eq!(needs("run"), Some(Duration::from_secs(600)));
    assert_eq!(needs("Start_Server"), Some(Duration::from_secs(45)));
    assert_eq!(needs("servers"), None);
    // A changed text is a new script.
    desk.put("projects/web/package.json", r#"{"scripts": {"test": "other"}}"#);
    assert!(!servers.has_run(web, "test"));
}

#[test]
fn an_application_that_does_not_work_is_explained_as_before() {
    let desk = with_projects("diagnose");
    let roots = [desk.work.join("projects").to_str().unwrap().to_owned()];
    let mut seen = 0;
    for (input, was) in cases("seen") {
        seen += 1;
        if input["no_projects"] == true {
            std::fs::remove_dir_all(desk.work.join("projects/web")).unwrap();
        }
        let looked: Seen = serde_json::from_value(input["seen"].clone()).unwrap();
        let found = serde_json::to_value(looked.diagnose(&startable(&roots))).unwrap();
        assert_eq!(desk.tidy(&found), desk.tidy(&was), "{input}");
    }
    assert_eq!(seen, 22);
    // At most five, and none from a hidden folder.
    for name in ["a", "b", "c", "d", "e", "f", ".hidden", "node_modules"] {
        desk.put(&format!("projects/{name}/package.json"), r#"{"scripts": {"dev": "x"}}"#);
    }
    assert_eq!(startable(&roots), ["a", "b", "c", "d", "e"]);
    std::fs::remove_dir_all(desk.work.join("projects/a")).unwrap();
    assert_eq!(startable(&roots), ["b", "c", "d", "e", "f"]);
    std::fs::remove_dir_all(desk.work.join("projects/b")).unwrap();
    assert_eq!(startable(&roots), ["c", "d", "e", "f"]);
}

#[test]
fn ports_and_last_lines_are_read_as_before() {
    let mut seen = 0;
    for (input, was) in cases("ports").filter(|(input, _)| input["ports"].is_string()) {
        seen += 1;
        assert_eq!(json!(ports::ports(input["ports"].as_str().unwrap())), was, "{input}");
    }
    for (input, was) in cases("lines") {
        seen += 1;
        let lines: Vec<&str> = input["lines"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let last = tail(lines.iter().copied(), 20);
        let last: Vec<String> = last
            .lines()
            .map(|line| jarvis_base::text::first(line, 200).to_owned())
            .collect();
        assert_eq!(json!(last), was["last"], "{input}");
        let lines: Vec<String> = lines.into_iter().map(str::to_owned).collect();
        assert_eq!(json!(telling(&lines)), was["telling"], "{input}");
    }
    assert_eq!(seen, 16);
}

#[tokio::test]
async fn a_page_is_read_as_before() {
    let mut seen = 0;
    for (input, was) in cases("page") {
        seen += 1;
        let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = door.local_addr().unwrap().port();
        let page = input["page"].as_str().unwrap().to_owned();
        let server = tokio::spawn(async move {
            let (mut line, _) = door.accept().await.unwrap();
            let mut question = [0; 1024];
            let n = line.read(&mut question).await.unwrap();
            let question = String::from_utf8_lossy(&question[..n]).into_owned();
            assert!(question.starts_with("GET / HTTP/1.1\r\n") && question.contains("User-Agent: JARVIS-devProbe"));
            line.write_all(page.as_bytes()).await.unwrap();
        });
        let got = serde_json::to_value(ports::page(port).await).unwrap();
        assert_eq!(got, was, "{input}");
        server.await.unwrap();
        // Nobody is there any more. A program that another test starts just now can hold the port for a moment.
        for _ in 0..100 {
            if !ports::is_open(port).await {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        let gone = ports::look(&[port]).await.remove(0);
        assert!(!gone.open && gone.http.is_none());
    }
    assert_eq!(seen, 11);
}

/// Answers every question with `answer`, and tells what it was asked.
async fn answering(port: u16, answer: &'static str) -> Option<tokio::sync::mpsc::UnboundedReceiver<String>> {
    let door = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.ok()?;
    let (tell, asked) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Ok((mut line, _)) = door.accept().await {
            let mut question = [0; 1024];
            let n = line.read(&mut question).await.unwrap_or(0);
            if n > 0 {
                let _ = tell.send(String::from_utf8_lossy(&question[..n]).into_owned());
                let _ = line.write_all(answer.as_bytes()).await;
            }
        }
    });
    Some(asked)
}

#[tokio::test]
async fn a_database_is_left_alone_and_jarvis_knows_its_own_memory() {
    let page = "HTTP/1.1 200 OK\r\nServer: api_key=abcdefghijklmnop1234567890\r\nContent-Length: 0\r\n\r\n";
    let own = "HTTP/1.1 200 OK\r\nContent-Length: 41\r\n\r\n{\"status\":\"alive\",\"model_state\":\"ready\"}";
    // Skipped where another program has the port.
    if let Some(mut asked) = answering(11211, page).await {
        let seen = ports::look(&[11211]).await.remove(0);
        assert!(seen.open && seen.http.is_none() && asked.try_recv().is_err());
    }
    if let Some(mut asked) = answering(8000, own).await {
        let seen = ports::look(&[8000]).await.remove(0);
        assert_eq!((seen.jarvis, seen.http), (Some("memory service"), None));
        assert!(asked.try_recv().unwrap().starts_with("GET /liveness "));
    }
    // One that says nothing holds nobody up.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let quiet = [silent.local_addr().unwrap().port()];
    let seen = ports::look(&quiet);
    let seen = tokio::time::timeout(Duration::from_secs(5), seen)
        .await
        .unwrap()
        .remove(0);
    assert!(seen.open && seen.http.is_none());
    // Another program that answers the same is not JARVIS's memory, and no key is told.
    let port = {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        door.local_addr().unwrap().port()
    };
    let _asked = answering(port, page).await.unwrap();
    let desk = Desk::new("ports");
    let many: Vec<String> = (0..40).map(|n| (n + 1).to_string()).collect();
    let tool: Arc<dyn Tool> = Arc::new(ports::DevStatus(Settings::of([("JARVIS_DEV_PORTS", &*many.join(","))])));
    let got = desk
        .run("dev_status", &tool, &json!({"ports": format!("{port}")}))
        .await;
    let got: Value = serde_json::from_str(got.as_str().unwrap()).unwrap();
    assert_eq!(
        got["ports"][0]["http"],
        json!({"status": 200, "server": "api_key=[REDACTED:secret]"})
    );
    // Those of the settings when none are named, and not more than thirty.
    let got = desk.run("dev_status", &tool, &json!({"ports": " "})).await;
    let got: Value = serde_json::from_str(got.as_str().unwrap()).unwrap();
    assert_eq!(got["ports"].as_array().unwrap().len(), 30);
}

/// A PC that says what the recording says.
#[derive(Default)]
struct Told {
    graphics: Vec<Graphics>,
    screens: Vec<Screen>,
    devices: Vec<Device>,
    apps: Vec<App>,
    services: Vec<Service>,
    listeners: Vec<(Listener, String)>,
    windows: Vec<Window>,
    front: usize,
    says_nothing: bool,
    counts: std::sync::atomic::AtomicU64,
}

impl Told {
    fn told<T>(&self, it: T) -> Read<T> {
        if self.says_nothing {
            Err(NotRead::Refused("nobody answered".into()))
        } else {
            Ok(it)
        }
    }
}

impl Pc for Told {
    fn counted(&self) -> Read<Counted> {
        // A quarter of the time between two looks.
        let n = self.counts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.told(Counted {
            busy: n * 25,
            idle: n * 75,
        })
    }
    fn machine(&self, load: f64) -> Read<Machine> {
        self.told(Machine {
            platform: "win32",
            release: "10.0.19045".into(),
            version: "Windows 10 Pro".into(),
            arch: "x64",
            cpu: Processor {
                model: "Core i3".into(),
                cores: 4,
                usage_percent: load,
            },
            memory: Memory::of(12 << 30, 6 << 30),
            uptime_hours: 25.5,
            disks: vec![Disk {
                mount: r"C:\".into(),
                room: Memory::of(500 << 30, 100 << 30),
            }],
            network: vec![Address {
                name: "Ethernet".into(),
                ipv4: "192.168.1.5".into(),
                internal: false,
            }],
        })
    }
    fn windows(&self) -> Read<Vec<Window>> {
        self.told(self.windows.clone())
    }
    fn in_front(&self) -> Read<Option<Window>> {
        self.told(self.windows.get(self.front).cloned())
    }
    fn listeners(&self) -> Read<Vec<(Listener, String)>> {
        self.told(self.listeners.clone())
    }
    fn graphics(&self) -> Read<Vec<Graphics>> {
        self.told(self.graphics.clone())
    }
    fn screens(&self) -> Read<Vec<Screen>> {
        self.told(self.screens.clone())
    }
    fn devices(&self, kinds: &[Kind]) -> Read<Vec<Device>> {
        self.told(
            self.devices
                .iter()
                .filter(|one| kinds.contains(&one.kind))
                .cloned()
                .collect(),
        )
    }
    fn apps(&self) -> Read<Vec<App>> {
        self.told(self.apps.clone())
    }
    fn services(&self) -> Read<Vec<Service>> {
        self.told(self.services.clone())
    }
}

fn text(it: &Value, name: &str) -> String {
    it[name].as_str().unwrap_or_default().to_owned()
}

fn small(it: &Value, name: &str) -> i32 {
    i32::try_from(it[name].as_i64().unwrap_or_default()).unwrap()
}

fn listed(raw: &Value) -> Vec<(Listener, String)> {
    let all = raw.as_array().into_iter().flatten().map(|it| {
        let one = Listener {
            port: u16::try_from(it["port"].as_u64().unwrap()).unwrap(),
            address: text(it, "address").parse::<IpAddr>().unwrap(),
            process: small(it, "pid").unsigned_abs(),
        };
        (one, text(it, "process"))
    });
    all.collect()
}

/// What PowerShell told the old brain, as this one gets it from Windows.
fn told(section: &str, input: &Value) -> Told {
    let raw = &input["raw"];
    let items = || raw["items"].as_array().into_iter().flatten();
    let device = |it: &Value, kind| Device {
        name: text(it, "name"),
        maker: text(it, "maker"),
        kind,
        works: it["status"] == "OK",
    };
    let word = |it: &Value, name: &str| -> &'static str { Box::leak(text(it, name).into_boxed_str()) };
    let mut told = Told::default();
    match section {
        "gpu" => {
            let n = |it: &Value, name: &str| it[name].as_u64().map(|n| u32::try_from(n).unwrap());
            told.graphics = items()
                .map(|it| Graphics {
                    name: text(it, "name"),
                    driver: text(it, "driver"),
                    memory: it["memoryBytes"].as_u64(),
                    width: n(it, "width"),
                    height: n(it, "height"),
                    refresh: n(it, "refreshHz"),
                    works: it["status"] == "OK",
                })
                .collect();
        }
        "displays" => {
            told.screens = items()
                .map(|it| Screen {
                    name: text(it, "name"),
                    is_main: it["primary"] == true,
                    x: small(it, "x"),
                    y: small(it, "y"),
                    width: small(it, "width"),
                    height: small(it, "height"),
                })
                .collect();
        }
        "audio" => {
            let cards = raw["devices"]
                .as_array()
                .unwrap()
                .iter()
                .map(|it| device(it, Kind::Sound));
            let ends = raw["endpoints"]
                .as_array()
                .unwrap()
                .iter()
                .map(|it| device(it, Kind::SoundEnd));
            told.devices = cards.chain(ends).collect();
        }
        "cameras" => {
            let kind = |it: &Value| {
                if it["kind"] == "Camera" {
                    Kind::Camera
                } else {
                    Kind::Image
                }
            };
            told.devices = items().map(|it| device(it, kind(it))).collect();
        }
        "apps" => {
            told.apps = items()
                .map(|it| App {
                    name: text(it, "name"),
                    version: text(it, "version"),
                    publisher: text(it, "publisher"),
                })
                .collect();
        }
        "services" => {
            told.services = items()
                .map(|it| Service {
                    name: text(it, "name"),
                    display: text(it, "display"),
                    status: word(it, "status"),
                    start: word(it, "start"),
                })
                .collect();
        }
        "ports" => told.listeners = listed(&raw["items"]),
        "windows" => {
            told.listeners = listed(&input["ports"]);
            // Windows gives only those that are there and belong to somebody.
            told.windows = items()
                .filter_map(|it| {
                    Some(Window {
                        process: Some(small(it, "pid").unsigned_abs()).filter(|process| *process > 0)?,
                        program: text(it, "process"),
                        title: text(it, "title"),
                        handle: handle(&text(it, "hwnd"))?,
                    })
                })
                .collect();
        }
        _ => {}
    }
    told
}

#[tokio::test]
async fn the_parts_of_the_pc_are_told_as_before() {
    let desk = Desk::new("parts");
    let mut seen = 0;
    for (input, was) in cases("section") {
        seen += 1;
        let section = input["section"].as_str().unwrap();
        let pc: Arc<dyn Pc> = Arc::new(told(section, &input));
        let tool: Arc<dyn Tool> = Arc::new(WindowsOverview(pc));
        let mut given = json!({ "section": section });
        if !input["filter"].is_null() {
            given["filter"] = input["filter"].clone();
        }
        let got = desk.run("windows_overview", &tool, &given).await;
        assert_eq!(desk.tidy(&got), desk.tidy(&was), "{section}");
    }
    for (input, was) in cases("sound") {
        seen += 1;
        assert_eq!(json!(looks::role(input["sound"].as_str().unwrap())), was, "{input}");
    }
    assert_eq!(seen, 21);
    let silent: Arc<dyn Pc> = Arc::new(Told {
        says_nothing: true,
        ..Told::default()
    });
    let tool: Arc<dyn Tool> = Arc::new(WindowsOverview(silent));
    let got = desk
        .run("windows_overview", &tool, &json!({"section": "Services"}))
        .await;
    assert_eq!(desk.tidy(&got), json!({"success": false, "error": "nobody answered"}));
    #[cfg(not(windows))]
    {
        let tool: Arc<dyn Tool> = Arc::new(WindowsOverview(Arc::new(looks::ThisPc)));
        let got = desk
            .run("windows_overview", &tool, &json!({"section": "windows"}))
            .await;
        let was = json!({"success": false, "error": "This needs Windows.", "windowsOnly": true});
        assert_eq!(desk.tidy(&got), was);
    }
}

#[tokio::test]
async fn the_open_windows_are_told_as_before() {
    let desk = Desk::new("windows");
    let mut seen = 0;
    for (input, was) in cases("open") {
        seen += 1;
        let open = input["open"].as_array();
        let windows = open.into_iter().flatten().map(|it| Window {
            process: small(it, "pid").unsigned_abs(),
            program: text(it, "name"),
            title: text(it, "windowTitle"),
            handle: handle(&text(it, "hwnd")).unwrap(),
        });
        let pc: Arc<dyn Pc> = Arc::new(Told {
            windows: windows.collect(),
            front: 1,
            says_nothing: open.is_none(),
            ..Told::default()
        });
        let name = input["tool"].as_str().unwrap();
        let tool: Arc<dyn Tool> = match name {
            "get_open_apps" => Arc::new(OpenApps(pc)),
            "get_active_window" => Arc::new(ActiveWindow(pc)),
            _ => Arc::new(IsAppOpen(pc)),
        };
        let got = desk.run(name, &tool, &input["args"]).await;
        assert_eq!(desk.tidy(&got), desk.tidy(&was), "{input}");
    }
    assert_eq!(seen, 10);
}

#[tokio::test(start_paused = true)]
async fn the_machine_is_told_without_names() {
    let desk = Desk::new("machine");
    let pc: Arc<dyn Pc> = Arc::new(Told::default());
    let tool: Arc<dyn Tool> = Arc::new(SystemOverview(pc.clone()));
    let got = desk.run("system_overview", &tool, &json!({})).await;
    let mut got: Value = serde_json::from_str(got.as_str().unwrap()).unwrap();
    assert!(got["takenAt"].take().as_str().unwrap().ends_with('Z'));
    let was = json!({
        "platform": "win32", "release": "10.0.19045", "version": "Windows 10 Pro", "arch": "x64",
        "cpu": {"model": "Core i3", "cores": 4, "usagePercent": 25.0},
        "memory": {"totalGB": 12.0, "freeGB": 6.0, "usedPercent": 50.0}, "uptimeHours": 25.5,
        "disks": [{"mount": "C:\\", "totalGB": 500.0, "freeGB": 100.0, "usedPercent": 80.0}],
        "network": [{"name": "Ethernet", "ipv4": "192.168.1.5", "internal": false}], "takenAt": null,
    });
    assert_eq!(got, was);
    // The sentence JARVIS says about it.
    let said = jarvis_core::say::commands::pc(&got.to_string());
    assert!(
        said.contains("6 of 12 GB memory free") && said.contains("100 GB free on drive C"),
        "{said}"
    );

    let tool: Arc<dyn Tool> = Arc::new(SystemInfo(pc));
    let got = desk.run("get_system_info", &tool, &json!({})).await;
    let lines: Vec<&str> = got.as_str().unwrap().lines().collect();
    assert_eq!(lines[3..], ["uptime: 25h 30m", "totalMemGB: 12 GB", "freeMemGB: 6 GB"]);
}
