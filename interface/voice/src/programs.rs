//! JARVIS's voice programs in Python: started, watched and started again
//! (`self_healing/selfHealingManager.ts`). One that keeps breaking stays off
//! until JARVIS starts again. They get their own settings and the token for the
//! line, and no other key.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use jarvis_base::child::{environment, is_passed, is_secret};
use jarvis_base::hits;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_pc::cage::Cage;
use tokio::io::{AsyncBufReadExt as _, AsyncRead, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use crate::own;

/// A program that broke waits so long, and twice and three times as long after that.
const PAUSE: Duration = Duration::from_secs(3);
/// So often within the window it is started again.
const TRIES: usize = 3;
const ENDS_WITHIN: Duration = Duration::from_secs(10);
/// The lines of one mistake come together.
const TOGETHER: Duration = Duration::from_millis(200);
const LONGEST_REPORT: usize = 60;

/// Who is told what goes wrong.
pub trait Reports: Send + Sync {
    /// `program`: "tts", "stt" …
    fn broke(&self, program: &str, why: &str);
    /// The owner hears it, as soon as nobody speaks.
    fn tell(&self, text: &str);
}

/// One of the programs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Which {
    /// "TTS", as it stands in the log and in JARVIS's problems.
    pub name: &'static str,
    /// From JARVIS's folder.
    pub file: &'static str,
    /// Not all at once: the disk of the owner's PC is slow.
    pub after: Duration,
}

/// All that JARVIS starts itself. `hears`: he listens without them (`ears.rs`).
pub fn all(settings: &Settings, hears: bool) -> Vec<Which> {
    let which = |name, file, ms| Which {
        name,
        file,
        after: Duration::from_millis(ms),
    };
    let mut all = vec![
        which("TTS", "voice/tts.py", 0),
        which("STT", "voice/stt.py", 0),
        which("WakeWord", "voice/wakeWords.py", 500),
    ];
    if own::is_wanted(settings) {
        all.retain(|one| one.name != "TTS");
    }
    if hears {
        all.retain(|one| !matches!(one.name, "STT" | "WakeWord"));
    }
    // Nothing ever switches this one on ("vision_start"): it only takes memory. So
    // it is started only for an owner who wants it.
    if settings.is_on("JARVIS_VISION") {
        all.push(which("Vision", "vision/screen_capture.py", 5_000));
    }
    all
}

/// The settings the voice programs read, and those of what they are made of.
fn is_for_voice(name: &str) -> bool {
    !is_secret(name)
        && hits!(
            r"^(?:JARVIS_(?:TTS|STT|WW|WAKEWORD)_|TTS_|STT_|VISION_|SDL_|PYTHON|HF_|HUGGINGFACE_|CT2_|TORCH_|CUDA_|OMP_|MKL_|KMP_)|^(?:BRIDGE_WS_URI|JARVIS_BRIDGE_DEV_MODE|LOG_LEVEL|HTTP_PROXY|HTTPS_PROXY|NO_PROXY|REQUESTS_CA_BUNDLE|SSL_CERT_FILE|PULSE_SERVER|XDG_CACHE_HOME|TESSDATA_PREFIX)$",
            "i",
            name
        )
}

/// Whether a line of a program tells of a mistake. One that only repeats what is
/// about to be said does not.
fn is_mistake(line: &str) -> bool {
    !hits!(r"^\s*(?:\[[\w-]+\]\s*)*(?:Queued|Speaking):", "i", line)
        && hits!(
            r"traceback \(most recent call last\)|error:|exception:|critical:|failed to|oserror|valueerror|attributeerror|importerror|runtimeerror",
            "i",
            line
        )
}

/// Closed with Ctrl+C, together with JARVIS: that is no break.
fn is_ctrl_c(code: i32) -> bool {
    code == -1_073_741_510
}

type Restart = oneshot::Sender<Result<(), String>>;

struct One {
    which: Which,
    ask: mpsc::UnboundedSender<Restart>,
}

/// What each of them does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    Waits,
    Runs,
    /// It ended by itself, as it should.
    Ended,
    /// It broke too often.
    Off,
}

pub struct Programs {
    all: Vec<One>,
    how: Arc<Mutex<Vec<(&'static str, How)>>>,
}

struct Keeper {
    which: Which,
    jarvis: PathBuf,
    python: PathBuf,
    with: Vec<(String, String)>,
    window: Duration,
    reports: Arc<dyn Reports>,
    how: Arc<Mutex<Vec<(&'static str, How)>>>,
}

impl Programs {
    /// Starts them, each in its turn. They end with `stop`.
    pub fn start(
        which: Vec<Which>,
        jarvis: &Path,
        settings: &Settings,
        reports: &Arc<dyn Reports>,
        stop: &Stop,
    ) -> (Self, Vec<tokio::task::JoinHandle<()>>) {
        let own = if cfg!(windows) {
            jarvis.join(".venv/Scripts/python.exe")
        } else {
            jarvis.join(".venv/bin/python")
        };
        let python = if own.exists() {
            own
        } else {
            PathBuf::from(if cfg!(windows) { "python" } else { "python3" })
        };
        let mut with: Vec<(String, String)> = settings
            .all()
            .filter(|(name, _)| is_for_voice(name) && !is_passed(name))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        with.extend([
            ("PYTHONUTF8".into(), "1".into()),
            ("PYTHONIOENCODING".into(), "utf-8".into()),
        ]);
        if let Some(token) = settings.raw("JARVIS_BRIDGE_TOKEN") {
            with.push(("JARVIS_BRIDGE_TOKEN".into(), token.to_owned()));
        }
        let minutes = settings.whole("JARVIS_SELFHEAL_RESTART_WINDOW_MIN", 30, 1, 1_440);
        let is_there = |which: &Which| {
            let is = jarvis.join(which.file).is_file();
            if !is {
                tracing::warn!("{} is not started: {} is not there", which.name, which.file);
            }
            is
        };
        let which: Vec<Which> = which.into_iter().filter(is_there).collect();
        let how = Arc::new(Mutex::new(which.iter().map(|one| (one.name, How::Waits)).collect()));
        let mut tasks = Vec::new();
        let all = which
            .into_iter()
            .map(|which| {
                let (ask, asked) = mpsc::unbounded_channel();
                let keeper = Keeper {
                    which,
                    jarvis: jarvis.to_owned(),
                    python: python.clone(),
                    with: with.clone(),
                    window: Duration::from_secs(minutes * 60),
                    reports: reports.clone(),
                    how: how.clone(),
                };
                let stop = stop.clone();
                tasks.push(tokio::spawn(async move { keeper.keep(asked, &stop).await }));
                One { which, ask }
            })
            .collect();
        (Self { all, how }, tasks)
    }

    pub fn how(&self, name: &str) -> Option<How> {
        let how = self.how.lock().unwrap_or_else(PoisonError::into_inner);
        how.iter().find(|(known, _)| *known == name).map(|(_, how)| how.clone())
    }

    /// Ends a program and starts it anew.
    ///
    /// # Errors
    /// JARVIS did not start it, it is off, or it does not end.
    pub async fn restart(&self, name: &str) -> Result<(), String> {
        let one = self.all.iter().find(|one| one.which.name.eq_ignore_ascii_case(name));
        let Some(one) = one else {
            return Err(format!(
                "{name} is not started by JARVIS in this run, so it cannot be restarted from here"
            ));
        };
        let (done, wait) = oneshot::channel();
        let off = format!("{name} was disabled after repeated crashes; restart JARVIS to enable it again");
        if one.ask.send(done).is_err() {
            return Err(off);
        }
        wait.await.unwrap_or(Err(off))
    }
}

/// Why a program is not running any more.
enum Over {
    Stopped,
    Asked(Restart),
    Broke(String),
    Ended,
}

impl Keeper {
    fn is_now(&self, now: How) {
        let mut how = self.how.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(mine) = how.iter_mut().find(|(name, _)| *name == self.which.name) {
            mine.1 = now;
        }
    }

    async fn keep(self, mut asked: mpsc::UnboundedReceiver<Restart>, stop: &Stop) {
        let name = self.which.name;
        let mut broke: VecDeque<Instant> = VecDeque::new();
        let mut pause = self.which.after;
        let mut answer: Option<Restart> = None;
        loop {
            // A wish of the owner or of a repair does not wait.
            if answer.is_none() && !pause.is_zero() {
                tokio::select! {
                    () = stop.stopped() => return,
                    Some(wish) = asked.recv() => answer = Some(wish),
                    () = tokio::time::sleep(pause) => {}
                }
            }
            let over = match self.begin() {
                Ok((mut child, cage)) => {
                    self.is_now(How::Runs);
                    if let Some(answer) = answer.take() {
                        let _ = answer.send(Ok(()));
                    }
                    let over = self.run(&mut child, &mut asked, stop).await;
                    // It, and everything it started.
                    let ended = end(&mut child, &cage).await;
                    match over {
                        Over::Asked(wish) if !ended => {
                            let _ = wish.send(Err(format!(
                                "{name} did not stop within {} s; no second copy was started",
                                ENDS_WITHIN.as_secs()
                            )));
                            return;
                        }
                        over => over,
                    }
                }
                Err(why) => {
                    if let Some(answer) = answer.take() {
                        let _ = answer.send(Err(why.clone()));
                    }
                    Over::Broke(why)
                }
            };
            match over {
                Over::Stopped => return,
                Over::Asked(wish) => {
                    tracing::info!("{name} is started again, as asked");
                    (answer, pause) = (Some(wish), Duration::ZERO);
                }
                Over::Ended => {
                    tracing::info!("{name} ended by itself");
                    self.is_now(How::Ended);
                    let wish = tokio::select! {
                        () = stop.stopped() => return,
                        wish = asked.recv() => wish,
                    };
                    let Some(wish) = wish else { return };
                    (answer, pause) = (Some(wish), Duration::ZERO);
                }
                Over::Broke(why) => {
                    self.is_now(How::Waits);
                    self.reports.broke(&name.to_lowercase(), &why);
                    let now = Instant::now();
                    broke.push_back(now);
                    while broke.front().is_some_and(|at| now - *at > self.window) {
                        broke.pop_front();
                    }
                    if broke.len() > TRIES {
                        let minutes = self.window.as_secs() / 60;
                        tracing::error!("{name} broke {} times within {minutes} min: it stays off", broke.len());
                        self.is_now(How::Off);
                        self.reports.tell(&format!(
                            "Sir, my {name} module has failed repeatedly and has been disabled."
                        ));
                        return;
                    }
                    pause = PAUSE * broke.len() as u32;
                    tracing::warn!(
                        "{name} is started again in {} s ({}/{TRIES})",
                        pause.as_secs(),
                        broke.len()
                    );
                }
            }
        }
    }

    fn begin(&self) -> Result<(Child, Cage), String> {
        let name = self.which.name;
        let mut command = Command::new(&self.python);
        command
            .arg(self.jarvis.join(self.which.file))
            .current_dir(&self.jarvis)
            .env_clear()
            .envs(environment())
            .envs(self.with.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let no = |e: std::io::Error| format!("{name} could not start: {e}");
        let mut cage = Cage::new().map_err(no)?;
        Cage::prepare(command.as_std_mut());
        let child = command.spawn().map_err(no)?;
        cage.hold(child.id().unwrap_or_default()).map_err(no)?;
        tracing::info!("{name} is started ({})", self.which.file);
        Ok((child, cage))
    }

    async fn run(&self, child: &mut Child, asked: &mut mpsc::UnboundedReceiver<Restart>, stop: &Stop) -> Over {
        let (out, err) = (child.stdout.take(), child.stderr.take());
        let words = async {
            tokio::join!(self.read(out, false), self.read(err, true));
        };
        tokio::pin!(words);
        let mut is_silent = false;
        loop {
            tokio::select! {
                biased;
                () = stop.stopped() => return Over::Stopped,
                Some(wish) = asked.recv() => return Over::Asked(wish),
                () = &mut words, if !is_silent => is_silent = true,
                ended = child.wait() => {
                    if !is_silent {
                        // Its last words say why.
                        let _ = tokio::time::timeout(TOGETHER * 2, words).await;
                    }
                    return match ended.map(|status| status.code()) {
                        Ok(Some(0)) => Over::Ended,
                        Ok(Some(code)) if is_ctrl_c(code) => Over::Ended,
                        Ok(Some(code)) => Over::Broke(format!("Process exited with code {code}")),
                        Ok(None) => Over::Broke("Process was ended from outside".into()),
                        Err(e) => Over::Broke(format!("Process was lost: {e}")),
                    };
                }
            }
        }
    }

    /// Its words go to the log, and its mistakes to JARVIS's problems.
    async fn read(&self, from: Option<impl AsyncRead + Unpin>, is_err: bool) {
        let Some(from) = from else { return };
        let mut from = BufReader::new(from);
        let mut report: Vec<String> = Vec::new();
        let mut bytes = Vec::new();
        loop {
            let next = async {
                bytes.clear();
                let read = from.read_until(b'\n', &mut bytes).await;
                read.is_ok_and(|n| n > 0)
            };
            let next = if report.is_empty() {
                Ok(next.await)
            } else {
                tokio::time::timeout(TOGETHER, next).await
            };
            let is_over = next == Ok(false);
            if next == Ok(true) {
                let line = String::from_utf8_lossy(&bytes).trim_end().to_owned();
                tracing::info!("[{}] {line}", self.which.name);
                let goes_on = !report.is_empty() && report.len() < LONGEST_REPORT;
                if is_err && (goes_on || is_mistake(&line)) {
                    report.push(line);
                }
                if report.len() < LONGEST_REPORT {
                    continue;
                }
            }
            if !report.is_empty() {
                let text = std::mem::take(&mut report).join("\n");
                self.reports.broke(&self.which.name.to_lowercase(), text.trim());
            }
            if is_over {
                return;
            }
        }
    }
}

/// Whether it is really over.
async fn end(child: &mut Child, cage: &Cage) -> bool {
    if let Err(e) = cage.end() {
        tracing::warn!("a voice program could not be ended: {e}");
    }
    let _ = child.start_kill();
    tokio::time::timeout(ENDS_WITHIN, child.wait()).await.is_ok()
}
