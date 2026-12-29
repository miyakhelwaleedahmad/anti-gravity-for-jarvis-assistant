//! Obscura, JARVIS's research browser (`control/obscura/obscuraTools.ts`): public
//! pages, read without a window and without the owner's sign-ins. JARVIS uses 22
//! of its 38 tools. No JavaScript, no cookies; clicking and typing wait for the
//! owner's review.
//!
//! Before anything is sent: the inputs are the reviewed ones and within limits,
//! and an address is a public web address. A page that ends at home is closed. A
//! page is opened once; how it went is read from the page.

pub mod process;
pub mod tools;

use std::sync::Arc;
use std::time::Duration;

use jarvis_base::text::{first, length};
use jarvis_base::{Url, found, hits, replaced};
use jarvis_core::plan::run::OUTCOME_UNKNOWN;
use jarvis_guard::risk::Args;
use jarvis_guard::web::{is_private, problem};
use process::{Allowed, Answer, MOST, Process, Trouble, Turn, allowed};
use serde_json::{Map, Value, json};

use crate::report::whole;

const MOST_FIELDS: usize = 50;
const MOST_TEXT: usize = 50_000;
/// So many points that the largest possible picture of them still fits in one
/// answer: 4 bytes each, a third more as text, and some room for the rest.
const MOST_POINTS: f64 = ((MOST - 64 * 1024) * 3 / 16) as f64;
const TO_LOOK: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Done,
    /// It is there, although some of its parts never came.
    Loaded,
    Failed,
    Unknown,
    /// Nothing was sent.
    Refused,
}

impl How {
    pub fn word(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Loaded => "loaded",
            Self::Failed => "failed",
            Self::Unknown => "unknown",
            Self::Refused => "refused",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Said {
    pub how: How,
    /// Obscura's words, which are mostly the page's own; or why not.
    pub text: String,
    /// What JARVIS saw afterwards.
    pub evidence: Option<String>,
    pub images: Vec<String>,
    /// Pictures that were too large to keep.
    pub lost: usize,
    /// The address and the title.
    pub page: Option<(String, String)>,
}

impl Said {
    fn new(how: How, text: impl Into<String>) -> Self {
        Self {
            how,
            text: text.into(),
            evidence: None,
            images: Vec::new(),
            lost: 0,
            page: None,
        }
    }

    pub fn is_good(&self) -> bool {
        matches!(self.how, How::Done | How::Loaded)
    }
}

impl From<Trouble> for Said {
    fn from(trouble: Trouble) -> Self {
        let how = if trouble.is_unknown { How::Unknown } else { How::Failed };
        Self::new(how, trouble.why)
    }
}

/// JARVIS's own limits, on top of those of Obscura: the least, the most, the longest.
#[derive(Clone, Copy)]
struct Bounds {
    least: f64,
    most: f64,
    long: usize,
}

fn bounds(tool: &str, input: &str) -> Bounds {
    let any = Bounds {
        least: f64::NEG_INFINITY,
        most: f64::INFINITY,
        long: usize::MAX,
    };
    let from = |least, most| Bounds { least, most, ..any };
    let long = |long| Bounds { long, ..any };
    match (tool.strip_prefix("browser_").unwrap_or(tool), input) {
        ("navigate" | "tab_new", "url") => long(2_048),
        ("snapshot" | "markdown", "max_chars") => from(0.0, 20_000.0),
        ("links" | "interactive_elements", "limit") => from(1.0, 500.0),
        ("search", "limit") => from(1.0, 100.0),
        ("search", "context_chars") => from(0.0, 500.0),
        ("wait_for" | "wait_for_text", "timeout") => from(0.0, 30.0),
        ("scroll", "amount") => from(0.0, 100_000.0),
        ("screenshot", "width" | "height") => from(f64::NEG_INFINITY, 3_840.0),
        (_, "ref" | "attribute" | "tab_id") => long(100),
        (_, "selector" | "query" | "text") => long(500),
        _ => any,
    }
}

fn is_of(kind: &str, value: &Value) -> bool {
    match kind {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        "object" => value.is_object(),
        "array" => value.is_array(),
        _ => true,
    }
}

/// 1953792: "1,953,792"
fn grouped(n: f64) -> String {
    let digits = format!("{n:.0}");
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// The size of a picture: the one asked for, or Obscura's own, which is sent too.
fn size(args: &Args) -> (Value, Value) {
    let n = |name: &str, usual: u32| {
        args.get(name)
            .filter(|n| n.is_number())
            .cloned()
            .unwrap_or(json!(usual))
    };
    (n("width", 1_280), n("height", 720))
}

/// The name JARVIS has for a tool of Obscura.
fn ours(tool: &str) -> String {
    tool.replacen("browser_", "obscura_", 1)
}

/// Why these inputs are not sent.
fn input_problem(tool: &Allowed, args: &Args) -> Option<String> {
    let none = Map::new();
    let known = tool.schema["properties"].as_object().unwrap_or(&none);
    if let Some(key) = args.keys().find(|key| !known.contains_key(*key)) {
        let names: Vec<&str> = known.keys().map(String::as_str).collect();
        let names = if names.is_empty() {
            "it takes none".to_owned()
        } else {
            names.join(", ")
        };
        return Some(format!("\"{key}\" is not one of its inputs ({names})"));
    }
    for key in tool.schema["required"].as_array().into_iter().flatten() {
        let key = key.as_str().unwrap_or_default();
        if !args.contains_key(key) {
            return Some(format!("\"{key}\" is required"));
        }
    }
    for (key, value) in args {
        let about = &known[key];
        let kind = about["type"].as_str().unwrap_or_default();
        if !is_of(kind, value) {
            return Some(format!("\"{key}\" must be a {kind}"));
        }
        if let Some(choice) = about["enum"].as_array().filter(|choice| !choice.contains(value)) {
            let choice: Vec<&str> = choice.iter().filter_map(Value::as_str).collect();
            return Some(format!("\"{key}\" must be one of {}", choice.join(", ")));
        }
        let bounds = bounds(&tool.name, key);
        if let Some(n) = value.as_f64() {
            let least = about["minimum"]
                .as_f64()
                .map_or(bounds.least, |least| least.max(bounds.least));
            if n < least {
                return Some(format!("\"{key}\" must be at least {}", whole(least)));
            }
            if let Some(over) = about["exclusiveMinimum"].as_f64().filter(|over| n <= *over) {
                return Some(format!("\"{key}\" must be more than {}", whole(over)));
            }
            let most = about["maximum"]
                .as_f64()
                .map_or(bounds.most, |most| most.min(bounds.most));
            if n > most {
                return Some(format!("\"{key}\" must be at most {}", whole(most)));
            }
        }
        if value.as_str().is_some_and(|text| length(text) > bounds.long) {
            return Some(format!("\"{key}\" must be at most {} characters", bounds.long));
        }
    }
    match tool.name.as_str() {
        "browser_get_attribute" if !args.contains_key("ref") && !args.contains_key("selector") => {
            Some("give \"ref\" or \"selector\"".into())
        }
        "browser_screenshot" => {
            let (width, height) = size(args);
            let points = width.as_f64().unwrap_or_default().ceil() * height.as_f64().unwrap_or_default().ceil();
            (points > MOST_POINTS).then(|| {
                format!(
                    "{width} x {height} is {} pixels; at most {} fit in one message from Obscura (its largest PNG \
                     could pass the 10 MiB limit and close the connection)",
                    grouped(points),
                    grouped(MOST_POINTS)
                )
            })
        }
        "browser_extract" => {
            let fields = args["schema"].as_object().unwrap_or(&none);
            if fields.is_empty() || fields.len() > MOST_FIELDS {
                return Some(format!("\"schema\" must have 1 to {MOST_FIELDS} fields"));
            }
            let is_good = |rule: &Value| rule.as_str().is_some_and(|rule| (1..=500).contains(&length(rule)));
            let (name, _) = fields.iter().find(|(_, rule)| !is_good(rule))?;
            Some(format!(
                "\"schema\": field \"{}\" must be a CSS selector of at most 500 characters",
                first(name, 40)
            ))
        }
        _ => None,
    }
}

/// A place at home, also when it is written as `::ffff:10.0.0.1` or with a point behind it.
fn is_at_home(url: &str) -> bool {
    let Some(host) = Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_lowercase))
    else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']').trim_end_matches('.');
    if host.starts_with("::ffff:") {
        return true;
    }
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_owned()
    };
    is_private(&format!("http://{host}/"))
}

/// Why Obscura is not sent there.
fn address_problem(raw: &str) -> Option<String> {
    let Ok(url) = Url::parse(raw) else {
        return Some(format!("\"{}\" is not a web address.", first(raw, 80)));
    };
    if !matches!(url.scheme(), "http" | "https") {
        return Some(format!(
            "Obscura opens only http and https addresses, not {}: ones.",
            url.scheme()
        ));
    }
    if let Some(why) = problem(raw, false) {
        return Some(why);
    }
    is_at_home(raw).then(|| {
        let host = url.host_str().unwrap_or_default();
        let port = url.port().map(|port| format!(":{port}")).unwrap_or_default();
        format!("{host}{port} is a local or private network address; Obscura does not open those for JARVIS.")
    })
}

fn from(answer: Answer) -> Said {
    let text = answer.text;
    if answer.is_error {
        let text = replaced!(&text, r"^Error:\s*", "", "");
        let text = if text.is_empty() {
            "Obscura reported an error.".into()
        } else {
            text
        };
        return Said::new(How::Failed, text);
    }
    let long = length(&text);
    let mut text = if long > MOST_TEXT {
        format!(
            "{}\n[cut: {} more characters]",
            first(&text, MOST_TEXT),
            long - MOST_TEXT
        )
    } else {
        text
    };
    let all = answer.images.len();
    let images: Vec<String> = answer.images.into_iter().filter(|image| image.len() <= MOST).collect();
    let lost = all - images.len();
    if lost > 0 {
        let was = if lost == 1 { " was" } else { "s were" };
        if !text.is_empty() {
            text.push('\n');
        }
        text += &format!("[{lost} image{was} too large to keep (over {} MiB)]", MOST >> 20);
    }
    Said {
        images,
        lost,
        ..Said::new(How::Done, text)
    }
}

/// The same page, whatever its place in it and a last "/".
fn is_same(a: &str, b: &str) -> bool {
    let plain = |raw: &str| {
        let Ok(mut url) = Url::parse(raw) else {
            return raw.to_owned();
        };
        url.set_fragment(None);
        let path = url.path().trim_end_matches('/').to_owned();
        url.set_path(&path);
        url.to_string()
    };
    plain(a) == plain(b)
}

/// What the page is after something moved it. That decides how it went.
async fn moved(turn: &mut Turn<'_>, tool: &Allowed, args: &Value, asked: Option<&str>) -> Said {
    let did = asked.map_or_else(
        || ours(&tool.name).replacen("obscura_", "", 1),
        |url| format!("open {url}"),
    );
    let answer = match turn.call(&tool.name, args, None).await {
        Ok(answer) => answer,
        Err(trouble) => return trouble.into(),
    };
    let gave_up = answer.is_error && hits!(r"navigation exceeded \d+\s*ms deadline", "i", &answer.text);
    if answer.is_error && !gave_up {
        return from(answer);
    }
    let look = turn
        .call("browser_snapshot", &json!({"max_chars": 200}), Some(TO_LOOK))
        .await;
    let seen = match look {
        Ok(seen) if !seen.is_error => seen.text,
        other => {
            let why = other.map_or_else(|trouble| trouble.why, |seen| seen.text);
            let why = why.replace(&format!("{OUTCOME_UNKNOWN}: "), "");
            return Said::new(
                How::Unknown,
                format!(
                    "{OUTCOME_UNKNOWN}: Obscura was asked to {did}, but the page could not be read afterwards ({}), so \
                     JARVIS does not know whether it opened. It was not tried again.",
                    first(&why, 160)
                ),
            );
        }
    };
    let line =
        |hit: Option<jarvis_base::pattern::Hit>| hit.map(|hit| hit.text(1).trim().to_owned()).unwrap_or_default();
    let url = line(found!(r"^URL: (.*)$", "m", &seen));
    let title = line(found!(r"^Title: (.*)$", "m", &seen));
    let has_text = seen.split_once("\n\n").is_some_and(|(_, body)| !body.trim().is_empty());
    let page = Some((url.clone(), title.clone()));
    if !url.is_empty() && is_at_home(&url) {
        let _ = turn.call("browser_close", &json!({}), None).await;
        let text = format!(
            "The page ended on a local network address ({}); JARVIS closed it.",
            first(&url, 120)
        );
        return Said {
            page,
            ..Said::new(How::Failed, text)
        };
    }
    let shows = !url.is_empty() && url != "about:blank" && (has_text || !title.is_empty());
    let is_it = asked.map_or(shows, |asked| is_same(&url, asked));
    if !gave_up {
        let evidence = if is_it || asked.is_none() {
            format!("the page shows {url}")
        } else {
            format!("the site sent it on to {url}")
        };
        return Said {
            evidence: Some(evidence),
            page,
            ..from(answer)
        };
    }
    if is_it && shows {
        let evidence = format!("the page {url} loaded; some of its resources did not finish within 30 s");
        return Said {
            evidence: Some(evidence),
            page,
            ..Said::new(How::Loaded, answer.text)
        };
    }
    let shown = if url.is_empty() { "no page" } else { &url };
    let text = format!("The page did not open: Obscura gave up after 30 s, and it shows {shown}.");
    Said {
        page,
        ..Said::new(How::Failed, text)
    }
}

pub struct Obscura {
    pub process: Arc<Process>,
}

impl Obscura {
    pub fn new(process: Arc<Process>) -> Self {
        Self { process }
    }

    /// Calls one tool, by Obscura's name for it. It goes on when nobody waits for
    /// it any more, and the next call waits for its end.
    pub async fn call(&self, name: &str, args: Args) -> Said {
        const NOTHING: &str = "Nothing was sent to Obscura.";
        let Some(tool) = allowed(name) else {
            return Said::new(How::Refused, format!("\"{name}\" is not an Obscura tool JARVIS uses."));
        };
        let called = ours(name);
        if let Some(why) = input_problem(tool, &args) {
            return Said::new(How::Refused, format!("{called}: {why}. {NOTHING}"));
        }
        let url = args.get("url").and_then(Value::as_str).map(str::to_owned);
        if let Some(why) = url.as_deref().and_then(address_problem) {
            return Said::new(How::Refused, format!("{why} {NOTHING}"));
        }
        let process = Arc::clone(&self.process);
        let work = tokio::spawn(async move {
            let mut turn = match process.turn().await {
                Ok(turn) => turn,
                Err(trouble) => return trouble.into(),
            };
            let not_as_reviewed = match turn.is_as_reviewed(tool) {
                Some(true) => None,
                Some(false) => Some("changed since v0.2.9 (its inputs differ)"),
                None => Some("is not in its tool list"),
            };
            if let Some(what) = not_as_reviewed {
                let name = &tool.name;
                let why =
                    format!("{called} is not used: Obscura's {name} {what}, so JARVIS waits for a review. {NOTHING}");
                return Said::new(How::Refused, why);
            }
            let is_close = tool.name == "browser_close";
            if (tool.kind == "navigate" && !is_close) || (tool.name == "browser_tab_new" && url.is_some()) {
                return moved(&mut turn, tool, &Value::Object(args), url.as_deref()).await;
            }
            let mut args = args;
            if tool.name == "browser_screenshot" {
                let (width, height) = size(&args);
                args.insert("width".into(), width);
                args.insert("height".into(), height);
            }
            match turn.call(&tool.name, &Value::Object(args), None).await {
                Ok(answer) => from(answer),
                Err(trouble) => trouble.into(),
            }
        });
        work.await
            .unwrap_or_else(|e| Said::new(How::Unknown, format!("{OUTCOME_UNKNOWN}: {e}")))
    }
}
