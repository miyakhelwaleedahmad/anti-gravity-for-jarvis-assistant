//! Results in words (`core/replyText.ts`, `core/voiceSummaries.ts`): at most
//! three short sentences, never JSON. Titles of windows and pages are other
//! people's words: cut short, and plain letters only.

use jarvis_base::secrets::redact;
use jarvis_base::text::{first, length};
use jarvis_base::{Url, found, hits, pattern, replaced};
use serde_json::Value;

use crate::plan::Check;

pub(super) fn joined(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [before @ .., last] => format!("{} and {last}", before.join(", ")),
    }
}

fn cut(text: &str, most: usize) -> String {
    if length(text) > most {
        format!("{}…", first(text, most - 1).trim())
    } else {
        text.to_owned()
    }
}

/// Plain words only.
fn words(text: &str, most: usize) -> String {
    let text = replaced!(text, r"\[REDACTED:[^\]]*\]", "g", " a hidden value ");
    let text = replaced!(&text, r"[^\p{L}\p{N}\s.,'&-]", "gu", " ");
    cut(replaced!(&text, r"\s+", "g", " ").trim(), most)
}

/// A fault, a line of a log or a request as words that can be said: no key, no
/// signs, no end of a sentence inside.
pub fn sayable(text: &str, most: usize) -> String {
    let text = replaced!(&redact(text), r"\[REDACTED:[^\]]*\]", "g", " a hidden value ");
    let text = replaced!(&text, r"[;:()[\]{}]", "g", ", ");
    let text = replaced!(&text, r"[.!?]+(?=\s|$)", "g", ",");
    let text = replaced!(&text, r"[^\p{L}\p{N}\s.,'&-]", "gu", " ");
    let text = replaced!(&text, r"\s+", "g", " ");
    let text = replaced!(&text, r"\s*,[\s,]*", "g", ", ");
    cut(&replaced!(&text, r"^[\s,]+|[\s,]+$", "g", ""), most)
}

/// Why a command was refused, for the ear: the rule that caught it is for the log.
pub fn without_rules(why: &str) -> String {
    let why = replaced!(
        why,
        r"Command matches (?:critical danger|blocked) pattern: \/.*\/[a-z]*",
        "g",
        "That command is on my list of dangerous ones."
    );
    let why = replaced!(
        &why,
        r"Command matches (?:high|medium)-risk pattern: \/.*\/[a-z]*",
        "g",
        "That command can change this PC."
    );
    replaced!(&why, r"\.\.(?=\s|$)", "g", ".")
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn is_true(value: &Value) -> bool {
    value.as_bool().unwrap_or(false)
}

/// "3 tabs are open, sir. On screen: Shop. The others: Next and Price table."
pub fn tabs(tabs: &[Value]) -> String {
    if tabs.is_empty() {
        return "No tab is open in the Chrome I can reach, sir.".into();
    }
    let name = |tab: &Value| {
        let title = words(tab["title"].as_str().unwrap_or(""), 40);
        let host = || Some(Url::parse(tab["url"].as_str()?).ok()?.host_str()?.to_owned());
        if title.is_empty() {
            host().unwrap_or_else(|| "an untitled tab".into())
        } else {
            title
        }
    };
    let on_screen = |tab: &Value| is_true(tab.get("visible").unwrap_or(&tab["active"]));
    let shown = tabs.iter().position(on_screen);
    let others: Vec<String> = tabs
        .iter()
        .enumerate()
        .filter(|(i, _)| Some(*i) != shown)
        .map(|(_, tab)| name(tab))
        .collect();
    let how_many = if tabs.len() == 1 {
        "One tab is".into()
    } else {
        format!("{} tabs are", tabs.len())
    };
    let mut said = vec![format!("{how_many} open, sir.")];
    if let Some(shown) = shown.map(|i| &tabs[i]) {
        let broken = shown["error"].as_str().is_some_and(|e| !e.is_empty());
        said.push(format!(
            "On screen: {}{}.",
            name(shown),
            if broken { ", which shows an error page" } else { "" }
        ));
    }
    let lead = match (shown.is_some(), others.len() <= 3) {
        (true, true) => "The others:",
        (false, true) => "They are:",
        (true, false) => "Others include",
        (false, false) => "They include",
    };
    if !others.is_empty() {
        said.push(format!("{lead} {}.", joined(&others[..others.len().min(3)])));
    }
    said.join(" ")
}

/// The names in a list of apps, each once.
fn app_names(apps: &Value) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for app in apps.as_array().into_iter().flatten() {
        let name = words(app["name"].as_str().unwrap_or(""), 24);
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

fn some_apps(names: &[String]) -> String {
    let more = if names.len() > 5 { " and more" } else { "" };
    format!("{}{more}", joined(&names[..names.len().min(5)]))
}

/// "What is open": the active window, the apps, Chrome's tabs.
pub fn system_state(state: &Value) -> String {
    let mut said = Vec::new();
    let active = words(state["activeWindow"]["title"].as_str().unwrap_or(""), 50);
    if !active.is_empty() {
        said.push(format!("The active window is {active}, sir."));
    }
    let apps = app_names(&state["openApps"]);
    if !apps.is_empty() {
        said.push(format!("{} open: {}.", count(apps.len(), "app"), some_apps(&apps)));
    }
    let tabs = state["chrome"]["tabs"].as_array().map_or(0, Vec::len);
    if is_true(&state["chrome"]["running"]) || tabs > 0 {
        said.push(format!("Chrome has {} open.", count(tabs, "tab")));
    }
    if said.is_empty() {
        "I cannot see any open window or app from here, sir.".into()
    } else {
        said.join(" ")
    }
}

/// "What is running": apps, and the local servers in words.
pub fn running(apps: &Value, servers: &str) -> String {
    let names = app_names(apps);
    if names.is_empty() {
        return servers.to_owned();
    }
    let apps = format!("{} open, sir: {}.", count(names.len(), "app"), some_apps(&names));
    if servers.is_empty() {
        apps
    } else {
        format!("{apps} {servers}")
    }
}

/// Why a request did not come to its end.
pub fn unfinished(status: &str, error: &str) -> String {
    if hits!(
        "not approved|APPROVAL_DENIED|did not approve|cancelled by user",
        "i",
        error
    ) {
        "it was not approved".into()
    } else if hits!("refused|blocked by safety|RISK_REFUSED|PERMISSION_DENIED", "i", error) {
        "the safety policy refused a step".into()
    } else if hits!("interrupt|abort", "i", error) {
        "it was interrupted".into()
    } else if status == "paused" {
        "JARVIS was shut down before it finished".into()
    } else if error.is_empty() {
        "it did not finish".into()
    } else {
        format!("it failed, {}", sayable(error, 60))
    }
}

/// "Continue what I was doing": the request, why it stopped, and the offer.
pub fn offer_to_go_on(request: &str, reason: &str) -> String {
    let request = sayable(request, 80);
    format!("Your last request, {request}, was not finished, sir: {reason}. Shall I try it again? Say yes or no.")
}

/// The same when there is nothing to go on with. `last`: the last request, when it is done.
pub fn ask_what_to_go_on_with(last: Option<&str>, on_screen: Option<&str>) -> String {
    let lead = match last {
        Some(request) => format!("Your last request, {}, is done, sir.", sayable(request, 80)),
        None => "I have no unfinished request to continue, sir.".into(),
    };
    let screen = on_screen
        .map(|title| format!(" On screen is {}.", words(title, 50)))
        .unwrap_or_default();
    format!("{lead}{screen} What would you like to continue?")
}

/// The weather from the tool's lines; `None`: this is no report.
pub fn weather(report: &str) -> Option<String> {
    let place = found!(r"Weather for ([^,:\n]+)", report)?;
    let temperature = found!(
        r"Temperature:\s*(-?[\d.]+)\s*(°[CF])(?:\s*\(feels like (-?[\d.]+)\s*°[CF]\))?",
        report
    )?;
    let (now, unit) = (temperature.text(1), temperature.text(2));
    let sky = found!(r"Condition:\s*([^\n]+)", report).map(|hit| hit.text(1).trim());
    let sky = sky
        .filter(|sky| *sky != "Unknown")
        .map(|sky| format!(" and {}", sky.to_lowercase()));
    let feels = temperature
        .group(3)
        .filter(|feels| *feels != now)
        .map(|feels| format!(", feels like {feels}{unit}"));
    let (place, sky, feels) = (place.text(1).trim(), sky.unwrap_or_default(), feels.unwrap_or_default());
    Some(format!("In {place} it is {now}{unit}{sky}{feels}, sir."))
}

/// What a command said, by its "Exit code: N".
pub fn command(result: &str) -> String {
    let Some(hit) = found!(r"^Exit code: (-?\d+|null)(?:\s*Output:)?([\s\S]*)$", result.trim()) else {
        return if length(result) < 150 {
            result.into()
        } else {
            "Done, sir. The output is in the console.".into()
        };
    };
    let output = hit.text(2).trim();
    let line = output
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && *line != "(no output)")
        .unwrap_or("");
    let why = if !line.is_empty() && length(line) <= 120 {
        line
    } else {
        "The output is in the console."
    };
    match hit.text(1) {
        "0" if line.is_empty() => "Done, sir.".into(),
        "0" if length(output) < 150 => format!("Done, sir. {line}"),
        "0" => "Done, sir. The output is in the console.".into(),
        "null" => format!("The command did not finish normally, sir. {why}"),
        code => format!("The command failed with exit code {code}, sir. {why}"),
    }
}

/// A reply with what was looked at behind it, when it was.
pub fn with_check(reply: &str, check: Option<&Check>) -> String {
    match check.filter(|check| check.verified) {
        Some(check) => format!(
            "{} I checked: {}.",
            replaced!(reply.trim(), "[.!]?$", "", "."),
            check.evidence
        ),
        None => reply.to_owned(),
    }
}

// ── Facts from the memory ────────────────────────────────────────────────────

/// "likes" as said to the owner: "like". `None`: no verb this knows.
fn verb_for_you(verb: &str) -> Option<String> {
    const VERBS: [&str; 25] = [
        "like", "love", "hate", "dislike", "prefer", "enjoy", "want", "need", "have", "own", "use", "work", "worked",
        "live", "lived", "study", "studied", "speak", "play", "know", "can", "cannot", "will", "are", "were",
    ];
    let other = match verb {
        "is" => "are",
        "was" => "were",
        "has" => "have",
        "does" => "do",
        "goes" => "go",
        "isnt" => "are not",
        "doesnt" | "dont" => "do not",
        _ if VERBS[..23].contains(&verb) => verb,
        _ if hits!("[^s]s$", verb) => {
            let verb = replaced!(verb, "ies$", "", "y");
            let verb = replaced!(&verb, "(ch|sh|ss|x)es$", "", "$1");
            return Some(replaced!(&verb, "([^s])s$", "", "$1"));
        }
        _ => return None,
    };
    Some(other.to_owned())
}

/// "User LIVES_IN Lahore" as "you live in Lahore"; `None`: this is no such fact.
pub fn relation(fact: &str) -> Option<String> {
    let hit = found!(r"^(\S.*?) ([A-Z]+(?:_[A-Z]+)*) (\S.*)$", fact)?;
    let (who, name, what) = (hit.text(1), hit.text(2), hit.text(3));
    let words = name.to_lowercase();
    let words: Vec<&str> = words.split('_').collect();
    let rest = if matches!(name, "IS_A" | "IS_AN") {
        let article = if hits!("^(?:an?|the) ", "i", what) {
            ""
        } else if hits!("^[aeiou]", "i", what) {
            "an "
        } else {
            "a "
        };
        format!("{article}{what}")
    } else {
        words[1..].iter().copied().chain([what]).collect::<Vec<_>>().join(" ")
    };
    if !hits!("^(?:the )?(?:user|owner)$", "i", who) {
        // Capitals alone are no fact: "The PDF failed".
        return (words.len() > 1 || words[0].ends_with('s')).then(|| format!("{who} {} {rest}", words[0]));
    }
    let all = words.join(" ");
    if let Some(hit) = found!(r"^(never|no longer|not)\b ?(.*)$", &all) {
        let mut after = hit.text(2).split(' ');
        let verb = after.next().unwrap_or("");
        let said = verb_for_you(verb);
        let are = said.as_deref() == Some("are");
        let is_not = hit.text(1) == "not";
        let lead = match (is_not, &said) {
            (true, Some(_)) if !are => "do not",
            (true, _) => "are not",
            _ => hit.text(1),
        };
        let said = if are && is_not {
            ""
        } else {
            said.as_deref().unwrap_or(verb)
        };
        let parts = ["you", lead, said].into_iter().chain(after).chain([what]);
        return Some(parts.filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" "));
    }
    Some(match verb_for_you(words[0]) {
        Some(said) => format!("you {said} {rest}"),
        // "ALLERGIC_TO nuts", "FAVORITE_COLOR blue"
        None if hits!("^(?:of|to|with|in|at|by|from|for|on)$", words[words.len() - 1]) => {
            format!("you are {all} {what}")
        }
        None => format!("your {all} is {what}"),
    })
}

struct Fact {
    origin: String,
    text: String,
}

/// The numbered lines of the memory's answer; `None`: another text.
fn facts(result: &str) -> Option<Vec<Fact>> {
    let mut all: Vec<Fact> = Vec::new();
    for line in result.lines() {
        let hit = found!(r"^(\d+)\. \[importance: [^,\]]*, id: [^,\]]*, ([^\]]*)\] (.*)$", line);
        // Only the next number begins a fact: a line break inside a note does not.
        match hit.filter(|hit| hit.text(1).parse() == Ok(all.len() + 1)) {
            Some(hit) => all.push(Fact {
                origin: hit.text(2).to_owned(),
                text: hit.text(3).to_owned(),
            }),
            None => {
                let last = all.last_mut()?;
                last.text.push(' ');
                last.text.push_str(line);
            }
        }
    }
    (!all.is_empty()).then_some(all)
}

/// Cut at a word when it is too long to say.
fn short_fact(text: &str) -> String {
    const MOST: usize = 220;
    let line = replaced!(text, r"\s+", "g", " ");
    let line = replaced!(line.trim(), r"[.\s]+$", "", "");
    if length(&line) <= MOST {
        return line;
    }
    format!("{}…", replaced!(first(&line, MOST + 1), r"\s+\S*$", "", ""))
}

/// The answers of the memory in words, without numbers and ids. Facts first;
/// notes from research only when there is nothing else, and as not checked.
/// `None`: this is no answer of the memory.
pub fn memory(results: &[&str]) -> Option<String> {
    const SAID: usize = 4;
    let mut all = Vec::new();
    for result in results
        .iter()
        .filter(|result| !result.starts_with("No relevant facts found"))
    {
        all.extend(facts(result)?);
    }
    if all.is_empty() {
        return (!results.is_empty()).then(|| "I found nothing about that in my memory, sir.".into());
    }
    let (mut known, mut notes): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    let add = |to: &mut Vec<String>, text: String| {
        if !to.contains(&text) {
            to.push(text);
        }
    };
    for fact in all {
        // One that a later one changed: "A (Update: B)".
        let parts = fact.text.split(" (Update: ").enumerate();
        let parts: Vec<&str> = parts
            .map(|(i, part)| {
                if i > 0 {
                    part.strip_suffix(')').unwrap_or(part)
                } else {
                    part
                }
                .trim()
            })
            .collect();
        let said: Vec<Option<String>> = parts.iter().map(|part| relation(part)).collect();
        let whole = || {
            let each = parts
                .iter()
                .zip(&said)
                .map(|(part, said)| said.clone().unwrap_or_else(|| (*part).to_owned()));
            each.collect::<Vec<_>>().join(", later: ")
        };
        if let Some(hit) = found!(r"^before: .* until (\d{4}-\d\d-\d\d)$", &fact.origin) {
            add(&mut known, format!("until {}: {}", hit.text(1), whole()));
        } else if !fact.origin.starts_with("from research") && (fact.origin == "from you" || said[0].is_some()) {
            add(&mut known, whole());
        } else {
            add(&mut notes, fact.text.clone());
        }
    }
    let now: Vec<String> = if known.is_empty() {
        vec![short_fact(&replaced!(
            &notes[0],
            r#"^Research \([\d-]+\) ".*?": "#,
            "",
            ""
        ))]
    } else {
        known.iter().take(SAID).map(|fact| short_fact(fact)).collect()
    };
    let left = if known.is_empty() {
        (0, notes.len() - 1)
    } else {
        (known.len() - now.len(), notes.len())
    };
    let more = [(left.0, "fact"), (left.1, "note")].into_iter().filter(|(n, _)| *n > 0);
    let more: Vec<String> = more
        .map(|(n, what)| format!("{n} more {what}{}", if n == 1 { "" } else { "s" }))
        .collect();
    let rest = if !more.is_empty() {
        let are = if left.0 + left.1 == 1 { "is" } else { "are" };
        format!(" {} {are} in the console.", more.join(" and "))
    } else if now.iter().any(|fact| fact.ends_with('…')) {
        " The rest is in the console.".into()
    } else {
        String::new()
    };
    let lead = if known.is_empty() {
        "The closest I have is a note from research or my own work, sir, not checked:"
    } else {
        "In my memory, sir:"
    };
    let text = now.join("; ");
    let end = if text.ends_with(['…', '!', '?']) { "" } else { "." };
    Some(format!("{lead} {text}{end}{rest}"))
}

pattern!(REFUSED_BY_POLICY, r"^Refused by safety policy:\s*");

/// Why a step of a repair did not run, in words. `code`: the registry's word for it.
pub fn repair_failed(code: &str, output: &str, evidence: Option<&str>) -> String {
    match code {
        "APPROVAL_DENIED" => "it was not approved".into(),
        "RATE_LIMITED" => "too many actions ran in the last minute".into(),
        _ if crate::plan::run::is_permission_denial(code) || crate::plan::run::is_permission_denial(output) => {
            "it needs full control mode; say \"enable full control mode\" and ask again".into()
        }
        "RISK_REFUSED" => {
            let why = REFUSED_BY_POLICY.replace(output, "");
            format!("the safety policy refused it ({})", first(&why, 120))
        }
        _ => format!("that failed: {}", first(evidence.unwrap_or(output), 120)),
    }
}

#[cfg(test)]
mod tests {
    use super::without_rules;

    #[test]
    fn no_rule_is_read_aloud() {
        for (why, said) in [
            (
                r"Command matches critical danger pattern: /format\s+[a-z]:/i",
                "That command is on my list of dangerous ones.",
            ),
            (
                r"Command matches blocked pattern: /\bdel\b.*\/s/i",
                "That command is on my list of dangerous ones.",
            ),
            (
                r"Command matches high-risk pattern: /^(npm|x)(\s|$)/i.",
                "That command can change this PC.",
            ),
            ("The file is not in the workspace.", "The file is not in the workspace."),
        ] {
            assert_eq!(without_rules(why), said);
        }
    }
}
