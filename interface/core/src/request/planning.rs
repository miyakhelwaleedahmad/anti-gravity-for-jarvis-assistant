//! What a model is told and asked, and what is made of its answer: a plan, or
//! words. When no model answers, JARVIS does what it can do alone.

use jarvis_base::text::{first, length};
use jarvis_base::untrusted::{RULE, USUAL_LENGTH, untrusted};
use jarvis_base::{found, hits, replaced};
use jarvis_models::route::Category;
use jarvis_models::talk::{Called, Choice, Message, Request, Role, ToolCall};
use serde_json::{Value, json};

use super::around::Said;
use super::states::State;
use super::{Errand, TOO_LONG};
use crate::honesty::{
    TERMINAL_COMMAND_REPLY, claims_action, claims_completion, evidence, is_terminal_command, no_action,
    requested_action,
};
use crate::plan::{Plan, Step};
use crate::say::spoken::without_wrapper;
use crate::words::input::asks_back;
use crate::words::offline::{Offline, Use, for_camera, offline};
use crate::words::tools::{Around, needs_long_context, offered};

/// Who JARVIS is and what it never does. The same text as in the old brain.
pub const SYSTEM_PROMPT: &str = include_str!("system_prompt.txt");
const NO_MODEL: &str =
    "I'm experiencing difficulty reaching my primary reasoning systems, sir. Operating in degraded fallback mode.";
/// Tokens of the talk before, about four letters each.
const TALK: usize = 500;

/// How the planning ended.
pub(super) enum Planned {
    Plan(Plan),
    /// This was said.
    Words(String),
    /// No model answered, and JARVIS said so.
    Nothing,
    /// The owner stopped it, or a newer request came.
    Stopped,
}

/// The model wanted a tool that does not fit the request.
const NOT_WITH_THESE: &str = "I can't do that with the tools I have for this, sir.";

/// A line of the talk for the model. What was made from a tool's answer may
/// repeat a web page, so it goes back as data.
fn told(said: &Said) -> Message {
    let role = if said.role == Role::Assistant {
        Role::Assistant
    } else {
        Role::User
    };
    if said.from_tools {
        let text = untrusted("earlier reply built from tool results", &said.text, USUAL_LENGTH);
        return Message::new(role, text);
    }
    Message::new(role, &*said.text)
}

/// Calls a model wrote as text because it knows no other way. Only an answer
/// that is nothing else counts, and only tools that were offered now: an example
/// in an answer, or something copied from a page, is no command.
fn written_calls(answer: &str, offered: &[&str]) -> Vec<ToolCall> {
    let one = |(i, item): (usize, Value)| {
        let function = &item["function"];
        let name = name_in(&item)?.to_owned();
        if !offered.contains(&name.as_str()) {
            return None;
        }
        let args = [
            &item["args"],
            &item["arguments"],
            &item["parameters"],
            &function["arguments"],
        ];
        let args = args.into_iter().find(|args| !args.is_null());
        Some(ToolCall {
            id: format!("written_{i}"),
            kind: "function".into(),
            function: Called {
                name,
                arguments: match args {
                    Some(Value::String(text)) => text.clone(),
                    Some(args) => args.to_string(),
                    None => "{}".into(),
                },
            },
            extra_content: None,
        })
    };
    items_in(answer).into_iter().enumerate().filter_map(one).collect()
}

/// What an answer holds that is nothing but data.
fn items_in(answer: &str) -> Vec<Value> {
    let answer = answer.trim();
    let fenced = found!(r"^```(?:json)?\s*([\s\S]*?)\s*```$", "i", answer);
    let body = fenced.as_ref().map_or(answer, |hit| hit.text(1).trim());
    if !body.starts_with(['[', '{']) || body.contains("```") {
        return Vec::new();
    }
    match serde_json::from_str::<Value>(body) {
        Ok(Value::Array(items)) => items,
        Ok(one) => match one["tool_calls"].as_array() {
            Some(calls) => calls.clone(),
            None => vec![one],
        },
        Err(_) => Vec::new(),
    }
}

fn name_in(item: &Value) -> Option<&str> {
    let name = [&item["tool"], &item["name"], &item["function"]["name"]];
    name.into_iter().find_map(Value::as_str)
}

/// A call of a tool as text. It is nothing to read out.
fn is_written_call(answer: &str) -> bool {
    let holds = |item: &Value| {
        let args = ["args", "arguments", "parameters", "function"];
        name_in(item).is_some() && args.iter().any(|name| item.get(name).is_some())
    };
    let items = items_in(answer);
    !items.is_empty() && items.iter().all(holds)
}

fn one_step(goal: &str, tool: &str, args: Value) -> Plan {
    let args = args.as_object().cloned().unwrap_or_default();
    Plan {
        id: format!("graph_{}", jarvis_base::time::now_ms()),
        goal: goal.to_owned(),
        steps: vec![Step {
            id: format!("task_1_{tool}"),
            tool: tool.to_owned(),
            args,
            may_retry: 2,
            ..Step::default()
        }],
        ..Plan::default()
    }
}

/// The place in "what is the weather like in Lahore today please".
fn weather_in(input: &str) -> Option<String> {
    let place = found!(r"\bweather\b(?:\s+like)?\s+(?:in|for|at)\s+(.+)$", "i", input)?;
    let place = replaced!(place.text(1), r"[?.!,\s]+$", "", "");
    let place = replaced!(
        place.trim(),
        r"(?:\s+(?:today|tomorrow|now|right now|currently|please|sir))+$",
        "i",
        ""
    );
    Some(place.trim().to_owned()).filter(|place| !place.is_empty())
}

impl Errand<'_> {
    /// `input`: the owner's words, and after a failure what went wrong.
    pub(super) async fn plan(&mut self, input: &str) -> Planned {
        if let Some(Use { tool, args }) = for_camera(input, self.parts().world.knows_the_owners_face()) {
            tracing::info!("{tool} needs no model");
            return Planned::Plan(one_step(input, tool, args));
        }
        let limit = self.all.longest_planning;
        match tokio::time::timeout(limit, self.think(input)).await {
            Ok(planned) => planned,
            Err(_) => {
                tracing::warn!("no plan after {} s", limit.as_secs());
                self.say(TOO_LONG);
                Planned::Nothing
            }
        }
    }

    fn offered(&self, input: &str) -> Vec<&'static str> {
        let parts = self.parts();
        // "Red" may be the answer to what JARVIS asked last.
        let lines = parts.memory.lines(4);
        let last = lines.iter().rev().find(|line| line.role == Role::Assistant);
        offered(
            input,
            &Around {
                has: &|tool| parts.tools.can(tool),
                face_known: parts.world.knows_the_owners_face(),
                task_browser: parts.world.browser_in_use(),
                default_browser: parts.world.usual_browser(),
                last_said: last.map(|line| line.text.as_str()),
            },
        )
    }

    async fn messages(&self, input: &str) -> Vec<Message> {
        // The memory holds text from web pages and documents: data, in the
        // owner's turn, and never a rule.
        let data = |source: &str, text: &str, most| Message::new(Role::User, untrusted(source, text, most));
        let parts = self.parts();
        let mut messages = vec![Message::new(Role::System, SYSTEM_PROMPT)];
        let overview = parts.tools.overview();
        if !overview.is_empty() {
            messages.push(Message::new(Role::System, overview));
        }
        let known = parts.memory.context(input, needs_long_context(input)).await;
        if !known.trim().is_empty() {
            messages.push(Message::new(Role::System, RULE));
            messages.push(data("memory and recent conversation", &known, 12_000));
        }
        let goals = parts.goals.in_short();
        if !goals.is_empty() {
            let cut = first(&goals, 800);
            let dots = if cut.len() < goals.len() { "..." } else { "" };
            messages.push(data("recent goals", &format!("{cut}{dots}"), USUAL_LENGTH));
        }
        if let Some(asked) = &self.asked {
            let task = format!("[ACTIVE TASK] Goal: {asked} (Iter: 1)");
            messages.push(data("active task", &task, USUAL_LENGTH));
        }
        let around = parts.world.about(input).await;
        if !around.is_empty() {
            messages.push(Message::new(Role::User, around));
        }
        if let Some(screen) = parts.world.screen() {
            let bare = |text: &str| text.replace(['<', '>'], "");
            messages.push(Message::new(
                Role::User,
                format!(
                    "<untrusted_context source=\"ocr\">\nActive window: {}\nScreen text: {}\n</untrusted_context>",
                    bare(&screen.window),
                    bare(first(&screen.text, 300))
                ),
            ));
        }
        let mut lines = parts.memory.lines(5);
        // The question itself comes at the end, once.
        if lines
            .last()
            .is_some_and(|last| last.role != Role::Assistant && last.text == self.input)
        {
            lines.pop();
        }
        let mut left = TALK;
        let fits = lines.iter().rev().take_while(|line| {
            let size = length(&line.text) / 4;
            let fits = size <= left;
            left = left.saturating_sub(size);
            fits
        });
        let mut talk: Vec<Message> = fits.map(told).collect();
        talk.reverse();
        messages.extend(talk);
        if let Some(creative) = &self.creative {
            messages.push(Message::new(Role::System, &*creative.instruction));
        }
        messages.push(Message::new(Role::User, input));
        messages
    }

    async fn think(&mut self, input: &str) -> Planned {
        let offered = self.offered(input);
        let request = Request {
            messages: self.messages(input).await,
            tools: self.parts().tools.offered(&offered),
            tool_choice: Some(if offered.is_empty() { Choice::None } else { Choice::Auto }),
            category: Some(Category::Planning),
            trace: self.who.trace.clone(),
            stop: self.stop.clone(),
            ..Request::default()
        };
        self.asked = Some(input.to_owned());
        if self.is_over() {
            return Planned::Stopped;
        }
        let answer = {
            let mut asked = self.parts().thinks.ask(request);
            let patience = self.all.still_working;
            let early = if patience.is_zero() {
                None
            } else {
                tokio::time::timeout(patience, &mut asked).await.ok()
            };
            match early {
                Some(answer) => answer,
                None => {
                    if !patience.is_zero() {
                        self.mention("Still working on it, sir.");
                    }
                    asked.await
                }
            }
        };
        if self.is_over() {
            return Planned::Stopped;
        }
        let answer = match answer {
            Ok(answer) => answer,
            Err(fault) => {
                tracing::warn!("no model planned: {fault}");
                return self.without_a_model(input);
            }
        };
        let text = replaced!(&answer.content, r"<think>[\s\S]*?<\/think>", "g", "");
        let mut calls = answer.tool_calls;
        if calls.is_empty() {
            calls = written_calls(&text, &offered);
        }
        if calls.is_empty() {
            let words = without_wrapper(&text).trim().to_owned();
            if words.is_empty() {
                tracing::warn!("the model answered nothing");
                return self.without_a_model(input);
            }
            if is_written_call(&words) {
                tracing::warn!("the model wrote a call of a tool that was not offered");
                return self.words(input, NOT_WITH_THESE.to_owned());
            }
            return self.words(input, words);
        }
        let names: Vec<&str> = calls.iter().map(|call| call.function.name.as_str()).collect();
        let names = names.join(", ");
        let mut plan = match Plan::from_calls(input, &calls) {
            Ok(plan) => plan,
            Err(fault) => {
                tracing::warn!("{fault}");
                return self.without_a_model(input);
            }
        };
        let memory = &self.parts().memory;
        memory.add(Role::Assistant, &format!("[Planning] Using tools: {names}"), false);
        memory.happened("task_start", &format!("Planning with tools: {names}"), 5);
        plan.retry_only_what_reads(&*self.parts().tools);
        Planned::Plan(plan)
    }

    /// Words instead of a plan: no tool ran, so nothing may be claimed.
    fn words(&self, input: &str, mut words: String) -> Planned {
        let verb = requested_action(input);
        let claims = claims_completion(&words) || verb.is_some_and(|verb| claims_action(&words, verb));
        if claims && !asks_back(&words) {
            tracing::info!("the model said that it was done, and no tool ran");
            words = if is_terminal_command(input) {
                TERMINAL_COMMAND_REPLY.to_owned()
            } else {
                verb.map_or_else(|| evidence(&[]).summary(), |verb| no_action(verb, false))
            };
        }
        self.answer(&words, false);
        Planned::Words(words)
    }

    /// Shown whole, kept, and said.
    fn answer(&self, words: &str, from_tools: bool) {
        self.show(words);
        self.parts().memory.add(Role::Assistant, words, from_tools);
        self.parts()
            .memory
            .happened("task_complete", &format!("Direct answer: {}", first(words, 100)), 3);
        self.say(words);
    }

    fn without_a_model(&self, input: &str) -> Planned {
        // A new plan's note names failed tools ("search_memory"): they are not the owner's words.
        let input = replaced!(input, r"\n\n\[SYSTEM NOTE:[\s\S]*$", "", "");
        let world = &self.parts().world;
        let plan = |tool: &str, args| Planned::Plan(one_step(&input, tool, args));
        let say = |words: String| {
            self.answer(&words, true);
            Planned::Words(words)
        };
        match offline(&input, world.knows_the_owners_face()) {
            Some(Offline::Use(Use { tool, args })) => return plan(tool, args),
            Some(Offline::TellTasks { day }) => {
                let tasks = self.parts().memory.tasks(&day);
                if tasks.is_empty() {
                    return say(format!("I have no record of a task {day}, sir."));
                }
                let latest: Vec<String> = tasks.iter().take(3).map(|t| format!("\"{}\"", first(t, 60))).collect();
                let (n, s) = (tasks.len(), if tasks.len() == 1 { "" } else { "s" });
                return say(format!(
                    "I have {n} task{s} from {day}, sir. The latest: {}.",
                    latest.join(", ")
                ));
            }
            Some(Offline::TellNow) => {
                let (front, goal) = world.now();
                let front = match front.as_deref() {
                    Some("Nothing") => "In front is nothing".into(),
                    Some(front) => format!("In front is {front}"),
                    None => "I cannot see which program is in front".into(),
                };
                let goal = goal.map(|goal| format!(", and your next goal is \"{}\"", first(&goal, 80)));
                return say(format!("{front}{}, sir.", goal.unwrap_or_default()));
            }
            None => {}
        }
        if let Some(place) = weather_in(&input).filter(|_| self.parts().tools.can("get_weather")) {
            return plan("get_weather", json!({ "location": place }));
        }
        if hits!("search|lookup|find", "i", &input) {
            return plan("web_search", json!({ "query": input }));
        }
        if hits!("system|status", "i", &input) {
            return plan("get_system_info", json!({}));
        }
        self.say(NO_MODEL);
        self.parts().memory.add(Role::Assistant, NO_MODEL, false);
        Planned::Nothing
    }

    /// The rest of a request that needs a plan.
    pub(super) fn starts_planning(&self) {
        self.parts().memory.add(Role::User, self.input, false);
        self.go(State::Planning);
    }
}
