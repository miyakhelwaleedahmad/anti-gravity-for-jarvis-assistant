//! A permit: the proof that a call was judged and let through. Only the guard
//! can make one, it is for this one call with these arguments, and using it
//! uses it up. A tool cannot run without one, so a forgotten check is a mistake
//! the compiler finds, and not an accident on the owner's PC
//! (`security/approvalScope.ts` did this at run time).
//!
//! Nobody else can make one:
//!
//! ```compile_fail,E0451
//! let permit = jarvis_guard::permit::Permit { tool: "files".into() };
//! ```
//!
//! It opens one call:
//!
//! ```
//! fn once(permit: jarvis_guard::permit::Permit) {
//!     let args = serde_json::Map::new();
//!     let _ = permit.open("files", &args);
//! }
//! ```
//!
//! And nobody can keep it for a second one:
//!
//! ```compile_fail,E0382
//! fn twice(permit: jarvis_guard::permit::Permit) {
//!     let args = serde_json::Map::new();
//!     let _ = permit.open("files", &args);
//!     let _ = permit.open("files", &args);
//! }
//! ```

use jarvis_base::fault::{Fault, Kind};
use jarvis_base::numbers::trim;
use jarvis_base::pattern;
use jarvis_base::text::length;
use serde_json::Value;

use crate::question::{Caller, Question, shown_parts};
use crate::risk::Args;

/// Why the call may run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum By {
    /// The level that is switched on is enough.
    Level,
    /// The owner's rule for everyday actions.
    Rule,
    /// The owner's yes to this question.
    Answer { question: String },
}

/// Not `Clone`, and without a way to change it.
#[derive(Debug)]
#[must_use = "a permit that is not used lets nothing run"]
pub struct Permit {
    tool: String,
    args: Args,
    action: Option<String>,
    /// What the owner was shown.
    target: Option<String>,
    level: u8,
    /// The session level it stands for, for this call only.
    stands_for: u8,
    by: By,
    /// The phone it was asked from.
    pub(crate) caller: Option<Caller>,
}

impl Permit {
    pub(crate) fn new(
        tool: &str,
        args: &Args,
        action: Option<String>,
        target: Option<String>,
        level: u8,
        stands_for: u8,
        by: By,
    ) -> Self {
        Self {
            tool: tool.to_owned(),
            args: args.clone(),
            action,
            target,
            level,
            stands_for,
            by,
            caller: None,
        }
    }

    /// Uses the permit for the call it was given for.
    ///
    /// # Errors
    /// `Refused` when it is another tool or when any argument is different.
    pub fn open(self, tool: &str, args: &Args) -> Result<Running, Fault> {
        if self.tool != tool || !same(&self.args, args) {
            return Err(Fault::new(
                Kind::Refused,
                format!("the permit is for another call than this one of {tool}"),
            ));
        }
        Ok(Running {
            permit: self,
            answered: false,
        })
    }
}

/// The call while it runs. A part of it that asks for itself is answered from
/// here when the owner said yes to the same thing already, and once only.
#[derive(Debug)]
pub struct Running {
    permit: Permit,
    answered: bool,
}

impl Running {
    pub fn tool(&self) -> &str {
        &self.permit.tool
    }

    pub fn args(&self) -> &Args {
        &self.permit.args
    }

    pub fn level(&self) -> u8 {
        self.permit.level
    }

    pub fn stands_for(&self) -> u8 {
        self.permit.stands_for
    }

    pub fn by(&self) -> &By {
        &self.permit.by
    }

    pub(crate) fn caller(&self) -> Option<&Caller> {
        self.permit.caller.as_ref()
    }

    /// Whether the owner's yes to this call answers `question`, too. Uses it up.
    pub fn answers(&mut self, question: &Question) -> bool {
        let p = &self.permit;
        if p.by == By::Level {
            return false; // nobody was asked, and no rule was used
        }
        if question.tool.is_some() {
            return false; // another call of a tool earns its own yes
        }
        let covered = !self.answered && covers(&p.args, p.target.as_deref(), &question.target);
        self.answered |= covered;
        covered
    }

    /// The same call asked again (a second try): the tool, the action and the target.
    pub fn is_same(&self, tool: &str, action: Option<&str>, target: &str) -> bool {
        let p = &self.permit;
        p.tool == tool && p.action.as_deref() == action && plain(p.target.as_deref().unwrap_or("")) == plain(target)
    }
}

/// The same arguments. One that is null and one that is not there are different.
pub fn same(a: &Args, b: &Args) -> bool {
    a == b
}

pattern!(QUOTES, r#"^["']|["']$"#, "g");
pattern!(SLASHES, r"[\\/]+", "g");
pattern!(SPACE, r"\s+", "g");
pattern!(LABELLED, r"^[A-Za-z][A-Za-z ]{0,40}:\s+([\s\S]+)$");

fn plain(text: &str) -> String {
    SPACE
        .replace(&SLASHES.replace(&QUOTES.replace(trim(text), ""), "/"), " ")
        .to_lowercase()
}

fn written(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Every value the owner saw: the target and the arguments.
fn approved_values(args: &Args, target: Option<&str>) -> Vec<String> {
    fn walk(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::String(_) | Value::Number(_) => out.push(written(value)),
            Value::Array(list) => {
                out.push(list.iter().map(written).collect::<Vec<_>>().join("+"));
                list.iter().for_each(|v| walk(v, out));
            }
            Value::Object(fields) => fields.values().for_each(|v| walk(v, out)),
            Value::Null | Value::Bool(_) => {}
        }
    }
    let mut out: Vec<String> = target.map(str::to_owned).into_iter().collect();
    // Not the action ("kill"): it says what to do, and not to what.
    args.iter()
        .filter(|(name, _)| *name != "action")
        .for_each(|(_, value)| walk(value, &mut out));
    out.iter().map(|v| plain(v)).filter(|v| length(v) >= 2).collect()
}

/// Whether a question asked inside a call ("Kill process: notepad.exe") is
/// about what the owner approved. A program finds its window by a part of the
/// name, so the approved value may be a part of what is asked.
pub fn covers(args: &Args, target: Option<&str>, asked: &str) -> bool {
    let asked = trim(asked);
    let subject = plain(LABELLED.find(asked).map_or(asked, |hit| hit.text(1)));
    if subject.is_empty() {
        return false;
    }
    // A very long one shows its start and its end: both must fit.
    let parts = shown_parts(&subject);
    approved_values(args, target).iter().any(|v| {
        subject.contains(v.as_str()) || parts.is_some_and(|(start, end)| v.starts_with(start) && v.ends_with(end))
    })
}
