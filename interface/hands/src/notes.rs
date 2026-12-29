//! `memory_brain`: the owner's commands for the notes in the Obsidian vault, and
//! the questions about errors of the past (`core/tools/secondBrainTool.ts`).

use std::sync::Arc;

use jarvis_base::numbers::trim;
use jarvis_base::replaced;
use jarvis_base::secrets::has_secret;
use jarvis_base::untrusted::untrusted;
use jarvis_core::words::liking::{Asks, GENERAL, detect, subject};
use jarvis_guard::risk::Args;
use jarvis_memory::likings::{Learned, Likings};
use jarvis_memory::notes::{Keep, Notes};
use jarvis_memory::polarity::terms;
use jarvis_memory::spaces::NewSpace;
use jarvis_models::talk::Later;
use jarvis_tools::{Look, Tool, Work};
use serde_json::{Value, json};

use crate::report::Report;

const ACTIONS: &str = "status, search, find_error, lessons, unresolved, init, organize, review_inbox, remember, \
                       remember_preference, create_space, learn, forget, recall";
const NO_SECRETS: &str = "I don't keep passwords, keys or tokens in my notes, sir.";

/// The errors JARVIS wrote down. They are kept by the part that repairs JARVIS.
pub trait Errors: Send + Sync {
    /// The last time an error like this came up; an empty text: the last one at all.
    fn find(&self, about: &str) -> Report;
    /// What was repaired and checked. `notes`: path and title of the lessons in the vault.
    fn lessons(&self, notes: &[(String, String)]) -> Report;
    fn unresolved(&self) -> Report;
}

pub struct MemoryBrain {
    pub notes: Arc<Notes>,
    pub likings: Arc<Likings>,
    /// `None` until that part is there. The tool says so, and not that there were none.
    pub errors: Option<Arc<dyn Errors>>,
}

fn told(good: bool, action: &str, message: impl Into<String>) -> Report {
    Report::default()
        .with("success", good)
        .with("action", action)
        .with("message", message.into())
}

/// Bad input or a rule of JARVIS, and no fault: it does not count against the tool.
fn refused(action: &str, message: impl Into<String>) -> Report {
    told(false, action, message).with("refused", true)
}

/// The end of a sentence for the owner.
fn sir(message: &str) -> String {
    format!("{}, sir.", message.strip_suffix('.').unwrap_or(message))
}

fn s(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

impl MemoryBrain {
    fn does(&self, action: &str, value: &str) -> Report {
        match action {
            "status" => self.status(),
            "init" => {
                let began = self.notes.begin();
                told(began.ok, action, sir(&began.message))
                    .with("created", began.created)
                    .with("migrated", began.migrated)
            }
            "organize" | "review_inbox" => self.organize(action),
            "learn" => {
                if trim(value).is_empty() {
                    return refused(action, "What should I learn, sir?");
                }
                if has_secret(value) {
                    return refused(action, NO_SECRETS);
                }
                self.learned(action, self.likings.learn(value, false))
            }
            "forget" => {
                let (of, about) = match detect(value) {
                    Asks::Forget { subject, topic, .. } => (Some(subject), topic),
                    _ => (subject(value), None),
                };
                let Some(of) = of else {
                    let which = "Which memories should I forget, sir? For example, your story preferences.";
                    return refused(action, which);
                };
                self.learned(action, self.likings.forget(of, about.as_deref()))
            }
            "recall" => {
                let of = match detect(value) {
                    Asks::Recall { subject, .. } => subject,
                    _ => subject(value).unwrap_or(GENERAL),
                };
                self.learned(action, Ok(self.likings.recall(of)))
            }
            "remember" | "remember_preference" => self.remember(action, value),
            "create_space" => self.new_space(action, value),
            "search" => self.search(action, value),
            "find_error" | "lessons" | "unresolved" => self.errors(action, value),
            _ => refused(action, format!("Unknown action \"{action}\". Use one of: {ACTIONS}.")),
        }
    }

    fn status(&self) -> Report {
        let status = self.notes.status();
        let waiting = status.pending;
        let message = if status.connected {
            let begun = if status.initialized {
                ""
            } else {
                ", not initialized yet"
            };
            let waiting = if waiting > 0 {
                format!(", {waiting} queued write(s) waiting")
            } else {
                String::new()
            };
            let spaces = status.categories;
            format!("My second brain is connected, sir: {spaces} memory spaces{begun}{waiting}.")
        } else {
            let waiting = if waiting > 0 {
                format!(" {waiting} write(s) are queued until it is back.")
            } else {
                String::new()
            };
            format!("My second brain is not connected, sir: {}.{waiting}", status.detail)
        };
        told(status.connected, "status", message).with("status", json!(status))
    }

    fn organize(&self, action: &str) -> Report {
        let tidied = match self.notes.tidy() {
            Ok(tidied) if tidied.ok => tidied,
            Ok(tidied) => return told(false, action, sir(&tidied.message)),
            Err(why) => return told(false, action, format!("I could not finish that, sir: {why}.")),
        };
        let left = self.notes.in_the_inbox();
        let likings = self.likings.tidy().unwrap_or_default();
        let (twice, unclear) = (likings.duplicates, likings.conflicts.join(", "));
        let about = if twice == 0 && unclear.is_empty() {
            String::new()
        } else {
            let unclear = if unclear.is_empty() {
                String::new()
            } else {
                format!("; my notes disagree about {unclear}, so tell me which is right")
            };
            format!(" Story preferences: {twice} duplicate{} retired{unclear}.", s(twice))
        };
        let message = tidied.message.strip_suffix('.').unwrap_or(&tidied.message);
        let message = format!(
            "{message}; {left} item{} still in the Memory Inbox, sir.{about}",
            s(left)
        );
        told(true, action, message)
            .with("moved", tidied.moved)
            .with("created", tidied.created)
            .with("merged", tidied.merged)
            .with("inbox", left)
            .with("preferences", json!(likings))
    }

    /// Success only for what really happened.
    fn learned(&self, action: &str, learned: Result<Learned, String>) -> Report {
        let learned = match learned {
            Ok(learned) => learned,
            Err(why) => return told(false, action, format!("I could not write that down, sir: {why}.")),
        };
        let good = !matches!(learned.status, "ignored" | "unavailable" | "failed");
        let not_set = self.notes.vault.open().is_err_and(|away| away.not_set);
        let is_refusal = learned.status == "ignored" || (learned.status == "unavailable" && not_set);
        let mut result = json!({"status": learned.status, "verified": learned.verified, "notes": learned.notes});
        if let Some(note) = learned.notes.first() {
            result["path"] = note.path.as_str().into();
        }
        let report = told(good, action, learned.message).with("result", result);
        if is_refusal {
            report.with("refused", true)
        } else {
            report
        }
    }

    fn remember(&self, action: &str, value: &str) -> Report {
        if trim(value).is_empty() {
            return refused(action, "What should I remember, sir?");
        }
        if has_secret(value) {
            return refused(action, NO_SECRETS);
        }
        let is_preference = action == "remember_preference";
        if is_preference && !detect(value).is_nothing() {
            return self.learned(action, self.likings.learn(value, true));
        }
        let new = Keep {
            text: value,
            explicit: true,
            source: Some("owner"),
            kind: is_preference.then_some("preference"),
            ..Keep::default()
        };
        let kept = match self.notes.keep(&new) {
            Ok(kept) => kept,
            Err(why) => return told(false, action, format!("I could not note that, sir: {why}.")),
        };
        let space = kept.category.as_deref().unwrap_or_default();
        let space = self
            .notes
            .space(space)
            .map_or_else(|| space.to_owned(), |space| space.title);
        let message = match kept.status {
            "saved" => {
                let old = if kept.replaced.is_some() {
                    " It replaces what I had noted before."
                } else {
                    ""
                };
                let new = kept.new_category.as_ref();
                let new = new.map(|new| format!(" I started a new memory space for it: {new}."));
                format!("Noted in {space}, sir.{old}{}", new.unwrap_or_default())
            }
            "updated" => format!("I already had that, sir; I updated the note in {space}."),
            "queued" => "My vault is not reachable, sir, so I queued it; it is filed when the vault is back.".into(),
            _ => format!("I did not keep that, sir: {}.", kept.reason),
        };
        let is_kept = kept.status != "skipped";
        let report = told(is_kept, action, message).with("result", json!(kept));
        if is_kept { report } else { report.with("refused", true) }
    }

    /// Why the vault cannot be used now, for the owner.
    fn away(&self, action: &str) -> Option<Report> {
        let away = self.notes.vault.open().err()?;
        let message = format!("My second brain is not available, sir: {}.", away.why);
        Some(if away.not_set {
            refused(action, message)
        } else {
            told(false, action, message)
        })
    }

    fn new_space(&self, action: &str, value: &str) -> Report {
        if let Some(away) = self.away(action) {
            return away;
        }
        let title = replaced!(trim(value), r"^(for|about|on)\s+", "i", "");
        if title.is_empty() {
            return refused(action, "What subject should the new space be for, sir?");
        }
        let wish = NewSpace {
            keywords: terms(&title),
            reason: "asked by the owner",
            ..NewSpace::default()
        };
        match self.notes.new_space(&title, &wish) {
            Ok(space) => {
                let message = format!("Created the memory space {}, sir.", space.folder);
                told(true, action, message).with("folder", space.folder)
            }
            Err(why) => {
                let message = format!("I did not create it, sir: {why}.");
                let rule = "not a clear space name|not a usable name|already exists|overlaps|limit of|new spaces today";
                if jarvis_base::pattern::Pattern::fixed(rule, "").hits(&why) {
                    refused(action, message)
                } else {
                    told(false, action, message)
                }
            }
        }
    }

    fn search(&self, action: &str, value: &str) -> Report {
        if let Some(away) = self.away(action) {
            return away;
        }
        let found = self.notes.search(value, 5);
        let Some(best) = found.first() else {
            return told(true, action, "Nothing in my notes matches that, sir.").with("hits", json!([]));
        };
        let n = found.len();
        let message = format!("I found {n} note{}, sir; the best is \"{}\".", s(n), best.title);
        let lines = found
            .iter()
            .map(|one| format!("- {} ({}): {}", one.title, one.path, one.snippet));
        let lines = lines.collect::<Vec<_>>().join("\n");
        told(true, action, message).with("notes", untrusted("second_brain:obsidian", &lines, 2_000))
    }

    fn errors(&self, action: &str, value: &str) -> Report {
        let Some(errors) = &self.errors else {
            return told(
                false,
                action,
                "I cannot look at my errors yet, sir: that part of me is not connected.",
            );
        };
        match action {
            "find_error" => errors.find(value),
            "lessons" => errors.lessons(&self.notes.lessons(5)),
            _ => errors.unresolved(),
        }
    }

    /// Whether what the report says is in the vault.
    fn is_so(&self, args: &Args, output: &str) -> Look {
        let Ok(report) = serde_json::from_str::<Value>(output) else {
            return Look::Unverifiable("the result was not JSON".into());
        };
        if report["success"] != true {
            return Look::Failed("the action reported failure".into());
        }
        let result = &report["result"];
        let vault = match self.notes.vault.open() {
            Ok(vault) => vault,
            Err(_) if result["status"] == "queued" => {
                return Look::Verified("queued in the outbox until the vault is back".into());
            }
            Err(away) => return Look::Failed(away.why),
        };
        let is_there = |path: &str| self.notes.vault.any(&vault, path).is_some();
        if let Some(notes) = result["notes"].as_array() {
            for note in notes {
                let (path, status) = (note["path"].as_str().unwrap_or_default(), &note["status"]);
                let Some(there) = self.notes.vault.any(&vault, path) else {
                    return Look::Failed(format!("{path} is not in the vault"));
                };
                let is = there.head.text("status");
                if *status != is.as_str() {
                    let status = status.as_str().unwrap_or_default();
                    return Look::Failed(format!("{path} is {is}, not {status}"));
                }
            }
            let n = notes.len();
            return Look::Verified(if n == 0 {
                "nothing was written; the notes were only read, or the owner was asked".into()
            } else {
                format!("{n} note{} in the vault as reported", s(n))
            });
        }
        let said = |good: bool, yes: String, no: &str| {
            if good {
                Look::Verified(yes)
            } else {
                Look::Failed(no.to_owned())
            }
        };
        match args.get("action").and_then(Value::as_str).unwrap_or_default() {
            "remember" | "remember_preference" => {
                let path = result["path"].as_str().unwrap_or_default();
                said(
                    is_there(path),
                    format!("{path} is in the vault"),
                    "the note is not in the vault",
                )
            }
            "create_space" => {
                let folder = report["folder"].as_str().unwrap_or_default();
                let is_there = !folder.is_empty() && self.notes.vault.has(&vault, folder);
                said(is_there, format!("{folder} exists"), "the folder is not in the vault")
            }
            "init" => {
                let index = is_there("JARVIS/00 Index/JARVIS Memory Index.md");
                said(
                    index,
                    "the main index is in the vault".into(),
                    "the main index is missing",
                )
            }
            _ => Look::Verified("the vault is connected and the action reported its result".into()),
        }
    }
}

impl Tool for MemoryBrain {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let done = tokio::task::spawn_blocking(move || self.does(work.word("action"), work.word("value")).line());
            done.await.map_err(|_| "the notes broke".into())
        })
    }

    fn look<'a>(&'a self, args: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move { Some(Ok(self.is_so(args, output))) })
    }
}
