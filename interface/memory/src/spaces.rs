//! The spaces of the second brain: the first ten and those that came later, and
//! which one fits a text. The list is `data/brain/registry.json`, as before.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use jarvis_base::secrets::redact;
use jarvis_base::text::first;
use jarvis_base::{hits, pattern, replaced};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::polarity::terms;

pub const VERSION: u64 = 1;
pub const INBOX: &str = "inbox";
pub const LESSONS: &str = "lessons";
pub const LESSONS_FOLDER: &str = "04 Lessons Learned";
pub const LOG_FOLDER: &str = "07 Daily Logs";
pub const NEW_SPACES_A_DAY: usize = 2;
const MOST_NEW_SPACES: usize = 40;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Space {
    pub id: String,
    pub title: String,
    pub folder: String,
    /// What kind of memory it holds: "preference", "knowledge", "project" …
    #[serde(rename = "type")]
    pub kind: String,
    pub description: String,
    pub keywords: Vec<String>,
    /// Written only by its own part of JARVIS: the index, errors, the log.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub system: bool,
    /// "initial", "discovered" or "requested".
    pub origin: String,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_into: Option<String>,
    #[serde(flatten)]
    more: Map<String, Value>,
}

/// Title, folder, kind, what it is for, its words; `None`: a space of the system.
type First = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
);
const FIRST: [First; 10] = [
    (
        "index",
        "Index",
        "00 Index",
        "system",
        "The map of JARVIS memory.",
        None,
    ),
    (
        "active_errors",
        "Active Errors",
        "01 Active Errors",
        "error",
        "Open issues from the issue record.",
        None,
    ),
    (
        "resolved_errors",
        "Resolved Errors",
        "02 Resolved Errors",
        "error",
        "Issues resolved with verification evidence.",
        None,
    ),
    (
        "preferences",
        "Preferences",
        "03 Preferences",
        "preference",
        "Stable instructions and preferences of the owner.",
        Some("prefer preference always never like dislike want default call style favourite favorite"),
    ),
    (
        LESSONS,
        "Lessons Learned",
        LESSONS_FOLDER,
        "experience",
        "Verified lessons from previous actions.",
        Some("lesson learned avoid mistake worked works fixed because next"),
    ),
    (
        "architecture",
        "Architecture",
        "05 Architecture",
        "project",
        "How JARVIS and the owner's systems are built, and why.",
        Some("architecture design component module service pipeline decision interface database schema"),
    ),
    (
        "projects",
        "Projects and Tasks",
        "06 Projects and Tasks",
        "project",
        "Projects, goals, tasks and their status.",
        Some("project task goal deadline todo milestone plan release status deliver"),
    ),
    (
        "daily",
        "Daily Logs",
        LOG_FOLDER,
        "log",
        "What JARVIS did each day, with outcomes.",
        None,
    ),
    (
        INBOX,
        "Memory Inbox",
        "08 Memory Inbox",
        "knowledge",
        "Items without a fitting space yet.",
        Some(""),
    ),
    (
        "templates",
        "Templates",
        "09 Templates",
        "system",
        "Note templates for each space.",
        None,
    ),
];

/// How a new space is asked for.
#[derive(Clone, Debug, Default)]
pub struct NewSpace<'a> {
    pub description: Option<&'a str>,
    pub keywords: Vec<String>,
    pub kind: Option<&'a str>,
    /// JARVIS found the subject itself; otherwise the owner asked for it.
    pub discovered: bool,
    pub reason: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub at: String,
    pub kind: String,
    pub subject: String,
    pub reason: String,
}

/// `data/brain/registry.json`, the file of the old brain.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Registry {
    pub schema_version: u64,
    pub categories: Vec<Space>,
    #[serde(default)]
    pub decisions: Vec<Decision>,
    /// A word that got no space, and when.
    #[serde(default)]
    pub rejected: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initialized_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault: Option<String>,
    #[serde(flatten)]
    more: Map<String, Value>,
}

impl Registry {
    /// From the text of the file; an unknown one counts as empty. The first
    /// spaces are always there.
    pub fn read(text: &str, at: &str) -> Self {
        let read = serde_json::from_str(text).ok();
        let mut registry = read.filter(|r: &Self| r.schema_version == VERSION).unwrap_or(Self {
            schema_version: VERSION,
            ..Self::default()
        });
        for one in FIRST {
            if registry.space(one.0).is_none() {
                registry.categories.push(first_space(one, at));
            }
        }
        registry
    }

    /// # Errors
    /// The name is no good, or there are too many.
    pub fn add(&mut self, name: &str, wish: &NewSpace<'_>, at: &str) -> Result<Space, String> {
        if let Some(problem) = self.name_problem(name) {
            return Err(problem);
        }
        let added = self.categories.iter().filter(|space| space.origin != "initial");
        if added.clone().count() >= MOST_NEW_SPACES {
            return Err(format!(
                "the limit of {MOST_NEW_SPACES} added spaces is reached; organize or merge first"
            ));
        }
        let today = added.filter(|space| space.created_at.starts_with(first(at, 10)));
        if wish.discovered && today.count() >= NEW_SPACES_A_DAY {
            return Err(format!("already {NEW_SPACES_A_DAY} new spaces today"));
        }
        let numbers = self.categories.iter().map(|space| {
            let digits = space.folder.bytes().take_while(u8::is_ascii_digit).count();
            space.folder[..digits].parse::<u32>().unwrap_or(0)
        });
        let number = numbers.fold(9, u32::max) + 1;
        let small = name.to_lowercase();
        let kind = wish.kind.filter(|kind| hits!(r"^[a-z][a-z_]{2,20}$", kind));
        let mut keywords = once(wish.keywords.iter().cloned().chain(terms(name)));
        keywords.truncate(20);
        let about = format!("Knowledge about {small}.");
        let space = Space {
            id: replaced!(&small, "[^a-z0-9]+", "g", "_"),
            title: name.to_owned(),
            folder: format!("{number:02} {name}"),
            kind: kind.unwrap_or("knowledge").into(),
            description: first(wish.description.unwrap_or(&about), 200).into(),
            keywords,
            system: false,
            origin: if wish.discovered { "discovered" } else { "requested" }.into(),
            created_at: at.to_owned(),
            merged_into: None,
            more: Map::new(),
        };
        self.categories.push(space.clone());
        Ok(space)
    }

    pub fn space(&self, id: &str) -> Option<&Space> {
        self.categories.iter().find(|space| space.id == id)
    }

    pub fn spaces(&self) -> impl Iterator<Item = &Space> {
        self.categories.iter().filter(|space| space.merged_into.is_none())
    }

    pub fn decide(&mut self, at: &str, kind: &str, subject: &str, reason: &str) {
        self.decisions.push(Decision {
            at: at.to_owned(),
            kind: kind.to_owned(),
            subject: first(subject, 80).to_owned(),
            reason: first(&redact(reason), 200).to_owned(),
        });
    }

    /// The space that fits best, with its points and why.
    pub fn fits(&self, text: &str, title: &str, kind: Option<&str>) -> (Space, f64, String) {
        let words: HashSet<String> = terms(&format!("{title} {text}")).into_iter().collect();
        let mut best: Option<(&Space, f64)> = None;
        for space in self.spaces().filter(|space| !space.system && space.id != INBOX) {
            let mut points = space.keywords.iter().filter(|word| words.contains(*word)).count() as f64;
            points += 1.5 * terms(&space.title).iter().filter(|word| words.contains(*word)).count() as f64;
            if kind == Some(space.kind.as_str()) {
                points += 2.0;
            }
            if best.is_none_or(|(_, most)| points > most) {
                best = Some((space, points));
            }
        }
        match best {
            Some((space, points)) if points >= 2.0 => {
                let why = format!("matches {} (score {points})", space.title);
                (space.clone(), points, why)
            }
            best => (
                self.space(INBOX).cloned().unwrap_or_else(|| first_space(FIRST[8], "")),
                best.map_or(0.0, |(_, points)| points),
                "no space fits well enough yet".into(),
            ),
        }
    }

    /// What is wrong with the name of a new space.
    fn name_problem(&self, name: &str) -> Option<String> {
        if !hits!(r"^[A-Za-z][A-Za-z0-9 &-]{2,39}$", name) {
            return Some(format!(
                "\"{name}\" is not a clear space name (3-40 letters, digits, spaces)"
            ));
        }
        let words = set(name);
        self.spaces().find_map(|space| {
            if space.title.to_lowercase() == name.to_lowercase() {
                return Some(format!("{} already exists", space.title));
            }
            let in_title = set(&space.title);
            let shared = |word: &String| space.keywords.contains(word) || in_title.contains(word);
            words.iter().any(shared).then(|| format!("it overlaps {}", space.title))
        })
    }
}

fn first_space((id, title, folder, kind, description, words): First, at: &str) -> Space {
    Space {
        id: id.into(),
        title: title.into(),
        folder: folder.into(),
        kind: kind.into(),
        description: description.into(),
        keywords: words
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_owned)
            .collect(),
        system: words.is_none(),
        origin: "initial".into(),
        created_at: at.to_owned(),
        merged_into: None,
        more: Map::new(),
    }
}

pub fn set(text: &str) -> BTreeSet<String> {
    terms(text).into_iter().collect()
}

pub fn once(words: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    words.into_iter().filter(|word| seen.insert(word.clone())).collect()
}

pub fn with_capitals(text: &str) -> String {
    pattern!(BEGINS, r"\b[a-z]", "g");
    BEGINS.replace_with(text, |hit| hit.all().to_uppercase())
}
