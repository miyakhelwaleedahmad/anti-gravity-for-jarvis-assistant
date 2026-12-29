//! `control_window` (`control/windowController.ts`): one window to the front, off
//! the screen, larger, elsewhere, or closed.

use std::sync::Arc;
use std::time::{Duration, Instant};

use jarvis_base::{found, hits};
use jarvis_guard::risk::Args;
use jarvis_models::talk::Later;
use jarvis_pc::desk::{Act, Window, handle, name};
use jarvis_tools::{Look, Tool, Work};

use super::app::{STAYS, closed};
use super::apps::{self, Plan};
use super::{Desktop, Done, action, do_with, may, message, no_such, number, told, until, windows, word};
use crate::looks::ask;

pub struct ControlWindow(pub Arc<dyn Desktop>);

fn is_handle(target: &str) -> bool {
    hits!(r"^0x[0-9a-fA-F]+$", target)
}

fn not_found(target: &str) -> String {
    format!("Window matching \"{target}\" not found.")
}

impl ControlWindow {
    async fn handle(&self, target: &str) -> Result<u64, String> {
        if is_handle(target) {
            return handle(target).ok_or_else(|| not_found(target));
        }
        let (_, found) = apps::matching(target, &windows(&self.0).await?);
        let window = apps::one_or_ask(target, found)?;
        Ok(window.ok_or_else(|| not_found(target))?.handle)
    }

    /// Does it with the window that is meant.
    async fn change(&self, target: &str, act: Act, did: &str) -> Done {
        let handle = self.handle(target).await?;
        do_with(&self.0, handle, act).await?;
        Ok(format!("{did} window {}", name(handle)))
    }

    async fn close(&self, work: &Work, target: &str) -> Done {
        if is_handle(target) {
            let all = ask(&self.0, |desktop| desktop.windows()).await.map_err(|why| {
                format!("Window {target} was not closed: which program owns it could not be read ({why}).")
            })?;
            let wanted = handle(target);
            let window = all.into_iter().find(|window| Some(window.handle) == wanted);
            let window =
                window.ok_or_else(|| format!("Window {target} was not closed: no visible window has that handle."))?;
            if let Some(browser) = apps::browser(&window.program) {
                return Err(apps::no_browser(browser));
            }
            return self.close_this(work, &window).await;
        }
        // No browser window is among those a plan closes.
        let found = match apps::to_close(target, &windows(&self.0).await?) {
            Plan::Browser(name) => return Err(apps::no_browser(name)),
            Plan::Page(name) => return Err(apps::no_page(target, name)),
            Plan::Nothing => Vec::new(),
            Plan::Close { windows, .. } => windows,
        };
        let window = apps::one_or_ask(target, found)?.ok_or_else(|| not_found(target))?;
        self.close_this(work, &window).await
    }

    async fn close_current(&self, work: &Work) -> Done {
        let front = ask(&self.0, |desktop| desktop.in_front()).await;
        let front = front.map_err(|why| format!("The window in front could not be read: {why}"))?;
        let window = front.ok_or("No active window to close.")?;
        self.close_this(work, &window).await
    }

    /// "Close the current window" alone closes no browser with all its tabs, no
    /// window of an unknown program (it may be one), and none JARVIS may run in.
    /// The owner says yes to that window, also when the call itself was approved.
    async fn close_this(&self, work: &Work, window: &Window) -> Done {
        const EFFECT: &str = "Closes the window; unsaved work may be lost.";
        let title = match window.title.trim() {
            "" => "the window in front".to_owned(),
            title => apps::short(title),
        };
        let browser = apps::browser(&window.program);
        if browser.is_some() || window.program.is_empty() {
            let (kind, what, called) = match browser {
                Some(name) => (
                    "Close Browser Window",
                    format!("the {name} window \"{title}\" and all its tabs"),
                    format!("{name} window"),
                ),
                None => (
                    "Close Unknown Window",
                    format!("the window \"{title}\" (its program could not be read)"),
                    "window".to_owned(),
                ),
            };
            if !may(work, kind, &format!("Close {what}"), EFFECT, true).await {
                return Err(format!("Not closed: the {called} \"{title}\" was not approved."));
            }
        } else if apps::is_guarded(&window.program) || apps::is_guarded(&window.title) {
            let what = format!("Close: {} ({})", window.title, window.program);
            if !may(work, "Close Protected Window", &what, EFFECT, true).await {
                return Err("Close window cancelled by user.".into());
            }
        }
        do_with(&self.0, window.handle, Act::Close).await?;
        Ok(format!("Closed window {}", window.name()))
    }

    async fn does(&self, work: &Work, action: &str, target: &str) -> Result<(&'static str, Done), String> {
        let n = |name, usual| number(&work.args, name, usual);
        Ok(match action {
            "focus" => ("focusWindow", self.change(target, Act::Focus, "Focused").await),
            "minimize" => ("minimizeWindow", self.change(target, Act::Minimize, "Minimized").await),
            "maximize" => ("maximizeWindow", self.change(target, Act::Maximize, "Maximized").await),
            "move" => {
                let done = match (n("x", 0), n("y", 0)) {
                    (Ok(x), Ok(y)) => self.change(target, Act::Move { x, y }, "Moved").await,
                    (Err(why), _) | (_, Err(why)) => Err(why),
                };
                ("moveWindow", done)
            }
            "resize" => {
                let done = match (n("width", 800), n("height", 600)) {
                    (Ok(width), Ok(height)) if width > 0 && height > 0 => {
                        self.change(target, Act::Size { width, height }, "Resized").await
                    }
                    (Err(why), _) | (_, Err(why)) => Err(why),
                    _ => Err("A window needs a width and a height above 0.".into()),
                };
                ("resizeWindow", done)
            }
            "close" => ("closeWindow", self.close(work, target).await),
            "close_current" => ("closeCurrentWindow", self.close_current(work).await),
            _ => return Err(no_such("window", action)),
        })
    }

    /// Whether the very window is as it should be now. A close is never taken on trust.
    async fn look_at(&self, action: &str, target: &str, message: &str) -> Look {
        let named = found!(r"\bwindow (0x[0-9A-F]+)$", message).and_then(|hit| handle(hit.text(1)));
        let asked = Some(target).filter(|target| is_handle(target)).and_then(handle);
        let Some(window) = named else {
            return Look::Failed("the result named no window, so nothing shows it was done".into());
        };
        if asked.is_some_and(|asked| asked != window) && action != "close_current" {
            return Look::Failed(format!(
                "it acted on window {}, not on {target}, the window asked for",
                name(window)
            ));
        }
        if matches!(action, "close" | "close_current") {
            let how = std::sync::Mutex::new(None);
            let gone = until(Duration::from_secs(3), async || {
                let now = closed(&self.0, window).await?;
                *how.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = now;
                Ok(now.is_some())
            });
            let gone = gone.await;
            return match (gone, how.into_inner().ok().flatten()) {
                (Err(why), _) => Look::Failed(format!("whether the window closed could not be read: {why}")),
                (Ok(false), _) => Look::Failed("the window is still open; it may be asking whether to save".into()),
                (Ok(true), Some(true)) => Look::Verified(format!("the window is {STAYS}")),
                (Ok(true), _) => Look::Verified("the window is gone".into()),
            };
        }
        let (is_so, other) = match action {
            "focus" => ("the window is in front", "another window is in front"),
            "minimize" => ("the window is minimised", "the window is not minimised"),
            "maximize" => ("the window is maximised", "the window is not maximised"),
            _ => return Look::Unverifiable("its new position or size is not read back".into()),
        };
        // Windows does it a moment later.
        let seen = until(Duration::from_secs(1), async || {
            let state = ask(&self.0, move |desktop| desktop.state(window)).await?;
            Ok(match action {
                "focus" => state.in_front,
                "minimize" => state.minimized,
                _ => state.maximized,
            })
        });
        match seen.await {
            Err(why) => Look::Unverifiable(why.to_string()),
            Ok(true) => Look::Verified(is_so.into()),
            Ok(false) => Look::Failed(other.into()),
        }
    }
}

impl Tool for ControlWindow {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let (action, target, begun) = (action(&work.args), word(&work.args, "target"), Instant::now());
            let (called, done) = self.does(&work, &action, &target).await?;
            let about = if action == "close_current" { "active" } else { &target };
            Ok(told(&work, called, about, begun, &done).pretty())
        })
    }

    fn look<'a>(&'a self, args: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            let (action, target) = (action(args), word(args, "target"));
            Some(Ok(self.look_at(&action, target.trim(), &message(output)).await))
        })
    }
}
