//! Fixed commands: done at once, without a model and without the memory. What
//! is said comes from what the tool gave back.

use jarvis_base::replaced;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::Errand;
use super::states::State;
use crate::plan::Args;
use crate::say::commands::{self, Ended, failed};
use crate::say::results;
use crate::tool::{Outcome, data};
use crate::words::route::{Route, preference_words};

const NO_TABS: &str = "I could not read my Chrome's tabs, sir.";
/// "Continue what I was doing" means nothing older than this.
const RECENT_MS: i64 = 12 * 3_600_000;

fn args(value: Value) -> Args {
    match value {
        Value::Object(args) => args.into_iter().filter(|(_, v)| !v.is_null()).collect(),
        _ => Args::new(),
    }
}

/// The sentence a tool made itself, or why it did not work.
fn own_words(outcome: &Outcome, field: &str, otherwise: &str) -> String {
    let said = outcome.answer();
    let said = said.as_ref().and_then(|answer| answer[field].as_str());
    said.map_or_else(|| failed(outcome, otherwise), str::to_owned)
}

/// One step of a repair, as the diagnosis proposes it.
struct Proposal {
    tool: String,
    args: Args,
    says: String,
    did: String,
}

impl Errand<'_> {
    async fn use_tool(&self, tool: &str, value: Value) -> Outcome {
        let outcome = self
            .parts()
            .tools
            .execute(tool, &args(value), &self.who, &self.stop)
            .await;
        if !outcome.success {
            tracing::info!("{tool}: {}", outcome.code());
        }
        outcome
    }

    /// The first line is said; the rest is for the eyes.
    async fn first_line(&self, tool: &str, value: Value, otherwise: &str) -> String {
        let outcome = self.use_tool(tool, value).await;
        let (first, rest) = outcome.output.split_once('\n').unwrap_or((&outcome.output, ""));
        if !rest.is_empty() {
            self.show(rest);
        }
        if outcome.success && !first.is_empty() {
            first.to_owned()
        } else {
            otherwise.to_owned()
        }
    }

    pub(super) async fn fixed(&mut self, route: &Route) {
        tracing::info!("a fixed command: {}", route.kind);
        // An offer holds for the very next sentence.
        let offer = super::lock(&self.all.offer).take();
        self.go(State::Planning);
        self.go(State::Executing);
        let reply = match route.kind {
            "continue_confirmed" => {
                self.follow_up = offer.map(|(words, _)| words);
                return;
            }
            "continue_work" => self.go_on().await,
            "stop" => {
                self.parts().voice.hush();
                route.reply.clone()
            }
            _ => self.done(route).await,
        };
        self.say(&reply);
    }

    async fn done(&self, route: &Route) -> String {
        let target = route.target.as_deref().unwrap_or_default();
        let ok = |outcome: Outcome, otherwise: &str| {
            if outcome.success {
                route.reply.clone()
            } else {
                failed(&outcome, otherwise)
            }
        };
        let tab = |outcome: Outcome, otherwise: &str| {
            let why = commands::tab(&outcome).filter(|_| !outcome.success);
            why.unwrap_or_else(|| ok(outcome, otherwise))
        };
        // What a command holds besides its kind, as data.
        let held = || data(target).unwrap_or_default();
        match route.kind {
            "open_app" => self.open(target, &route.reply).await,
            "close_browser_tab" => tab(
                self.use_tool("control_browser", json!({"action": "close", "target": target}))
                    .await,
                &format!("I tried to close the tab \"{target}\" but encountered an issue, sir."),
            ),
            "close_current_tab" => tab(
                self.use_tool("control_browser", json!({"action": "close_current"}))
                    .await,
                "I tried to close the current tab but encountered an issue, sir.",
            ),
            "close_app" => ok(
                self.use_tool("control_app", json!({"action": "close", "target": target}))
                    .await,
                &format!("I tried to close the application \"{target}\" but encountered an issue, sir."),
            ),
            "close_browser" => ok(
                self.use_tool("control_browser", json!({"action": "close_browser"}))
                    .await,
                "I did not close JARVIS's Chrome, sir.",
            ),
            "close_current_window" => ok(
                self.use_tool("control_window", json!({"action": "close_current"}))
                    .await,
                "I tried to close the active window but encountered an issue, sir.",
            ),
            "get_system_state" => {
                let outcome = self.use_tool("get_system_state", json!({})).await;
                self.show(&outcome.output);
                if outcome.success {
                    results::system_state(&outcome.answer().unwrap_or_default())
                } else {
                    "Failed to retrieve system state, sir.".into()
                }
            }
            "get_browser_tabs" => {
                let outcome = self.use_tool("get_browser_tabs", json!({})).await;
                self.show(&outcome.output);
                match outcome.answer() {
                    Some(Value::Array(tabs)) => results::tabs(&tabs),
                    _ => outcome.field("spoken").unwrap_or_else(|| NO_TABS.into()),
                }
            }
            "is_tab_open" => {
                let outcome = self.use_tool("is_tab_open", json!({ "tabNameOrUrl": target })).await;
                match (outcome.success, outcome.output == "true") {
                    (true, true) => format!("Yes, the {target} tab is open, sir."),
                    (true, false) => format!("No, the {target} tab is not open, sir."),
                    _ => outcome.field("spoken").unwrap_or_else(|| NO_TABS.into()),
                }
            }
            "whats_running" => {
                let (apps, servers) = tokio::join!(
                    self.use_tool("get_open_apps", json!({})),
                    self.use_tool("dev_status", json!({}))
                );
                let servers = commands::servers(&servers);
                if apps.success {
                    results::running(&apps.answer().unwrap_or_default(), &servers)
                } else {
                    let why = apps.field("spoken");
                    let why = why.unwrap_or_else(|| "I can't read the open windows right now, sir.".into());
                    format!("{why} {servers}")
                }
            }
            "enable_full_control_session" => {
                let outcome = self.use_tool(route.kind, json!({ "source": self.source() })).await;
                if outcome.success {
                    "Full control mode enabled, sir.".into()
                } else if outcome.code() == "PERMISSION_DENIED" {
                    // It says where the mode can be switched on.
                    outcome.output
                } else {
                    failed(&outcome, "I did not turn on full control mode, sir.")
                }
            }
            "status" => {
                let outcome = self.use_tool("system_overview", json!({})).await;
                commands::pc(if outcome.success { &outcome.output } else { "" })
            }
            "dev_status" => commands::servers(&self.use_tool("dev_status", json!({})).await),
            "diagnose_app" => self.diagnose().await,
            "agent_status" => {
                let (question, agent) = target.split_once('|').map_or((target, None), |(q, a)| (q, Some(a)));
                let question = if question.is_empty() { "summary" } else { question };
                self.first_line(
                    "agent_status",
                    json!({"question": question, "agent": agent}),
                    "I could not read what the agents are doing, sir.",
                )
                .await
            }
            "goal_status" => {
                self.first_line("goal_status", json!({}), "I could not read the goals, sir.")
                    .await
            }
            "agent_stop" => {
                let which = if target.is_empty() { "latest" } else { target };
                let outcome = self.use_tool("cancel_agent_task", json!({ "which": which })).await;
                own_words(&outcome, "message", "I could not stop the agents, sir.")
            }
            "delegate" => {
                let task = json!({"task": target, "specialist": route.specialist});
                let outcome = self.use_tool("delegate_task", task).await;
                let started = outcome
                    .answer()
                    .and_then(|a| Some(format!("On it, sir. {}", a["message"].as_str()?)));
                started.unwrap_or_else(|| failed(&outcome, "I could not start the agents, sir."))
            }
            "goal_control" => {
                let (action, goal) = target.split_once('|').unwrap_or((target, ""));
                let outcome = self
                    .use_tool("goal_control", json!({"action": action, "goal": goal}))
                    .await;
                let error = |a: Value| Some(format!("{} Sir.", a["error"].as_str()?));
                let error = outcome.answer().filter(|a| !a["message"].is_string()).and_then(error);
                error.unwrap_or_else(|| own_words(&outcome, "message", "I could not change that goal, sir."))
            }
            "goal_create" => {
                let goal = held();
                let outcome = self
                    .use_tool(
                        "goal_create",
                        json!({"objective": goal["objective"], "kind": goal["kind"], "schedule": goal["scheduleText"]}),
                    )
                    .await;
                let error = |a: Value| Some(format!("I could not record that goal: {}", a["error"].as_str()?));
                let error = outcome.answer().filter(|a| !a["message"].is_string()).and_then(error);
                error.unwrap_or_else(|| own_words(&outcome, "message", "I could not record that goal, sir."))
            }
            "youtube_search" | "youtube_play" | "site_search" => {
                let asked = held();
                let what = match route.kind {
                    "youtube_search" => json!({"query": asked["query"], "open": asked["open"]}),
                    "youtube_play" => json!({"action": asked["action"]}),
                    _ => json!({"site": asked["site"], "query": asked["query"]}),
                };
                commands::desktop(route.kind, &asked, &self.use_tool(route.kind, what).await)
            }
            "youtube_trending" => {
                let asked = held();
                let what = json!({"region": asked["region"], "category": asked["category"]});
                let outcome = self.use_tool(route.kind, what).await;
                self.show(&outcome.output);
                commands::trending(&outcome)
            }
            "health_check" | "self_check_full" | "repair_report" | "investigate_stuck" => {
                let mode = match route.kind {
                    "health_check" => "quick",
                    "self_check_full" => "full",
                    "repair_report" => "report",
                    _ => "stuck",
                };
                let outcome = self.use_tool("self_check", json!({ "mode": mode })).await;
                if let Some(Value::Array(details)) = outcome.answer().map(|a| a["details"].clone()) {
                    let lines: Vec<&str> = details.iter().filter_map(Value::as_str).collect();
                    self.show(&lines.join("\n"));
                }
                own_words(&outcome, "spoken", "I could not check myself, sir.")
            }
            "heal" | "repair_last" | "repair_continue" | "repair_stop" | "repair_explain_block" => {
                let action = match route.kind {
                    "heal" => "heal",
                    "repair_last" => "last",
                    "repair_continue" => "continue",
                    "repair_stop" => "stop",
                    _ => "explain",
                };
                let outcome = self.use_tool("self_repair", json!({ "action": action })).await;
                own_words(&outcome, "spoken", "I could not start the repair, sir.")
            }
            "memory_brain" => {
                let action = if target.is_empty() { "status" } else { target };
                let own = if action == "remember_preference" {
                    preference_words(self.input)
                } else {
                    String::new()
                };
                let value = if own.is_empty() {
                    route.value.clone().unwrap_or_default()
                } else {
                    own
                };
                let outcome = self
                    .use_tool("memory_brain", json!({"action": action, "value": value}))
                    .await;
                own_words(&outcome, "message", "I could not reach my second brain, sir.")
            }
            "propose_code_repair" => {
                let outcome = self.use_tool(route.kind, json!({})).await;
                own_words(&outcome, "spoken", "I could not start the code repair, sir.")
            }
            "list_capabilities" => {
                let outcome = self.use_tool(route.kind, json!({})).await;
                self.show(&outcome.output);
                if outcome.success {
                    route.reply.clone()
                } else {
                    "I could not read my tool list, sir.".into()
                }
            }
            "what_can_you_do" => {
                self.show(&self.parts().tools.overview());
                route.reply.clone()
            }
            _ => route.reply.clone(),
        }
    }

    fn source(&self) -> Value {
        serde_json::to_value(self.who.source).unwrap_or_default()
    }

    async fn open(&self, name: &str, reply: &str) -> String {
        let outcome = self
            .use_tool("open_app", json!({"target": name, "source": self.source()}))
            .await;
        let answer = data(&outcome.output).unwrap_or_default();
        // JARVIS's own Chrome says why in a sentence; the whole of it is in the console.
        let chrome = if !outcome.success && answer["method"] == "jarvis-chrome" {
            let whole = outcome.code();
            let first = jarvis_base::found!(r"^[\s\S]*?\.(?=\s)", whole).map_or(whole, |hit| hit.all());
            answer["spoken"].as_str().unwrap_or(first).to_owned()
        } else {
            String::new()
        };
        let reply = if outcome.success {
            if outcome.check().is_some_and(|check| !check.verified) {
                format!("I started {name}, sir, but I can't check from here that it opened.")
            } else {
                reply.to_owned()
            }
        } else if !chrome.is_empty() {
            format!("I couldn't open {name}, sir. {chrome}")
        } else {
            let otherwise = format!("I tried to open {name} but encountered an issue, sir.");
            failed(&outcome, &otherwise)
        };
        match super::answer::notice(&outcome.output).filter(|_| outcome.success) {
            Some(notice) => format!("{notice} {reply}"),
            None => reply,
        }
    }

    /// "Why isn't my application working?": what was found, the repairs it
    /// proposes, each through the guard, and a second look.
    async fn diagnose(&self) -> String {
        let look = async || {
            let outcome = self.use_tool("diagnose_app", json!({})).await;
            self.show(&outcome.output);
            outcome.answer()
        };
        let Some(before) = look().await else {
            return "I could not check the application, sir.".into();
        };
        let faults = before["faults"].as_array().map_or(&[][..], Vec::as_slice);
        let repairs = |fault: &Value| fault["repairs"].as_array().cloned().unwrap_or_default();
        let proposals: Vec<Proposal> = faults
            .iter()
            .flat_map(repairs)
            .map(|repair| Proposal {
                tool: repair["tool"].as_str().unwrap_or_default().to_owned(),
                args: args(repair["args"].clone()),
                says: repair["says"].as_str().unwrap_or_default().to_owned(),
                did: repair["did"].as_str().unwrap_or_default().to_owned(),
            })
            .collect();
        if proposals.is_empty() {
            return commands::diagnosis(&before);
        }
        let named = faults.iter().filter(|fault| !repairs(fault).is_empty());
        let named: Vec<&str> = named.filter_map(|fault| fault["text"].as_str()).collect();
        let why = format!(
            "To get your application working, JARVIS needs to repair this: {}.",
            named.join("; ")
        );
        let mut done = Vec::new();
        let mut reloaded = None;
        for step in &proposals {
            self.parts()
                .memory
                .happened("repair", &format!("Repair: {}", step.says), 7);
            let outcome = self.repair(&why, &step.tool, &step.args).await;
            if !outcome.success {
                let why = results::repair_failed(outcome.code(), &outcome.output, outcome.evidence());
                let ended = Ended::Stopped {
                    says: &step.says,
                    why: &why,
                };
                return commands::repair(&before, &done, &ended);
            }
            if step.tool == "browser_navigate" {
                reloaded = Some(step.args.get("tab").and_then(Value::as_str).unwrap_or_default());
            }
            done.push(step.did.clone());
        }
        let after = look().await;
        let ended = Ended::Through {
            after,
            reloaded_tab: reloaded,
        };
        commands::repair(&before, &done, &ended)
    }

    /// A step of a repair: the owner sees the failure as the reason.
    pub(super) async fn repair(&self, why: &str, tool: &str, args: &Args) -> Outcome {
        let who = jarvis_guard::Who {
            repairs: Some(why.to_owned()),
            ..self.who.clone()
        };
        self.parts().tools.execute(tool, args, &who, &self.stop).await
    }

    /// "Continue what I was doing": the last request, when it is recent and
    /// not done. It is only offered; a yes makes it a request of its own.
    async fn go_on(&self) -> String {
        let now = self.parts().world.clock().now_ms;
        let last = self.parts().goals.latest();
        let last = last.filter(|last| now - last.at < RECENT_MS);
        if let Some(last) = last
            .as_ref()
            .filter(|l| l.status != "completed" && l.status != "cancelled")
        {
            *super::lock(&self.all.offer) = Some((last.words.clone(), Instant::now()));
            return results::offer_to_go_on(&last.words, &results::unfinished(&last.status, &last.error));
        }
        let (browser, window) = tokio::join!(
            self.use_tool("browser_state", json!({})),
            self.use_tool("get_active_window", json!({}))
        );
        let bare = replaced!(
            &browser.output,
            r"^<untrusted_context[^>]*>\n?|\n?<\/untrusted_context>$",
            "g",
            ""
        );
        let title = |value: &Value| value["title"].as_str().filter(|t| !t.is_empty()).map(str::to_owned);
        let tab = data(&bare)
            .filter(|_| browser.success)
            .and_then(|state| title(&state["visibleTab"]));
        let on_screen = tab.or_else(|| title(&window.answer()?));
        let done = last.filter(|last| last.status == "completed").map(|last| last.words);
        results::ask_what_to_go_on_with(done.as_deref(), on_screen.as_deref())
    }
}
