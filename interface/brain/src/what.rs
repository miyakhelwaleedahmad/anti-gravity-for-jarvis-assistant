//! `jarvis-brain what <sentence>`: what the brain would make of a sentence. It
//! does nothing with it, and asks no model.

use std::fmt::Write as _;

use jarvis_core::words::browser::Browser;
use jarvis_core::words::delegation::Clock;
use jarvis_core::words::offline::{Offline, offline};
use jarvis_core::words::route::{Myself, route};
use jarvis_core::words::tools::{Around, offered};
use jarvis_tools::about::{About, catalogue};

/// Replies about JARVIS itself need a JARVIS that runs.
struct NotRunning;

impl Myself for NotRunning {
    fn how_i_am(&self) -> String {
        "(how it is, when it runs)".into()
    }
    fn what_i_can_do(&self, _: bool) -> String {
        "(what it can do, when it runs)".into()
    }
    fn my_tools(&self) -> String {
        "(its tools, when it runs)".into()
    }
}

pub fn what(sentence: &str) -> String {
    let zone = jiff::tz::TimeZone::system();
    let clock = Clock {
        now_ms: i64::try_from(jarvis_base::time::now_ms()).unwrap_or_default(),
        zone: zone.iana_name().unwrap_or("UTC").to_owned(),
    };
    if let Some(route) = route(sentence, false, &clock, &NotRunning) {
        let mut text = format!("A fixed command, done without a model: {}", route.kind);
        if let Some(target) = &route.target {
            let _ = write!(text, " ({target})");
        }
        if !route.reply.is_empty() {
            let _ = write!(text, "\nIt would say: {}", route.reply);
        }
        return text;
    }
    let known = catalogue().unwrap_or_default();
    let around = Around {
        has: &|tool| known.iter().any(|about: &About| about.name == tool),
        face_known: false,
        task_browser: None,
        default_browser: Browser::default(),
        last_said: None,
    };
    let tools = offered(sentence, &around);
    let tools = if tools.is_empty() {
        "none, it would only talk".to_owned()
    } else {
        tools.join(", ")
    };
    let alone = match offline(sentence, false) {
        Some(Offline::Use(step)) => format!("it would use {} by itself", step.tool),
        Some(_) => "it knows the answer by itself".into(),
        None => "it would say that it cannot think now".into(),
    };
    format!("A model would think about this.\nTools it would be offered: {tools}\nIf no model answers: {alone}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sentence_is_explained_and_nothing_is_done() {
        let opened = what("open notepad");
        assert!(opened.contains("open_app (notepad)") && opened.contains("Opening notepad, sir."));
        let asked = what("what is my blood group");
        assert!(asked.contains("search_memory") && asked.contains("by itself"));
        assert!(what("tell me a story").contains("it would only talk"));
    }
}
