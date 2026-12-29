//! The browser tools (`core/tools/browserTools.ts`, `browserActionTools.ts`, the
//! skills `control_browser`, `get_browser_tabs` and `is_tab_open`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use jarvis_base::hits;
use jarvis_base::numbers::trim;
use jarvis_base::text::first;
use jarvis_guard::question::{About, Question, Undo};
use jarvis_guard::risk::Args;
use jarvis_models::talk::Later;
use jarvis_tools::{Look, Tool, Work};
use serde_json::{Value, json};

use super::Browser;
use super::act::Did;
use super::line::{Done, Fault, Port, Target};
use super::tabs::{Tab, clean, clean_url, framed, hidden};
use crate::diagnose;
use crate::report::{Report, check, looked, said};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// `browser_state`
    State,
    /// `browser_read_page`
    ReadPage,
    /// `browser_page_structure`
    Structure,
    /// `get_browser_tabs`
    Tabs,
    /// `is_tab_open`
    IsOpen,
    /// `browser_navigate`
    Navigate,
    /// `browser_tab`
    Tab,
    /// `browser_click`
    Click,
    /// `browser_type`
    Type,
    /// `browser_select`
    Select,
    /// `browser_scroll`
    Scroll,
    /// `browser_screenshot`
    Screenshot,
    /// `browser_download`
    Download,
    /// `browser_upload`
    Upload,
    /// `control_browser`: the older words for the same.
    Control,
}

pub struct BrowserTool {
    pub browser: Arc<Browser>,
    pub what: What,
}

fn text(args: &Args, name: &str) -> String {
    args.get(name).map(|value| said(Some(value))).unwrap_or_default()
}

fn flag(args: &Args, name: &str, otherwise: bool) -> bool {
    args.get(name)
        .map_or(otherwise, |value| *value == true || *value == "true")
}

/// A tab whose address is on youtube.com, or an empty one.
fn is_youtube_or_blank(url: &str) -> bool {
    hits!(
        r"^\s*about:blank\s*$|^https?://(?:[^/?#@]+\.)?youtube\.com(?::\d+)?(?:[/?#]|$)",
        "i",
        url
    )
}

fn is_sensitive(tab: &Target) -> bool {
    hits!("antigravity|github", "i", &format!("{} {}", tab.title, tab.url))
}

/// The end of a tab: its level comes from the tab that was found, not from the
/// words asked for. "youtube" can also match a page for signing in to Google.
async fn may_close(work: &Work, tool: &str, tab: &Target) -> Done<()> {
    let level = if is_youtube_or_blank(&tab.url) { 1 } else { 2 };
    let name = if tab.title.is_empty() { &tab.url } else { &tab.title };
    let name = clean(name, 60);
    if work.guard().level_fits(tool, level).is_err() {
        return Err(format!("Permission level {level} required to close the tab \"{name}\".").into());
    }
    if !is_sensitive(tab) {
        return Ok(());
    }
    let question = Question::new(About {
        tool: Some(tool),
        action: Some("close"),
        title: Some("Close browser tab"),
        target: &format!("Close sensitive tab: \"{name}\""),
        request: work.who.request.as_deref().unwrap_or_default(),
        effect: "Closes this tab of JARVIS's Chrome.",
        risk: 2,
        undo: Undo::Partial,
        source: work.who.source.unwrap_or_default(),
        agent: work.who.agent.as_deref(),
        agent_ids: work.who.agent_ids.clone(),
        ..About::default()
    });
    if work.ask(question).await.approved {
        Ok(())
    } else {
        Err("Action cancelled by user.".into())
    }
}

impl BrowserTool {
    fn name(&self) -> &'static str {
        match self.what {
            What::Control => "control_browser",
            _ => "browser_tab",
        }
    }

    /// Why JARVIS's Chrome is not the one this request is about.
    fn limit(&self, work: &Work) -> Done<()> {
        self.browser
            .choice
            .limit(&work.who)
            .map_or(Ok(()), |limit| Err(limit.into()))
    }

    // ── Reading ──────────────────────────────────────────────────────────────

    async fn at(&self) -> Done<Port> {
        match self.browser.chrome.running().await? {
            Some(running) => Ok(running.at),
            None => Err(match self.browser.chrome.checked().await {
                Err(why) => {
                    let why = why.to_string();
                    Fault::Said(why.replace("so no tab was changed", "so its tabs cannot be read"))
                }
                Ok(_) => "JARVIS's Chrome has just started; ask again.".into(),
            }),
        }
    }

    async fn read(&self, work: &Work) -> Done<String> {
        self.limit(work)?;
        let at = self.at().await?;
        if self.what == What::State {
            return Ok(framed(&self.browser.open_tabs(&at).await?));
        }
        let name = work.word("tab");
        let Some(tab) = self.browser.one_tab(name, &at).await? else {
            return Err(if trim(name).is_empty() {
                "No tab is open.".into()
            } else {
                let name = jarvis_base::replaced!(name, "[\"\\n]", "g", "");
                format!("No open tab matches \"{}\".", first(&name, 120)).into()
            });
        };
        Ok(match self.what {
            What::ReadPage => framed(&self.browser.text(&at, &tab).await?),
            _ => framed(&self.browser.built(&at, &tab).await?),
        })
    }

    /// A failure that can be said. "Not read" is never "no tab is open".
    fn not_read(&self, work: &Work, why: &Fault) -> String {
        let words = why.to_string();
        let (error, spoken) = if self.limit(work).is_err() {
            (words.clone(), words)
        } else if words.contains("is not running") {
            (
                words,
                "My Chrome is not running, sir, so I can't see its tabs.".to_owned(),
            )
        } else {
            (
                format!("JARVIS's Chrome did not list its tabs: {words}"),
                "I could not read my Chrome's tabs, sir.".to_owned(),
            )
        };
        Report::bad(&error).with("spoken", spoken).line()
    }

    async fn tabs(&self, work: &Work) -> Done<String> {
        self.limit(work)?;
        let at = self.at().await?;
        let mut tabs = self.browser.open_tabs(&at).await?.tabs;
        // Those behind the first twenty by title and address, so that none is left out.
        for page in at.pages().await? {
            if !tabs.iter().any(|tab| tab.id == page.id) {
                tabs.push(Tab {
                    id: page.id,
                    title: clean(&page.title, 200),
                    url: first(&hidden(&page.url), 500).to_owned(),
                    ..Tab::default()
                });
            }
        }
        serde_json::to_string_pretty(&tabs).map_err(|e| e.to_string().into())
    }

    async fn is_open(&self, work: &Work) -> Done<String> {
        let words = trim(&text(&work.args, "tabNameOrUrl")).to_lowercase();
        if words.is_empty() {
            return Ok("false".into());
        }
        self.limit(work)?;
        let pages = self.at().await?.pages().await?;
        let has = |text: &str| text.to_lowercase().contains(&words);
        Ok(pages.iter().any(|page| has(&page.title) || has(&page.url)).to_string())
    }

    // ── Acting ───────────────────────────────────────────────────────────────

    /// What the action is called in its report, and what it is about when it fails.
    fn called(&self, args: &Args) -> (String, String) {
        let action = text(args, "action").to_lowercase();
        let name = text(args, "ref");
        match self.what {
            What::Navigate => {
                let action = if action.is_empty() { "go".to_owned() } else { action };
                let target = if action == "go" {
                    clean_url(&text(args, "url"), 160)
                } else {
                    action.clone()
                };
                (action, target)
            }
            What::Tab => {
                let tab = args.get("tab").and_then(Value::as_str);
                let target = tab.map_or_else(|| clean_url(&text(args, "url"), 160), str::to_owned);
                (action, target)
            }
            What::Type => ("type".into(), name),
            What::Select => ("select".into(), name),
            What::Scroll => {
                let target = if name.is_empty() { Self::direction(args) } else { &name };
                ("scroll".into(), target.to_owned())
            }
            What::Screenshot => {
                let tab = args.get("tab").and_then(Value::as_str);
                ("screenshot".into(), tab.unwrap_or("the tab on screen").to_owned())
            }
            What::Download => ("download".into(), name),
            What::Upload => ("upload".into(), name),
            _ => ("click".into(), name),
        }
    }

    fn direction(args: &Args) -> &'static str {
        match text(args, "direction").to_lowercase().as_str() {
            "up" => "up",
            "top" => "top",
            "bottom" => "bottom",
            _ => "down",
        }
    }

    async fn act(&self, work: &Work) -> Done<Did> {
        self.limit(work)?;
        let (args, browser) = (&work.args, &self.browser);
        let word = |name: &str| work.word(name);
        let name = text(args, "ref");
        match self.what {
            What::Navigate => {
                let (action, _) = self.called(args);
                Box::pin(browser.navigate(&action, word("url"), word("tab"))).await
            }
            What::Tab => match text(args, "action").to_lowercase().as_str() {
                "new" => Ok(Box::pin(browser.new_tab(word("url"))).await?.0),
                action @ ("switch" | "close") => {
                    let (at, tab) = browser.named_tab(word("tab")).await?;
                    if action == "switch" {
                        return browser.switch(&at, &tab).await;
                    }
                    Box::pin(may_close(work, self.name(), &tab)).await?;
                    Box::pin(browser.close_tab(&at, &tab)).await
                }
                action => Err(format!("Unknown browser_tab action \"{}\".", clean(action, 20)).into()),
            },
            What::Type => {
                let (clear, enter) = (flag(args, "clear", true), flag(args, "enter", false));
                // As it is: a blank before a word can be meant.
                let typed = args.get("text").and_then(Value::as_str).unwrap_or_default();
                Box::pin(browser.type_into(&name, typed, clear, enter)).await
            }
            What::Select => Box::pin(browser.select(&name, word("option"))).await,
            What::Scroll => Box::pin(browser.scroll(&name, Self::direction(args), word("tab"))).await,
            What::Screenshot => Box::pin(browser.picture(word("tab"))).await,
            What::Download => Box::pin(browser.download(&name)).await,
            What::Upload => Box::pin(browser.upload(&name, word("path"), work.guard())).await,
            _ => Box::pin(browser.click(&name)).await,
        }
    }

    // ── control_browser ──────────────────────────────────────────────────────

    /// The words JARVIS says about it, and what it saw afterwards.
    async fn control(&self, work: &Work, action: &str, target: &str) -> Done<(String, Option<Did>)> {
        self.limit(work)?;
        let browser = &self.browser;
        let found = |tab: Option<Target>, otherwise: String| tab.ok_or(Fault::Said(otherwise));
        match action {
            "list" => {
                let at = self.browser.chrome.checked().await?;
                let pages = at.pages().await?;
                let pages: Vec<Report> = pages
                    .into_iter()
                    .map(|page| {
                        Report::default()
                            .with("title", page.title)
                            .with("url", hidden(&page.url))
                    })
                    .collect();
                Ok((serde_json::to_string_pretty(&pages).unwrap_or_default(), None))
            }
            "open_url" => {
                let (did, tab) = Box::pin(browser.new_tab(target)).await?;
                let at = browser.chrome.checked().await?;
                at.bring_forward(&tab.id).await?;
                Ok((format!("Opened URL: {} (tab {})", did.target, tab.id), Some(did)))
            }
            "close_browser" => Box::pin(self.close_chrome(work)).await,
            _ => {
                let at = browser.chrome.checked().await?;
                let tab = browser.one_tab(target, &at).await?;
                let title = |tab: &Target| format!("\"{}\" (tab {})", tab.title, tab.id);
                match action {
                    "focus" => {
                        let tab = found(tab, format!("Browser tab matching \"{target}\" not found."))?;
                        let did = browser.switch(&at, &tab).await?;
                        Ok((format!("Focused tab: {}", title(&tab)), Some(did)))
                    }
                    "refresh" => {
                        let none = if trim(target).is_empty() {
                            "No tab is open in JARVIS's Chrome.".into()
                        } else {
                            format!("No browser tab matches \"{target}\".")
                        };
                        let tab = found(tab, none)?;
                        let did = Box::pin(browser.navigate("reload", "", &tab.id)).await?;
                        let words = if did.good {
                            format!("Refreshed tab: {} (checked: {})", title(&tab), did.evidence)
                        } else {
                            format!(
                                "Reloaded tab {}, but the check found that {}",
                                title(&tab),
                                did.evidence
                            )
                        };
                        Ok((words, Some(did)))
                    }
                    _ => {
                        let none = if action == "close_current" {
                            "No tab is open in JARVIS's Chrome.".into()
                        } else {
                            format!("Tab matching \"{target}\" is not open, so nothing was closed.")
                        };
                        let tab = found(tab, none)?;
                        Box::pin(may_close(work, self.name(), &tab)).await?;
                        let did = Box::pin(browser.close_tab(&at, &tab)).await?;
                        Ok((format!("Closed tab: {}", title(&tab)), Some(did)))
                    }
                }
            }
        }
    }

    /// The whole Chrome of JARVIS. The owner is asked every time, with what is
    /// open in it, whatever was allowed before. Their own Chrome is never reached.
    async fn close_chrome(&self, work: &Work) -> Done<(String, Option<Did>)> {
        const NOT: &str = "JARVIS's Chrome was not closed";
        if work.guard().level_fits("control_browser", 2).is_err() {
            return Err("Permission Level 2 required to close JARVIS's Chrome.".into());
        }
        let Some(chrome) = self.browser.chrome.running().await? else {
            return Err("JARVIS's Chrome is not open; JARVIS never closes your own Chrome.".into());
        };
        let pages = chrome.at.pages().await.unwrap_or_default();
        let titles: Vec<String> = pages
            .iter()
            .take(3)
            .map(|page| {
                format!(
                    "\"{}\"",
                    clean(if page.title.is_empty() { &page.url } else { &page.title }, 40)
                )
            })
            .collect();
        let titles = match titles.join(", ") {
            none if none.is_empty() => String::new(),
            some => format!(": {some}{}", if pages.len() > 3 { ", …" } else { "" }),
        };
        let tabs = format!("{} tab{}{titles}", pages.len(), if pages.len() == 1 { "" } else { "s" });
        let question = Question::new(About {
            tool: Some("control_browser"),
            action: Some("close_browser"),
            title: Some("Close JARVIS's Chrome"),
            target: &format!("Close JARVIS's Chrome ({tabs})? Your own Chrome stays open."),
            request: work.who.request.as_deref().unwrap_or_default(),
            effect: "Closes every tab of JARVIS's own Chrome.",
            risk: 2,
            undo: Undo::Partial,
            source: work.who.source.unwrap_or_default(),
            agent: work.who.agent.as_deref(),
            agent_ids: work.who.agent_ids.clone(),
            ..About::default()
        });
        if !work.ask(question).await.approved {
            return Err(format!("{NOT}: not approved.").into());
        }
        // JARVIS has said by now that it was not done.
        if work.stop.is_stopped() {
            return Err(format!("{NOT}: the request had already ended when the answer came.").into());
        }
        let port = chrome.at.port;
        if self.browser.chrome.close(&chrome).await? {
            let did = Did {
                good: true,
                evidence: format!("nothing answers on JARVIS's Chrome's port {port} any more"),
                ..Did::default()
            };
            let words = format!("Closed JARVIS's Chrome ({tabs}) (port {port} no longer answers).");
            Ok((words, Some(did)))
        } else {
            Err(format!("JARVIS's Chrome is still open: port {port} still answers after the close request.").into())
        }
    }

    async fn controlled(&self, work: &Work) -> Result<String, String> {
        let action = text(&work.args, "action").to_lowercase();
        let target = text(&work.args, "target");
        let (called, about) = match action.as_str() {
            "list" => ("getChromeTabs", "browser"),
            "focus" => ("focusBrowserTab", target.as_str()),
            "close" => ("closeBrowserTab", target.as_str()),
            "close_current" => ("closeCurrentBrowserTab", "active"),
            "open_url" => ("openBrowserUrl", target.as_str()),
            "refresh" => ("refreshBrowserTab", target.as_str()),
            "close_browser" => ("closeBrowser", "JARVIS Chrome"),
            _ => return Err(format!("Unknown browser action: \"{action}\"")),
        };
        let begun = Instant::now();
        let asked = if action == "close_current" { "" } else { target.as_str() };
        let done = if action == "close" && trim(&target).is_empty() {
            Err("Say which tab to close.".into())
        } else {
            Box::pin(self.control(work, &action, asked)).await
        };
        #[allow(clippy::cast_possible_truncation)]
        let took = begun.elapsed().as_millis() as u64;
        let report = |good: bool, message: &str, error: Option<String>| {
            Report::default()
                .with("success", good)
                .with("action", called)
                .with("target", about)
                .with("permissionLevel", work.guard().session.level())
                .with("durationMs", took)
                .with("message", message)
                .with("error", error)
        };
        Ok(match done {
            Ok((message, did)) => {
                let mut report = report(true, &message, None);
                if let Some(did) = did {
                    report = report.with("check", check(did.good, &did.evidence));
                }
                report
            }
            Err(why) => report(false, "", Some(why.to_string())),
        }
        .pretty())
    }
}

impl Tool for BrowserTool {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            Ok(match self.what {
                What::State | What::ReadPage | What::Structure => {
                    let read = Box::pin(self.read(&work)).await;
                    read.unwrap_or_else(|why| format!("Error: {why}"))
                }
                What::Tabs => match Box::pin(self.tabs(&work)).await {
                    Ok(tabs) => tabs,
                    Err(why) => self.not_read(&work, &why),
                },
                What::IsOpen => match self.is_open(&work).await {
                    Ok(is_open) => is_open,
                    Err(why) => self.not_read(&work, &why),
                },
                What::Control => return Box::pin(self.controlled(&work)).await,
                _ => {
                    let (action, target) = self.called(&work.args);
                    match Box::pin(self.act(&work)).await {
                        Ok(did) => did.report(&action),
                        Err(why) => Report::default()
                            .with("success", false)
                            .with("action", action)
                            .with("target", target)
                            .with("error", clean(&why.to_string(), 400)),
                    }
                    .pretty()
                }
            })
        })
    }

    fn look<'a>(&'a self, _: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            if matches!(
                self.what,
                What::State | What::ReadPage | What::Structure | What::Tabs | What::IsOpen
            ) {
                return None;
            }
            let nothing = || Look::Unverifiable("the action reported no check".into());
            Some(Ok(looked(output).unwrap_or_else(nothing)))
        })
    }

    /// Chrome may have to start, and a page to load.
    fn needs(&self, _: &Args) -> Option<Duration> {
        match self.what {
            What::Download => Some(Duration::from_secs(150)),
            What::Navigate | What::Tab | What::Click | What::Type | What::Control => {
                Some(self.browser.to_load + Duration::from_secs(30))
            }
            _ => None,
        }
    }
}

impl diagnose::Tabs for Browser {
    fn open(&self) -> Later<'_, Option<Vec<diagnose::Tab>>> {
        Box::pin(async move {
            let running = self.chrome.running().await.ok()??;
            let open = self.open_tabs(&running.at).await.ok()?;
            let tabs = open.tabs.into_iter().map(|tab| diagnose::Tab {
                id: tab.id,
                title: tab.title,
                url: tab.url,
                status: tab.status,
                error: tab.error,
            });
            Some(tabs.collect())
        })
    }
}

/// For the report of a tool that opens a page in JARVIS's Chrome on its way.
pub fn page_of(did: &Did) -> Value {
    did.page
        .as_ref()
        .map_or(Value::Null, |(url, title)| json!({"url": url, "title": title}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_is_youtube_by_its_address_and_not_by_its_words() {
        for yes in [
            "https://www.youtube.com/watch?v=1",
            "http://youtube.com",
            "about:blank",
            "https://m.youtube.com:443/",
        ] {
            assert!(is_youtube_or_blank(yes), "{yes}");
        }
        for no in [
            "https://accounts.google.com/?continue=https://www.youtube.com/",
            "https://notyoutube.com/",
            "https://youtube.com.evil.example/",
            "https://a@youtube.com.example/",
            "javascript:'youtube.com'",
        ] {
            assert!(!is_youtube_or_blank(no), "{no}");
        }
    }
}
