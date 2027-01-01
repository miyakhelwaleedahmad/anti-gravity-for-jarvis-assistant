//! JARVIS's own window: what is written there, and what the owner types
//! (`startCLI` in `jarvis.ts`, `core/modelCommands.ts`).

use std::io::Write as _;
use std::sync::Arc;

use jarvis_base::hits;
use jarvis_base::text::first;
use jarvis_core::words::input::has_no_words;
use jarvis_guard::question::Source;
use jarvis_health::own::Said;
use serde_json::Value;

use super::House;

/// A console that is closed is no reason to break.
pub(super) fn print(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{text}");
    let _ = out.flush();
}

const MODEL_HELP: &str = "Model commands:
  model status                         which model each specialist uses
  model list <specialist>              its approved models
  model set <specialist> <model>       e.g. model set conversation flash
  model reset <specialist>             back to its default
Specialists: conversation (Gemini), research (GPT), coding (Claude), camera and camera backup (Claude or GPT).";

fn models_told(all: &Value) -> String {
    let word = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let mut lines = vec!["Models, sir:".to_owned()];
    for one in list(&all["specialists"]) {
        let chosen = &one["selected"];
        let choice = if chosen.is_object() {
            format!(
                "your choice ({}, set {} by {})",
                word(&chosen["name"]),
                first(&word(&chosen["at"]), 16).replace('T', " "),
                word(&chosen["by"])
            )
        } else {
            "default".into()
        };
        lines.push(format!(
            "  {} ({}): {}, {choice}. Default: {}.",
            word(&one["label"]),
            word(&one["family"]),
            word(&one["current"]),
            word(&one["defaultModel"])
        ));
        if let Some(why) = one["unavailable"].as_str() {
            lines.push(format!("    Not choosable yet: {why}."));
        }
        let choices = list(&one["choices"]);
        let choices: Vec<String> = choices
            .iter()
            .map(|one| format!("{} ({})", word(&one["name"]), word(&one["id"])))
            .collect();
        let choices = if choices.is_empty() {
            "none".into()
        } else {
            choices.join(", ")
        };
        lines.push(format!("    Approved: {choices}."));
    }
    for one in list(&all["fixed"]) {
        lines.push(format!(
            "  {}: {} ({}).",
            word(&one["label"]),
            word(&one["model"]),
            word(&one["note"])
        ));
    }
    let warnings = list(&all["warnings"]);
    for one in warnings.iter().chain([&all["problem"]]).filter_map(Value::as_str) {
        lines.push(format!("  Note: {one}"));
    }
    lines.join("\n")
}

impl House {
    /// A command about the models, or `None` when it is none.
    fn model_command(&self, line: &str) -> Option<String> {
        let line = line.trim().trim_end_matches(['.', '!', '?']);
        let words: Vec<&str> = line.split_whitespace().collect();
        let small: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
        let selection = &self.rest()?.hands.selection;
        let help = |why: &str| format!("{why}\n{MODEL_HELP}");
        // "camera backup" is one specialist.
        let is_backup = small.len() > 3 && ["camera", "eyes"].contains(&small[2].as_str()) && small[3] == "backup";
        let who = if is_backup {
            "camera backup".to_owned()
        } else {
            small.get(2).cloned().unwrap_or_default()
        };
        let rest = &words[(if is_backup { 4 } else { 3 }).min(words.len())..];
        let one_only = |verb: &str| {
            help(&format!(
                "\"model {verb}\" takes one specialist; I read \"{}\". For example: model {verb} conversation.",
                words[2..].join(" ")
            ))
        };
        let small: Vec<&str> = small.iter().map(String::as_str).collect();
        Some(match small[..] {
            ["model" | "models"] | ["model", "status"] => models_told(&selection.status()),
            ["model", "help", ..] => MODEL_HELP.into(),
            ["model", "list"] => help("Say which specialist: model list research."),
            ["model", "reset"] => help("Say which specialist: model reset research."),
            ["model", "list", ..] if !rest.is_empty() => one_only("list"),
            ["model", "reset", ..] if !rest.is_empty() => one_only("reset"),
            ["model", "list", ..] => match selection.list(&who) {
                Some(told) => {
                    let one = &told["specialist"];
                    let word = |value: &Value| value.as_str().unwrap_or_default().to_owned();
                    let chosen = one["selected"]["id"].as_str();
                    let mut lines = vec![format!(
                        "{} ({}) uses {}{}. Approved models:",
                        word(&one["label"]),
                        word(&one["family"]),
                        word(&one["current"]),
                        match one["selected"]["name"].as_str() {
                            Some(name) => format!(" (your choice: {name})"),
                            None => " (default)".into(),
                        }
                    )];
                    for choice in one["choices"].as_array().into_iter().flatten() {
                        let mark = if chosen.is_some_and(|id| choice["id"] == id) {
                            "  ← chosen"
                        } else {
                            ""
                        };
                        lines.push(format!("  {}: {}{mark}", word(&choice["name"]), word(&choice["id"])));
                    }
                    if let Some(why) = one["unavailable"].as_str() {
                        lines.push(format!("Not choosable yet: {why}."));
                    }
                    lines.join("\n")
                }
                None => selection.set(&who, "", "cli").text,
            },
            ["model", "reset", ..] => selection.reset(&who, "cli").text,
            ["model", "set", ..] if who.is_empty() || rest.is_empty() => {
                help("Say the specialist and the model: model set research terra.")
            }
            ["model", "set", ..] => selection.set(&who, &rest.join(" "), "cli").text,
            _ => return None,
        })
    }

    fn state_told(&self) -> String {
        let Some(rest) = self.rest() else {
            return "JARVIS is still starting.".into();
        };
        let mut lines = vec![format!("State: {}", rest.requests.states.now().name())];
        let connected = self.connected();
        lines.push(format!(
            "Voice programs that are connected: {}",
            if connected.is_empty() {
                "none".into()
            } else {
                connected.join(", ")
            }
        ));
        for one in self.ledger.all(Some(&connected), (self.now)()) {
            let state = serde_json::to_value(one.state).unwrap_or_default();
            lines.push(format!(
                "  {}: {} ({})",
                one.pipeline.label(),
                state.as_str().unwrap_or_default(),
                one.detail
            ));
        }
        lines.join("\n")
    }

    /// A line the owner typed. `true`: JARVIS ends.
    pub(super) fn typed(self: &Arc<Self>, line: &str) -> bool {
        let Some(rest) = self.rest() else { return false };
        // The answer to a question on display is no command.
        if rest.guard.gate.typed(line) {
            return false;
        }
        let input = line.trim();
        if input.is_empty() {
            return false;
        }
        if has_no_words(input) {
            print(&format!("[JARVIS] Ignored: no words in \"{}\".", first(input, 40)));
            return false;
        }
        let small = input.to_lowercase();
        match small.as_str() {
            "exit" | "quit" => return true,
            "status" => print(&self.state_told()),
            "memory" => {
                let store = &rest.keeper.store;
                let (facts, before) = store.all();
                print(&format!(
                    "Memory: {} facts, {} that were true before, {} lines of the talk.",
                    facts.len(),
                    before.len(),
                    store.lines(usize::MAX).len()
                ));
            }
            "tools" => print(&format!(
                "Tools: {}",
                rest.registry.names().collect::<Vec<_>>().join(", ")
            )),
            _ if small == "goals"
                || hits!(r"^goal \S", "i", input) && !hits!(r"^goal (?:control|create)\b", "i", input) =>
            {
                let which = input.get(5..).unwrap_or_default().trim();
                let which = if which.eq_ignore_ascii_case("status") {
                    ""
                } else {
                    which
                };
                let now = (self.now)();
                print(&rest.book.all().told(which, now));
            }
            _ => {
                if let Some(reply) = self.phone_order(input, true) {
                    print(&format!("[JARVIS] {}", reply.text));
                } else if let Some(reply) = rest.own.answer(input, Said::Typed) {
                    print(&format!("[JARVIS] {}", reply.text));
                    if let Some(later) = reply.later {
                        tokio::spawn(async move {
                            if let Ok(report) = later.await {
                                print(&format!("[JARVIS] {report}"));
                            }
                        });
                    }
                } else if let Some(text) = self.model_command(input) {
                    print(&format!("[JARVIS] {text}"));
                } else {
                    rest.way.ask(input, Source::Cli);
                }
            }
        }
        false
    }

    /// Reads what the owner types, until JARVIS ends or the console is closed.
    pub(super) fn read_the_console(self: &Arc<Self>) {
        let (me, runtime) = (Arc::downgrade(self), tokio::runtime::Handle::current());
        // A line is waited for without an end, so this thread belongs to nobody.
        let read = move || {
            let mut line = String::new();
            loop {
                line.clear();
                let read = std::io::stdin().read_line(&mut line);
                let Some(me) = me.upgrade() else { return };
                let _inside = runtime.enter();
                match read {
                    Ok(0) => {
                        me.stop.stop("the console was closed");
                        return;
                    }
                    Ok(_) if me.typed(&line) => {
                        me.stop.stop("the owner typed it");
                        return;
                    }
                    Ok(_) => {}
                    Err(e) => {
                        tracing::warn!("the console cannot be read: {e}");
                        return;
                    }
                }
            }
        };
        let _ = std::thread::Builder::new().name("jarvis-console".into()).spawn(read);
    }
}
