//! `control_app` (`control/appController.ts`): opens an app, closes its windows,
//! brings it to the front, or closes and opens it again.

use std::sync::Arc;
use std::time::{Duration, Instant};

use jarvis_base::text::first;
use jarvis_base::{found, hits};
use jarvis_guard::apps::{Rule, rule};
use jarvis_guard::permit::By;
use jarvis_guard::risk::Args;
use jarvis_models::talk::Later;
use jarvis_pc::Read;
use jarvis_pc::desk::{Act, Window, handle};
use jarvis_pc::input::Key;
use jarvis_tools::{Look, Tool, Work};

use super::apps::{self, Plan};
use super::{Desktop, Done, Hand, Start, action, do_with, may, message, no_such, told, until, windows, word};
use crate::browser::Browser;
use crate::looks::ask;

pub struct ControlApp {
    pub desktop: Arc<dyn Desktop>,
    pub browser: Arc<Browser>,
}

/// What Windows is given for a name that is asked about and is no program.
const NAMES: [(&str, &str); 7] = [
    ("cmd", "cmd.exe"),
    ("command prompt", "cmd.exe"),
    ("powershell", "powershell.exe"),
    ("camera", "microsoft.windows.camera:"),
    ("webcam", "microsoft.windows.camera:"),
    ("webcam camera", "microsoft.windows.camera:"),
    ("notification settings", "ms-settings:notifications"),
];

fn starts(target: &str) -> String {
    let name = target.trim().to_lowercase();
    let known = NAMES.iter().find(|(said, _)| *said == name);
    known.map_or(target, |(_, starts)| starts).to_owned()
}

/// What its launcher said, when it was not good.
pub fn launched(target: &str, code: Option<i32>) -> Result<(), String> {
    match code {
        None | Some(0) => Ok(()),
        Some(code) => Err(format!(
            "The launcher (cmd.exe) exited with code {code}, so {target} may not have opened."
        )),
    }
}

/// The titles of windows, for a question.
fn titles(windows: &[Window]) -> String {
    let all: Vec<String> = windows.iter().map(|window| format!("\"{}\"", window.title)).collect();
    first(&all.join(", "), 240).to_owned()
}

impl ControlApp {
    /// Windows+A opens the notifications, and closes them when they are open.
    async fn panel_key(&self) -> Result<(), String> {
        let keys = Hand::Press(["win", "a"].iter().filter_map(|key| Key::named(key)).collect());
        let done = ask(&self.desktop, move |desktop| desktop.hand(&keys)).await;
        done.map_err(|why| why.to_string())
    }

    async fn front(&self) -> Result<Option<Window>, String> {
        let front = ask(&self.desktop, |desktop| desktop.in_front()).await;
        front.map_err(|why| format!("The window in front could not be read: {why}"))
    }

    async fn open(&self, work: &Work, target: &str) -> Done {
        let what = match rule(target) {
            Rule::Refuse(why) => return Err(format!("Refused by safety policy: {why}")),
            Rule::Open(what) => what,
            Rule::Ask { .. } => {
                let what = format!("Open app: {target}");
                if !may(work, "Open App", &what, "Starts the application.", false).await {
                    return Err(format!("Open cancelled: opening \"{target}\" was not approved."));
                }
                starts(target)
            }
        };
        if apps::is_panel(target) {
            if apps::shows_panel(self.front().await?.as_ref()) {
                return Ok("The notifications are already open on the right of the screen.".into());
            }
            self.panel_key().await?;
            return Ok("I opened the notifications on the right of the screen.".into());
        }
        // Pages and Chrome go to JARVIS's own Chrome.
        let is_page = hits!(r"^(?:https?:\/\/|www\.)", "i", &what);
        if is_page || what == "chrome.exe" {
            let page = is_page.then(|| {
                if what.starts_with("www.") {
                    format!("https://{what}")
                } else {
                    what.clone()
                }
            });
            let shown = Box::pin(self.browser.show(page.as_deref())).await;
            let (at, tab) = shown.map_err(|why| why.to_string())?;
            return Ok(format!(
                "Opened \"{target}\" in JARVIS's Chrome (port {}, tab {}).",
                at.port, tab.id
            ));
        }
        tracing::info!("opening \"{target}\" ({what})");
        let code = self.desktop.start(Start::Open(&what)).await;
        let code = code.map_err(|why| format!("Failed to open \"{target}\": {why}"))?;
        launched(target, code)?;
        Ok(format!("Opened \"{target}\" successfully."))
    }

    async fn close(&self, work: &Work, target: &str) -> Done {
        if apps::is_panel(target) {
            if !apps::shows_panel(self.front().await?.as_ref()) {
                return Ok("The notifications are not open.".into());
            }
            self.panel_key().await?;
            return Ok("I closed the notifications.".into());
        }
        // Worked out first: a question names the windows, and nothing is asked for what is not done anyway.
        let (all, exact) = match apps::to_close(target, &windows(&self.desktop).await?) {
            Plan::Nothing => return Err(format!("No open application matches \"{target}\".")),
            Plan::Browser(name) => return Err(apps::no_browser(name)),
            Plan::Page(name) => return Err(apps::no_page(target, name)),
            Plan::Close { windows, exact } => (windows, exact),
        };
        let effect = "Closes the application; unsaved work may be lost.";
        let n = all.len();
        if apps::means_guarded(target) || all.iter().any(|window| apps::is_guarded(&window.program)) {
            let programs: Vec<&str> = all.iter().map(|window| window.program.as_str()).collect();
            let what = format!("Close app: {target} ({}): {}", programs.join(", "), titles(&all));
            if !may(work, "Close Protected App", &what, effect, true).await {
                return Err(format!("Close action cancelled by user for protected app: {target}"));
            }
        } else if (n > 1 || !exact) && !(exact && *work.call().await.by() == By::Rule) {
            // All windows of just the program that was named: not asked about when the owner lets closing run.
            let count = if n > 1 {
                format!("{n} windows")
            } else {
                "1 window".into()
            };
            let what = format!("Close {count} matching {target}: {}", titles(&all));
            if !may(work, "Close Matching Windows", &what, effect, true).await {
                return Err(format!(
                    "Close cancelled: closing {count} matching \"{target}\" was not approved."
                ));
            }
        }
        for window in &all {
            do_with(&self.desktop, window.handle, Act::Close).await?;
        }
        let handles: Vec<String> = all.iter().map(Window::name).collect();
        Ok(format!(
            "Closed {n} window(s) matching \"{target}\" (windows {}).",
            handles.join(", ")
        ))
    }

    async fn focus(&self, target: &str) -> Done {
        let (_, found) = apps::matching(target, &windows(&self.desktop).await?);
        let Some(window) = apps::one_or_ask(target, found)? else {
            return Err(format!("No running window found for app \"{target}\"."));
        };
        do_with(&self.desktop, window.handle, Act::Focus).await?;
        Ok(format!("Focused window: \"{}\"", window.title))
    }

    async fn restart(&self, work: &Work, target: &str) -> Done {
        if let Rule::Refuse(why) = rule(target) {
            return Err(format!("Refused by safety policy: {why}")); // before anything is closed
        }
        match self.close(work, target).await {
            Ok(_) => tokio::time::sleep(Duration::from_secs(1)).await,
            // It did not run: then it is only opened.
            Err(why) if why.starts_with("No open application matches") => {}
            Err(why) => return Err(why),
        }
        Box::pin(self.open(work, target)).await
    }
}

/// How long an app has until it runs: on a slow PC it takes a while.
const TO_RUN: Duration = Duration::from_secs(15);
const TO_CLOSE: Duration = Duration::from_secs(3);
pub const STAYS: &str = "no longer shown; the program may still run in the background";

/// How a window is closed: gone, or only hidden, as apps with a sign by the clock do. `None`: it is still there.
pub async fn closed(desktop: &Arc<dyn Desktop>, handle: u64) -> Read<Option<bool>> {
    let state = ask(desktop, move |desktop| desktop.state(handle)).await?;
    Ok(if !state.exists {
        Some(false)
    } else if !state.visible {
        Some(true)
    } else {
        None
    })
}

/// Whether the app runs, looked at for a while.
pub async fn runs(desktop: &Arc<dyn Desktop>, target: &str) -> Look {
    let starts = match rule(target) {
        Rule::Open(what) => what,
        _ => starts(target),
    };
    let program = apps::program(&starts);
    let runs = until(TO_RUN, async || {
        let all = ask(desktop, |desktop| desktop.windows()).await?;
        if all
            .iter()
            .any(|one| apps::speaks_of(target, &one.title) || apps::speaks_of(target, &one.program))
        {
            return Ok(true);
        }
        let all = ask(desktop, |desktop| desktop.programs()).await?;
        Ok(all.iter().any(|one| apps::program(&one.name) == program))
    });
    match runs.await {
        Ok(true) => Look::Verified(format!("{target} is running")),
        Ok(false) => Look::Failed(format!("{target} is not running")),
        Err(why) => Look::Unverifiable(why.to_string()),
    }
}

/// Whether JARVIS's Chrome has the tab.
pub async fn has_tab(browser: &Browser, port: u16, tab: &str) -> Look {
    let at = match browser.chrome.running().await {
        Ok(Some(running)) if running.at.port == port => running.at,
        _ => return Look::Failed(format!("JARVIS's Chrome does not answer on port {port}")),
    };
    match at.page(tab).await {
        Ok(Some(page)) => Look::Verified(format!(
            "JARVIS's Chrome has the tab {}",
            crate::browser::tabs::clean_url(&page.url, 80)
        )),
        Ok(None) => Look::Failed("the tab is not open in JARVIS's Chrome".into()),
        Err(_) => Look::Failed(format!("JARVIS's Chrome does not answer on port {port}")),
    }
}

impl ControlApp {
    /// Never "failed" for the panel: a second try would press the same keys again.
    async fn look_at_panel(&self, open: bool) -> Look {
        let last = std::sync::Mutex::new(String::new());
        let seen = until(TO_CLOSE, async || {
            let front = ask(&self.desktop, |desktop| desktop.in_front()).await?;
            let title = front.as_ref().map(|window| window.title.clone()).unwrap_or_default();
            let is_so = if open {
                apps::shows_panel(front.as_ref())
            } else {
                !title.is_empty() && !apps::shows_panel(front.as_ref())
            };
            *last.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = title;
            Ok(is_so)
        });
        let seen = seen.await;
        let last = last.into_inner().unwrap_or_default();
        match seen {
            Ok(true) if open => Look::Verified("the notifications are open on the right of the screen".into()),
            Ok(true) => Look::Verified("the notifications are closed".into()),
            Ok(false) if !last.is_empty() => {
                Look::Unverifiable(format!("the window in front is \"{}\"", first(&last, 60)))
            }
            _ => Look::Unverifiable("which window is in front could not be read".into()),
        }
    }

    /// The windows that were named as closed, and no others.
    async fn look_at_closed(&self, target: &str, handles: &[u64]) -> Look {
        let hidden = std::sync::atomic::AtomicBool::new(false);
        let gone = until(TO_CLOSE, async || {
            for handle in handles {
                match closed(&self.desktop, *handle).await? {
                    None => return Ok(false),
                    Some(true) => hidden.store(true, std::sync::atomic::Ordering::Relaxed),
                    Some(false) => {}
                }
            }
            Ok(true)
        });
        match gone.await {
            Err(why) => Look::Failed(format!("whether the windows closed could not be read: {why}")),
            Ok(false) => Look::Failed(format!(
                "a window of {target} is still open; it may be asking whether to save"
            )),
            Ok(true) => {
                let how = if hidden.into_inner() { STAYS } else { "gone" };
                Look::Verified(match handles.len() {
                    1 => format!("the window is {how}"),
                    n => format!("the {n} windows are {how}"),
                })
            }
        }
    }

    async fn look_at(&self, action: &str, target: &str, message: &str) -> Look {
        if let Some(tab) = found!(r"in JARVIS's Chrome \(port (\d+), tab ([A-Za-z0-9]+)\)\.$", message) {
            return has_tab(&self.browser, tab.text(1).parse().unwrap_or(0), tab.text(2)).await;
        }
        if target.trim().is_empty() {
            return Look::Unverifiable("no app was named".into());
        }
        match action {
            "open" | "close" if apps::is_panel(target) => self.look_at_panel(action == "open").await,
            "open" | "restart" => runs(&self.desktop, target).await,
            "close" => {
                // At the end: the name before it can hold anything.
                let named = found!(r"\(windows ([^()]*)\)\.$", message).map(|hit| hit.text(1).to_owned());
                let handles: Vec<u64> = named
                    .iter()
                    .flat_map(|all| all.split(", ").filter_map(handle))
                    .collect();
                if handles.is_empty() {
                    return Look::Failed("the close named no window, so nothing shows it was done".into());
                }
                self.look_at_closed(target, &handles).await
            }
            "focus" => match self.front().await {
                Err(why) => Look::Unverifiable(why),
                Ok(Some(front)) if apps::speaks_of(target, &front.program) || apps::speaks_of(target, &front.title) => {
                    Look::Verified(format!("{target} is in front"))
                }
                Ok(front) => {
                    let name = front.map(|front| front.program).filter(|name| !name.is_empty());
                    Look::Failed(format!("{} is in front", name.as_deref().unwrap_or("another window")))
                }
            },
            _ => Look::Unverifiable("nothing to check".into()),
        }
    }
}

impl Tool for ControlApp {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let (action, target, begun) = (action(&work.args), word(&work.args, "target"), Instant::now());
            let (called, done) = match action.as_str() {
                "open" => ("openApp", Box::pin(self.open(&work, &target)).await),
                "close" => ("closeApp", self.close(&work, &target).await),
                "focus" => ("focusApp", self.focus(&target).await),
                "restart" => ("restartApp", Box::pin(self.restart(&work, &target)).await),
                _ => return Err(no_such("app", &action)),
            };
            Ok(told(&work, called, &target, begun, &done).pretty())
        })
    }

    fn look<'a>(&'a self, args: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            let (action, target) = (action(args), word(args, "target"));
            Some(Ok(self.look_at(&action, &target, &message(output)).await))
        })
    }

    /// JARVIS's Chrome may have to start for a page.
    fn needs(&self, _: &Args) -> Option<Duration> {
        Some(Duration::from_secs(60))
    }
}
