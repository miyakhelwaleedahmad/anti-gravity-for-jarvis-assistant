//! Facts and the talk (`memory/memoryManager.ts`), in `memory/jarvis_memory.json`.
//! A new fact replaces what it contradicts; the old one is kept in the archive.
//! What the owner said is never replaced by what the web says, and what the
//! owner confirmed never fades.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_base::chance::{bits, in_36};
use jarvis_base::numbers::{fixed, trim};
use jarvis_base::secrets::redact;
use jarvis_base::settings::Settings;
use jarvis_base::text::{first, length};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokio::sync::{Notify, mpsc};

use crate::index::Index;
use crate::polarity::says_no;
use crate::rules::{Candidate, changes, rank};
use jarvis_base::files;

const MOST_FACTS: usize = 500;
/// Tokens of the talk that are kept, about four letters each.
const TALK: usize = 3_000;
const DAY_MS: f64 = 86_400_000.0;
/// Writing waits for a quiet moment, but not longer than this.
const LATEST: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// The owner said it, or said yes to it.
    User,
    /// JARVIS found it out.
    Agent,
    /// From the web or a document.
    External,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Line {
    pub id: String,
    pub role: String,
    pub content: String,
    pub timestamp: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// Fields this version does not know.
    #[serde(flatten)]
    more: Map<String, Value>,
}

/// The mark of a line that was made from what a tool gave back.
const FROM_TOOLS: &str = "from_tool_output";

impl Line {
    pub fn is_from_tools(&self) -> bool {
        self.tags.iter().flatten().any(|tag| tag == FROM_TOOLS)
    }
}

fn five() -> f64 {
    5.0
}

fn one() -> u64 {
    1
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fact {
    pub id: String,
    pub fact: String,
    #[serde(default)]
    pub source: String,
    pub timestamp: i64,
    /// 0 to 10. It grows with use and fades without.
    #[serde(default = "five")]
    pub importance: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_accessed: Option<i64>,
    #[serde(default)]
    pub access_count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    #[serde(default = "one")]
    pub version: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decayed_through: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmed: Option<bool>,
    // In the archive:
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(flatten)]
    more: Map<String, Value>,
}

impl Fact {
    pub fn origin(&self) -> Origin {
        self.origin.unwrap_or_else(|| origin_of(&self.source))
    }

    /// It never fades and is never pushed out.
    pub fn stays(&self) -> bool {
        self.confirmed == Some(true) || self.source == "relation"
    }

    fn may_replace(&self, older: &Self) -> bool {
        self.stays() || (!older.stays() && !(self.origin() == Origin::External && older.origin() == Origin::User))
    }

    fn may_be_told(&self) -> bool {
        self.source != "agent_failure"
    }

    fn used(&self) -> i64 {
        self.last_accessed.unwrap_or(self.timestamp)
    }

    fn is_used_now(&mut self, now: i64) {
        self.last_accessed = Some(now);
        self.access_count += 1;
        self.importance = (self.importance + 0.5).min(10.0);
    }
}

fn origin_of(source: &str) -> Origin {
    match source.to_lowercase().as_str() {
        "conversation" | "user" | "user_feedback" | "owner" => Origin::User,
        "agents" | "research" | "web" | "document" | "documents" | "news" => Origin::External,
        _ => Origin::Agent,
    }
}

/// A list of the file. What cannot be read stays in it, untouched.
#[derive(Clone, Debug)]
struct List<T> {
    known: Vec<T>,
    strange: Vec<Value>,
}

impl<T> Default for List<T> {
    fn default() -> Self {
        Self {
            known: Vec::new(),
            strange: Vec::new(),
        }
    }
}

impl<'de, T: serde::de::DeserializeOwned> Deserialize<'de> for List<T> {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let mut list = Self::default();
        for value in Option::<Vec<Value>>::deserialize(from)?.unwrap_or_default() {
            match T::deserialize(&value) {
                Ok(one) => list.known.push(one),
                Err(_) => list.strange.push(value),
            }
        }
        Ok(list)
    }
}

impl<T: Serialize> Serialize for List<T> {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq as _;
        let mut list = to.serialize_seq(Some(self.known.len() + self.strange.len()))?;
        self.known.iter().try_for_each(|one| list.serialize_element(one))?;
        self.strange.iter().try_for_each(|one| list.serialize_element(one))?;
        list.end()
    }
}

/// The file.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Data {
    short_term: List<Line>,
    long_term: List<Fact>,
    session_id: String,
    session_summary: Option<String>,
    superseded: List<Fact>,
    #[serde(flatten)]
    more: Map<String, Value>,
}

/// What the index still has to hear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    Add { id: String },
    Remove { text: String },
}

/// A fact that is no longer known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gone {
    pub id: String,
    pub fact: String,
    /// What the index did: "deleted", or why not.
    pub index: String,
}

/// What was forgotten.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Forgotten {
    Gone(Vec<Gone>),
    /// So many fit: too many to guess which were meant.
    TooMany(usize),
}

/// How a fact comes in.
#[derive(Clone, Debug)]
pub struct New<'a> {
    pub fact: &'a str,
    pub source: &'a str,
    pub importance: f64,
    /// The owner was asked about exactly this, and said yes.
    pub confirmed: bool,
}

impl<'a> New<'a> {
    pub fn said(fact: &'a str) -> Self {
        Self {
            fact,
            source: "conversation",
            importance: 5.0,
            confirmed: false,
        }
    }
}

/// Facts that were true before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Before {
    pub id: String,
    pub fact: String,
    pub from: i64,
    pub until: i64,
}

pub type Time = Arc<dyn Fn() -> i64 + Send + Sync>;

pub struct Store {
    file: PathBuf,
    data: Mutex<Data>,
    index: Arc<dyn Index>,
    now: Time,
    changed: Notify,
    quiet: Duration,
    patience: Duration,
    jobs: mpsc::UnboundedSender<Job>,
    /// Taken by whoever does them.
    todo: Mutex<Option<mpsc::UnboundedReceiver<Job>>>,
    writing: tokio::sync::Mutex<()>,
}

fn tokens(text: &str) -> usize {
    length(text).div_ceil(4)
}

impl Store {
    /// `jarvis`: the folder that holds `memory`.
    ///
    /// # Errors
    /// The file is there and cannot be read. It is not touched then: better no
    /// memory for a day than none at all.
    pub fn open(jarvis: &Path, index: Arc<dyn Index>, now: Time, settings: &Settings) -> std::io::Result<Self> {
        let file = jarvis.join("memory").join("jarvis_memory.json");
        let mut data: Data = match std::fs::read_to_string(&file) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{}: {e}", file.display()))
            })?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Data::default(),
            Err(e) => return Err(e),
        };
        files::keep_the_old(&file)?;
        let strange = data.short_term.strange.len() + data.long_term.strange.len() + data.superseded.strange.len();
        if strange > 0 {
            tracing::warn!("{strange} entries of the memory cannot be read; they are kept as they are");
        }
        if data.session_id.is_empty() {
            data.session_id = new_id(now());
        }
        let (jobs, todo) = mpsc::unbounded_channel();
        let store = Self {
            file,
            data: Mutex::new(data),
            index,
            now,
            changed: Notify::new(),
            quiet: Duration::from_millis(settings.amount("JARVIS_MEMORY_WRITE_DEBOUNCE_MS", 2_000.0) as u64),
            patience: Duration::from_millis(settings.whole("JARVIS_VECTOR_SEARCH_BUDGET_MS", 1_500, 100, 10_000)),
            jobs,
            todo: Mutex::new(Some(todo)),
            writing: tokio::sync::Mutex::default(),
        };
        store.clear_contradictions();
        Ok(store)
    }

    fn data(&self) -> MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ask_index(&self, job: Job) {
        let _ = self.jobs.send(job);
    }

    // ── The file ─────────────────────────────────────────────────────────────

    /// Writes what changed when it is quiet, and tells the index, until `stop`.
    /// At the end everything is written.
    pub async fn keep(&self, stop: &jarvis_base::stop::Stop) {
        let todo = self.todo.lock().unwrap_or_else(PoisonError::into_inner).take();
        let index = async {
            let Some(mut todo) = todo else { return };
            while let Some(job) = todo.recv().await {
                self.tell_index(job).await;
            }
        };
        let write = async {
            loop {
                self.changed.notified().await;
                let _ = tokio::time::timeout(LATEST, async {
                    while tokio::time::timeout(self.quiet, self.changed.notified()).await.is_ok() {}
                })
                .await;
                self.write().await;
            }
        };
        let _ = stop.unless(async { tokio::join!(index, write) }).await;
        self.write().await;
    }

    /// Now, whatever is written.
    pub async fn write(&self) {
        // One after the other: an older state never comes over a newer one.
        let _one = self.writing.lock().await;
        let data = self.data().clone();
        let file = self.file.clone();
        let written = tokio::task::spawn_blocking(move || {
            let text = serde_json::to_string_pretty(&data)?;
            files::replace(&file, &text)
        });
        match written.await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                tracing::error!("the memory cannot be written: {e}");
                self.changed.notify_one();
            }
            Err(_) => tracing::error!("the memory was not written"),
        }
    }

    async fn tell_index(&self, job: Job) {
        match job {
            Job::Remove { text } => {
                let done = self.index.remove(&text).await;
                tracing::info!("the index: \"{}\" {done}", first(&text, 60));
            }
            Job::Add { id } => {
                let find = |data: &Data| data.long_term.known.iter().find(|f| f.id == id).map(|f| f.fact.clone());
                let Some(fact) = find(&self.data()) else { return };
                if self.is_known_already(&fact, &id).await {
                    return;
                }
                if let Err(why) = self.index.add(&fact, &id).await {
                    tracing::debug!("not in the index: {why}");
                }
            }
        }
    }

    /// The same said in other words: the older one counts more, and the new one goes.
    async fn is_known_already(&self, fact: &str, id: &str) -> bool {
        let near = tokio::time::timeout(self.patience, self.index.near(fact, 1)).await;
        let Some(near) = near.unwrap_or_default().into_iter().next() else {
            return false;
        };
        if near.score <= 0.95 || near.text == fact || says_no(&near.text) != says_no(fact) {
            return false;
        }
        let mut data = self.data();
        let facts = &mut data.long_term.known;
        let Some(new) = facts.iter().position(|f| f.id == id) else {
            return false;
        };
        let confirmed = facts[new].confirmed == Some(true);
        let Some(old) = facts.iter_mut().find(|f| f.fact == near.text) else {
            return false;
        };
        old.importance = (old.importance + 1.0).min(10.0);
        old.last_accessed = Some((self.now)());
        old.access_count += 1;
        old.confidence = Some((old.confidence.unwrap_or(0.8) + 0.05).min(1.0));
        if confirmed {
            old.confirmed = Some(true);
            old.origin = Some(Origin::User);
        }
        facts.remove(new);
        drop(data);
        self.changed.notify_one();
        true
    }

    // ── The talk ─────────────────────────────────────────────────────────────

    pub fn session(&self) -> String {
        self.data().session_id.clone()
    }

    /// Without keys, whoever wrote them.
    pub fn say(&self, role: &str, text: &str, from_tools: bool) {
        let now = (self.now)();
        let mut data = self.data();
        data.short_term.known.push(Line {
            id: new_id(now),
            role: role.to_owned(),
            content: redact(text),
            timestamp: now,
            tags: from_tools.then(|| vec![FROM_TOOLS.to_owned()]),
            more: Map::new(),
        });
        let lines = &mut data.short_term.known;
        if lines.iter().map(|line| tokens(&line.content)).sum::<usize>() > TALK {
            let old: Vec<Line> = lines.drain(..lines.len() / 2).collect();
            let old: Vec<String> = old.iter().map(|m| format!("[{}] {}", m.role, m.content)).collect();
            let short = format!("Summarized older context: {}...", first(&old.join("\n"), 500));
            data.session_summary = Some(match data.session_summary.take() {
                Some(before) if !before.is_empty() => format!("{before}\n{short}"),
                _ => short,
            });
        }
        drop(data);
        self.changed.notify_one();
    }

    /// The last lines, the newest at the end.
    pub fn lines(&self, most: usize) -> Vec<Line> {
        let data = self.data();
        let lines = &data.short_term.known;
        lines[lines.len().saturating_sub(most)..].to_vec()
    }

    pub fn summary(&self) -> Option<String> {
        self.data().session_summary.clone()
    }

    pub fn forget_the_talk(&self) {
        self.data().short_term.known.clear();
        self.changed.notify_one();
    }

    // ── Facts ────────────────────────────────────────────────────────────────

    /// # Errors
    /// There is nothing to remember in it.
    pub fn remember(&self, new: &New<'_>) -> Result<(), String> {
        let now = (self.now)();
        let text = redact(trim(new.fact));
        if text.is_empty() {
            return Err("[Memory] rememberFact requires a non-empty fact.".into());
        }
        let fact = Fact {
            id: new_id(now),
            source: new.source.to_owned(),
            timestamp: now,
            importance: new.importance,
            last_accessed: Some(now),
            access_count: 0,
            confidence: Some(0.8),
            version: 1,
            decayed_through: None,
            origin: Some(if new.confirmed {
                Origin::User
            } else {
                origin_of(new.source)
            }),
            confirmed: new.confirmed.then_some(true),
            superseded_at: None,
            superseded_by: None,
            reason: None,
            more: Map::new(),
            fact: text,
        };
        let id = fact.id.clone();
        let mut data = self.data();
        // What the owner says now is never refused, only what others found.
        let is_theirs = fact.origin() != Origin::User;
        let says_otherwise =
            |old: &&Fact| is_theirs && !fact.may_replace(old) && changes(&fact.fact, &old.fact).is_some();
        if let Some(old) = data.long_term.known.iter().find(says_otherwise) {
            // The old brain kept both, and told both.
            return Err(format!("[Memory] not kept: the owner's own word is \"{}\".", old.fact));
        }
        let older = std::mem::take(&mut data.long_term.known);
        for old in older {
            match changes(&fact.fact, &old.fact).filter(|_| fact.may_replace(&old)) {
                Some(reason) => {
                    self.ask_index(Job::Remove { text: old.fact.clone() });
                    archive(&mut data, old, &fact.id, reason, now);
                }
                None => data.long_term.known.push(old),
            }
        }
        data.long_term.known.push(fact);
        let facts = &mut data.long_term.known;
        if facts.len() > MOST_FACTS {
            facts.sort_by(|a, b| (b.stays().cmp(&a.stays())).then(b.importance.total_cmp(&a.importance)));
            let room = MOST_FACTS.max(facts.iter().filter(|f| f.stays()).count());
            for out in facts.drain(room..) {
                self.ask_index(Job::Remove { text: out.fact });
            }
        }
        drop(data);
        self.ask_index(Job::Add { id });
        self.changed.notify_one();
        Ok(())
    }

    /// An old file may hold both sides of a contradiction: the newer one stays.
    fn clear_contradictions(&self) {
        let now = (self.now)();
        let mut data = self.data();
        let mut newest: Vec<Fact> = data.long_term.known.clone();
        newest.sort_by_key(|f| std::cmp::Reverse(f.timestamp));
        let mut kept: Vec<Fact> = Vec::new();
        let mut gone = Vec::new();
        for fact in newest {
            let newer = kept.iter().find_map(|k| {
                Some((
                    k.id.clone(),
                    changes(&k.fact, &fact.fact).filter(|_| k.may_replace(&fact))?,
                ))
            });
            match newer {
                Some((by, why)) => gone.push((fact, by, format!("{why} (found at start)"))),
                None => kept.push(fact),
            }
        }
        for (fact, by, why) in gone {
            data.long_term.known.retain(|f| f.id != fact.id);
            archive(&mut data, fact, &by, why, now);
            self.changed.notify_one();
        }
    }

    /// The facts that answer a question, the best first. Being asked for makes
    /// a fact stronger.
    pub async fn search(&self, question: &str, most: usize) -> Vec<(Fact, f64)> {
        if self.data().long_term.known.is_empty() {
            return Vec::new();
        }
        let near = tokio::time::timeout(self.patience, self.index.near(question, most)).await;
        let near = near.unwrap_or_default();
        let now = (self.now)();
        let mut data = self.data();
        let facts = &mut data.long_term.known;
        // By its number, or else by its words.
        let mut nearness: Vec<(String, f64)> = Vec::new();
        for near in &near {
            let by_id = near.id.as_ref().and_then(|id| facts.iter().find(|f| f.id == *id));
            if let Some(fact) = by_id.or_else(|| facts.iter().find(|f| f.fact == near.text)) {
                nearness.retain(|(id, _)| *id != fact.id);
                nearness.push((fact.id.clone(), near.score));
            }
        }
        let candidates = facts.iter().filter(|f| f.may_be_told()).map(|f| Candidate {
            fact: f,
            text: &f.fact,
            near: nearness
                .iter()
                .find(|(id, _)| *id == f.id)
                .map_or(0.0, |(_, score)| *score),
            importance: f.importance,
            used: f.used(),
            from_owner: f.origin() == Origin::User,
        });
        let ranked = rank(question, candidates.collect(), now);
        let best: Vec<(String, f64)> = ranked
            .into_iter()
            .take(most)
            .map(|(f, score)| (f.id.clone(), score))
            .collect();
        let mut found = Vec::new();
        for (id, score) in best {
            if let Some(fact) = facts.iter_mut().find(|f| f.id == id) {
                fact.is_used_now(now);
                found.push((fact.clone(), score));
            }
        }
        drop(data);
        if !found.is_empty() {
            self.changed.notify_one();
        }
        found
    }

    /// What was true before and fits the question, the latest first.
    pub fn before(&self, question: &str, most: usize) -> Vec<Before> {
        let now = (self.now)();
        let data = self.data();
        let candidates = data
            .superseded
            .known
            .iter()
            .filter(|f| f.may_be_told())
            .map(|f| Candidate {
                fact: f,
                text: &f.fact,
                near: 0.0,
                importance: f.importance,
                used: f.used(),
                from_owner: f.origin() == Origin::User,
            });
        let ranked = rank(question, candidates.collect(), now);
        let mut before: Vec<Before> = ranked
            .into_iter()
            .take(most)
            .map(|(f, _)| Before {
                id: f.id.clone(),
                fact: f.fact.clone(),
                from: f.timestamp,
                until: f.superseded_at.unwrap_or(f.timestamp),
            })
            .collect();
        before.sort_by_key(|b| std::cmp::Reverse(b.until));
        before
    }

    /// What a model gets about a question, with where each fact is from.
    pub async fn for_planning(&self, question: &str, most: usize) -> String {
        let found = self.search(question, most).await;
        if found.is_empty() {
            return String::new();
        }
        let lines = found.iter().map(|(fact, _)| {
            let from = match fact.origin() {
                Origin::User => "from you",
                Origin::Agent => "inferred by JARVIS",
                Origin::External => "from research, unverified",
            };
            format!(
                "• [imp:{}, used:{}x, {from}] {}",
                fixed(fact.importance, 1),
                fact.access_count,
                fact.fact
            )
        });
        let lines = lines.collect::<Vec<_>>().join("\n");
        format!("[MEMORY CONTEXT — {} relevant fact(s) retrieved]\n{lines}", found.len())
    }

    /// Facts nobody asked for lose a tenth of a point a day, and go below 1.
    /// How many faded, and how many went.
    pub fn fade(&self) -> (usize, usize) {
        let now = (self.now)();
        let mut data = self.data();
        let (mut faded, mut gone) = (0, Vec::new());
        data.long_term.known.retain_mut(|fact| {
            let seen = fact.used();
            if fact.stays() || ((now - seen) as f64) < DAY_MS {
                return true;
            }
            let from = fact.decayed_through.map_or(seen as f64, |at| at.max(seen as f64));
            let days = ((now as f64 - from) / DAY_MS).max(0.0);
            fact.importance = (fact.importance - 0.1 * days).max(0.0);
            fact.decayed_through = Some(now as f64);
            faded += 1;
            if fact.importance < 1.0 {
                gone.push(fact.fact.clone());
                return false;
            }
            true
        });
        drop(data);
        let removed = gone.len();
        for text in gone {
            self.ask_index(Job::Remove { text });
        }
        if faded > 0 {
            self.changed.notify_one();
        }
        (faded, removed)
    }

    /// Every fact that holds this text, or has this number, also in the archive.
    pub async fn forget(&self, id: Option<&str>, text: &str, most: usize) -> Forgotten {
        let needle = trim(text).to_lowercase();
        let is_meant = |fact: &Fact| {
            id == Some(fact.id.as_str()) || (length(&needle) >= 3 && fact.fact.to_lowercase().contains(&needle))
        };
        let gone = {
            let mut data = self.data();
            let count = data
                .long_term
                .known
                .iter()
                .chain(&data.superseded.known)
                .filter(|f| is_meant(f))
                .count();
            if count > most {
                return Forgotten::TooMany(count);
            }
            let mut gone: Vec<Fact> = data.long_term.known.extract_if(.., |f| is_meant(f)).collect();
            gone.extend(data.superseded.known.extract_if(.., |f| is_meant(f)));
            gone
        };
        // Forgetting is written at once.
        self.write().await;
        let mut told = Vec::new();
        for fact in gone {
            let index = self.index.remove(&fact.fact).await;
            told.push(Gone {
                id: fact.id,
                fact: fact.fact,
                index,
            });
        }
        Forgotten::Gone(told)
    }

    /// The owner liked (1) or did not like (-1) what these facts led to.
    pub fn judge(&self, ids: &[String], impact: f64) {
        let mut data = self.data();
        for fact in data.long_term.known.iter_mut().filter(|f| ids.contains(&f.id)) {
            let impact = impact * (1.0 - fact.importance / 10.0);
            fact.importance = (fact.importance + impact).clamp(0.0, 10.0);
        }
        drop(data);
        self.changed.notify_one();
    }

    /// The most important ones.
    pub fn facts(&self, most: usize) -> Vec<Fact> {
        let mut facts = self.data().long_term.known.clone();
        facts.sort_by(|a, b| b.importance.total_cmp(&a.importance));
        facts.truncate(most);
        facts
    }

    /// As they are in the file.
    pub fn all(&self) -> (Vec<Fact>, Vec<Fact>) {
        let data = self.data();
        (data.long_term.known.clone(), data.superseded.known.clone())
    }

    pub fn in_short(&self) -> String {
        let facts = self.facts(10);
        if facts.is_empty() {
            return "No long-term facts stored yet.".into();
        }
        let facts: Vec<String> = facts.iter().map(|f| format!("- {}", f.fact)).collect();
        format!("What I remember about you:\n{}", facts.join("\n"))
    }
}

fn archive(data: &mut Data, old: Fact, by: &str, reason: String, now: i64) {
    if data.superseded.known.iter().any(|f| f.id == old.id) {
        return;
    }
    data.superseded.known.push(Fact {
        superseded_at: Some(now),
        superseded_by: Some(by.to_owned()),
        reason: Some(reason),
        ..old
    });
}

fn new_id(now: i64) -> String {
    let chance = in_36(bits() >> 28);
    format!("{now}-{}", first(&chance, 7))
}
