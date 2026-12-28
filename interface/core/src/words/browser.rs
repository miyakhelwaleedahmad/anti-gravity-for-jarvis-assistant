//! Which browser a sentence names (`core/browserChoice.ts`).

use jarvis_base::{hits, replaced};
use serde::{Deserialize, Serialize};

use super::input::normal;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Browser {
    /// The owner's own Chrome, with their tabs and sign-ins. JARVIS opens pages there and cannot read it.
    #[default]
    Everyday,
    /// JARVIS's own Chrome, which it can read and act in.
    Jarvis,
    /// JARVIS's research browser: public pages, read without a window.
    Obscura,
}

impl Browser {
    pub fn name(self) -> &'static str {
        match self {
            Self::Everyday => "your everyday Chrome",
            Self::Jarvis => "JARVIS Chrome",
            Self::Obscura => "Obscura",
        }
    }
}

/// The browser the words name; `None` when they name none, or more than one.
pub fn named_in(text: &str) -> Option<Browser> {
    let t = replaced!(&text.to_lowercase(), "[’`]", "g", "'");
    let mut named = Vec::new();
    if hits!(r"\b(?:jarvis(?:'s)?|your)\s+(?:own\s+)?chrome\b", &t) {
        named.push(Browser::Jarvis);
    }
    if hits!(
        r"\b(?:my|everyday|normal|regular|personal)\s+(?:own\s+|everyday\s+|normal\s+|regular\s+)?chrome\b",
        &t
    ) {
        named.push(Browser::Everyday);
    }
    // Also as speech wrote it ("obscure of browser").
    if hits!(r"\bobscura\b", &t) || hits!(r"\bobscura\b", &normal(&t)) {
        named.push(Browser::Obscura);
    }
    if let [one] = named[..] { Some(one) } else { None }
}

/// "everyday", "jarvis", or a word for one of them.
pub fn from_word(word: &str) -> Option<Browser> {
    let w = replaced!(&word.to_lowercase(), "[’`]", "g", "'");
    match jarvis_base::numbers::trim(&w) {
        "everyday" | "my" | "mine" | "my chrome" | "my everyday chrome" | "everyday chrome" | "normal" | "regular"
        | "personal" | "user" => Some(Browser::Everyday),
        "jarvis" | "jarvis chrome" | "jarvis's chrome" | "jarvis's" | "your" | "your chrome" => Some(Browser::Jarvis),
        "obscura" | "obscura browser" => Some(Browser::Obscura),
        _ => None,
    }
}
