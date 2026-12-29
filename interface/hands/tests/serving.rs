//! Project servers for real: small ones in Node, started, stopped and broken.

mod desk;

use std::sync::Arc;
use std::time::{Duration, Instant};

use desk::{Desk, args};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_guard::Who;
use jarvis_hands::dev::Dev;
use jarvis_hands::diagnose::{DiagnoseApp, Tab, Tabs};
use jarvis_hands::ports;
use jarvis_hands::servers::Servers;
use jarvis_models::talk::Later;
use jarvis_pc::holders::programs;
use jarvis_tools::{Look, Tool};
use serde_json::{Value, json};

fn free_port() -> u16 {
    let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    door.local_addr().unwrap().port()
}

/// Answers on PORT, writes the number of its child, and ends with code 3 when it is asked for /crash.
const SERVER: &str = r#"
const { spawn } = require('child_process');
const child = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { stdio: 'ignore' });
require('fs').writeFileSync('child.txt', String(child.pid));
const port = Number(process.env.PORT);
require('http').createServer((request, answer) => {
  if (request.url === '/crash') { console.error('Error: the database is gone'); process.exit(3); }
  answer.end('<title>My shop</title>');
}).listen(port, '127.0.0.1', () => console.log(`ready on http://localhost:${port}/`));
"#;

struct Place {
    desk: Desk,
    servers: Arc<Servers>,
    dev: Arc<dyn Tool>,
}

impl Place {
    /// A project "web" with `server.js`. `to_start`: how long a server may need, in ms.
    fn new(name: &str, server: &str, to_start: u32) -> Self {
        let desk = Desk::new(name);
        let projects = desk.work.join("projects");
        std::fs::create_dir_all(&projects).unwrap();
        let settings = Settings::of([
            ("JARVIS_LEVEL2_POLICY", "ask"),
            ("JARVIS_PROJECT_DIRS", projects.to_str().unwrap()),
            // Nobody else's server on this PC is in the way.
            ("JARVIS_DEV_PORTS", &free_port().to_string()),
            ("JARVIS_DEV_SERVER_START_MS", &to_start.to_string()),
            ("JARVIS_DEV_RUN_TIMEOUT_MS", "3000"),
        ]);
        let desk = desk.set(settings);
        let scripts = json!({"dev": "node server.js", "test": "node slow.js"});
        desk.put("projects/web/package.json", &json!({"scripts": scripts}).to_string());
        desk.put("projects/web/server.js", server);
        let servers = Arc::new(Servers::new(&desk.settings));
        let dev: Arc<dyn Tool> = Arc::new(Dev::new(servers.clone(), &desk.settings));
        Self { desk, servers, dev }
    }

    async fn does(&self, given: Value, stop: &Stop) -> Value {
        let (all, who) = (args(&given), Who::default());
        let work = self.desk.let_through("data_tools", &all, &who, stop).await.unwrap();
        let text = self.dev.clone().run(work).await.unwrap();
        let report: Value = serde_json::from_str(&text).unwrap();
        println!("{report:#}");
        // The look afterwards says what the tool saw.
        if report["check"].is_object() {
            let look = self.dev.look(&args(&given), &text).await.unwrap().unwrap();
            let is_good = report["check"]["status"] == "verified";
            assert_eq!(matches!(look, Look::Verified(_)), is_good);
        }
        report
    }

    async fn start(&self, port: u16) -> Value {
        let given = json!({"action": "start_server", "project": "web", "port": port});
        self.does(given, &Stop::new()).await
    }

    async fn child(&self) -> u32 {
        let file = self.desk.work.join("projects/web/child.txt");
        until("the child", || std::fs::read_to_string(&file).ok()?.parse().ok()).await
    }

    fn evidence(report: &Value) -> &str {
        report["check"]["evidence"].as_str().unwrap()
    }
}

async fn until<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(Instant::now() < end, "not in time: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn runs(process: u32) -> bool {
    programs().unwrap().get(&process).is_some_and(|name| name == "node")
        && std::fs::read_to_string(format!("/proc/{process}/stat")).map_or(cfg!(windows), |line| !line.contains(") Z "))
}

/// Wine does not say who listens on a port.
fn says_who_listens() -> bool {
    std::env::var_os("WINEPREFIX").is_none()
}

#[tokio::test]
async fn a_server_is_started_seen_and_stopped_with_all_it_started() {
    let place = Place::new("serving", SERVER, 30_000);
    let port = free_port();
    let report = place.start(port).await;
    let process = report["pid"].as_u64().unwrap();
    assert_eq!(report["port"], port);
    if says_who_listens() {
        assert_eq!(report["check"]["status"], "verified");
        let evidence = Place::evidence(&report);
        assert!(evidence.contains(&format!("it answers on port {port} (HTTP 200), held by process ")));
    } else {
        assert_eq!(report["check"]["status"], "unverifiable");
        assert!(Place::evidence(&report).contains("the port list names no process"));
    }
    let child = place.child().await;
    assert!(runs(child));
    // What the guard and a repair ask about it.
    let web = place.desk.work.join("projects").join("web");
    assert!(place.servers.is_own(process) && !place.servers.is_own(1) && place.servers.is_served(port));
    assert!(place.servers.has_run(web.to_str().unwrap(), "dev"));
    assert_eq!(
        place.servers.on_port(port).unwrap().process.map(u64::from),
        Some(process)
    );

    let list = place.does(json!({"action": "servers"}), &Stop::new()).await;
    assert_eq!(list["servers"][0]["answering"], true);
    assert_eq!(
        (&list["servers"][0]["pid"], &list["stopped"]),
        (&json!(process), &json!([]))
    );
    // The same port once more: said, and nothing begins.
    let again = place.start(port).await;
    assert_eq!(again["error"], format!("Port {port} is already in use."));

    let given = json!({"action": "stop_server", "project": "web"});
    let report = place.does(given.clone(), &Stop::new()).await;
    assert_eq!(
        (&report["check"]["status"], &report["did"]),
        (&json!("verified"), &json!("stopped 1 server"))
    );
    let stopped = &report["stops"][0];
    assert_eq!(
        (&stopped["outcome"], &stopped["portClosed"]),
        (&json!("forced"), &json!(true))
    );
    assert!(Place::evidence(&report).contains(&format!("process {process} (port {port}): stopped, port closed")));
    let gone = stopped["processes"].as_array().unwrap();
    assert!(
        gone.iter().any(|one| one["pid"] == child && one["ended"] == true),
        "{gone:?}"
    );
    assert!(!runs(child) && !ports::is_open(port).await);
    assert!(!place.servers.is_own(process) && !place.servers.is_served(port));
    let list = place.does(json!({"action": "servers"}), &Stop::new()).await;
    assert_eq!(
        (&list["servers"], &list["stopped"][0]["exit"]["by"]),
        (&json!([]), &json!("jarvis"))
    );
    let report = place.does(given, &Stop::new()).await;
    assert!(
        report["error"]
            .as_str()
            .unwrap()
            .starts_with("JARVIS started no server in ")
    );
}

#[tokio::test]
async fn one_server_is_stopped_and_its_neighbour_goes_on() {
    let place = Place::new("neighbours", SERVER, 30_000);
    let shop = json!({"scripts": {"dev": "node ../web/server.js"}}).to_string();
    place.desk.put("projects/shop/package.json", &shop);
    let (one, two) = (free_port(), free_port());
    let web = place.start(one).await["pid"].clone();
    let given = json!({"action": "start_server", "project": "shop", "port": two});
    let shop = place.does(given, &Stop::new()).await["pid"].clone();
    let given = json!({"action": "stop_server", "pid": web});
    let report = place.does(given.clone(), &Stop::new()).await;
    assert_eq!(
        (&report["stopped"], &report["check"]["status"]),
        (&json!([web]), &json!("verified"))
    );
    assert!(!ports::is_open(one).await && ports::is_open(two).await);
    assert!(place.servers.is_own(shop.as_u64().unwrap()));
    // Its number is nobody's any more.
    let again = place.does(given, &Stop::new()).await;
    assert!(again["error"].as_str().unwrap().ends_with("is not one of them."));
}

struct OneTab(u16);

impl Tabs for OneTab {
    fn open(&self) -> Later<'_, Option<Vec<Tab>>> {
        let url = format!("http://localhost:{}/", self.0);
        let own = Tab {
            id: "T1".into(),
            title: "My shop".into(),
            url,
            error: Some("ERR_CONNECTION_REFUSED".into()),
            ..Tab::default()
        };
        let settings = Tab {
            url: "chrome://settings".into(),
            ..own.clone()
        };
        // The same port at another place is not this PC's.
        let far = Tab {
            id: "T2".into(),
            url: format!("http://example.com:{}/", self.0),
            ..own.clone()
        };
        Box::pin(async move { Some(vec![own, settings, far]) })
    }
}

#[tokio::test]
async fn a_server_that_breaks_is_explained() {
    let place = Place::new("breaking", SERVER, 30_000);
    // One of the ports that are looked at anyway: told once.
    let port = place.servers.watched[0];
    let process = place.start(port).await["pid"].clone();
    let child = place.child().await;
    {
        use std::io::{Read as _, Write as _};
        let mut line = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        line.write_all(b"GET /crash HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        // Until it hangs up. On Windows that can be an error.
        let _ = line.read_to_end(&mut Vec::new());
    }
    let tabs = Arc::new(OneTab(port));
    let tool: Arc<dyn Tool> = Arc::new(DiagnoseApp {
        servers: place.servers.clone(),
        tabs,
    });
    let found = place.desk.run("diagnose_app", &tool, &json!({})).await;
    let found: Value = serde_json::from_str(found.as_str().unwrap()).unwrap();
    println!("{found:#}");
    let fault = &found["faults"][0];
    let says = format!(
        "the web server on port {port} stopped by itself (exit code 3), so the tab for it shows an error page \
         (connection refused)"
    );
    assert_eq!(
        (&fault["text"], &fault["line"]),
        (&json!(says), &json!("Error: the database is gone"))
    );
    let repairs: Vec<&Value> = fault["repairs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| &r["args"])
        .collect();
    let web = place.desk.work.join("projects").join("web");
    let start = json!({"action": "start_server", "project": web.to_str().unwrap(), "script": "dev", "port": port});
    assert_eq!(repairs, [&start, &json!({"action": "reload", "tab": "T1"})]);
    assert_eq!(
        (found["tabs"].as_array().unwrap().len(), &found["servers"][0]["pid"]),
        (2, &process)
    );
    assert_eq!((&found["tabs"][1]["port"], &found["ports"]), (&Value::Null, &json!([])));
    // What it left running is gone too, and it can be started again.
    until("the end of the child", || (!runs(child)).then_some(())).await;
    assert_eq!(place.servers.on_port(port).unwrap().process, None);
    let again = place.does(start, &Stop::new()).await;
    assert_eq!(again["port"], port);
}

#[tokio::test]
async fn a_server_that_does_not_begin_is_told_with_its_words() {
    let place = Place::new(
        "not-beginning",
        "console.error('no database'); process.exit(4);",
        30_000,
    );
    let report = place.start(free_port()).await;
    assert_eq!(report["check"]["status"], "failed");
    // npm gives its own code for that, or the same.
    assert!(Place::evidence(&report).starts_with("the server stopped at once (exit code "));
    assert!(report["output"].as_str().unwrap().contains("no database"));
    assert!(place.servers.running().is_empty());
}

#[tokio::test]
async fn a_port_of_somebody_else_is_not_the_servers() {
    // It names two ports and opens none: one was open before, the other one is opened by this test.
    let (before, after) = (std::net::TcpListener::bind("127.0.0.1:0").unwrap(), free_port());
    let taken = before.local_addr().unwrap().port();
    let server = format!(
        "console.log('on http://localhost:{taken}/ and http://127.0.0.1:{after}/'); setInterval(() => {{}}, 1000);"
    );
    let place = Place::new("others", &server, 5_000);
    let other = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1200));
        std::net::TcpListener::bind(("127.0.0.1", after)).unwrap()
    });
    let report = place
        .does(json!({"action": "start_server", "project": "web"}), &Stop::new())
        .await;
    let _other = other.join().unwrap();
    if says_who_listens() {
        let evidence = Place::evidence(&report);
        assert_eq!(report["check"]["status"], "failed");
        let own = std::process::id();
        for part in [
            "no port of its own answered within 5 seconds",
            &format!("port {taken}, which it named, was already in use before the start"),
            &format!("port {after} answers, but process {own} holds it, not the started server"),
            "JARVIS stopped it (process ",
        ] {
            assert!(evidence.contains(part), "{part}: {evidence}");
        }
        assert!(place.servers.running().is_empty());
    } else {
        // Nobody can say whose it is, and that is what is told.
        assert_eq!(report["check"]["status"], "unverifiable");
    }
}

#[tokio::test]
async fn a_stop_in_the_middle_leaves_nothing_behind() {
    let server = "require('fs').writeFileSync('child.txt', String(process.pid)); setInterval(() => {}, 1000);";
    let place = Place::new("middle", server, 30_000);
    let stop = Stop::new();
    let begun = Instant::now();
    let given = json!({"action": "start_server", "project": "web"});
    let (report, own) = tokio::join!(place.does(given.clone(), &stop), async {
        let own = place.child().await;
        assert!(runs(own));
        stop.stop("enough");
        own
    });
    assert!(Place::evidence(&report).contains("JARVIS's time for this step ran out after"));
    assert!(!runs(own) && place.servers.running().is_empty());
    assert!(begun.elapsed() < Duration::from_secs(20));
    let report = place.does(given.clone(), &stop).await;
    assert!(report["error"].as_str().unwrap().ends_with("nothing was started."));

    // Nobody waits for the answer any more: the server ends all the same.
    let _ = std::fs::remove_file(place.desk.work.join("projects/web/child.txt"));
    let quiet = Stop::new();
    let own = tokio::select! {
        report = place.does(given, &quiet) => panic!("{report}"),
        own = place.child() => own,
    };
    until("its end", || (!runs(own)).then_some(())).await;
}

#[tokio::test]
async fn a_script_that_takes_too_long_ends_with_its_children() {
    let place = Place::new("slow", "", 1_000);
    let slow = SERVER.replace("process.env.PORT", &free_port().to_string());
    place.desk.put("projects/web/slow.js", &slow);
    let report = place
        .does(
            json!({"action": "run", "project": "web", "script": "test"}),
            &Stop::new(),
        )
        .await;
    assert_eq!((&report["timedOut"], &report["exitCode"]), (&json!(true), &Value::Null));
    assert!(
        report["output"]
            .as_str()
            .unwrap()
            .contains("ready on http://localhost:")
    );
    assert_eq!(Place::evidence(&report), "the script was stopped after 3 seconds");
    let child = place.child().await;
    until("the end of the child", || (!runs(child)).then_some(())).await;
}

#[tokio::test]
async fn what_a_script_leaves_running_goes_on() {
    let place = Place::new("leaving", "", 1_000);
    let leaves = "const { spawn } = require('child_process');
        // On Windows Node ends its children with itself, when they are not on their own.
        const detached = process.platform === 'win32';
        const child = spawn(process.execPath, ['-e', 'setTimeout(() => {}, 6000)'], { stdio: 'ignore', detached });
        require('fs').writeFileSync('child.txt', String(child.pid));
        child.unref();";
    place.desk.put("projects/web/slow.js", leaves);
    let report = place
        .does(
            json!({"action": "run", "project": "web", "script": "test"}),
            &Stop::new(),
        )
        .await;
    assert_eq!((&report["timedOut"], &report["exitCode"]), (&json!(false), &json!(0)));
    let child = place.child().await;
    assert!(runs(child), "it was ended with the script");
    until("its own end", || (!runs(child)).then_some(())).await;
}

#[tokio::test]
async fn a_command_ends_when_jarvis_is_stopped_and_stays_in_its_folder() {
    let place = Place::new("command-stop", "", 1_000);
    let script = json!({"scripts": {"test": "node wait.js"}}).to_string();
    place.desk.put("package.json", &script);
    place.desk.put(
        "wait.js",
        "require('fs').writeFileSync('projects/web/child.txt', String(process.pid)); setInterval(() => {}, 1000);",
    );
    let tool: Arc<dyn Tool> = Arc::new(jarvis_hands::command::RunCommand);
    let (stop, who) = (Stop::new(), Who::default());
    let given = args(&json!({"command": "npm run test"}));
    let work = place.desk.let_through("data_tools", &given, &who, &stop).await.unwrap();
    let (said, own) = tokio::join!(tool.clone().run(work), async {
        let own = place.child().await;
        stop.stop("enough");
        own
    });
    assert_eq!(said.unwrap(), "Error: ABORTED");
    until("its end", || (!runs(own)).then_some(())).await;

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/", place.desk.work.join("out")).unwrap();
        let given = args(&json!({"command": "git status", "workingDir": "out"}));
        let work = place
            .desk
            .let_through("data_tools", &given, &who, &Stop::new())
            .await
            .unwrap();
        let said = tool.run(work).await.unwrap();
        assert!(said.ends_with("is outside the project workspace."), "{said}");
    }
}
