//! What is said when the plan went well: the tool's own words where they are
//! good enough, or a model's, held against what the steps show.

use jarvis_base::text::{first, length};
use jarvis_base::untrusted::{RULE, untrusted};
use jarvis_base::{hits, replaced};
use jarvis_models::route::Category;
use jarvis_models::talk::{Message, Request, Role};

use super::Errand;
use crate::honesty::{
    Evidence, NO_ACTION_NOTE, Outcome, Step as Shown, TERMINAL_COMMAND_REPLY, checked, evidence, is_terminal_command,
    no_action, requested_action,
};
use crate::plan::{Plan, State, Step};
use crate::say::results;
use crate::say::spoken::{MOST_SENTENCES, Speaker, without_wrapper};
use crate::tool::data;

/// Tools whose answer needs no second model: it is a sentence already, or one
/// can be made from it.
const SPEAK_FOR_THEMSELVES: [&str; 14] = [
    "open_app",
    "get_system_info",
    "search_memory",
    "read_file",
    "get_weather",
    "run_command",
    "get_active_window",
    "site_search",
    "youtube_search",
    "improvements",
    "speak_first",
    "look_through_camera",
    "take_photo",
    "owner_face",
];

/// Something the tool wants said before the reply, such as which browser was used.
pub(super) fn notice(output: &str) -> Option<String> {
    let notice = data(output)?.get("notice")?.as_str()?.trim().to_owned();
    Some(notice).filter(|notice| !notice.is_empty())
}

/// A name as it is written: "youtube" is YouTube.
fn proper(name: &str) -> String {
    match name.trim().to_lowercase().as_str() {
        "youtube" => "YouTube",
        "google" => "Google",
        "gmail" => "Gmail",
        "github" => "GitHub",
        "chrome" => "Chrome",
        "notepad" => "Notepad",
        "calculator" | "calc" => "Calculator",
        "cmd" => "Command Prompt",
        "" => "that",
        _ => name.trim(),
    }
    .to_owned()
}

/// A model's words without its thinking; `None` when nothing is left.
fn reply_of(text: &str) -> Option<String> {
    let text = replaced!(text, r"<think>[\s\S]*?(?:<\/think>|$)", "g", "");
    Some(without_wrapper(&text).trim().to_owned()).filter(|reply| !reply.is_empty())
}

/// From the answers of tools that speak for themselves, each with its own.
fn own_replies(steps: &[Step], show: &dyn Fn(&str)) -> String {
    let mut said: Vec<String> = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        // Several searches in the memory are one answer.
        if step.tool == "search_memory" && steps[..i].iter().any(|before| before.tool == step.tool) {
            continue;
        }
        let reply = own_reply(&steps[i..], show);
        if !said.contains(&reply) {
            said.push(reply);
        }
    }
    if said.is_empty() {
        return "Task completed, sir.".into();
    }
    said.join(" ")
}

/// A text a tool read that is too long to be the answer. A model says what is in it.
fn is_long_text(step: &Step) -> bool {
    let result = step.result.as_deref().unwrap_or_default();
    !matches!(step.tool.as_str(), "run_command" | "get_weather" | "search_memory")
        && length(result) >= 150
        && data(result).is_none()
}

/// From the answer of the first of these steps.
fn own_reply(steps: &[Step], show: &dyn Fn(&str)) -> String {
    let Some(step) = steps.first() else {
        return "Task completed, sir.".into();
    };
    let result = step.result.as_deref().unwrap_or_default();
    if step.tool == "open_app" {
        let name = proper(step.args.get("target").and_then(|t| t.as_str()).unwrap_or_default());
        let tried = data(result).is_some_and(|r| r["dryRun"] == true)
            || step.args.get("dryRun").is_some_and(|dry| *dry == true);
        let reply = if tried {
            format!("I checked that {name} can be opened, sir; I did not open it.")
        } else if step.check.as_ref().is_some_and(|check| !check.verified) {
            format!("I started {name}, sir, but I can't check from here that it opened.")
        } else {
            format!("Opening {name}, sir.")
        };
        return match notice(result) {
            Some(notice) => format!("{notice} {reply}"),
            None => reply,
        };
    }
    if result.is_empty() {
        return "Task completed, sir.".into();
    }
    match step.tool.as_str() {
        "run_command" => {
            show(result);
            return results::command(result);
        }
        "get_weather" => {
            show(result);
            return results::weather(result).unwrap_or_else(|| {
                if !is_readable(result) {
                    NONSENSE.into()
                } else if length(result) < 150 {
                    result.to_owned()
                } else {
                    "The weather report is in the console, sir.".into()
                }
            });
        }
        "search_memory" => {
            let found = steps.iter().filter(|step| step.tool == "search_memory");
            let found: Vec<&str> = found.filter_map(|step| step.result.as_deref()).collect();
            if let Some(reply) = results::memory(&found) {
                show(&found.join("\n"));
                return reply;
            }
        }
        _ => {}
    }
    let Some(answer) = data(result) else {
        if !is_readable(result) {
            show(result);
            return NONSENSE.into();
        }
        if length(result) < 150 {
            return result.to_owned();
        }
        show(result);
        return "Done, sir. The result is in the console.".into();
    };
    if answer["success"] == true {
        for (field, most) in [("target", 0), ("message", 0), ("output", 500)] {
            let text = match &answer[field] {
                serde_json::Value::String(text) => text.clone(),
                // Lists and fields are not for the ear.
                serde_json::Value::Number(number) => number.to_string(),
                _ => continue,
            };
            if text.is_empty() || !is_readable(&text) {
                continue;
            }
            return match (field, most) {
                ("target", _) => format!("Opening {}, sir.", proper(&text)),
                (_, 0) => text,
                (_, most) => first(&text, most).to_owned(),
            };
        }
    }
    "Done, sir.".into()
}

/// Said when a tool's answer is cut off or no words at all.
const NONSENSE: &str = "I got an answer I cannot read, sir. It is in the console.";

/// Words, and not data that was cut off, nothing, or signs nobody can say.
fn is_readable(text: &str) -> bool {
    let text = text.trim();
    let is_strange = |c: char| c == '\u{fffd}' || (c.is_control() && !matches!(c, '\n' | '\r' | '\t'));
    !text.is_empty()
        && !text.starts_with(['{', '['])
        && !matches!(text, "null" | "undefined" | "true" | "false")
        && !text.contains(is_strange)
}

/// A short sentence, and no data.
fn is_natural(text: &str) -> bool {
    is_readable(text)
        && length(text) <= 280
        && !text.starts_with(['{', '['])
        && !text.contains("\\n")
        && !hits!(r#":\s*""#, text)
}

impl Errand<'_> {
    pub(super) async fn succeed(&self, plan: &Plan) {
        let tools = &self.parts().tools;
        let shown = plan.steps.iter().map(|step| Shown {
            tool: step.tool.clone(),
            outcome: match step.state {
                State::Done => Outcome::Done,
                State::Failed => Outcome::Failed,
                _ => Outcome::NotRun,
            },
            result: step.result.clone().unwrap_or_default(),
            verified: step.check.as_ref().filter(|c| c.verified).map(|c| c.evidence.clone()),
            acted: tools.acts(&step.tool, &step.args),
        });
        let shown: Vec<Shown> = shown.collect();
        let shows = evidence(&shown);
        // Asked to do something, and only read: nothing was done.
        let verb = requested_action(self.input);
        let idle = verb.filter(|_| shows.verified.is_empty() && shows.unconfirmed.is_empty());
        let whole = idle.is_none() && shows.not_run.is_empty();

        let speaks = |step: &Step| SPEAK_FOR_THEMSELVES.contains(&step.tool.as_str()) && !is_long_text(step);
        if whole && plan.steps.iter().all(speaks) {
            let reply = own_replies(&plan.steps, &|text| self.show(text));
            self.tell(&reply, plan.steps.first());
            return;
        }
        let done = |step: &&Step| step.state == State::Done && step.result.as_deref().is_some_and(|r| !r.is_empty());
        let done: Vec<&Step> = plan.steps.iter().filter(done).collect();
        if let ([step], true) = (done.as_slice(), whole)
            && let Some(result) = step.result.as_deref().filter(|result| is_natural(result))
        {
            self.tell(result, Some(step));
            return;
        }

        let from_steps = match idle {
            Some(_) if is_terminal_command(self.input) => TERMINAL_COMMAND_REPLY.to_owned(),
            Some(verb) => no_action(verb, true),
            None => shows.summary(),
        };
        let request = self.about(&done, &shows, idle.is_some());
        let said = if shows.may_stream() {
            self.stream(&request).await
        } else {
            None
        };
        if said.is_some() || self.is_over() {
            return;
        }
        let reply = match self.parts().thinks.ask(request).await {
            Ok(reply) => reply_of(&reply.content),
            Err(fault) => {
                tracing::warn!("no model put the result into words: {fault}");
                None
            }
        };
        if self.is_over() {
            return;
        }
        // Never silence, and never more than what the steps show.
        let reply = reply.map_or(from_steps, |reply| {
            if shows.may_stream() {
                return reply;
            }
            let (reply, changed) = checked(&reply, &shows, self.input);
            if changed {
                tracing::info!("the reply said more than the steps show, and was changed");
            }
            reply
        });
        self.keep(&reply);
        self.say(&reply);
    }

    fn keep(&self, reply: &str) {
        self.show(reply);
        self.parts().memory.add(Role::Assistant, reply, true);
    }

    /// A reply as it is. What was looked at is shown and kept, and not read out.
    fn tell(&self, reply: &str, step: Option<&Step>) {
        let check = step.and_then(|step| step.check.as_ref());
        self.keep(&results::with_check(reply, check));
        self.say(reply);
    }

    /// The question to a model: these results in a sentence or two.
    fn about(&self, done: &[&Step], shows: &Evidence<'_>, idle: bool) -> Request {
        let results = done.iter().map(|step| {
            let check = step.check.as_ref().filter(|check| check.verified);
            let check = check.map(|check| format!(" (checked: {})", check.evidence));
            let result = step.result.as_deref().unwrap_or_default();
            format!("[{}]: {result}{}", step.tool, check.unwrap_or_default())
        });
        let results = results.collect::<Vec<_>>().join("\n");
        let note = if idle {
            format!(" {NO_ACTION_NOTE}")
        } else {
            String::new()
        };
        let rule = format!(
            "You are JARVIS. Convert the tool results into a single concise natural-language response. Address the user \
             as \"sir\". Be brief and direct. Say only what the tool results show was done; never write tool results, \
             tags or tool names yourself.{note} {} {RULE}",
            shows.note()
        );
        Request {
            messages: vec![
                Message::new(Role::System, rule),
                Message::new(Role::User, self.input),
                Message::new(
                    Role::User,
                    format!(
                        "{}\n\nRespond naturally in 1-2 sentences.",
                        untrusted("tool results", &results, 12_000)
                    ),
                ),
            ],
            max_tokens: Some(200),
            category: Some(Category::Conversation),
            trace: self.who.trace.clone(),
            stop: self.stop.clone(),
            ..Request::default()
        }
    }

    /// Said while it still arrives. `None`: nothing came of it.
    async fn stream(&self, request: &Request) -> Option<()> {
        let mut whole = String::new();
        let result = {
            let most = self.creative.as_ref().map_or(MOST_SENTENCES, |c| c.most_spoken);
            // A phone gets the whole reply at its end, and no single sentences.
            let say = |text: &str| {
                if self.who.caller.is_none() {
                    self.say(text);
                }
            };
            let mut speaker = Speaker::new(most, say, |_: &str| {});
            let mut tell = |piece: &str| {
                let piece = piece.replace('\u{fffd}', "'");
                whole.push_str(&piece);
                speaker.push(&piece);
            };
            let result = self.parts().thinks.stream(request.clone(), &mut tell).await;
            if result.is_ok() && !self.is_over() {
                speaker.end();
            }
            result
        };
        if let Err(fault) = result {
            tracing::warn!("the reply broke off: {fault}");
            return None;
        }
        let reply = reply_of(&whole)?;
        self.keep(&reply);
        self.parts()
            .memory
            .happened("task_complete", &format!("Synthesized: {}", first(&reply, 100)), 3);
        Some(())
    }
}
