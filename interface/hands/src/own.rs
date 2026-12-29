//! What JARVIS says and changes about itself: what it can do, which models it
//! uses, full control mode, and how it and the PC are now (`capabilityTool`,
//! `modelSettingsTool`, `skills/*_full_control_session`, `skills/get_*_state`).

use std::sync::{Arc, OnceLock};

use jarvis_base::numbers::trim;
use jarvis_base::time::{iso, now_ms};
use jarvis_guard::question::Source;
use jarvis_models::selection::Selection;
use jarvis_models::talk::Later;
use jarvis_pc::desk::Window;
use jarvis_tools::about::{About, Category, External};
use jarvis_tools::{Look, Tool, Work};
use serde_json::{Value, json};

use jarvis_guard::risk::Args;

use crate::browser::Browser;
use crate::browser::tabs::{clean, clean_url};
use crate::looks::{Pc, ask};
use crate::report::{as_number, said};

fn word(args: &Args, name: &str) -> String {
    let value = args.get(name).filter(|value| !value.is_null());
    trim(&value.map(|value| said(Some(value))).unwrap_or_default()).to_owned()
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

/// What JARVIS can do, in groups. Filled when all tools are there.
#[derive(Clone, Default)]
pub struct Abilities(Arc<OnceLock<Vec<Value>>>);

impl Abilities {
    /// `windows`: whether JARVIS runs on it.
    pub fn are(&self, groups: &[(Category, Vec<&About>)], windows: bool) {
        let tool = |about: &&About| {
            let (least, most) = about.risks();
            let approval = match most {
                0 | 1 => "none",
                2 => "policy",
                _ => "required",
            };
            let external = match about.external {
                External::None => "none",
                External::Query => "query",
                External::Change => "change",
            };
            let missing = about.missing(windows);
            let mut one = json!({
                "name": about.name, "summary": about.effect, "risk": [least, most], "approval": approval,
                "reversible": about.reversible.word(), "external": external, "available": missing.is_none(),
            });
            if let Some(actions) = &about.actions {
                one["actions"] = actions.iter().map(|action| action.name.as_str()).collect();
            }
            if let Some(why) = missing {
                one["unavailableBecause"] = why.into();
            }
            one
        };
        let group = |(category, tools): &(Category, Vec<&About>)| json!({"category": category.name(), "tools": tools.iter().map(tool).collect::<Vec<Value>>()});
        let _ = self.0.set(groups.iter().map(group).collect());
    }
}

/// `list_capabilities`
pub struct ListAbilities(pub Abilities);

impl Tool for ListAbilities {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let wanted = word(&work.args, "category").to_uppercase();
            let all = self.0.0.get().map(Vec::as_slice).unwrap_or_default();
            let all: Vec<&Value> = all
                .iter()
                .filter(|group| wanted.is_empty() || group["category"] == wanted.as_str())
                .collect();
            serde_json::to_string_pretty(&all).map_err(|e| e.to_string())
        })
    }
}

/// `model_settings`. A model only looks: changing one is the owner's own command, which goes to `Selection`.
pub struct ModelSettings(pub Arc<Selection>);

impl Tool for ModelSettings {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let action = said(work.args.get("action"));
            let no = |text: String| json!({"ok": false, "changed": false, "text": text}).to_string();
            Ok(match action.to_lowercase().as_str() {
                "status" => self.0.status().to_string(),
                "list" => {
                    let who = word(&work.args, "specialist");
                    self.0.list(&who).map_or_else(
                        || {
                            no(format!(
                                "There is no specialist called \"{who}\", sir. The specialists are conversation, \
                                 research, coding, camera, camera backup."
                            ))
                        },
                        |told| told.to_string(),
                    )
                }
                "set" | "reset" => {
                    return Err(
                        "Refused by safety policy: only the owner's own command (\"model set …\" in CMD) can change a \
                         specialist's model."
                            .into(),
                    );
                }
                _ => no(format!("Unknown action \"{action}\": use status, list, set or reset.")),
            })
        })
    }

    fn look<'a>(&'a self, _: &'a Args, _: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async { Some(Ok(Look::Verified("read only, nothing to check".into()))) })
    }
}

// ── Full control mode ────────────────────────────────────────────────────────

fn came_by(work: &Work) -> &'static str {
    match work.who.source {
        Some(Source::Voice) => "voice",
        _ => "cli",
    }
}

/// `enable_full_control_session`
pub struct SwitchOn;

impl Tool for SwitchOn {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let session = &work.guard().session;
            let long = work.args.get("durationMinutes").map_or(10.0, |n| as_number(Some(n)));
            let long = if long.is_finite() { long.clamp(1.0, 30.0) } else { 10.0 };
            let by = came_by(&work);
            Ok(match word(&work.args, "action").to_lowercase().as_str() {
                "status" => {
                    let (id, by) = session.about();
                    let left = session.left().map(|s| format!("{}m {}s", s / 60, s % 60));
                    format!(
                        "{} | Session: {} | Remaining: {} | Activated by: {}",
                        session.status(),
                        id.as_deref().unwrap_or("none"),
                        left.as_deref().unwrap_or("N/A"),
                        by.as_deref().unwrap_or("N/A")
                    )
                }
                "disable" => {
                    session.switch_off(&format!("manual_by_{by}"));
                    session.status()
                }
                "renew" if !session.is_on() => {
                    "No active full control session to renew. Please enable a session first, sir.".into()
                }
                // More time is a new yes, as for switching it on.
                "renew" if !matches!(work.call().await.by(), jarvis_guard::permit::By::Answer { .. }) => {
                    "Error: more time for full control mode needs your yes, sir.".into()
                }
                "renew" => {
                    if session.add(long) {
                        format!("Full control session renewed by {long} min. {}", session.status())
                    } else {
                        "Session renewal failed, sir. The session may have already expired.".into()
                    }
                }
                _ => match session.switch_on(&*work.call().await, long, by) {
                    Ok(_) => session.status(),
                    Err(why) => {
                        tracing::warn!("full control mode stays off: {why}");
                        "Error: Full control session was cancelled because explicit approval was not provided, sir."
                            .into()
                    }
                },
            })
        })
    }
}

/// `disable_full_control_session`
pub struct SwitchOff;

impl Tool for SwitchOff {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let session = &work.guard().session;
            session.switch_off(&format!("manual_by_{}", came_by(&work)));
            Ok(session.status())
        })
    }
}

/// `get_permission_status`
pub struct Permission;

impl Tool for Permission {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move { Ok(work.guard().session.status()) })
    }
}

/// `cancel_current_action`: what it stops belongs to whoever runs requests. It says whether anything ran.
pub struct Cancel(pub Arc<dyn Fn() -> bool + Send + Sync>);

impl Tool for Cancel {
    fn run(self: Arc<Self>, _: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            Ok(if (self.0)() {
                "Cancelled current running action.".into()
            } else {
                "Nothing is running that I could stop, sir.".into()
            })
        })
    }
}

// ── How it is now ────────────────────────────────────────────────────────────

/// JARVIS's own parts: which of them are there, as each of them says.
pub trait Parts: Send + Sync {
    fn now(&self) -> Later<'_, Value>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// `get_jarvis_service_status`
    Parts,
    /// `get_pc_state`
    Pc,
    /// `get_system_state`
    System,
}

pub struct StateTool {
    pub what: State,
    pub pc: Arc<dyn Pc>,
    pub browser: Arc<Browser>,
    pub parts: Arc<dyn Parts>,
}

fn window(one: &Window) -> Value {
    json!({"title": one.title, "processName": one.program, "pid": one.process, "hwnd": one.name()})
}

impl StateTool {
    /// JARVIS's own Chrome. Its addresses go to a model: what was typed into a form is not in them.
    async fn chrome(&self) -> Value {
        let running = self.browser.chrome.running().await;
        let Ok(Some(running)) = running else {
            return json!({"running": false, "tabs": []});
        };
        let mut told = json!({"running": true, "debugPort": running.at.port, "tabs": []});
        match self.browser.open_tabs(&running.at).await {
            Ok(open) => {
                let tab = |tab: &crate::browser::tabs::Tab| json!({"title": clean(&tab.title, 120), "url": clean_url(&tab.url, 300), "active": tab.visible});
                told["tabs"] = open.tabs.iter().map(tab).collect();
            }
            Err(why) => told["error"] = why.to_string().into(),
        }
        told
    }

    async fn windows(&self) -> Result<(Value, Value), String> {
        let read = async {
            let front = ask(&self.pc, |pc| pc.in_front()).await?;
            let all = ask(&self.pc, |pc| pc.windows()).await?;
            Ok::<_, jarvis_pc::NotRead>((front, all))
        };
        let (front, all) = read.await.map_err(|why| why.to_string())?;
        let nothing = json!({"title": "", "processName": "", "pid": 0});
        let front = front.as_ref().map_or(nothing, window);
        let one = |one: &Window| json!({"name": one.program, "pid": one.process, "windowTitle": one.title, "hwnd": one.name()});
        Ok((front, all.iter().map(one).collect()))
    }

    async fn tell(&self) -> Value {
        if self.what == State::Parts {
            return self.parts.now().await;
        }
        let (windows, chrome, parts) = tokio::join!(self.windows(), self.chrome(), self.parts.now());
        let mut told = json!({"chrome": chrome, "jarvisServices": parts});
        match windows {
            Ok((front, all)) => {
                told["activeWindow"] = front;
                told["openApps"] = all;
            }
            // Not read is not "no windows".
            Err(why) if self.what == State::Pc => {
                return json!({
                    "success": false, "action": "getPcState", "target": "system",
                    "error": format!("The open windows could not be read: {why}"),
                });
            }
            Err(why) => told["windowsUnavailable"] = why.into(),
        }
        if self.what == State::System {
            told["timestamp"] = iso(now_ms()).into();
            let machine = ask(&self.pc, |pc| pc.machine(0.0)).await;
            told["system"] = match machine {
                Ok(machine) => json!({
                    "platform": machine.platform, "freeMemoryGb": machine.memory.free_gb,
                    "totalMemoryGb": machine.memory.total_gb,
                }),
                Err(why) => json!({"error": why.to_string()}),
            };
        }
        told
    }
}

impl Tool for StateTool {
    fn run(self: Arc<Self>, _: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move { Ok(pretty(&Box::pin(self.tell()).await)) })
    }
}

/// `deep_search`: a web search with another name for its question.
pub struct DeepSearch(pub Arc<dyn Tool>);

impl Tool for DeepSearch {
    fn run(self: Arc<Self>, mut work: Work) -> Later<'static, Result<String, String>> {
        let topic = word(&work.args, "topic");
        if topic.is_empty() {
            return Box::pin(async { Ok("Error: topic is required for deep_search.".into()) });
        }
        work.args = Args::from_iter([("query".to_owned(), topic.into())]);
        self.0.clone().run(work)
    }
}
