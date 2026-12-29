//! The PC under JARVIS's hands: windows, apps, the keyboard, the mouse, other
//! programs and files (`control/pcControlKernel.ts` and what is behind it).
//!
//! Whether something may be done is the guard's to say, before the call. Here it
//! is only asked what the owner could not see then: which windows, which program.

pub mod app;
pub mod apps;
pub mod elements;
pub mod file;
pub mod input;
pub mod open;
pub mod picture;
pub mod process;
pub mod system;
pub mod window;

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use jarvis_base::text::first;
use jarvis_guard::question::{About, Question};
use jarvis_guard::risk::Args;
use jarvis_models::talk::Later;
use jarvis_pc::desk::{self, Act, State, Window};
use jarvis_pc::elements::{Did, Inside, Known};
use jarvis_pc::input::{self as keys, Button, Key};
use jarvis_pc::picture::Of;
use jarvis_pc::programs::{self, Program};
use jarvis_pc::{NotRead, Read, clip};
use jarvis_tools::Work;
use tokio::process::Command;
use tokio::time::timeout;

use crate::looks::ask;
use crate::report::{Report, as_number, round, said};
use crate::run::environment;

/// One thing done with the mouse or the keyboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hand {
    Go(i32, i32),
    /// Where the pointer is.
    Click(Button),
    Drag((i32, i32), (i32, i32)),
    Wheel(i32),
    Press(Vec<Key>),
    Write(String),
}

/// What is started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start<'a> {
    /// As from the Start menu: a program, a page of Windows, a folder. Only what the guard's list gave.
    Open(&'a str),
    /// A program by its name.
    Program(&'a str),
}

/// The PC that is worked on. The tests put one in its place that does nothing.
pub trait Desktop: Send + Sync {
    fn windows(&self) -> Read<Vec<Window>>;
    fn in_front(&self) -> Read<Option<Window>>;
    fn state(&self, handle: u64) -> Read<State>;
    fn act(&self, handle: u64, act: Act) -> Read<()>;
    fn programs(&self) -> Read<Vec<Program>>;
    fn end(&self, process: u32, name: &str) -> Read<bool>;
    fn service(&self, name: &str, run: bool) -> Read<()>;
    fn hand(&self, hand: &Hand) -> Read<()>;
    /// The keys that make a sign on the owner's keyboard.
    fn sign(&self, sign: char) -> Option<Vec<Key>>;
    fn copied(&self) -> Read<Option<String>>;
    fn copy(&self, text: &str) -> Read<()>;
    fn picture(&self, of: Of, file: &Path) -> Read<(u32, u32)>;
    fn inside(&self, window: Option<u64>) -> Read<Inside>;
    fn touch(&self, known: &Known, act: &jarvis_pc::elements::Act) -> Read<Did>;
    /// With what its starter said, when it ended soon.
    fn start<'a>(&'a self, what: Start<'a>) -> Later<'a, Result<Option<i32>, String>>;
}

pub struct ThisDesktop;

/// A starter that hands on what it opens ends at once.
const TO_HAND_OVER: Duration = Duration::from_secs(3);

impl Desktop for ThisDesktop {
    fn windows(&self) -> Read<Vec<Window>> {
        desk::windows()
    }
    fn in_front(&self) -> Read<Option<Window>> {
        desk::in_front()
    }
    fn state(&self, handle: u64) -> Read<State> {
        desk::state(handle)
    }
    fn act(&self, handle: u64, act: Act) -> Read<()> {
        desk::act(handle, act)
    }
    fn programs(&self) -> Read<Vec<Program>> {
        programs::all()
    }
    fn end(&self, process: u32, name: &str) -> Read<bool> {
        programs::end(process, name)
    }
    fn service(&self, name: &str, run: bool) -> Read<()> {
        programs::service(name, run)
    }
    fn hand(&self, hand: &Hand) -> Read<()> {
        match hand {
            Hand::Go(x, y) => keys::go(*x, *y),
            Hand::Click(button) => keys::click(*button),
            Hand::Drag(from, to) => keys::drag(*from, *to),
            Hand::Wheel(by) => keys::wheel(*by),
            Hand::Press(all) => keys::press(all),
            Hand::Write(text) => keys::write(text),
        }
    }
    fn sign(&self, sign: char) -> Option<Vec<Key>> {
        keys::sign(sign)
    }
    fn copied(&self) -> Read<Option<String>> {
        clip::read()
    }
    fn copy(&self, text: &str) -> Read<()> {
        clip::write(text)
    }
    fn picture(&self, of: Of, file: &Path) -> Read<(u32, u32)> {
        jarvis_pc::picture::save(of, file)
    }
    fn inside(&self, window: Option<u64>) -> Read<Inside> {
        jarvis_pc::elements::inside(window)
    }
    fn touch(&self, known: &Known, act: &jarvis_pc::elements::Act) -> Read<Did> {
        jarvis_pc::elements::act(known, act)
    }

    fn start<'a>(&'a self, what: Start<'a>) -> Later<'a, Result<Option<i32>, String>> {
        Box::pin(async move {
            if !cfg!(windows) {
                return Err(NotRead::OnlyWindows.to_string());
            }
            let mut command = match what {
                Start::Open(what) => {
                    let mut command = Command::new("cmd.exe");
                    command.args(["/c", "start", "", what]);
                    #[cfg(windows)]
                    command.creation_flags(0x0800_0200); // no window, a group of its own
                    command
                }
                Start::Program(name) => {
                    let command = Command::new(format!("{name}.exe"));
                    #[cfg(windows)]
                    let command = {
                        let mut command = command;
                        command.creation_flags(0x0000_0210); // a console of its own, when it wants one
                        command
                    };
                    command
                }
            };
            // An app does not get JARVIS's keys.
            command.env_clear().envs(environment());
            command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            let mut child = command.spawn().map_err(|e| e.to_string())?;
            if matches!(what, Start::Program(_)) {
                return Ok(None);
            }
            match timeout(TO_HAND_OVER, child.wait()).await {
                Ok(ended) => Ok(ended.map_err(|e| e.to_string())?.code()),
                Err(_) => Ok(None),
            }
        })
    }
}

/// How such a tool answers. `Err`: it was not done.
pub type Done = Result<String, String>;

/// What the tool gives back, in the words of the old kernel.
pub fn told(work: &Work, called: &str, about: &str, begun: Instant, done: &Done) -> Report {
    #[allow(clippy::cast_possible_truncation)]
    let took = begun.elapsed().as_millis() as u64;
    let (message, error) = match done {
        Ok(message) => (message.as_str(), None),
        Err(why) => ("", Some(why.as_str())),
    };
    Report::default()
        .with("success", done.is_ok())
        .with("action", called)
        .with("target", about)
        .with("permissionLevel", work.guard().session.level())
        .with("durationMs", took)
        .with("message", message)
        .with("error", error)
}

/// The message of such an answer.
fn message(output: &str) -> String {
    let report: serde_json::Value = serde_json::from_str(output).unwrap_or_default();
    report["message"].as_str().unwrap_or(output).to_owned()
}

/// Whether the owner says yes. The yes to the whole call answers it, when it is
/// about the same thing. `unseen`: never then, because the owner was not shown
/// yet what this is about.
async fn may(work: &Work, title: &str, what: &str, effect: &str, unseen: bool) -> bool {
    let call = if unseen {
        Some(work.call().await.tool().to_owned())
    } else {
        None
    };
    let question = Question::new(About {
        tool: call.as_deref(),
        title: Some(title),
        target: what,
        request: work.who.request.as_deref().unwrap_or_default(),
        effect,
        risk: 3,
        source: work.who.source.unwrap_or_default(),
        agent: work.who.agent.as_deref(),
        agent_ids: work.who.agent_ids.clone(),
        ..About::default()
    });
    work.ask(question).await.approved
}

/// The open windows.
async fn windows(desktop: &Arc<dyn Desktop>) -> Result<Vec<Window>, String> {
    let all = ask(desktop, |desktop| desktop.windows()).await;
    all.map_err(|why| format!("The open windows could not be read: {why}"))
}

/// Does it with one window.
async fn do_with(desktop: &Arc<dyn Desktop>, handle: u64, act: Act) -> Result<(), String> {
    let done = ask(desktop, move |desktop| desktop.act(handle, act)).await;
    done.map_err(|why| why.to_string())
}

/// Looks until it is so, for so long.
async fn until<F: Future<Output = Result<bool, NotRead>>>(most: Duration, look: impl Fn() -> F) -> Read<bool> {
    let begun = tokio::time::Instant::now();
    loop {
        if look().await? {
            return Ok(true);
        }
        if begun.elapsed() >= most {
            return Ok(false);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Why what was asked for is not on this list.
fn no_such(kind: &str, action: &str) -> String {
    format!("Unknown {kind} action: \"{action}\"")
}

/// An argument as a text.
fn word(args: &Args, name: &str) -> String {
    let value = args.get(name).filter(|value| !value.is_null());
    value.map(|value| said(Some(value))).unwrap_or_default()
}

/// The action that was asked for, in small letters.
fn action(args: &Args) -> String {
    word(args, "action").to_lowercase()
}

/// A whole number for a place or a size on the screen.
fn number(args: &Args, name: &str, usual: i32) -> Result<i32, String> {
    let Some(value) = args.get(name).filter(|value| !value.is_null()) else {
        return Ok(usual);
    };
    let n = round(as_number(Some(value)));
    if n.is_nan() || n.abs() >= 1e6 {
        return Err(format!(
            "\"{}\" is no number for {name}.",
            first(&said(Some(value)), 40)
        ));
    }
    #[allow(clippy::cast_possible_truncation)]
    Ok(n as i32)
}
