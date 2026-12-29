//! The five Obscura tools (`core/tools/obscuraBrowserTools.ts`). Only the owner's
//! own requests use them, and never an agent. A page's words come back marked as
//! text from outside.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use jarvis_base::replaced;
use jarvis_base::text::first;
use jarvis_base::time::{iso, now_ms};
use jarvis_base::untrusted::untrusted;
use jarvis_core::words::browser::Browser;
use jarvis_guard::risk::Args;
use jarvis_models::talk::Later;
use jarvis_tools::{Look, Tool, Work};
use serde_json::json;

use super::{How, Obscura, Said};
use crate::browser::choice::Choice;
use crate::report::{Report, check, looked, said};

const FOR_THE_OWNER: &str =
    "Obscura is used only for the owner's own requests for now; an agent cannot use it. Nothing was sent to Obscura.";
const NOT_LOOKED_AT: &str = "Obscura reported it done; JARVIS has no separate check for this action";
const PAGE: &str = "obscura-page";

/// A tool: its name, its actions with Obscura's own tool for each, and whether its report holds a look.
pub struct Group {
    pub name: &'static str,
    actions: &'static [(&'static str, &'static str)],
    looks: bool,
}

pub const GROUPS: [Group; 5] = [
    Group {
        name: "obscura_browse",
        actions: &[
            ("navigate", "browser_navigate"),
            ("back", "browser_back"),
            ("forward", "browser_forward"),
            ("reload", "browser_reload"),
            ("close", "browser_close"),
        ],
        looks: true,
    },
    Group {
        name: "obscura_read",
        actions: &[
            ("snapshot", "browser_snapshot"),
            ("markdown", "browser_markdown"),
            ("links", "browser_links"),
            ("interactive_elements", "browser_interactive_elements"),
            ("detect_forms", "browser_detect_forms"),
            ("get_attribute", "browser_get_attribute"),
            ("count", "browser_count"),
            ("extract", "browser_extract"),
            ("search", "browser_search"),
        ],
        looks: false,
    },
    Group {
        name: "obscura_wait",
        actions: &[("for", "browser_wait_for"), ("for_text", "browser_wait_for_text")],
        looks: false,
    },
    Group {
        name: "obscura_view",
        actions: &[("scroll", "browser_scroll"), ("screenshot", "browser_screenshot")],
        looks: true,
    },
    Group {
        name: "obscura_tabs",
        actions: &[
            ("new", "browser_tab_new"),
            ("list", "browser_tab_list"),
            ("switch", "browser_tab_switch"),
            ("close", "browser_tab_close"),
        ],
        looks: true,
    },
];

/// Actions that give back no words of a page.
const WORDLESS: [&str; 5] = ["close", "scroll", "screenshot", "new", "switch"];

pub struct ObscuraTool {
    pub obscura: Arc<Obscura>,
    pub choice: Arc<Choice>,
    pub group: &'static Group,
    /// Where pictures are kept.
    pub pictures: PathBuf,
}

impl ObscuraTool {
    fn report(&self, action: &str, did: &Said) -> Report {
        let report = Report::default()
            .with("success", did.is_good())
            .with("tool", self.group.name)
            .with("action", action)
            .with("outcome", did.how.word());
        if !did.is_good() {
            return report.with("error", did.text.as_str());
        }
        let mut report = report;
        if let Some(evidence) = &did.evidence {
            report = report.with("evidence", evidence.as_str());
        }
        if let Some((url, title)) = &did.page {
            if !url.is_empty() {
                report = report.with("url", url.as_str());
            }
            if !title.is_empty() {
                report = report.with("page_title", untrusted(PAGE, title, 300));
            }
        }
        // After Obscura gave up waiting, its text is its own error and not the page's words.
        if !WORDLESS.contains(&action) && !did.text.is_empty() && did.how == How::Done {
            report = report.with("page_text", untrusted(PAGE, &did.text, 20_000));
        }
        let look = match &did.evidence {
            Some(evidence) => check(true, evidence),
            None => json!({"status": "unverifiable", "evidence": NOT_LOOKED_AT}),
        };
        report.with("check", look)
    }

    fn no(&self, action: &str, how: How, why: &str) -> Report {
        self.report(action, &Said::new(how, why))
    }

    fn keep(&self, action: &str, did: &Said) -> Result<Report, String> {
        let Some(image) = did.images.first() else {
            let why = if did.lost > 0 {
                "Obscura's screenshot was too large for JARVIS to keep (over 10 MiB), so nothing was saved."
            } else {
                "Obscura returned no image."
            };
            return Ok(self.no(action, How::Failed, why));
        };
        let name = format!("obscura-{}.png", replaced!(&iso(now_ms()), "[:.]", "g", "-"));
        let file = self.pictures.join(&name);
        let png = BASE64_STANDARD
            .decode(image)
            .map_err(|e| format!("the picture could not be read: {e}"))?;
        std::fs::create_dir_all(&self.pictures)
            .and_then(|()| std::fs::write(&file, png))
            .map_err(|e| format!("the picture could not be saved: {e}"))?;
        Ok(Report::default()
            .with("success", true)
            .with("tool", self.group.name)
            .with("action", action)
            .with("outcome", "done")
            .with("file", file.to_string_lossy())
            .with("check", check(true, &format!("the screenshot was saved ({name})"))))
    }

    async fn act(&self, work: &Work) -> Result<Report, String> {
        let group = self.group;
        let action = work
            .args
            .get("action")
            .map(|action| said(Some(action)))
            .unwrap_or_default();
        if work.who.agent.is_some() {
            return Ok(self.no(&action, How::Refused, FOR_THE_OWNER));
        }
        let Some((_, tool)) = group.actions.iter().find(|(known, _)| *known == action) else {
            let known: Vec<&str> = group.actions.iter().map(|(known, _)| *known).collect();
            let why = format!(
                "{} has no action \"{}\" (it has {}). Nothing was sent to Obscura.",
                group.name,
                first(&action, 40),
                known.join(", ")
            );
            return Ok(self.no(&action, How::Refused, &why));
        };
        let mut args: Args = work.args.clone();
        args.remove("action");
        let did = self.obscura.call(tool, args).await;
        // What the owner says next without naming a browser stays here.
        if did.how != How::Refused && work.who.request.is_some() {
            self.choice.goes_on_in(Some(Browser::Obscura));
        }
        if action == "screenshot" && did.is_good() {
            return self.keep(&action, &did);
        }
        Ok(self.report(&action, &did))
    }
}

impl Tool for ObscuraTool {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move { Ok(Box::pin(self.act(&work)).await?.pretty()) })
    }

    fn look<'a>(&'a self, _: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            let nothing = || Look::Unverifiable("the call reported no check".into());
            self.group.looks.then(|| Ok(looked(output).unwrap_or_else(nothing)))
        })
    }

    /// A start, a page, and a look at it.
    fn needs(&self, _: &Args) -> Option<Duration> {
        let limits = self.obscura.process.limits;
        Some(limits.to_start + limits.to_answer + super::TO_LOOK)
    }
}
