//! `open_app` (`skills/automation`): the apps and pages of the guard's list. A
//! page, or Chrome, opens in the browser that is meant.

use std::sync::Arc;
use std::time::Duration;

use jarvis_base::hits;
use jarvis_base::numbers::trim;
use jarvis_core::words::browser::{Browser as Which, named_in};
use jarvis_guard::apps::{Answer, resolve};
use jarvis_guard::question::{About, Question};
use jarvis_guard::risk::Args;
use jarvis_models::talk::Later;
use jarvis_tools::{Look, Tool, Work};
use serde_json::Value;

use super::app::{has_tab, launched, runs};
use super::{Desktop, Start, word};
use crate::browser::Browser;
use crate::browser::everyday::Everyday;
use crate::report::Report;

pub struct OpenApp {
    pub desktop: Arc<dyn Desktop>,
    pub browser: Arc<Browser>,
    pub everyday: Arc<Everyday>,
}

fn is_on(args: &Args, name: &str) -> bool {
    match args.get(name) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(yes)) => *yes,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(_) => true,
    }
}

impl OpenApp {
    /// The owner's yes at the console, for Command Prompt.
    async fn may(&self, work: &Work, opens: &str, why: &str) -> bool {
        let question = Question::new(About {
            title: Some("Open Command Prompt"),
            target: opens,
            request: work.who.request.as_deref().unwrap_or_default(),
            reason: why,
            risk: 3,
            source: work.who.source.unwrap_or_default(),
            agent: work.who.agent.as_deref(),
            agent_ids: work.who.agent_ids.clone(),
            ..About::default()
        });
        work.ask(question).await.approved
    }

    async fn page(&self, work: &Work, page: Option<&str>) -> (&'static str, Result<Option<(u16, String)>, String>) {
        let named = work.who.request.as_deref().and_then(named_in);
        let browser = named.unwrap_or_else(|| self.browser.choice.usual());
        // Obscura has no window: what the owner wants to see goes to the everyday Chrome.
        let is_own = browser == Which::Jarvis;
        let shown_in = if is_own { Which::Jarvis } else { Which::Everyday };
        self.browser.choice.goes_on_in(Some(shown_in));
        if is_own {
            let shown = Box::pin(self.browser.show(page)).await;
            let shown = shown.map(|(at, tab)| Some((at.port, tab.id)));
            return ("jarvis-chrome", shown.map_err(|why| why.to_string()));
        }
        ("everyday-chrome", self.everyday.bring(page).await.map(|()| None))
    }

    async fn open(&self, work: &Work) -> Report {
        let target = word(&work.args, "target");
        let target = trim(&target);
        if target.is_empty() {
            return Report::bad("Error: target is required to open an application or URL.");
        }
        let (what, dry) = (resolve(target), is_on(&work.args, "dryRun"));
        let refused = match what.answer {
            Answer::Opens => None,
            Answer::Refused(why) => Some(why),
            Answer::Asks(why) if dry => Some(why),
            Answer::Asks(why) => (!self.may(work, &what.open, why).await).then_some(why),
        };
        work.guard().tells("open_app", &what.open, "LOW_RISK", refused);
        let report = |good: bool| {
            Report::default()
                .with("success", good)
                .with("target", target)
                .with("resolvedTarget", what.open.as_str())
        };
        if let Some(why) = refused {
            return report(false).with("dryRun", dry).with("error", why);
        }
        if dry {
            return report(true).with("dryRun", true);
        }
        let is_page = hits!(r"^https?:\/\/", "i", &what.open);
        let (method, done) = if is_page || what.open == "chrome.exe" {
            Box::pin(self.page(work, is_page.then_some(what.open.as_str()))).await
        } else {
            let done = self.desktop.start(Start::Open(&what.open)).await;
            ("cmd-start", done.and_then(|code| launched(target, code)).map(|()| None))
        };
        let report = report(done.is_ok()).with("method", method);
        match done {
            Err(why) => report.with("error", why),
            Ok(None) => report,
            Ok(Some((port, tab))) => report.with("port", port).with("tabId", tab),
        }
    }

    async fn look_at(&self, args: &Args, output: &str) -> Look {
        let report: Value = serde_json::from_str(output).unwrap_or_default();
        if let (Some(port), Some(tab)) = (report["port"].as_u64(), report["tabId"].as_str()) {
            return has_tab(&self.browser, u16::try_from(port).unwrap_or(0), tab).await;
        }
        if is_on(args, "dryRun") {
            return Look::Unverifiable("a dry run opens nothing".into());
        }
        let opened = report["resolvedTarget"].as_str().unwrap_or_default();
        if hits!(r"^(?:https?:|www\.|ms-settings:|shell:)", "i", opened) || report["method"] == "everyday-chrome" {
            return Look::Unverifiable("a web page or a Windows page opened, which is not checked".into());
        }
        runs(&self.desktop, trim(&word(args, "target"))).await
    }
}

impl Tool for OpenApp {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move { Ok(Box::pin(self.open(&work)).await.line()) })
    }

    fn look<'a>(&'a self, args: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move { Some(Ok(self.look_at(args, output).await)) })
    }

    /// JARVIS's Chrome may have to start.
    fn needs(&self, _: &Args) -> Option<Duration> {
        Some(Duration::from_secs(60))
    }
}
