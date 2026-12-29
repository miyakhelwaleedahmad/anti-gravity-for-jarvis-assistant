//! The one Obscura (`control/obscura/obscuraSupervisor.ts`): `obscura mcp`, which
//! takes a line of JSON and answers with one (the Model Context Protocol). It
//! starts when it is needed first, does one thing at a time, and ends after five
//! minutes without work, and with JARVIS.
//!
//! Only the 22 reviewed tools are ever sent, whoever asks. What was under way
//! when it stopped or fell silent has an unknown outcome and is not sent again.

use std::process::Stdio;
use std::sync::{Arc, LazyLock, Mutex, PoisonError, Weak};
use std::time::Duration;

use jarvis_base::settings::Settings;
use jarvis_base::text::first;
use jarvis_base::{pattern, replaced};
use jarvis_core::plan::run::OUTCOME_UNKNOWN;
use jarvis_pc::cage::Cage;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::time::{Instant, timeout, timeout_at};

/// The version of the protocol that Obscura v0.2.9 speaks, and the only one offered.
const PROTOCOL: &str = "2024-11-05";
/// The longest answer.
pub const MOST: usize = 10 * 1024 * 1024;

/// What Obscura gets of JARVIS's environment: where things are. No key, and none of its own settings.
const PASSED: [&str; 18] = [
    "APPDATA",
    "HOMEDRIVE",
    "HOMEPATH",
    "LOCALAPPDATA",
    "PATH",
    "PROCESSOR_ARCHITECTURE",
    "PROGRAMFILES",
    "SYSTEMDRIVE",
    "SYSTEMROOT",
    "TEMP",
    "TMP",
    "USERNAME",
    "USERPROFILE",
    "HOME",
    "LOGNAME",
    "SHELL",
    "TERM",
    "USER",
];

/// A tool of Obscura that JARVIS may use, with its inputs as they were when it was reviewed.
#[derive(Clone, Debug, Deserialize)]
pub struct Allowed {
    pub name: String,
    pub kind: String,
    pub schema: Value,
}

pub static ALLOWED: LazyLock<Vec<Allowed>> =
    LazyLock::new(|| serde_json::from_str(include_str!("allowed.json")).unwrap_or_default());

pub fn allowed(name: &str) -> Option<&'static Allowed> {
    ALLOWED.iter().find(|one| one.name == name)
}

/// How long things may take, and how often it may stop.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub to_start: Duration,
    /// Above Obscura's own 30 seconds for a page, so that its answer comes first.
    pub to_answer: Duration,
    pub idle: Duration,
    pub crashes: usize,
    pub within: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            to_start: Duration::from_secs(30),
            to_answer: Duration::from_secs(40),
            idle: Duration::from_secs(5 * 60),
            crashes: 3,
            within: Duration::from_secs(5 * 60),
        }
    }
}

/// How it is started: the program and its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub file: String,
    pub args: Vec<String>,
}

impl Program {
    /// `<JARVIS_OBSCURA_PATH> mcp`, and nothing else.
    ///
    /// # Errors
    /// Obscura is not set up on this PC.
    pub fn of(settings: &Settings) -> Result<Self, String> {
        let raw = settings.text("JARVIS_OBSCURA_PATH").unwrap_or_default().trim();
        let raw = raw
            .strip_prefix('"')
            .and_then(|raw| raw.strip_suffix('"'))
            .unwrap_or(raw);
        if raw.is_empty() {
            return Err(
                "Obscura is not set up: set JARVIS_OBSCURA_PATH in .env to the full path of obscura.exe.".into(),
            );
        }
        let here = std::env::current_dir().unwrap_or_default();
        let file = jarvis_base::paths::HERE.resolve(&here.to_string_lossy(), raw);
        let name = jarvis_base::paths::HERE.name(&file);
        if !matches!(name.to_lowercase().as_str(), "obscura.exe" | "obscura") {
            return Err(format!("JARVIS_OBSCURA_PATH must point to obscura.exe, not {name}."));
        }
        match std::fs::metadata(&file) {
            Err(_) => Err(format!("Obscura was not found at {file} (JARVIS_OBSCURA_PATH).")),
            Ok(is) if !is.is_file() => Err(format!("JARVIS_OBSCURA_PATH is a folder, not obscura.exe: {file}.")),
            Ok(_) => Ok(Self {
                file,
                args: vec!["mcp".into()],
            }),
        }
    }
}

/// Why nothing came back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub why: String,
    /// It may have happened: it is never sent again.
    pub is_unknown: bool,
}

fn no(why: impl Into<String>) -> Trouble {
    Trouble {
        why: why.into(),
        is_unknown: false,
    }
}

/// What Obscura said to a call.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub is_error: bool,
    pub text: String,
    /// Pictures, as text.
    pub images: Vec<String>,
}

#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase")]
#[derive(Default)]
struct Said {
    content: Vec<Block>,
    is_error: bool,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Block {
    r#type: String,
    text: Option<String>,
    data: Option<String>,
    mime_type: Option<String>,
}

/// Why no answer was read.
enum Lost {
    /// The line has ended, or an answer was too long to be read.
    Over,
    Late,
}

pattern!(
    WINDOWS_PATH,
    r#"(^|.)((?:[A-Za-z]:|\\\\[^\\\s]+\\[^\\\s]+)\\(?:[^\\/:*?"<>|\r\n]+\\)*[^\\/:*?"<>|\r\n\s]+)"#,
    "g"
);
// Not "and/or", and not in a web address.
pattern!(UNIX_PATH, r#"(^|[^\w.~:/])(/(?:[^/\r\n:"'()]+/)+[^/\s:"'()]+)"#, "g");

/// A text of Obscura without the folders of this PC.
pub fn without_folders(text: &str) -> String {
    let mut text = text.to_owned();
    for rule in [&WINDOWS_PATH, &UNIX_PATH] {
        let paths: Vec<String> = rule.all(&text).map(|hit| hit.text(2).to_owned()).collect();
        for path in paths {
            let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
            text = text.replace(&path, name);
        }
    }
    text
}

struct Live {
    child: Child,
    cage: Cage,
    input: Option<ChildStdin>,
    from: BufReader<ChildStdout>,
    next: u64,
    /// Its own list of tools.
    tools: Vec<Value>,
}

impl Live {
    async fn say(&mut self, message: &Value) -> Result<(), Lost> {
        let input = self.input.as_mut().ok_or(Lost::Over)?;
        let line = format!("{message}\n");
        input.write_all(line.as_bytes()).await.map_err(|_| Lost::Over)
    }

    /// One line, not longer than the limit.
    async fn hear(&mut self) -> Result<Vec<u8>, Lost> {
        let mut line = Vec::new();
        loop {
            let piece = self.from.fill_buf().await.map_err(|_| Lost::Over)?;
            if piece.is_empty() {
                return Err(Lost::Over);
            }
            let end = piece.iter().position(|sign| *sign == b'\n');
            let n = end.unwrap_or(piece.len());
            line.extend_from_slice(&piece[..n]);
            self.from.consume(end.map_or(n, |end| end + 1));
            if line.len() > MOST {
                return Err(Lost::Over);
            }
            if end.is_some() {
                return Ok(line);
            }
        }
    }

    /// Asks, and waits for the answer to just this question.
    async fn ask(&mut self, method: &str, params: Value, until: Instant) -> Result<Value, Lost> {
        self.next += 1;
        let id = self.next;
        let work = async {
            self.say(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
                .await?;
            loop {
                let line = self.hear().await?;
                if let Ok(said) = serde_json::from_slice::<Value>(&line)
                    && said["id"] == id
                    && said.get("method").is_none()
                {
                    return Ok(said);
                }
            }
        };
        timeout_at(until, work).await.unwrap_or(Err(Lost::Late))
    }

    /// Its input ends, which is its word to go. What is still there after that is ended.
    async fn end(mut self) {
        drop(self.input.take());
        if timeout(Duration::from_secs(2), self.child.wait()).await.is_err() {
            let _ = self.child.start_kill();
        }
        if let Err(e) = self.cage.end() {
            tracing::warn!("Obscura was not ended at once: {e}");
        }
        let _ = timeout(Duration::from_secs(2), self.child.wait()).await;
    }
}

#[derive(Default)]
struct State {
    live: Option<Live>,
    /// When it stopped by itself, or had to be stopped.
    crashes: Vec<Instant>,
    /// Counts the calls, for the end after a while without one.
    used: u64,
}

pub struct Process {
    program: Result<Program, String>,
    pub limits: Limits,
    /// One thing at a time: Obscura has one page that everything is about.
    turn: tokio::sync::Mutex<State>,
    /// The program file is being read ahead.
    reading: tokio::sync::Mutex<()>,
    me: Weak<Self>,
    /// For `is_running` without waiting for the turn.
    number: Mutex<Option<u32>>,
}

/// The turn of one caller: its calls come one after the other, with nobody between.
pub struct Turn<'a> {
    process: &'a Process,
    state: tokio::sync::MutexGuard<'a, State>,
}

async fn listen(err: ChildStderr) {
    let mut lines = BufReader::new(err).lines();
    let mut told = 0;
    while let Ok(Some(line)) = lines.next_line().await {
        let line = replaced!(&line, r"\u001b\[[0-9;]*m", "g", "");
        let line = without_folders(line.trim());
        if !line.is_empty() && told < 200 {
            told += 1;
            tracing::warn!("Obscura: {}", first(&line, 300));
        }
    }
}

impl Process {
    pub fn new(program: Result<Program, String>, limits: Limits) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            program,
            limits,
            turn: tokio::sync::Mutex::default(),
            reading: tokio::sync::Mutex::default(),
            me: me.clone(),
            number: Mutex::default(),
        })
    }

    /// Why it cannot be used on this PC.
    pub fn not_set_up(&self) -> Option<&str> {
        self.program.as_ref().err().map(String::as_str)
    }

    /// Its number, while it runs.
    pub fn is_running(&self) -> Option<u32> {
        *self.number.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn runs_as(&self, number: Option<u32>) {
        *self.number.lock().unwrap_or_else(PoisonError::into_inner) = number;
    }

    /// Reads the program file once, so that Windows has it at hand for the first
    /// start: from a slow disk that takes ten seconds and more. A start waits for it.
    pub async fn read_ahead(&self) {
        let Ok(program) = &self.program else { return };
        let _reading = self.reading.lock().await;
        let file = program.file.clone();
        let read = tokio::task::spawn_blocking(move || {
            std::fs::File::open(file).and_then(|mut file| std::io::copy(&mut file, &mut std::io::sink()))
        });
        match timeout(Duration::from_secs(30), read).await {
            Ok(Ok(Ok(bytes))) => tracing::info!("Obscura's program file was read ahead ({} MB)", bytes >> 20),
            Ok(Ok(Err(e))) => tracing::warn!("Obscura's program file was not read ahead: {e}"),
            _ => tracing::warn!("Obscura's program file was not read ahead in time"),
        }
    }

    fn launch(program: &Program) -> Result<(Child, Cage), String> {
        let mut cage = Cage::new().map_err(|e| format!("Windows gave nothing to hold it together ({e})"))?;
        let mut command = Command::new(&program.file);
        command.args(&program.args).env_clear();
        command.envs(PASSED.iter().filter_map(|name| Some((name, std::env::var_os(name)?))));
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        Cage::prepare(command.as_std_mut());
        let child = command.spawn().map_err(|e| e.to_string())?;
        let number = child.id().ok_or("it ended before it began")?;
        cage.hold(number)
            .map_err(|e| format!("it could not be held together ({e})"))?;
        Ok((child, cage))
    }

    async fn start(&self) -> Result<Live, Trouble> {
        let program = self.program.as_ref().map_err(|why| no(without_folders(why)))?;
        drop(self.reading.lock().await);
        let begun = Instant::now();
        let until = begun + self.limits.to_start;
        let could_not = |why: &str| no(format!("Obscura could not start: {}", without_folders(why)));
        // Windows reads the whole program first, and nothing else has to wait for that.
        let launch = {
            let program = program.clone();
            let here = tokio::runtime::Handle::current();
            tokio::task::spawn_blocking(move || {
                let _here = here.enter();
                Self::launch(&program)
            })
        };
        let (mut child, cage) = launch
            .await
            .map_err(|e| could_not(&e.to_string()))?
            .map_err(|why| could_not(&why))?;
        let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (Some(input), Some(out), Some(err)) = pipes else {
            return Err(could_not("it could not be heard"));
        };
        tokio::spawn(listen(err));
        self.runs_as(child.id());
        let mut live = Live {
            child,
            cage,
            input: Some(input),
            from: BufReader::new(out),
            next: 0,
            tools: Vec::new(),
        };
        let lost = |lost| match lost {
            Lost::Over => could_not("Connection closed"),
            Lost::Late => no(format!(
                "Obscura did not start within {} s, so JARVIS stopped it.",
                self.limits.to_start.as_secs_f64()
            )),
        };
        let hello = async {
            let offer = json!({"protocolVersion": PROTOCOL, "capabilities": {},
                               "clientInfo": {"name": "jarvis", "version": "2"}});
            let said = live.ask("initialize", offer, until).await.map_err(lost)?;
            let version = said["result"]["protocolVersion"].as_str().unwrap_or("none");
            if version != PROTOCOL {
                return Err(could_not(&format!(
                    "Server's protocol version is not supported: {version}"
                )));
            }
            live.say(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
                .await
                .map_err(lost)?;
            let mut said = live.ask("tools/list", json!({}), until).await.map_err(lost)?;
            serde_json::from_value(said["result"]["tools"].take()).map_err(|e| could_not(&e.to_string()))
        };
        match hello.await {
            Ok(tools) => {
                live.tools = tools;
                tracing::info!(
                    "Obscura started in {} ms with {} tools",
                    begun.elapsed().as_millis(),
                    live.tools.len()
                );
                Ok(live)
            }
            Err(why) => {
                self.runs_as(None);
                live.end().await;
                tracing::warn!("{}", why.why);
                Err(why)
            }
        }
    }

    /// Waits for the turn, and starts Obscura when it does not run.
    ///
    /// # Errors
    /// It could not be started, or stopped too often.
    pub async fn turn(&self) -> Result<Turn<'_>, Trouble> {
        let mut state = self.turn.lock().await;
        state.used += 1;
        if let Some(live) = &mut state.live
            && !matches!(live.child.try_wait(), Ok(None))
        {
            tracing::warn!("Obscura stopped by itself");
            self.gone(&mut state).await;
        }
        if state.live.is_none() {
            let Limits { within, crashes, .. } = self.limits;
            state.crashes.retain(|at| at.elapsed() < within);
            if state.crashes.len() >= crashes {
                let left = within
                    .saturating_sub(state.crashes[0].elapsed())
                    .as_secs()
                    .div_ceil(60)
                    .max(1);
                let minutes = |n: u64| format!("{n} minute{}", if n == 1 { "" } else { "s" });
                return Err(no(format!(
                    "Obscura stopped {} times in {}, so JARVIS keeps it off for about {}; it was not started again.",
                    state.crashes.len(),
                    minutes((within.as_secs() + 30) / 60),
                    minutes(left).replacen(' ', " more ", 1)
                )));
            }
            match self.start().await {
                Ok(live) => state.live = Some(live),
                Err(why) => {
                    if self.program.is_ok() {
                        state.crashes.push(Instant::now());
                    }
                    return Err(why);
                }
            }
        }
        Ok(Turn { process: self, state })
    }

    /// Ends it, and counts it as a crash.
    async fn gone(&self, state: &mut State) {
        state.crashes.push(Instant::now());
        self.runs_as(None);
        if let Some(live) = state.live.take() {
            live.end().await;
        }
    }

    /// Ends it now, after what is under way.
    pub async fn stop(&self) {
        let mut state = self.turn.lock().await;
        self.runs_as(None);
        if let Some(live) = state.live.take() {
            live.end().await;
        }
    }

    async fn end_when_idle(self: Arc<Self>, used: u64) {
        tokio::time::sleep(self.limits.idle).await;
        let mut state = self.turn.lock().await;
        if state.used == used
            && let Some(live) = state.live.take()
        {
            tracing::info!("Obscura ended after {} s without work", self.limits.idle.as_secs());
            self.runs_as(None);
            live.end().await;
        }
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        if self.state.live.is_some()
            && let Some(process) = self.process.me.upgrade()
        {
            tokio::spawn(process.end_when_idle(self.state.used));
        }
    }
}

impl Turn<'_> {
    /// Whether Obscura still offers a tool with the inputs that were reviewed. `None`: it has no such tool.
    pub fn is_as_reviewed(&self, tool: &Allowed) -> Option<bool> {
        let tools = self.state.live.as_ref()?.tools.iter();
        let theirs = tools.into_iter().find(|theirs| theirs["name"] == *tool.name)?;
        Some(theirs["inputSchema"] == tool.schema)
    }

    /// # Errors
    /// Nothing came back, and mostly nobody knows whether it happened.
    pub async fn call(&mut self, name: &str, args: &Value, limit: Option<Duration>) -> Result<Answer, Trouble> {
        if allowed(name).is_none() {
            let name = first(name, 60);
            return Err(no(format!(
                "\"{name}\" is not on JARVIS's Obscura allow-list, so it was not sent to Obscura."
            )));
        }
        let unknown = |why: String| Trouble {
            why: format!("{OUTCOME_UNKNOWN}: {why}"),
            is_unknown: true,
        };
        let stopped = || {
            unknown(format!(
                "Obscura stopped while it was doing {name}, so JARVIS does not know whether it happened; it was not \
                 tried again."
            ))
        };
        let Some(live) = &mut self.state.live else {
            return Err(stopped());
        };
        let limit = limit
            .unwrap_or(self.process.limits.to_answer)
            .min(self.process.limits.to_answer);
        let call = json!({"name": name, "arguments": args});
        let mut said = match live.ask("tools/call", call, Instant::now() + limit).await {
            Ok(said) => said,
            Err(lost) => {
                // One that hangs would hold up everything after it for as long again.
                self.process.gone(&mut self.state).await;
                return Err(match lost {
                    Lost::Over => stopped(),
                    Lost::Late => unknown(format!(
                        "Obscura did not answer {name} within {} s, so JARVIS stopped it; whether it happened is not \
                         known. It was not tried again.",
                        limit.as_secs_f64()
                    )),
                });
            }
        };
        if let Some(error) = said.get("error") {
            return Ok(Answer {
                is_error: true,
                text: error["message"]
                    .as_str()
                    .unwrap_or("Obscura reported an error.")
                    .to_owned(),
                images: Vec::new(),
            });
        }
        let said: Said = serde_json::from_value(said["result"].take()).map_err(|e| {
            unknown(format!(
                "JARVIS could not read Obscura's answer to {name} ({e}), so it does not know whether it happened; it \
                 was not tried again."
            ))
        })?;
        let texts = said.content.iter().filter(|block| block.r#type == "text");
        let text: Vec<&str> = texts.map(|block| block.text.as_deref().unwrap_or_default()).collect();
        let text = text.join("\n");
        let images = said
            .content
            .into_iter()
            .filter(|block| block.r#type == "image" && block.mime_type.is_some());
        Ok(Answer {
            is_error: said.is_error,
            text,
            images: images.filter_map(|block| block.data).collect(),
        })
    }
}
