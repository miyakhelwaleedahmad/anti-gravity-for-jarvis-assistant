//! What JARVIS may say was done (`core/actionHonesty.ts`). "Close the YouTube
//! tab" once ran a tool that only reads the list of tabs, and the model said "I
//! have closed it, sir". So a claim is held against what the steps show, and
//! replaced when nothing proves it.

use std::sync::LazyLock;

use jarvis_base::numbers::trim;
use jarvis_base::pattern::Pattern;
use jarvis_base::{hits, pattern, replaced};
use serde_json::{Map, Value};

pattern!(
    /// Wake word and polite openings before the verb.
    OPENING, r"^(?:(?:hey|ok|okay)\s+)?(?:jarvis[\s,.:!-]+)?(?:(?:please|kindly)\s+|(?:can|could|would|will) you(?: please)?\s+|i (?:want|need) you to\s+)*");
/// Verbs that ask for an action, with their past forms where not regular.
#[rustfmt::skip]
const ACTION_VERBS: &[(&str, &str)] = &[
    ("close", ""), ("open", ""), ("launch", ""), ("start", ""), ("kill", ""), ("quit", "quit"), ("exit", ""),
    ("end", ""), ("delete", ""), ("remove", ""), ("rename", ""), ("move", ""), ("copy", "copied"), ("create", ""),
    ("type", ""), ("click", ""), ("press", ""), ("play", ""), ("pause", ""), ("resume", ""), ("minimize", ""),
    ("minimise", ""), ("maximize", ""), ("maximise", ""), ("restore", ""), ("restart", ""), ("install", ""),
    ("uninstall", ""), ("send", "sent"), ("save", ""), ("download", ""), ("upload", ""), ("refresh", ""),
    ("reload", ""), ("mute", ""), ("unmute", ""), ("submit", "submitted"), ("run", "ran"), ("execute", ""),
];
/// Programs a pasted command line starts with.
#[rustfmt::skip]
const TERMINAL_PROGRAMS: &[&str] = &[
    "node", "npm", "pnpm", "npx", "yarn", "tsx", "python", "python3", "py", "pip", "git", "powershell", "pwsh",
    "cmd", "deno", "bun",
];
pattern!(
    /// A script or program path, or a cmd.exe variable such as %TEMP%.
    SCRIPT_PATH, r"\.(?:mjs|cjs|js|ts|ps1|bat|cmd|exe|py|sh)\b|%[A-Za-z_][\w()]*%", "i");
/// -ing forms that double the last letter.
#[rustfmt::skip]
const DOUBLED: &[(&str, &str)] = &[
    ("quit", "quitting"), ("submit", "submitting"), ("run", "running"),
];
pattern!(NEGATION, r"\b(?:not|no|nothing|never|none|cannot|unable)\b|n't\b");
pattern!(
    /// Politeness that contains a negation word but negates nothing.
    POLITE_NEGATION, r"\b(?:no worries|no problem|not to worry)\b", "g");
pattern!(
    /// A clause that starts with "done", "all set" or "task completed".
    DONE_OPENING, r"^\s*(?:sir\s+)?(?:done|all set|task completed|completed)\b");
fn ing_form(verb: &str) -> String {
    if let Some((_, form)) = DOUBLED.iter().find(|(v, _)| *v == verb) {
        return (*form).to_owned();
    }
    match verb.strip_suffix('e') {
        Some(stem) if !stem.is_empty() && !stem.ends_with('e') => format!("{stem}ing"),
        _ => format!("{verb}ing"),
    }
}

fn past_form(verb: &str) -> String {
    let own = ACTION_VERBS
        .iter()
        .find(|(v, _)| *v == verb)
        .map_or("", |(_, form)| *form);
    if !own.is_empty() {
        own.to_owned()
    } else if verb.ends_with('e') {
        format!("{verb}d")
    } else if hits!(r"[^aeiou]y$", verb) {
        format!("{}ied", &verb[..verb.len() - 1])
    } else {
        format!("{verb}ed")
    }
}

/// Past forms of every action verb ("ran" and "run" for run).
static PAST: LazyLock<String> = LazyLock::new(|| {
    let verbs = ACTION_VERBS.iter().map(|(v, _)| past_form(v));
    let forms: Vec<String> = verbs
        .chain(["run", "finished", "done", "completed"].map(str::to_owned))
        .collect();
    format!("(?:{})", forms.join("|"))
});
pattern!(
    /// "I have executed", "I ran", "I'm running", "I'll start", "we've launched".
    FIRST_PERSON_CLAIM,
    {
        let verbs: Vec<&str> = ACTION_VERBS.iter().map(|(v, _)| *v).collect();
        let ing: Vec<String> = verbs.iter().map(|v| ing_form(v)).collect();
        format!(
            r"\b(?:i|we)\b(?:'ve|'m|'ll| have| had| am| will| just| now| already| successfully|\s)*\b(?:{}|{}|{})\b",
            *PAST,
            ing.join("|"),
            verbs.join("|")
        )
    }
);
pattern!(
    /// "has been started", "have been run".
    PERFECT_PASSIVE,
    format!(r"\b(?:has|have) been (?:{})\b", *PAST)
);
pattern!(SUCCESSFULLY, format!(r"\bsuccessfully (?:{})\b", *PAST));

/// A command line typed at JARVIS's prompt (`git status`, `node x.mjs`, a path
/// of a script, %TEMP%): a request to run something. Questions are none.
pub fn is_terminal_command(input: &str) -> bool {
    let text = trim(input);
    if text.is_empty() || text.ends_with('?') {
        return false;
    }
    let mut words = text.split_whitespace();
    let first = replaced!(words.next().unwrap_or(""), r#"^["']|["']$"#, "g", "").to_lowercase();
    let first = first.strip_suffix(".exe").unwrap_or(&first);
    (TERMINAL_PROGRAMS.contains(&first) && words.next().is_some()) || SCRIPT_PATH.hits(text)
}

/// The verb, when the request begins with one that asks for an action.
pub fn requested_action(input: &str) -> Option<&'static str> {
    let text = trim(input).to_lowercase();
    if text.ends_with('?') {
        return None;
    }
    let rest = OPENING.replace(&text, "");
    let mut words = rest.split_whitespace();
    let first = words.next().unwrap_or("");
    let word = first.split(|c: char| !c.is_ascii_lowercase()).next().unwrap_or("");
    let word = if word == "exec" { "execute" } else { word };
    if let Some((verb, _)) = ACTION_VERBS.iter().find(|(verb, _)| *verb == word) {
        // "type of cpu …", "end of the month …": a noun, and no request.
        return (words.next() != Some("of")).then_some(verb);
    }
    is_terminal_command(input).then_some("run")
}

/// The reply in small letters, without promises that wait for the owner: "tell
/// me the name and I'll save it". Nothing was done yet, and the reply says so.
fn without_promises(reply: &str) -> String {
    const PROMISE: &str = r"(?:i|we)(?:'ll| will)\b(?![^.!?\n]*\bnow\b)[^.!?\n,;:]*?";
    const WAITS: &str = r"(?:once|when|if|after|as soon as|the moment) you(?:'ve| have)? (?:tell|told|give|given|say|said|fill|filled|name|choose|chosen|pick|picked|send|sent|share|shared|answer|confirm|approve|let me know)\b";
    static RULES: LazyLock<[Pattern; 2]> = LazyLock::new(|| {
        let asks = format!(
            r"(?:(?:tell me|give me|say|fill in|let me know) (?:the|your|its|his|her|what|which|who|where|when|how)\b|{WAITS})"
        );
        [
            format!(
                r"\b({asks}[^.!?\n]*?(?:[,;—–-]|\b(?:and|then|so)\b)\s*(?:then )?){PROMISE}(?=[.!?\n,;:]|\b(?:and|but|so)\b|$)"
            ),
            format!(r"\b{PROMISE}\b(?={WAITS})"),
        ]
        .map(|rule| Pattern::fixed(&rule, "g"))
    });
    let text = replaced!(&reply.to_lowercase(), "[‘’]", "g", "'");
    RULES[1].replace(&RULES[0].replace(&text, "$1"), "")
}

fn denies(part: &str) -> bool {
    NEGATION.hits(&POLITE_NEGATION.replace(part, ""))
}

/// The reply says that `verb` was done or is being done: "closed", "closing the
/// tab now", "will close", "done". What was found is no claim ("no tab is open,
/// so nothing was closed").
pub fn claims_action(reply: &str, verb: &str) -> bool {
    pattern!(PARTS, r"[.;,:!?\n]|\b(?:but|and|so)\b");
    let now_open = if verb == "open" { "|now open" } else { "" };
    let Ok(claim) = Pattern::new(
        &format!(
            r"\b(?:{}|{}|(?:will|'ll|going to|about to) {verb}|done|completed|successfully|all set{now_open})\b",
            past_form(verb),
            ing_form(verb)
        ),
        "",
    ) else {
        return false;
    };
    let text = without_promises(reply);
    PARTS
        .split(&text)
        .into_iter()
        .flatten()
        .any(|part| claim.hits(part) && !denies(part))
}

pub const NO_ACTION_NOTE: &str = "Only read-only tools ran, so nothing was changed. Do not say that anything was done; \
    say what the results show.";

/// `checked`: tools that only read did run.
pub fn no_action(verb: &str, checked: bool) -> String {
    let looked = if checked { " I only checked what is there." } else { "" };
    format!("I didn't {verb} anything, sir.{looked}")
}

/// The reply says that something was done, whatever was asked: "I have
/// executed …", "the server has been started", "Done". Not with a "not", not in
/// a question or an offer, and not about others ("the bridge was completed in 1998").
pub fn claims_completion(reply: &str) -> bool {
    pattern!(PARTS, r"[.;,:!\n]|\b(?:but|and|so)\b");
    if hits!(r#"\?["')\]]*\s*$"#, trim(reply)) {
        return false;
    }
    let text = without_promises(reply);
    PARTS.split(&text).into_iter().flatten().any(|part| {
        !denies(part)
            && !hits!(r"\b(?:can|could|would|should|may|might)\b", part)
            && [&FIRST_PERSON_CLAIM, &PERFECT_PASSIVE, &SUCCESSFULLY, &DONE_OPENING]
                .iter()
                .any(|rule| rule.hits(part))
    })
}

// ── What the steps show ──────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Failed,
    /// Skipped, or never reached.
    NotRun,
}

/// One step of a plan, as it went.
#[derive(Clone, Debug)]
pub struct Step {
    pub tool: String,
    pub outcome: Outcome,
    pub result: String,
    /// The check afterwards says that it worked, and what it saw.
    pub verified: Option<String>,
    /// It changed something, or ran a command.
    pub acted: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Evidence<'s> {
    /// Acted, and checked.
    pub verified: Vec<&'s Step>,
    /// Acted, and nobody could check it.
    pub unconfirmed: Vec<&'s Step>,
    pub read: Vec<&'s Step>,
    pub not_run: Vec<&'s Step>,
    pub failed: Vec<&'s Step>,
}

/// Running it is the action, whatever its risk is.
pub fn runs_a_command(tool: &str, args: &Map<String, Value>) -> bool {
    let action = args.get("action").and_then(Value::as_str).unwrap_or("").to_lowercase();
    tool == "run_command" || (tool == "dev" && ["run", "start_server", "stop_server"].contains(&action.as_str()))
}

fn ended_well(step: &Step) -> bool {
    step.tool == "run_command" && hits!(r"^Exit code: 0\b", &step.result)
}

pub fn evidence(steps: &[Step]) -> Evidence<'_> {
    let mut e = Evidence::default();
    for step in steps {
        match step.outcome {
            Outcome::Failed => &mut e.failed,
            Outcome::NotRun => &mut e.not_run,
            Outcome::Done if !step.acted => &mut e.read,
            Outcome::Done if step.verified.is_some() || ended_well(step) => &mut e.verified,
            Outcome::Done => &mut e.unconfirmed,
        }
        .push(step);
    }
    e
}

impl Evidence<'_> {
    fn all_checked(&self) -> bool {
        self.unconfirmed.is_empty() && self.not_run.is_empty() && self.failed.is_empty()
    }

    /// Only a reply about actions that were all checked is spoken as it comes.
    pub fn may_stream(&self) -> bool {
        !self.verified.is_empty() && self.all_checked()
    }

    /// What the model is told the steps show.
    pub fn note(&self) -> String {
        let parts: Vec<String> = [
            ("checked and done", &self.verified),
            ("ran, but whether it worked could not be checked", &self.unconfirmed),
            ("did not run", &self.not_run),
            ("failed", &self.failed),
            ("only read, changed nothing", &self.read),
        ]
        .into_iter()
        .filter(|(_, steps)| !steps.is_empty())
        .map(|(what, steps)| {
            format!(
                "{what}: {}",
                steps.iter().map(|s| name(s)).collect::<Vec<_>>().join(", ")
            )
        })
        .collect();
        if parts.is_empty() {
            return String::new();
        }
        format!(
            "What the steps show ({}). Say nothing was done except what was checked and done.",
            parts.join("; ")
        )
    }

    fn sentences(&self) -> Vec<String> {
        let mut said = Vec::new();
        for step in &self.verified {
            let saw = step
                .verified
                .as_deref()
                .filter(|v| !v.is_empty())
                .unwrap_or("it finished with exit code 0");
            let saw = saw.strip_suffix('.').unwrap_or(saw);
            said.push(format!("The {} step was done and checked: {saw}.", name(step)));
        }
        for (steps, what) in [
            (&self.unconfirmed, "ran, but I couldn't confirm that it worked"),
            (&self.not_run, "did not run"),
            (&self.failed, "failed"),
        ] {
            said.extend(steps.iter().map(|step| format!("The {} step {what}.", name(step))));
        }
        said
    }

    /// What happened, from the steps alone.
    pub fn summary(&self) -> String {
        let said = self.sentences();
        if said.is_empty() {
            return if self.read.is_empty() {
                "I did nothing new just now, sir."
            } else {
                "I didn't change anything, sir. I only checked what is there."
            }
            .to_owned();
        }
        // "The files step …" → "Sir, the files step …"
        format!("Sir, t{}", &said.join(" ")[1..])
    }
}

fn name(step: &Step) -> String {
    step.tool.replace('_', " ")
}

pub const TERMINAL_COMMAND_REPLY: &str =
    "I didn't run that command, sir. To run it, type it in a separate Command Prompt window.";

/// The reply JARVIS may give, and whether it was changed. A claim that nothing
/// proves is replaced by what the steps show.
pub fn checked(reply: &str, e: &Evidence<'_>, input: &str) -> (String, bool) {
    let verb = requested_action(input);
    let claims = claims_completion(reply) || verb.is_some_and(|verb| claims_action(reply, verb));
    let kept = (reply.to_owned(), false);
    if e.verified.is_empty() && e.unconfirmed.is_empty() {
        if !claims {
            return kept;
        }
        let instead = if is_terminal_command(input) {
            TERMINAL_COMMAND_REPLY.to_owned()
        } else {
            verb.map_or_else(|| e.summary(), |verb| no_action(verb, !e.read.is_empty()))
        };
        return (instead, true);
    }
    if e.all_checked() {
        return kept;
    }
    if claims {
        return (e.summary(), true);
    }
    let missing = Evidence {
        verified: Vec::new(),
        read: Vec::new(),
        ..e.clone()
    };
    (format!("{reply} {}", missing.sentences().join(" ")), true)
}
