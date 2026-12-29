//! The project servers JARVIS started (`tools/devTools.ts`). Each runs in a cage
//! (`jarvis_pc::cage`): it ends with everything it started when it is stopped,
//! and also when JARVIS crashes. A server counts as started when a port that
//! nobody had before answers, and a program in its own cage holds that port.

use std::collections::{HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::join_all;
use jarvis_base::pattern;
use jarvis_base::pattern::Pattern;
use jarvis_base::secrets::redact;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_base::text::first;
use jarvis_base::time::{iso, now_ms};
use jarvis_core::plan::recover;
use jarvis_guard::projects::{Scripts, script_text};
use jarvis_pc::cage::{Cage, Held};
use jarvis_pc::holders::{Listener, listeners};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt as _};
use tokio::process::Child;
use tokio::sync::watch;
use tokio::time::{Instant, sleep, timeout};

use crate::ports;
use crate::report::Report;
use crate::run::{Line, Shell};

/// Between two looks whether it answers.
const LOOK: Duration = Duration::from_millis(250);
const TO_END: Duration = Duration::from_secs(10);
/// The same when the time of the call is over: only as long as somebody still waits.
const TO_END_LATE: Duration = Duration::from_millis(1500);
const TO_CLOSE: Duration = Duration::from_secs(3);
/// A slow PC writes the end of a program down a moment after it.
pub const TO_SETTLE: Duration = Duration::from_secs(2);
const MOST_LINES: usize = 200;
const LAST_LINES: usize = 20;

/// The scripts in the project's package.json.
pub fn scripts(project: &str) -> Scripts {
    let text = std::fs::read(Path::new(project).join("package.json")).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let mut all: Value = serde_json::from_str(text.trim_start_matches('\u{FEFF}')).unwrap_or_default();
    match all["scripts"].take() {
        Value::Object(scripts) => scripts,
        _ => Scripts::new(),
    }
}

/// Which program runs the scripts of a project.
pub fn manager(project: &str) -> &'static str {
    let has = |name| Path::new(project).join(name).exists();
    if has("pnpm-lock.yaml") {
        "pnpm"
    } else if has("yarn.lock") {
        "yarn"
    } else {
        "npm"
    }
}

/// The last `most` lines that are not empty, without keys.
pub fn tail<'t>(lines: impl DoubleEndedIterator<Item = &'t str>, most: usize) -> String {
    let mut last: Vec<&str> = lines.rev().filter(|line| !line.trim().is_empty()).take(most).collect();
    last.reverse();
    let text = redact(&last.join("\n"));
    let cut = text.char_indices().rev().nth(5_999).map_or(0, |(at, _)| at);
    text[cut..].to_owned()
}

/// How a server ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Exit {
    pub code: Option<i32>,
    pub at: String,
    /// "jarvis", or "itself": a mistake in it, or somebody else ended it.
    pub by: &'static str,
}

#[derive(Default)]
struct State {
    port: Option<u16>,
    is_stopping: bool,
    exit: Option<Exit>,
    lines: VecDeque<String>,
}

pub struct Server {
    pub process: u32,
    pub project: String,
    pub script: String,
    pub since: String,
    state: Mutex<State>,
    cage: Cage,
    /// Becomes true when it has ended and its last lines are here.
    over: watch::Receiver<bool>,
}

impl Server {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn port(&self) -> Option<u16> {
        self.state().port
    }

    pub fn exit(&self) -> Option<Exit> {
        self.state().exit.clone()
    }

    pub fn runs(&self) -> bool {
        self.state().exit.is_none()
    }

    fn output(&self, most: usize) -> String {
        let state = self.state();
        tail(state.lines.iter().map(String::as_str), most)
    }

    /// Its last lines, for the diagnosis.
    pub fn last_lines(&self) -> Vec<String> {
        let last = self.output(LAST_LINES);
        let last = last.split('\n').filter(|line| !line.is_empty());
        last.map(|line| first(line, 200).to_owned()).collect()
    }

    async fn listen(&self, from: Option<impl AsyncRead + Unpin>) {
        let Some(mut from) = from else { return };
        let (mut piece, mut rest) = ([0; 4096], Vec::new());
        while let Ok(n @ 1..) = from.read(&mut piece).await {
            rest.extend_from_slice(&piece[..n]);
            loop {
                let end = rest.iter().position(|b| *b == b'\n').map(|at| at + 1);
                // A server that never ends its line does not fill the memory.
                let end = end.or_else(|| (rest.len() > 16 * 1024).then_some(rest.len()));
                let Some(end) = end else { break };
                let line: Vec<u8> = rest.drain(..end).collect();
                self.keep(&line);
            }
        }
        self.keep(&rest);
    }

    fn keep(&self, line: &[u8]) {
        let line = String::from_utf8_lossy(line);
        let line = line.trim_end();
        if line.is_empty() {
            return;
        }
        let mut state = self.state();
        state.lines.push_back(line.to_owned());
        if state.lines.len() > MOST_LINES {
            state.lines.pop_front();
        }
    }

    /// Until it ends. Then what it left running ends as well.
    async fn watch(self: Arc<Self>, mut child: Child, over: watch::Sender<bool>) {
        let (out, err) = (child.stdout.take(), child.stderr.take());
        let end = async {
            let code = child.wait().await.ok().and_then(|status| status.code());
            {
                let mut state = self.state();
                state.exit = Some(Exit {
                    code,
                    at: iso(now_ms()),
                    by: if state.is_stopping { "jarvis" } else { "itself" },
                });
            }
            if let Err(e) = self.cage.end() {
                tracing::warn!("what the server {} left running was not ended: {e}", self.process);
            }
        };
        tokio::join!(end, self.listen(out), self.listen(err));
        let _ = over.send(true);
    }

    /// Whether it ends within that time, with its last lines.
    pub async fn is_over(&self, limit: Duration) -> bool {
        let mut over = self.over.clone();
        matches!(timeout(limit, over.wait_for(|over| *over)).await, Ok(Ok(_)))
    }

    /// Ends it with everything in its cage, and looks until all of it is gone.
    async fn end(&self, stop: &Stop) -> Ended {
        self.state().is_stopping = true;
        let mut held: Vec<Held> = Vec::new();
        let begun = Instant::now();
        let mut ended = Ended::default();
        loop {
            let look = || -> std::io::Result<Vec<Held>> {
                // Ended also when Windows does not let JARVIS look at one of them.
                let there = self.cage.take_hold();
                self.cage.end()?;
                there
            };
            match look() {
                Ok(there) => {
                    ended.refused = None;
                    ended.is_empty = there.is_empty();
                    // One can have been started while the others were ended.
                    for one in there {
                        if !held.iter().any(|known| known.process == one.process) {
                            held.push(one);
                        }
                    }
                }
                Err(e) => ended.refused = Some(e.to_string()),
            }
            ended.programs = held
                .iter()
                .map(|one| (one.process, one.has_ended().unwrap_or(false)))
                .collect();
            let is_late = stop.is_stopped();
            let limit = if is_late { TO_END_LATE } else { TO_END };
            if ended.is_done() || begun.elapsed() > limit {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
        // Its end is written down as this stop's.
        if ended.is_done() {
            self.is_over(Duration::from_secs(1)).await;
        }
        ended.is_root_gone = !self.runs();
        ended.is_late = stop.is_stopped();
        ended
    }
}

/// What a stop found.
#[derive(Clone, Debug, Default)]
struct Ended {
    /// Each program that was in the cage, and whether it is gone.
    programs: Vec<(u32, bool)>,
    is_empty: bool,
    refused: Option<String>,
    is_root_gone: bool,
    /// The time of the call was over before.
    is_late: bool,
}

impl Ended {
    fn is_done(&self) -> bool {
        self.is_empty && self.refused.is_none() && self.programs.iter().all(|(_, gone)| *gone)
    }

    fn left(&self) -> Vec<u32> {
        let left = self.programs.iter().filter(|(_, gone)| !gone);
        left.map(|(process, _)| *process).collect()
    }

    /// "all 3 processes in its Windows job were confirmed terminated, …"
    fn words(&self) -> String {
        const NOT: &str = "complete cleanup could not be verified";
        if let Some(why) = &self.refused {
            return format!("{NOT}: Windows did not do it ({why})");
        }
        if !self.is_done() {
            return format!("{NOT}: Windows was told to end everything in its job, but not all of it was seen to end");
        }
        match self.programs.len() {
            0 | 1 => {
                "the one process in its Windows job was confirmed terminated, through a handle on that exact process"
                    .into()
            }
            n => format!(
                "all {n} processes in its Windows job were confirmed terminated, each through a handle on that exact \
                 process"
            ),
        }
    }
}

fn numbers(all: &[u32]) -> String {
    let all: Vec<String> = all.iter().map(u32::to_string).collect();
    let word = if all.len() == 1 { "process" } else { "processes" };
    format!("{word} {}", all.join(", "))
}

/// Ends a server that never became one, also when nobody waits for it any more.
struct Trying(Option<Arc<Server>>);

impl Drop for Trying {
    fn drop(&mut self) {
        if let Some(server) = self.0.take() {
            server.state().is_stopping = true;
            let _ = server.cage.end();
        }
    }
}

pattern!(
    /// An address of this PC in what a server writes.
    OWN_ADDRESS,
    r"(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]):(\d{2,5})",
    "g"
);

fn named_in(text: &str, rule: &Pattern) -> Vec<u16> {
    rule.all(text).filter_map(|hit| hit.text(1).parse().ok()).collect()
}

/// Asking who holds a port can wait for the disk.
async fn holders() -> Result<Vec<Listener>, String> {
    let asked = tokio::task::spawn_blocking(listeners).await;
    asked.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}

pub struct Servers {
    all: Mutex<Vec<Arc<Server>>>,
    /// The last server on each port, in the order in which the ports came up.
    known: Mutex<Vec<(u16, Arc<Server>)>>,
    /// Scripts that ran since JARVIS started: the same one, unchanged, is not asked about again.
    ran: Mutex<HashSet<String>>,
    pub watched: Vec<u16>,
    to_start: Duration,
}

/// Before the server is one, there is nothing to report.
const NOT_BEGUN: &str = "JARVIS's time for this step ran out before the server was started; nothing was started.";

impl Servers {
    pub fn new(settings: &Settings) -> Self {
        Self {
            all: Mutex::default(),
            known: Mutex::default(),
            ran: Mutex::default(),
            watched: ports::watched(settings),
            to_start: Duration::from_millis(settings.amount("JARVIS_DEV_SERVER_START_MS", 30_000.0) as u64),
        }
    }

    /// The time a start needs: until it answers, and the looks before and after.
    pub fn time_to_start(&self) -> Duration {
        self.to_start + Duration::from_secs(15)
    }

    fn all(&self) -> Vec<Arc<Server>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn running(&self) -> Vec<Arc<Server>> {
        self.all().into_iter().filter(|server| server.runs()).collect()
    }

    pub fn known(&self) -> Vec<(u16, Arc<Server>)> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    // What the guard and the repair of a failed step ask.

    pub fn is_own(&self, process: u64) -> bool {
        self.running().iter().any(|server| u64::from(server.process) == process)
    }

    pub fn is_served(&self, port: u16) -> bool {
        self.running().iter().any(|server| server.port() == Some(port))
    }

    pub fn on_port(&self, port: u16) -> Option<recover::Server> {
        let (_, server) = self.known().into_iter().find(|(known, _)| *known == port)?;
        Some(recover::Server {
            project: server.project.clone(),
            script: server.script.clone(),
            process: server.runs().then_some(server.process),
        })
    }

    fn key(project: &str, script: &str) -> String {
        let real = std::fs::canonicalize(project).map_or_else(|_| project.to_owned(), |p| p.to_string_lossy().into());
        format!("{real}\0{script}\0{}", script_text(&scripts(project), script))
    }

    pub fn has_run(&self, project: &str, script: &str) -> bool {
        let ran = self.ran.lock().unwrap_or_else(PoisonError::into_inner);
        ran.contains(&Self::key(project, script))
    }

    /// The owner said yes to this script, as it is now.
    pub fn runs_now(&self, project: &str, script: &str) {
        let mut ran = self.ran.lock().unwrap_or_else(PoisonError::into_inner);
        ran.insert(Self::key(project, script));
    }

    fn begin(&self, project: &str, script: &str, port: Option<u16>) -> Result<Arc<Server>, String> {
        let port = port.map(|port| port.to_string());
        let mut with = vec![("BROWSER", "none"), ("FORCE_COLOR", "0")];
        with.extend(port.as_deref().map(|port| ("PORT", port)));
        let line = format!("{} run {script}", manager(project));
        let line = Line {
            line: &line,
            by: Shell::Cmd,
            folder: Path::new(project),
            with: &with,
        };
        let (child, cage) = line.start()?;
        let (over, is_over) = watch::channel(false);
        let server = Arc::new(Server {
            process: child.id().unwrap_or_default(),
            project: project.to_owned(),
            script: script.to_owned(),
            since: iso(now_ms()),
            state: Mutex::default(),
            cage,
            over: is_over,
        });
        tokio::spawn(Arc::clone(&server).watch(child, over));
        let mut all = self.all.lock().unwrap_or_else(PoisonError::into_inner);
        // One that has ended is still known by its port.
        all.retain(|server| server.runs());
        all.push(Arc::clone(&server));
        Ok(server)
    }

    /// Starts a server and waits until it answers.
    ///
    /// # Errors
    /// Nothing was started, and why.
    pub async fn start(&self, project: &str, script: &str, port: Option<u16>, stop: &Stop) -> Result<Report, String> {
        if let Some(port) = port
            && ports::is_open(port).await
        {
            return Err(format!("Port {port} is already in use."));
        }
        // None of the ports that are taken now can be the new server's.
        let mut before: HashSet<u16> = holders().await.unwrap_or_default().iter().map(|one| one.port).collect();
        for seen in join_all(
            self.watched
                .iter()
                .map(|port| async { (*port, ports::is_open(*port).await) }),
        )
        .await
        {
            before.extend(seen.1.then_some(seen.0));
        }
        if stop.is_stopped() {
            return Err(NOT_BEGUN.into());
        }
        let server = self.begin(project, script, port)?;
        let mut trying = Trying(Some(Arc::clone(&server)));
        let begun = Instant::now();
        let found = self.wait_for(&server, port, &before, stop).await;
        let folder = jarvis_base::paths::HERE.name(project).to_owned();
        let did = format!("started \"{script}\" in {folder} (process {})", server.process);
        let report = Report::default()
            .with("project", project)
            .with("script", script)
            .with("pid", server.process);
        let failed = |why: String| json!({"status": "failed", "evidence": why});

        if let Some(port) = found.port
            && !stop.is_stopped()
        {
            let page = ports::page(port).await;
            if !stop.is_stopped() && server.runs() {
                trying.0 = None;
                server.state().port = Some(port);
                self.remember(port, &server);
                let http = page.map(|page| format!(" (HTTP {})", page.status)).unwrap_or_default();
                let check = match found.holder {
                    Ok(holder) => json!({"status": "verified", "evidence": format!(
                        "it answers on port {port}{http}, held by process {holder}, started for this server"
                    )}),
                    Err(why) => json!({"status": "unverifiable", "evidence": format!(
                        "port {port} answers{http} since the start, but JARVIS could not tell which process holds it: {why}"
                    )}),
                };
                let report = report.with("port", port).with("did", did);
                return Ok(report.with("containment", "job").with("check", check));
            }
        }
        if !server.runs() {
            server.is_over(Duration::from_secs(1)).await;
            let code = server.exit().and_then(|exit| exit.code);
            let code = code.map_or_else(|| "null".into(), |code| code.to_string());
            return Ok(report.with("did", did).with("output", server.output(40)).with(
                "check",
                failed(format!("the server stopped at once (exit code {code})")),
            ));
        }
        let ended = server.end(stop).await;
        let is_late = stop.is_stopped();
        let mut why = Vec::new();
        if is_late {
            why.push(format!(
                "JARVIS's time for this step ran out after {} s",
                begun.elapsed().as_secs_f64().round()
            ));
        }
        why.extend(
            (found.used_before.iter())
                .map(|port| format!("port {port}, which it named, was already in use before the start")),
        );
        why.extend(found.others.iter().map(|(port, process)| {
            format!("port {port} answers, but process {process} holds it, not the started server")
        }));
        let within = if is_late {
            String::new()
        } else {
            format!(" within {} seconds", self.to_start.as_secs_f64())
        };
        let why = if why.is_empty() {
            String::new()
        } else {
            format!(" ({})", why.join("; "))
        };
        let end = if ended.is_done() {
            format!("JARVIS stopped it (process {})", server.process)
        } else {
            let left = Some(ended.left()).filter(|left| !left.is_empty());
            format!(
                "JARVIS could not stop {}",
                numbers(&left.unwrap_or(vec![server.process]))
            )
        };
        Ok(report.with("did", did).with("output", server.output(40)).with(
            "check",
            failed(format!("no port of its own answered{within}{why}; {end}")),
        ))
    }

    fn remember(&self, port: u16, server: &Arc<Server>) {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        match known.iter_mut().find(|(at, _)| *at == port) {
            Some((_, last)) => *last = Arc::clone(server),
            None => known.push((port, Arc::clone(server))),
        }
    }

    async fn wait_for(&self, server: &Server, asked: Option<u16>, before: &HashSet<u16>, stop: &Stop) -> Found {
        let mut found = Found {
            port: None,
            holder: Err(String::new()),
            used_before: Vec::new(),
            others: Vec::new(),
        };
        let until = Instant::now() + self.to_start;
        while Instant::now() < until && !stop.is_stopped() && server.runs() {
            sleep(LOOK).await;
            let named = named_in(&server.output(MOST_LINES), &OWN_ADDRESS);
            let mut maybe: Vec<u16> = asked.into_iter().chain(named.iter().copied()).collect();
            maybe.extend(&self.watched);
            let table = holders().await;
            // Without a name for any port the system cannot say which are the server's.
            let why = match &table {
                Err(why) => Some(why.clone()),
                Ok(all) if all.iter().all(|one| one.process == 0) => Some("the port list names no process".into()),
                Ok(_) => None,
            };
            let mut seen = HashSet::new();
            for port in maybe {
                if !seen.insert(port) {
                    continue;
                }
                if before.contains(&port) {
                    if named.contains(&port) && !found.used_before.contains(&port) {
                        found.used_before.push(port);
                    }
                    continue;
                }
                let holder = match (&table, &why) {
                    (Ok(all), None) => {
                        let mut holding = all.iter().filter(|one| one.port == port && one.process != 0).peekable();
                        let Some(first) = holding.peek().map(|one| one.process) else {
                            continue;
                        };
                        match server.cage.programs() {
                            Ok(own) => match holding.find(|one| own.contains(&one.process)) {
                                Some(one) => Ok(one.process),
                                None => {
                                    if !found.others.iter().any(|(known, _)| *known == port) {
                                        found.others.push((port, first));
                                    }
                                    continue;
                                }
                            },
                            Err(e) => Err(format!("the server's job could not be read ({e})")),
                        }
                    }
                    (_, why) => Err(why.clone().unwrap_or_default()),
                };
                if ports::is_open(port).await {
                    found.port = Some(port);
                    found.holder = holder;
                    return found;
                }
            }
        }
        found
    }

    /// Stops one server, or those of a project.
    ///
    /// # Errors
    /// None of them is JARVIS's own.
    pub async fn stop(&self, process: Option<u64>, project: Option<&str>, stop: &Stop) -> Result<Report, String> {
        let mut servers = self.running();
        if let Some(process) = process {
            servers.retain(|server| u64::from(server.process) == process);
            if servers.is_empty() {
                return Err(format!(
                    "JARVIS stops only servers it started; process {process} is not one of them."
                ));
            }
        } else {
            let project = project.unwrap_or_default();
            servers.retain(|server| server.project == project);
            if servers.is_empty() {
                return Err(format!("JARVIS started no server in {project}."));
            }
        }
        let stopped = join_all(servers.iter().map(|server| Self::stop_one(server, stop))).await;
        let processes: Vec<u32> = servers.iter().map(|server| server.process).collect();
        let good = stopped.iter().all(|one| one.is_good);
        let words: Vec<&str> = stopped.iter().map(|one| one.words.as_str()).collect();
        let s = if processes.len() == 1 { "" } else { "s" };
        Ok(Report::default()
            .with("stopped", processes.as_slice())
            .with("did", format!("stopped {} server{s}", processes.len()))
            .with(
                "stops",
                stopped.iter().map(|one| one.report.clone()).collect::<Vec<Value>>(),
            )
            .with("check", crate::report::check(good, &words.join("; "))))
    }

    async fn stop_one(server: &Server, stop: &Stop) -> StoppedOne {
        let ended = server.end(stop).await;
        let is_done = ended.is_done() && ended.is_root_gone;
        let port = server.port();
        let is_closed = match port {
            Some(port) => {
                let until = Instant::now() + if is_done { TO_CLOSE } else { Duration::ZERO };
                loop {
                    if !ports::is_open(port).await {
                        break true;
                    }
                    if Instant::now() >= until {
                        break false;
                    }
                    sleep(Duration::from_millis(50)).await;
                }
            }
            None => true,
        };
        let is_good = is_done && is_closed;
        let left = ended.left();
        let how = if is_done {
            "stopped".to_owned()
        } else if left.is_empty() {
            "still running".into()
        } else {
            format!("still running ({})", numbers(&left))
        };
        let on = port.map(|port| format!(" (port {port})")).unwrap_or_default();
        let closed = match (port, is_closed) {
            (None, _) => "",
            (_, true) => ", port closed",
            (_, false) => ", port still open",
        };
        let late = match (ended.is_late, is_good) {
            (false, _) => "",
            (_, true) => "; JARVIS's time for this step ran out during the stop",
            (_, false) => {
                "; JARVIS's time for this step ran out during the stop, so the stop timed out and is not confirmed"
            }
        };
        let root = if ended.is_root_gone { "ended" } else { "still running" };
        let outcome = match (is_good, ended.is_late) {
            (true, _) => "forced",
            (false, true) => "timeout",
            (false, false) => "failed",
        };
        let programs = ended.programs.iter();
        let programs = programs.map(|(process, gone)| json!({"pid": process, "ended": gone}));
        StoppedOne {
            is_good,
            words: format!(
                "process {}{on}: {how}{closed} (root process {root}; {}{late})",
                server.process,
                ended.words()
            ),
            report: json!({
                "pid": server.process, "port": port, "outcome": outcome, "rootEnded": ended.is_root_gone,
                "portClosed": is_closed, "processes": programs.collect::<Vec<_>>(), "stillRunning": left,
            }),
        }
    }

    /// Waits for those that are silent, and may just have ended.
    async fn settle(&self) {
        let running = self.running();
        let silent = running.iter().map(|server| async {
            if let Some(port) = server.port()
                && !ports::is_open(port).await
            {
                server.is_over(TO_SETTLE).await;
            }
        });
        join_all(silent).await;
    }

    pub async fn list(&self) -> Report {
        self.settle().await;
        let running = self.running();
        let running = running.iter().map(|server| async {
            let port = server.port();
            let is_answering = match port {
                Some(port) => ports::is_open(port).await,
                None => false,
            };
            json!({
                "pid": server.process, "project": server.project, "script": server.script, "port": port,
                "startedAt": server.since, "running": true, "answering": is_answering, "containment": "job",
            })
        });
        let running = join_all(running).await;
        let ended = self.known().into_iter().filter_map(|(port, server)| {
            Some(json!({
                "port": port, "project": server.project, "script": server.script, "pid": server.process,
                "exit": server.exit()?, "lastLines": server.last_lines(),
            }))
        });
        Report::default()
            .with("servers", running)
            .with("stopped", ended.collect::<Vec<_>>())
    }
}

struct StoppedOne {
    is_good: bool,
    words: String,
    report: Value,
}

struct Found {
    port: Option<u16>,
    /// Who holds it, or why that is not known.
    holder: Result<u32, String>,
    /// Named by the server, and taken before.
    used_before: Vec<u16>,
    /// New ones that another program holds.
    others: Vec<(u16, u32)>,
}
