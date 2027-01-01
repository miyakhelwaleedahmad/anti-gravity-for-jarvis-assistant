//! What the owner is shown and told before an action that needs a yes, and how
//! an answer is read (`security/approvalRequest.ts`):
//!
//! ACTION / WHY / TARGET / EXPECTED EFFECT / RISK / REVERSIBILITY
//!
//! Level 4 asks for a code that is typed. No voice can approve it.

use jarvis_base::chance::{in_36, letters};
use jarvis_base::numbers::{number, trim};
use jarvis_base::pattern;
use jarvis_base::secrets::redact;
use jarvis_base::settings::Settings;
use jarvis_base::text::{first, last, length};
use jarvis_base::time::now_ms;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::risk::Args;

/// Where the request came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    #[default]
    Cli,
    Voice,
    Text,
    Llm,
    /// The owner's paired phone.
    Phone,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Undo {
    Yes,
    Partial,
    No,
    #[default]
    Unknown,
}

impl Undo {
    pub fn word(self) -> &'static str {
        match self {
            Self::Yes => "yes",
            Self::Partial => "partial",
            Self::No => "no",
            Self::Unknown => "unknown",
        }
    }

    fn shown(self) -> &'static str {
        match self {
            Self::Yes => "Yes",
            Self::Partial => "Partly",
            Self::No => "No",
            Self::Unknown => "Not stated",
        }
    }

    fn said(self) -> &'static str {
        match self {
            Self::Yes => "It can be undone.",
            Self::Partial => "It can only partly be undone.",
            Self::No => "It cannot be undone.",
            Self::Unknown => "",
        }
    }
}

/// The agent a call belongs to, by its names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentIds {
    pub agent: String,
    pub task: String,
    pub root_task: String,
}

/// The background goal a call works for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Goal {
    pub id: String,
    pub task: String,
    pub title: String,
}

/// Who asked from a phone. Only they may answer what is asked for it: the same
/// phone, in the same session of its page, with the same name in Tailscale.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Caller {
    pub phone: String,
    pub session: String,
    /// A fingerprint of the name.
    pub user: String,
}

/// What a question is made of.
#[derive(Clone, Debug, Default)]
pub struct About<'a> {
    pub tool: Option<&'a str>,
    pub action: Option<&'a str>,
    /// Shown when the call has no title of its own.
    pub title: Option<&'a str>,
    pub target: &'a str,
    /// Every argument of the call, as it will run.
    pub args: Option<&'a Args>,
    /// The owner's words. Shown as WHY.
    pub request: &'a str,
    /// Why a yes is needed. WHY when there are no words of the owner.
    pub reason: &'a str,
    pub risk: u8,
    pub risk_detail: &'a str,
    pub effect: &'a str,
    pub undo: Undo,
    pub source: Source,
    pub agent: Option<&'a str>,
    pub agent_ids: Option<AgentIds>,
    pub goal: Option<Goal>,
    pub caller: Option<Caller>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub id: String,
    pub tool: Option<String>,
    /// "End process"
    pub action: String,
    pub why: String,
    pub target: String,
    /// The arguments of the call, for the phone.
    pub details: Option<String>,
    /// The sum of the whole arguments, also of what is too long to show.
    exact: [u8; 32],
    pub effect: String,
    /// 0 to 4
    pub risk: u8,
    pub risk_detail: Option<String>,
    pub undo: Undo,
    pub source: Source,
    pub agent: Option<String>,
    pub agent_ids: Option<AgentIds>,
    pub goal: Option<Goal>,
    /// `None`: it is asked at the PC, and no phone may answer it.
    pub caller: Option<Caller>,
    /// Level 4: only `APPROVE <code>`, typed.
    code: Option<String>,
    /// Milliseconds since 1970.
    pub asked_at: u64,
    /// So that no two questions have the same seal.
    salt: String,
}

/// Titles for the calls that can need a yes.
#[rustfmt::skip]
const TITLES: &[(&str, &str)] = &[
    ("control_app open", "Open app"),
    ("control_app focus", "Focus app"),
    ("control_app close", "Close app"),
    ("control_app restart", "Restart app"),
    ("control_window close", "Close window"),
    ("control_window close_current", "Close the current window"),
    ("control_window move", "Move window"),
    ("control_window resize", "Resize window"),
    ("control_browser close", "Close browser tab"),
    ("browser_navigate go", "Open a web address"),
    ("browser_navigate back", "Go back a page"),
    ("browser_navigate forward", "Go forward a page"),
    ("browser_navigate reload", "Reload the page"),
    ("browser_tab new", "Open a new tab"),
    ("browser_tab switch", "Switch tab"),
    ("browser_tab close", "Close a tab"),
    ("browser_click", "Click on a web page"),
    ("browser_type", "Type into a web page"),
    ("browser_select", "Choose an option on a web page"),
    ("browser_scroll", "Scroll a web page"),
    ("browser_screenshot", "Save a screenshot of a tab"),
    ("browser_download", "Download a file"),
    ("browser_upload", "Upload a file to a web page"),
    ("files create", "Create a file or folder"),
    ("files modify", "Change a file"),
    ("files rename", "Rename a file or folder"),
    ("files move", "Move a file or folder"),
    ("files delete", "Delete (to the JARVIS trash)"),
    ("files restore", "Restore from the JARVIS trash"),
    ("files empty_trash", "Empty the JARVIS trash for good"),
    ("git commit", "Commit changes"),
    ("git switch", "Switch branch"),
    ("git_push", "Push commits to the remote"),
    ("dev run", "Run a project script"),
    ("dev start_server", "Start a development server"),
    ("dev stop_server", "Stop a development server"),
    ("control_browser close_current", "Close the current browser tab"),
    ("control_keyboard type", "Type text"),
    ("control_keyboard press_key", "Press a key"),
    ("control_keyboard press_hotkey", "Press a keyboard shortcut"),
    ("control_mouse click", "Click"),
    ("control_mouse right_click", "Right-click"),
    ("control_mouse double_click", "Double-click"),
    ("control_mouse drag", "Drag with the mouse"),
    ("control_mouse move", "Move the mouse"),
    ("control_mouse scroll", "Scroll"),
    ("control_file write", "Write file"),
    ("control_file copy", "Copy file"),
    ("control_file move", "Move file"),
    ("control_file rename", "Rename file"),
    ("control_file delete", "Delete file"),
    ("control_file create_folder", "Create folder"),
    ("control_file delete_folder", "Delete folder"),
    ("control_process kill", "End process"),
    ("control_process restart", "Restart process"),
    ("control_system shell", "Run a Command Prompt command"),
    ("control_system powershell", "Run a PowerShell command"),
    ("control_system start_service", "Start service"),
    ("control_system stop_service", "Stop service"),
    ("control_system restart_service", "Restart service"),
    ("control_system restart_jarvis", "Restart JARVIS services"),
    ("control_system settings", "Open a Settings page"),
    ("run_command", "Run a developer command"),
    ("write_file", "Write file"),
    ("open_app", "Open app"),
    ("enable_full_control_session", "Turn on full control mode"),
];
/// Without 0 and O, 1 and I, so that a code reads one way only.
const CODE_LETTERS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const RISK_NAMES: [&str; 5] = ["safe", "low", "moderate", "high", "critical"];
/// The most a question shows of its target: the start and the end of a longer one.
const TARGET_START: usize = 800;
const TARGET_END: usize = 200;
/// How much of a target is said aloud.
const SAID_OF_TARGET: usize = 60;

pattern!(SPACE, r"\s+", "g");

fn one_line(text: &str, most: usize) -> String {
    let flat = SPACE.replace(&redact(text), " ");
    let flat = trim(&flat);
    if length(flat) > most {
        format!("{}…", first(flat, most - 1))
    } else {
        flat.to_owned()
    }
}

/// All of the target, or its start and its end and how much is missing between
/// them. The end of a long command must not be approved unseen.
fn whole_target(text: &str) -> String {
    let flat = one_line(text, usize::MAX);
    match length(&flat).checked_sub(TARGET_START + TARGET_END) {
        None | Some(0) => flat,
        Some(missing) => format!(
            "{}… [{missing} more characters not shown] …{}",
            first(&flat, TARGET_START),
            last(&flat, TARGET_END)
        ),
    }
}

pattern!(SHORTENED, r"^([\s\S]*)… \[\d+ more characters not shown\] …([\s\S]*)$");

/// The start and the end of a target that was too long to show whole.
pub fn shown_parts(target: &str) -> Option<(&str, &str)> {
    let hit = SHORTENED.find(target)?;
    Some((hit.group(1)?, hit.group(2)?))
}

pub fn risk_name(level: u8) -> &'static str {
    RISK_NAMES[usize::from(level.min(4))]
}

impl Question {
    pub fn new(about: About<'_>) -> Self {
        let tool = about.tool.filter(|t| !t.is_empty());
        let call = match (tool, about.action) {
            (Some(tool), Some(action)) => format!("{tool} {action}"),
            (tool, _) => tool.unwrap_or("").to_owned(),
        };
        let title = TITLES.iter().find(|(known, _)| *known == call).map(|(_, title)| *title);
        let or = |text: &str, other: &str| {
            if text.is_empty() {
                other.to_owned()
            } else {
                text.to_owned()
            }
        };
        let request = trim(about.request);
        let risk = about.risk.min(4);
        let made = now_ms();
        let args = about.args.map(|args| Value::Object(args.clone()).to_string());
        Self {
            exact: Sha256::digest(args.as_deref().unwrap_or(about.target).as_bytes()).into(),
            details: args.map(|args| whole_target(&args)),
            salt: letters(CODE_LETTERS, 26),
            caller: about.caller,
            id: format!(
                "apr_{}_{}",
                in_36(made),
                letters(b"0123456789abcdefghijklmnopqrstuv", 4)
            ),
            tool: tool.map(str::to_owned),
            action: title.or(about.title).map_or_else(|| or(&call, "Action"), str::to_owned),
            why: if request.is_empty() {
                one_line(&or(about.reason, "JARVIS planned this step."), 160)
            } else {
                format!("You asked: \"{}\"", one_line(request, 140))
            },
            target: whole_target(&or(about.target, "—")),
            effect: one_line(&or(about.effect, &or(about.reason, "Not described by this tool.")), 160),
            risk,
            risk_detail: Some(about.risk_detail)
                .filter(|d| !d.is_empty())
                .map(|d| one_line(d, 100)),
            undo: about.undo,
            source: about.source,
            agent: about.agent.filter(|a| !a.is_empty()).map(|a| one_line(a, 120)),
            agent_ids: about.agent_ids,
            goal: about.goal.map(|goal| Goal {
                title: one_line(&goal.title, 100),
                ..goal
            }),
            code: (risk >= 4).then(|| letters(CODE_LETTERS, 4)),
            asked_at: made,
        }
    }

    /// A sum of everything that is approved: this question, the action with its
    /// exact arguments, and who may answer from where. The phone signs this and
    /// nothing else, so its yes fits no other question.
    pub fn seal(&self) -> [u8; 32] {
        let caller = self.caller.as_ref();
        let of = |part: fn(&Caller) -> &String| caller.map_or("", |caller| part(caller));
        let (risk, asked_at) = (self.risk.to_string(), self.asked_at.to_string());
        let mut sum = Sha256::new();
        for part in [
            "jarvis-yes-1",
            &self.id,
            &self.salt,
            self.tool.as_deref().unwrap_or(""),
            &self.action,
            &self.target,
            self.details.as_deref().unwrap_or(""),
            &self.why,
            &self.effect,
            &risk,
            self.undo.word(),
            self.agent.as_deref().unwrap_or(""),
            self.code.as_deref().unwrap_or(""),
            &asked_at,
            if caller.is_some() { "phone" } else { "pc" },
            of(|caller| &caller.phone),
            of(|caller| &caller.session),
            of(|caller| &caller.user),
        ] {
            // With its length, so that no part can reach into the next one.
            sum.update((part.len() as u64).to_le_bytes());
            sum.update(part.as_bytes());
        }
        sum.update(self.exact);
        sum.finalize().into()
    }

    /// For the owner's paired phone, which shows it as the console does.
    pub fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }

    /// Only the typed code answers it.
    pub fn is_strong(&self) -> bool {
        self.code.is_some()
    }

    /// The block in the console. The only place that shows the code.
    pub fn shown(&self, seconds: u64, voice: VoiceLimit) -> String {
        let (rule, thin) = ("=".repeat(65), "-".repeat(65));
        let detail = self
            .risk_detail
            .as_ref()
            .map_or_else(String::new, |d| format!(" ({d})"));
        let mut lines = vec![
            String::new(),
            rule.clone(),
            format!("JARVIS NEEDS YOUR APPROVAL  (request {})", self.id),
            thin.clone(),
            format!("  ACTION:           {}", self.action),
            format!("  WHY:              {}", self.why),
        ];
        if let Some(agent) = &self.agent {
            lines.push(format!("  ASKED BY AGENT:   {agent}"));
        }
        if let Some(goal) = &self.goal {
            lines.push(format!(
                "  FOR GOAL:         {} ({}, task {})",
                goal.title, goal.id, goal.task
            ));
        }
        lines.extend([
            format!("  TARGET:           {}", self.target),
            format!("  EXPECTED EFFECT:  {}", self.effect),
            format!(
                "  RISK:             Level {} — {}{detail}",
                self.risk,
                risk_name(self.risk)
            ),
            format!("  REVERSIBILITY:    {}", self.undo.shown()),
            thin,
            "  Do you approve this action?".into(),
            match &self.code {
                Some(code) => format!("  Type APPROVE {code} within {seconds} s. Voice cannot approve this."),
                None => format!(
                    "  Type APPROVE, YES or CONFIRM within {seconds} s.{}",
                    if voice.may_approve(self) {
                        ""
                    } else {
                        " Voice cannot approve this one."
                    }
                ),
            },
            "  Anything else, or no answer, cancels it.".into(),
            rule,
            String::new(),
        ]);
        lines.join("\n")
    }

    /// The question as JARVIS says it: short, with a few words of the target.
    pub fn said(&self, voice: VoiceLimit) -> String {
        pattern!(OLD_LABEL, r"^[A-Za-z][A-Za-z ]{1,40}:\s+");
        pattern!(ARGUMENTS, r"^\s*[[{]");
        let named = OLD_LABEL.replace(&self.target, "");
        // The arguments of a call are not read out: long and garbled.
        let sayable = !named.is_empty() && named != "—" && !ARGUMENTS.hits(&named);
        let action = self.action.to_lowercase();
        let on = if sayable {
            format!(" on {}", one_line(&named, SAID_OF_TARGET))
        } else {
            String::new()
        };
        let more = if sayable && length(&named) > SAID_OF_TARGET {
            "That is only its start; the whole of it is in the console."
        } else {
            ""
        };
        if self.is_strong() {
            let more = if more.is_empty() {
                String::new()
            } else {
                format!("{more} ")
            };
            return format!(
                "Sir, this is a critical action: {action}{on}. {more}It needs the code shown in the console. Voice \
                 cannot approve it."
            );
        }
        // An agent's question says which agent asks, by its own name.
        let asker = self.agent.as_deref().map_or_else(
            || "I need".to_owned(),
            |a| format!("the {} needs", a.rsplit(" › ").next().unwrap_or(a)),
        );
        let goal = self.goal.as_ref().filter(|g| !g.title.is_empty());
        let goal = goal.map_or_else(String::new, |g| format!(" for the goal \"{}\"", one_line(&g.title, 60)));
        let parts = [
            &*format!("Sir, {asker} your approval to {action}{on}{goal}."),
            more,
            &*format!("Risk level {}.", self.risk),
            self.undo.said(),
            // Ends on "cancel": an echo of the last word can only be a no.
            if voice.may_approve(self) {
                "Do you approve this action? Say approve or cancel."
            } else {
                "Voice cannot approve this one: type approve in the console, or say cancel."
            },
        ];
        parts
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// A typed answer: only the exact words, and for level 4 only the code.
    pub fn is_approved_by(&self, typed: &str) -> bool {
        let typed = SPACE.replace(trim(typed), " ").to_uppercase();
        match &self.code {
            Some(code) => typed == format!("APPROVE {code}"),
            None => matches!(typed.as_str(), "APPROVE" | "YES" | "CONFIRM"),
        }
    }
}

/// The highest risk a spoken yes may approve. Speech can come from anybody in
/// the room, from a film or a song, so level 3 is typed unless the owner says
/// otherwise (`JARVIS_VOICE_APPROVAL_MAX_RISK`, 0 to 3), and level 4 always.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceLimit(u8);

impl VoiceLimit {
    pub fn of(settings: &Settings) -> Self {
        let set = settings.text("JARVIS_VOICE_APPROVAL_MAX_RISK").map(number);
        Self(match set {
            Some(0.0) => 0,
            Some(1.0) => 1,
            Some(3.0) => 3,
            _ => 2,
        })
    }

    /// The lowest risk that has to be typed.
    pub fn above(self) -> u8 {
        self.0 + 1
    }

    pub fn may_approve(self, question: &Question) -> bool {
        !question.is_strong() && question.risk <= self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    Yes,
    No,
    /// Not an answer.
    Other,
}

pattern!(NO_LETTERS, r"[^a-z'\s]", "g");
pattern!(NAME_FIRST, r"^(?:hey )?jarvis ");
pattern!(NAME, r"\bjarvis\b", "g");
pattern!(POLITE_LAST, r" (?:sir|please|jarvis)$");
pattern!(OK_FIRST, r"^(?:ok|okay) ");
pattern!(
    YES,
    r"^(?:yes )?(?:i )?(?:approve|approved|confirm|confirmed)(?: it| that)?(?: (?:approve|approved|confirm|confirmed))*$|^yes(?: yes)*$"
);
pattern!(
    NO,
    r"^(?:no|nope|deny|denied|cancel|cancel it|stop|abort|reject|don't|do not|no don't|no do not)(?: it| that)?$"
);

/// Spoken words as an answer. A "yes" counts only right after JARVIS asked: the
/// gate looks at the time.
pub fn heard(text: &str) -> Heard {
    let tidy = |text: &str| trim(&SPACE.replace(text, " ")).to_owned();
    let mut words = tidy(&NO_LETTERS.replace(&text.to_lowercase(), " "));
    words = NAME_FIRST.replace(&words, "");
    words = tidy(&NAME.replace(&words, " "));
    words = OK_FIRST.replace(&POLITE_LAST.replace(&words, ""), "");
    if YES.hits(&words) {
        Heard::Yes
    } else if NO.hits(&words) {
        Heard::No
    } else {
        Heard::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is not shown, or only shortened, is sealed as well.
    #[test]
    fn two_questions_that_look_the_same_have_two_seals() {
        let of = |args: &str| {
            let args: Value = serde_json::from_str(args).unwrap();
            let mut question = Question::new(About {
                tool: Some("files"),
                target: "a.txt",
                args: args.as_object(),
                risk: 3,
                ..About::default()
            });
            (question.id, question.salt) = ("one".into(), "salt".into());
            question.asked_at = 0;
            question
        };
        let long = "x".repeat(10_000);
        let text = |middle: &str| format!(r#"{{"path": "a.txt", "text": "{long}{middle}{long}"}}"#);
        let (one, two) = (of(&text("1")), of(&text("2")));
        assert_eq!(one.details, two.details, "the middle is not shown");
        assert_eq!(one.seal(), of(&text("1")).seal());
        assert_ne!(one.seal(), two.seal());
    }
}
