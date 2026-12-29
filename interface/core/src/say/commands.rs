//! What is said about a fixed command and its result: the PC's state, the local
//! servers, a diagnosis, YouTube (`core/replyText.ts`, `core/voiceSummaries.ts`).

use jarvis_base::text::first;
use jarvis_base::{hits, replaced};
use serde_json::Value;

use super::results::{joined, sayable};
use crate::plan::judge::check_failed;
use crate::plan::run::is_permission_denial;
use crate::say::results::without_rules;
use crate::tool::{Outcome, data};

const FULL_CONTROL_HINT: &str = "That needs full control mode, sir. Say 'enable full control mode', then ask again.";
const NOT_APPROVED: &str = "Cancelled, sir. You did not approve it, so nothing was done.";
const TOO_OFTEN: &str = "I've done that too many times in the last minute, sir. Try again in a minute.";
const NO_SERVERS: &str = "I could not check the local servers, sir.";
const NO_STATE: &str = "I could not read the system state, sir.";

fn text<'v>(value: &'v Value, name: &str) -> &'v str {
    value[name].as_str().unwrap_or_default()
}

/// A number as the owner reads it: no ".0" behind a whole one.
fn number(value: &Value) -> String {
    value.as_f64().map_or_else(|| "?".into(), |n| n.to_string())
}

/// Why a command did not work. `otherwise`: said when there is no better reason.
pub fn failed(outcome: &Outcome, otherwise: &str) -> String {
    let code = outcome.code();
    match code {
        "APPROVAL_DENIED" => NOT_APPROVED.into(),
        "RATE_LIMITED" => TOO_OFTEN.into(),
        "VERIFICATION_FAILED" => check_failed(&outcome.output),
        "RISK_REFUSED" => format!(
            "I couldn't do that, sir. {}",
            without_rules(&replaced!(&outcome.output, r"^Refused by safety policy:\s*", "", ""))
        ),
        _ if is_permission_denial(code) || is_permission_denial(&outcome.output) => FULL_CONTROL_HINT.into(),
        _ if !code.is_empty() && jarvis_base::text::length(code) <= 120 => format!("{otherwise} {code}"),
        _ => otherwise.to_owned(),
    }
}

/// A tab that was not closed, when the reason is the owner's to know.
pub fn tab(outcome: &Outcome) -> Option<String> {
    const LIMIT: &str = "Your everyday Chrome is the browser for this, sir, and I can't read or control it yet. Say \"in \
                         JARVIS Chrome\" to use mine instead.";
    let why = replaced!(outcome.code(), r"^Error:\s*", "", "").trim().to_owned();
    if hits!(r"^(?:Which tab, sir\?|No tab is on screen)", &why) && jarvis_base::text::length(&why) <= 160 {
        Some(why)
    } else if why.starts_with("Your everyday Chrome is the browser for this")
        || why.starts_with("Obscura is the browser for this")
    {
        Some(LIMIT.into())
    } else if why.starts_with("JARVIS's own Chrome is not running, so no tab was changed") {
        // At the start only: a refusal can quote the title of a page, and a page chooses its title.
        Some("My Chrome is not running, sir, so I did not change any tab.".into())
    } else {
        None
    }
}

/// "CPU at 13 percent, 4.2 of 12 GB memory free, 100 GB free on drive C, sir."
pub fn pc(output: &str) -> String {
    let said = || {
        let state = data(output)?;
        let (cpu, memory) = (state["cpu"]["usagePercent"].as_f64()?, &state["memory"]);
        let mut parts = vec![
            format!("CPU at {} percent", cpu.round()),
            format!(
                "{} of {} GB memory free",
                number(&memory["freeGB"]),
                number(&memory["totalGB"])
            ),
        ];
        let disks = state["disks"].as_array()?;
        let own = disks
            .iter()
            .find(|disk| hits!(r"^(?:c:\\|\/)$", "i", text(disk, "mount")));
        if let Some(disk) = own.or(disks.first()) {
            let mount = match text(disk, "mount") {
                "/" => "the system disk".into(),
                mount => format!("drive {}", first(mount, 1)),
            };
            let free = disk["freeGB"].as_f64()?.round();
            parts.push(format!("{free} GB free on {mount}"));
        }
        Some(format!("{}, sir.", parts.join(", ")))
    };
    said().unwrap_or_else(|| NO_STATE.into())
}

/// The local servers on the usual ports.
pub fn servers(outcome: &Outcome) -> String {
    /// They answer, but not in the language of the web: PostgreSQL, Redis, …
    const NOT_WEB: [u64; 6] = [1433, 3306, 5432, 6379, 11211, 27017];
    let Some(state) = outcome.answer() else {
        return NO_SERVERS.into();
    };
    let ports = state["ports"].as_array().map_or(&[][..], Vec::as_slice);
    let port = |server: &Value| server["port"].as_u64().unwrap_or_default();
    let (own, others): (Vec<&Value>, Vec<&Value>) = ports.iter().partition(|server| !text(server, "jarvis").is_empty());
    let own: String = own
        .iter()
        .filter(|server| server["open"] == true)
        .map(|server| format!(" Port {} is my own {}.", port(server), text(server, "jarvis")))
        .collect();
    let open: Vec<String> = others
        .iter()
        .filter(|server| server["open"] == true)
        .map(|server| {
            let n = port(server);
            if let Some(status) = server["http"]["status"].as_u64() {
                format!("port {n} answers {status}")
            } else if NOT_WEB.contains(&n) {
                format!("port {n} is open")
            } else {
                format!("port {n} is open but does not answer HTTP")
            }
        })
        .collect();
    let are = match open.len() {
        0 => {
            let looked: Vec<String> = others.iter().map(|server| port(server).to_string()).collect();
            return format!(
                "No development server is running on the usual ports, sir ({}).{own}",
                looked.join(", ")
            );
        }
        1 => "One local server is".into(),
        n => format!("{n} local servers are"),
    };
    format!("{are} running, sir: {}.{own}", open.join("; "))
}

// ── "Why isn't my application working?" ──────────────────────────────────────

fn faults(diagnosis: &Value) -> &[Value] {
    diagnosis["faults"].as_array().map_or(&[], Vec::as_slice)
}

fn fault(fault: &Value) -> String {
    let said = sayable(text(fault, "text"), 140);
    let mut signs = said.chars();
    let said: String = signs
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .chain(signs)
        .collect();
    match text(fault, "line") {
        "" => format!("{said}, sir."),
        line => format!("{said}, sir; its last line was: {}.", sayable(line, 100)),
    }
}

/// What was found, when nothing is repaired.
pub fn diagnosis(found: &Value) -> String {
    let question = text(found, "question");
    let Some((worst, more)) = faults(found).split_first() else {
        if !question.is_empty() {
            return question.to_owned();
        }
        let well = found["healthy"].as_array().into_iter().flatten().take(2);
        let well: Vec<String> = well.filter_map(Value::as_str).map(|h| sayable(h, 140)).collect();
        return format!("I see no fault, sir: {}. What looks wrong?", joined(&well));
    };
    let more = match more.len() {
        0 => String::new(),
        1 => "There is one more problem; the console lists them.".into(),
        n => format!("There are {n} more problems; the console lists them."),
    };
    let note = worst["note"].as_str().unwrap_or(question);
    let said = [fault(worst), note.to_owned(), more];
    said.into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// How a repair ended.
pub enum Ended<'e> {
    /// This step was not done, and why.
    Stopped { says: &'e str, why: &'e str },
    /// Looked at again; `None`: that was not possible.
    Through {
        after: Option<Value>,
        reloaded_tab: Option<&'e str>,
    },
}

pub fn repair(before: &Value, done: &[String], ended: &Ended<'_>) -> String {
    let faults = faults(before);
    let repaired = |fault: &&Value| fault["repairs"].as_array().is_some_and(|r| !r.is_empty());
    let opening = faults
        .iter()
        .find(repaired)
        .or(faults.first())
        .map_or_else(|| "I found a problem, sir.".into(), fault);
    let did = joined(done);
    match ended {
        Ended::Stopped { says, why } => {
            let tried = if done.is_empty() {
                "I wanted to".into()
            } else {
                format!("I {did}, then wanted to")
            };
            format!("{opening} {tried} {}, but {}.", sayable(says, 140), sayable(why, 160))
        }
        Ended::Through { after: None, .. } => {
            format!("{opening} I {did}, but I could not look again to check it.")
        }
        Ended::Through {
            after: Some(after),
            reloaded_tab,
        } => {
            if let Some(left) = self::faults(after).first() {
                return format!("{opening} I {did}, but {}.", sayable(text(left, "text"), 140));
            }
            let mut tabs = after["tabs"].as_array().into_iter().flatten();
            let title = reloaded_tab
                .and_then(|id| tabs.find(|tab| text(tab, "id") == id))
                .map_or("", |tab| text(tab, "title"));
            let shows = match title {
                "" => String::new(),
                title => format!(", and the tab shows {}", sayable(title, 40)),
            };
            format!("{opening} I {did}; it answers now{shows}.")
        }
    }
}

// ── YouTube and the search pages ─────────────────────────────────────────────

/// `asked`: what the fixed command holds (query, action, site).
pub fn desktop(kind: &str, asked: &Value, outcome: &Outcome) -> String {
    let Some(r) = data(&outcome.output).filter(Value::is_object) else {
        return if outcome.code() == "APPROVAL_DENIED" {
            NOT_APPROVED.into()
        } else {
            "I could not do that, sir.".into()
        };
    };
    if r["success"] != true {
        return format!("I could not do that, sir. {}", first(text(&r, "error"), 160));
    }
    // Shown in the owner's own Chrome and read apart from it: the tool says it whole.
    if r["shown"]["browser"] == "everyday"
        && let Some(spoken) = r["spoken"].as_str()
    {
        return spoken.to_owned();
    }
    let check = &r["check"];
    let good = check["status"] == "verified";
    let evidence = text(check, "evidence");
    let evidence = evidence.strip_suffix('.').unwrap_or(evidence);
    let or = |otherwise: &'static str| if evidence.is_empty() { otherwise } else { evidence }.to_owned();
    if check["status"] == "unverifiable" {
        return format!(
            "I opened it in your browser, sir, but I could not check it: {}.",
            first(evidence, 160)
        );
    }
    let query = first(text(asked, "query"), 60);
    match kind {
        "youtube_search" if r["chosen"].is_object() => {
            let title = first(text(&r["chosen"], "title"), 90);
            let by = match text(&r["chosen"], "channel") {
                "" => String::new(),
                channel => format!(" by {channel}"),
            };
            if good {
                format!("Playing \"{title}\"{by}, sir.")
            } else {
                format!("I opened \"{title}\"{by}, sir, but {evidence}.")
            }
        }
        "youtube_search" => match r["results"][0]["title"].as_str().filter(|_| good) {
            Some(title) => format!(
                "Here are the YouTube results for \"{query}\", sir. The first is \"{}\".",
                first(title, 90)
            ),
            None => format!(
                "I opened YouTube for \"{query}\", sir, but {}.",
                or("I could not read the results")
            ),
        },
        "youtube_play" if !good => format!("I tried, sir, but {evidence}."),
        "youtube_play" if asked["action"] == "pause" => "Paused, sir.".into(),
        "youtube_play" => "Playing, sir.".into(),
        _ if good => format!("Here are the {} results for \"{query}\", sir.", text(asked, "site")),
        _ => format!(
            "I opened {}, sir, but {}.",
            text(asked, "site"),
            or("could not check the page")
        ),
    }
}

/// The first three of a list of videos: a title, its address, who made it.
pub fn trending(outcome: &Outcome) -> String {
    let out = outcome.output.as_str();
    if !outcome.success || hits!(r"^\s*Error", out) {
        let why = replaced!(out, r"^\s*Error:\s*", "", "");
        return format!("I can't get trending videos right now, sir. {}", first(&why, 200));
    }
    let head = out.lines().next().unwrap_or_default();
    let items = replaced!(out, r"\n\s*\n", "g", "\u{0}");
    let items = items.split('\u{0}').filter_map(|block| {
        let lines: Vec<&str> = block.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
        let at = lines.iter().position(|line| hits!(r"^https?:\/\/", line))?;
        let title = replaced!(lines.get(at.checked_sub(1)?)?, r"^\d+\.\s*", "", "");
        let by = lines
            .get(at + 1)
            .and_then(|line| line.split(" · ").next())
            .unwrap_or("");
        let by = if by.is_empty() {
            String::new()
        } else {
            format!(" by {by}")
        };
        Some(format!("{}{by}", first(&title, 70)))
    });
    let top: Vec<String> = items
        .take(3)
        .enumerate()
        .map(|(i, item)| format!("{}. {item}", i + 1))
        .collect();
    let top = top.join("; ");
    if top.is_empty() {
        return first(head, 200).to_owned();
    }
    if !head.contains("mostPopular") {
        return format!(
            "I don't have YouTube's own chart without a YouTube API key, sir. Video search shows these recent popular \
             videos: {top}. That is search order, not a ranking; the list is in the console."
        );
    }
    let region = jarvis_base::found!(r"region (\w{2})", out).map(|hit| format!(" for {}", hit.text(1)));
    format!(
        "On YouTube's most-popular chart{} right now, sir: {top}. The full list is in the console.",
        region.unwrap_or_default()
    )
}
