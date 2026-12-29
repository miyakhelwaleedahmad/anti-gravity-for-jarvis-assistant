//! JARVIS's own Chrome (`control/jarvisChrome.ts`, `perception/chromeProfile.ts`).
//! JARVIS starts it when it needs one, with a profile of its own. Chrome picks a
//! free port and writes it into that profile, with a path that is new for each
//! run: a Chrome that answers there with that path is JARVIS's, and a file left by
//! a closed one never counts. It stays open when JARVIS ends.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use jarvis_base::hits;
use jarvis_base::settings::Settings;
use serde_json::json;
use tokio::time::{Instant, sleep};

use super::line::{Done, Fault, Port};
use super::page::{READS, VISIBILITY, evaluate};
use crate::run::environment;

const HINT: &str = "JARVIS opens pages in a Chrome of its own (a separate profile, not your everyday Chrome). If it \
                    cannot start it, install Google Chrome, or set JARVIS_CHROME_PATH in .env to the full path of its \
                    program (on Windows usually C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe).";

pub struct Chrome {
    /// The owner starts a Chrome on this port, and JARVIS starts none.
    fixed: Option<u16>,
    pub profile: PathBuf,
    program: Option<String>,
    may_start: bool,
    /// Only the tests: without a window.
    pub more: Vec<String>,
    to_start: Duration,
    /// Looking and starting are one step: who asks meanwhile gets its result.
    starting: tokio::sync::Mutex<()>,
}

/// A Chrome that answers, and which run of it.
#[derive(Clone, Debug)]
pub struct Running {
    pub at: Port,
    path: String,
}

/// Where Chrome is when nobody says it.
fn usual_places() -> Vec<PathBuf> {
    let set = |name| std::env::var_os(name).map(PathBuf::from);
    if cfg!(windows) {
        let roots = [
            set("ProgramFiles").or(Some(r"C:\Program Files".into())),
            set("ProgramFiles(x86)").or(Some(r"C:\Program Files (x86)".into())),
            set("LOCALAPPDATA"),
        ];
        let in_it = |root: PathBuf| {
            root.join("Google")
                .join("Chrome")
                .join("Application")
                .join("chrome.exe")
        };
        return roots.into_iter().flatten().map(in_it).collect();
    }
    let names = ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"];
    let folders: Vec<PathBuf> = set("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    names
        .iter()
        .flat_map(|name| folders.iter().map(move |folder| folder.join(name)))
        .collect()
}

/// The program: the one the owner named and no other, or where it usually is.
pub fn program(settings: &Settings) -> Option<PathBuf> {
    let places = match settings.text("JARVIS_CHROME_PATH") {
        Some(named) => vec![PathBuf::from(named)],
        None => usual_places(),
    };
    places.into_iter().find(|place| place.exists())
}

/// Chrome answers before its first tab is on the screen, and the tab on the screen
/// is the one that is meant when none is named. One that stays hidden is not waited for.
async fn shows(at: &Port) {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        for page in at.pages().await.unwrap_or_default() {
            if let Ok(line) = at.line_to(&page).await
                && let Ok(how) = evaluate(&line, &VISIBILITY, Duration::from_secs(1), READS).await
                && how == "visible"
            {
                return;
            }
        }
        sleep(Duration::from_millis(100)).await;
    }
}

impl Chrome {
    pub fn new(settings: &Settings, home: &Path) -> Self {
        let fixed = settings.amount("JARVIS_CDP_PORT", 0.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let fixed = (fixed.fract() == 0.0 && (1.0..65536.0).contains(&fixed)).then_some(fixed as u16);
        let usual = if cfg!(windows) {
            "jarvis-chrome-profile"
        } else {
            ".jarvis-chrome-profile"
        };
        let named = settings.text("JARVIS_CHROME_PROFILE").map(PathBuf::from);
        let start = settings.text("JARVIS_CHROME_AUTOSTART").unwrap_or_default();
        Self {
            fixed,
            profile: named.unwrap_or_else(|| home.join(usual)).components().collect(),
            program: program(settings).map(|program| program.to_string_lossy().into_owned()),
            may_start: !hits!("^(off|0|false|no)$", "i", start.trim()),
            more: Vec::new(),
            // From a slow disk the first start of a day takes long.
            to_start: Duration::from_secs(45),
            starting: tokio::sync::Mutex::default(),
        }
    }

    fn at(&self, port: u16) -> Port {
        let not_there = if self.fixed == Some(port) {
            format!(
                "Chrome is not reachable for JARVIS on 127.0.0.1:{port}. JARVIS_CDP_PORT is set, so start your Chrome \
                 with --remote-debugging-port={port} --user-data-dir=<a separate profile folder>, or remove \
                 JARVIS_CDP_PORT from .env so that JARVIS starts its own Chrome."
            )
        } else {
            format!(
                "Chrome is not reachable for JARVIS on 127.0.0.1:{port}: JARVIS's own Chrome is not running (it starts \
                 when JARVIS opens a page). {HINT}"
            )
        };
        Port { port, not_there }
    }

    /// What Chrome wrote into the profile: its port, and the path of its run.
    fn written(&self) -> Option<(u16, String)> {
        let text = std::fs::read_to_string(self.profile.join("DevToolsActivePort")).ok()?;
        let mut lines = text.lines();
        let port = lines.next()?.parse().ok().filter(|port| *port > 0)?;
        let path = lines.next()?.trim();
        path.starts_with("/devtools/browser/").then(|| (port, path.to_owned()))
    }

    /// The path of the Chrome on a port. `None`: nobody answers.
    async fn path_at(&self, at: &Port) -> Done<Option<String>> {
        match at.version().await {
            Ok(version) => Ok(Some(version.path())),
            // Busy is not gone: no second Chrome is started for it.
            Err(Fault::Silent(why)) => Err(Fault::Silent(why)),
            Err(_) => Ok(None),
        }
    }

    /// JARVIS's Chrome, when it runs. Starts nothing.
    ///
    /// # Errors
    /// It took the question and does not answer.
    pub async fn running(&self) -> Done<Option<Running>> {
        if let Some(port) = self.fixed {
            let at = self.at(port);
            return Ok(self.path_at(&at).await?.map(|path| Running { at, path }));
        }
        let Some((port, path)) = self.written() else {
            return Ok(None);
        };
        let at = self.at(port);
        let is_ours = self.path_at(&at).await?.as_ref() == Some(&path);
        Ok(is_ours.then_some(Running { at, path }))
    }

    /// The Chrome in which something is changed: never one on a port that was left
    /// in the profile, or guessed.
    ///
    /// # Errors
    /// It does not run.
    pub async fn checked(&self) -> Done<Port> {
        match self.running().await? {
            Some(running) => Ok(running.at),
            None => Err(format!(
                "JARVIS's own Chrome is not running, so no tab was changed (it starts when JARVIS opens a page). {HINT}"
            )
            .into()),
        }
    }

    /// The same, started first when it does not run.
    ///
    /// # Errors
    /// It could not be started, and what helps.
    pub async fn ensure(&self) -> Done<Port> {
        let _one_at_a_time = self.starting.lock().await;
        if let Some(running) = self.running().await? {
            return Ok(running.at);
        }
        if let Some(port) = self.fixed {
            return Err(format!(
                "Nothing answers on Chrome's debugging port {port}. JARVIS_CDP_PORT is set, so JARVIS uses only the \
                 Chrome you start on that port: start it, or remove JARVIS_CDP_PORT from .env so that JARVIS starts its \
                 own Chrome."
            )
            .into());
        }
        let profile = self.profile.display();
        if !self.may_start {
            return Err(format!(
                "JARVIS's Chrome is not running, and JARVIS_CHROME_AUTOSTART is off, so JARVIS does not start it. \
                 Remove that line from .env, or start Chrome yourself with --remote-debugging-port=0 \
                 --user-data-dir=\"{profile}\"."
            )
            .into());
        }
        let Some(program) = &self.program else {
            return Err(format!("Chrome was not found on this PC. {HINT}").into());
        };
        tracing::info!("starting Chrome ({program}) with JARVIS's own profile ({profile})");
        let mut child = self.launch(program).map_err(|e| {
            Fault::Said(format!(
                "Chrome could not be run ({program}): {e}. Check JARVIS_CHROME_PATH."
            ))
        })?;
        self.answers(&mut child).await
    }

    /// Chrome goes on when JARVIS ends, and knows none of its keys.
    fn launch(&self, program: &str) -> std::io::Result<Child> {
        std::fs::create_dir_all(&self.profile)?;
        let mut command = Command::new(program);
        command.args([
            "--remote-debugging-port=0",
            "--no-first-run",
            "--no-default-browser-check",
        ]);
        command.arg(format!("--user-data-dir={}", self.profile.display()));
        command.args(&self.more).arg("about:blank");
        command.env_clear().envs(environment());
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0000_0208); // detached, a group of its own
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        command.spawn()
    }

    async fn answers(&self, child: &mut Child) -> Done<Port> {
        let until = Instant::now() + self.to_start;
        let mut ended = None;
        let profile = self.profile.display();
        while Instant::now() < until {
            sleep(Duration::from_millis(150)).await;
            // One that is just starting can be slow to answer.
            if let Ok(Some(running)) = self.running().await {
                tracing::info!("JARVIS's Chrome answers on 127.0.0.1:{}", running.at.port);
                shows(&running.at).await;
                return Ok(running.at);
            }
            if let Ok(Some(status)) = child.try_wait() {
                let (at, code) = *ended.get_or_insert((Instant::now(), status.code()));
                if at.elapsed() > Duration::from_secs(1) {
                    return Err(match code {
                        // Another Chrome with this profile took it over.
                        Some(0) => format!(
                            "Chrome closed again without opening its debugging port. Usually a Chrome window is already \
                             open with JARVIS's profile ({profile}) but without that port: close that window and ask \
                             again."
                        ),
                        code => {
                            let code = code.map_or_else(|| "unknown".into(), |code| code.to_string());
                            format!(
                                "Chrome exited with code {code} without opening its debugging port (profile {profile})."
                            )
                        }
                    }
                    .into());
                }
            }
        }
        Err(format!(
            "Chrome did not open its debugging port within {} s. Close any Chrome window that uses JARVIS's profile \
             ({profile}) and ask again.",
            self.to_start.as_secs()
        )
        .into())
    }

    /// Closes that run of Chrome, and no other one that has its port now. `false`: it still answers.
    ///
    /// # Errors
    /// It was not asked to close.
    pub async fn close(&self, chrome: &Running) -> Done<bool> {
        const OPEN: &str = "JARVIS's Chrome is still open";
        match self.path_at(&chrome.at).await {
            Ok(None) => return Ok(true),
            Ok(Some(path)) if path != chrome.path => {
                return Err(format!(
                    "JARVIS's Chrome is not open: port {} now answers for another browser, which was not closed.",
                    chrome.at.port
                )
                .into());
            }
            Ok(Some(_)) => {}
            Err(why) => {
                let why = why.to_string();
                let why = why.trim_end_matches('.');
                return Err(format!("{OPEN}: {why}, so it was not asked to close.").into());
            }
        }
        let line = chrome.at.line_to_chrome().await;
        let line = line.map_err(|why| Fault::Said(format!("{OPEN}: it could not be reached to close it ({why}).")))?;
        // It may hang up before it answers: the port is what is looked at.
        let _ = line.send("Browser.close", json!({}), Duration::from_secs(3)).await;
        drop(line);
        for _ in 0..50 {
            if matches!(self.path_at(&chrome.at).await, Ok(None)) {
                return Ok(true);
            }
            sleep(Duration::from_millis(100)).await;
        }
        Ok(false)
    }
}
