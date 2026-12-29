//! The owner's likes and dislikes in stories, poems and jokes, each a note in
//! the vault (`memory/memoryIntelligence.ts`). What a sentence says is found by
//! `jarvis_core::words::liking`; here it is kept, changed, told and forgotten. A
//! note the owner wrote counts like the others and is never changed.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use jarvis_base::text::{first, length};
use jarvis_base::time::iso;
use jarvis_base::untrusted::untrusted;
use jarvis_core::words::liking::{Asks, GENERAL, Liking, Stance, detect, plural};
use serde::Serialize;

use crate::notes::Notes;
use crate::store::Time;
use crate::vault::{Head, Note, ROOT, number_of, safe_name, title};

const DOMAIN: &str = "creative";
const SPACE: &str = "preferences";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Changed {
    pub path: String,
    pub status: &'static str,
}

/// What JARVIS says about it, and what it did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Learned {
    /// "saved", "unchanged", "superseded", "forgotten", "recalled", "asked",
    /// "ignored", "unavailable" or "failed".
    pub status: &'static str,
    pub message: String,
    /// Every note was read back and says what it should.
    pub verified: bool,
    pub notes: Vec<Changed>,
}

impl Learned {
    fn only(status: &'static str, message: impl Into<String>, verified: bool) -> Self {
        Self {
            status,
            message: message.into(),
            verified,
            notes: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub likes: Vec<String>,
    pub dislikes: Vec<String>,
    /// One note says yes and one says no.
    pub unclear: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Looked {
    pub checked: usize,
    pub duplicates: usize,
    pub conflicts: Vec<String>,
}

pub struct Likings {
    notes: Arc<Notes>,
    now: Time,
}

/// A topic without capitals and without the "s" at the end of longer words.
fn key(topic: &str) -> String {
    let words = topic.to_lowercase();
    let words = words.split_whitespace().map(|word| {
        if length(word) > 4 {
            word.strip_suffix('s').unwrap_or(word)
        } else {
            word
        }
    });
    words.collect::<Vec<_>>().join(" ")
}

fn stance(note: &Note) -> Option<Stance> {
    match note.head.text("stance").as_str() {
        "like" => Some(Stance::Like),
        "dislike" => Some(Stance::Dislike),
        _ => None,
    }
}

fn is_about(note: &Note, subject: &str) -> bool {
    note.head.text("subject") == subject
}

fn topic(note: &Note) -> String {
    key(&note.head.text("topic"))
}

fn joined(list: &[String]) -> String {
    match list {
        [] => String::new(),
        [one] => one.clone(),
        [begin @ .., last] => format!("{} and {last}", begin.join(", ")),
    }
}

/// A new line of the history stands before the links.
fn with_line(body: &str, line: &str) -> String {
    let body = body.trim_end();
    match body.find("\n## Related") {
        Some(at) => format!("{}\n{line}\n{}\n", body[..at].trim_end(), &body[at..]),
        None => format!("{body}\n{line}\n"),
    }
}

fn capital(text: &str) -> String {
    let mut signs = text.chars();
    signs
        .next()
        .map(|c| c.to_uppercase().chain(signs).collect())
        .unwrap_or_default()
}

/// In the order in which they came, those with the same key together.
fn groups(notes: &[Note], key: impl Fn(&Note) -> String) -> Vec<(String, Vec<&Note>)> {
    let mut groups: Vec<(String, Vec<&Note>)> = Vec::new();
    for note in notes {
        let key = key(note);
        match groups.iter_mut().find(|(known, _)| *known == key) {
            Some((_, group)) => group.push(note),
            None => groups.push((key, vec![note])),
        }
    }
    groups
}

/// A note as it should be now, to be read back.
struct Expected {
    path: String,
    status: &'static str,
    fields: Vec<(&'static str, String)>,
}

impl Expected {
    fn now(path: String, status: &'static str) -> Self {
        Self {
            path,
            status,
            fields: Vec::new(),
        }
    }

    fn with(mut self, name: &'static str, value: &str) -> Self {
        self.fields.push((name, value.to_owned()));
        self
    }
}

impl Likings {
    pub fn new(notes: Arc<Notes>, now: Time) -> Self {
        Self { notes, now }
    }

    fn at(&self) -> String {
        iso(u64::try_from((self.now)()).unwrap_or_default())
    }

    fn folder(&self) -> Option<String> {
        self.notes.space(SPACE).map(|space| space.folder)
    }

    /// Read anew each time, so that what the owner changes by hand counts at once.
    fn all(&self, vault: &Path) -> Vec<Note> {
        let Some(folder) = self.folder() else {
            return Vec::new();
        };
        let paths = self.notes.vault.list(vault, &format!("{ROOT}/{folder}"));
        let notes = paths.iter().filter_map(|path| self.notes.vault.any(vault, path));
        let is_liking = |note: &Note| {
            note.head.is("memory_domain", DOMAIN)
                && note.head.is("type", "preference")
                && note.head.get("subject").is_some()
                && stance(note).is_some()
        };
        notes.filter(is_liking).collect()
    }

    fn active(&self, vault: &Path) -> Vec<Note> {
        let notes = self.all(vault).into_iter();
        notes.filter(|note| note.head.is("status", "active")).collect()
    }

    /// `false`: it is the owner's own note, and stays as it is.
    fn rewrite(&self, vault: &Path, note: &Note, head: Head, body: &str) -> Result<bool, String> {
        if note.ours {
            self.notes
                .write_again(vault, note, head.with("updated", self.at()), body)?;
        }
        Ok(note.ours)
    }

    /// Links to a note that no longer counts go to the one in its place, or away.
    fn relink(&self, vault: &Path, old: &str, new: Option<&str>) -> Result<(), String> {
        let (from, line) = (format!("[[{old}]]"), format!("- [[{old}]]"));
        for note in self.all(vault) {
            let Some(at) = note
                .body
                .find("\n## Related")
                .filter(|_| note.ours && note.title() != old)
            else {
                continue;
            };
            let (begin, links) = note.body.split_at(at);
            if !links.contains(&from) {
                continue;
            }
            let new = new.filter(|new| note.title() != *new && !links.contains(&format!("[[{new}]]")));
            let links: Vec<String> = links
                .split('\n')
                .filter_map(|l| match new {
                    _ if l.trim() != line => Some(l.to_owned()),
                    Some(new) => Some(format!("- [[{new}]]")),
                    None => None,
                })
                .collect();
            let links = links.join("\n");
            let links = if links.contains("\n- [[") {
                links.trim_end_matches('\n')
            } else {
                ""
            };
            self.rewrite(vault, &note, note.head.clone(), &format!("{begin}{links}\n"))?;
        }
        Ok(())
    }

    fn are_so(&self, vault: &Path, expected: &[Expected]) -> bool {
        expected.iter().all(|e| {
            self.notes.vault.any(vault, &e.path).is_some_and(|note| {
                note.head.text("status") == e.status
                    && e.fields.iter().all(|(name, value)| note.head.text(name) == *value)
            })
        })
    }

    /// Does what one sentence of the owner asks for. `explicit`: the owner said
    /// "remember", so there is nothing to ask about.
    ///
    /// # Errors
    /// The vault refuses it.
    pub fn learn(&self, text: &str, explicit: bool) -> Result<Learned, String> {
        match detect(text) {
            Asks::Nothing { .. } => {
                let nothing = "I did not find anything to remember in that, sir.";
                Ok(Learned::only("ignored", nothing, false))
            }
            Asks::Ask { question } => Ok(Learned::only("asked", question, false)),
            Asks::Recall { subject, .. } => Ok(self.recall(subject)),
            Asks::Forget { subject, topic, .. } => self.forget(subject, topic.as_deref()),
            Asks::Save { mut candidates } => {
                if explicit {
                    for one in &mut candidates {
                        (one.explicit, one.confidence) = (true, 1.0);
                    }
                }
                self.save(&candidates)
            }
        }
    }

    fn save(&self, likings: &[Liking]) -> Result<Learned, String> {
        let vault = match self.notes.vault.open() {
            Ok(vault) => vault,
            Err(away) => return Ok(cannot(&away.why)),
        };
        let mut written: Vec<Expected> = Vec::new();
        let mut said: Vec<String> = Vec::new();
        let (mut new, mut superseded) = (false, false);
        for liking in likings {
            let Some(folder) = self.folder() else {
                let none = format!("I have no {SPACE} space in my notes, sir.");
                return Ok(Learned::only("failed", none, false));
            };
            let (at, word, phrase) = (self.at(), liking.stance.word(), &liking.phrase);
            let active = self.active(&vault);
            let is_same = |note: &&Note| is_about(note, liking.subject) && topic(note) == key(&liking.topic);
            let (agree, against): (Vec<&Note>, Vec<&Note>) = active
                .iter()
                .filter(is_same)
                .partition(|note| stance(note) == Some(liking.stance));
            let mut about;
            let current = if let Some(known) = agree.iter().find(|note| note.ours) {
                let line = format!("- {at}: said again: \"{}\"", first(&liking.words, 200));
                self.rewrite(&vault, known, known.head.clone(), &with_line(&known.body, &line))?;
                written.push(Expected::now(known.path.clone(), "active").with("stance", word));
                about = format!("I already had that you {word} {phrase}");
                known.title().to_owned()
            } else {
                let name = if liking.stance == Stance::Like {
                    "Likes"
                } else {
                    "Dislikes"
                };
                let name = safe_name(&format!("{name} {phrase}"), 70)?;
                let path = self.notes.free(&vault, &format!("{folder}/{name}.md"))?;
                let name = title(&path).to_owned();
                let related = active
                    .iter()
                    .filter(|note| !against.iter().any(|o| o.path == note.path));
                let related: Vec<String> = related
                    .take(8)
                    .map(|note| format!("- [[{}]]\n", note.title()))
                    .collect();
                let mut body = format!(
                    "# {name}\n\nThe owner {word}s {phrase}.\n\n**Owner's words:** \"{}\"\n\n**Applies to:** {} · \
                     **Confidence:** {}\n\n## History\n\n- {at}: saved{}\n",
                    first(&liking.words, 300),
                    plural(liking.subject),
                    liking.confidence,
                    if liking.explicit { " (asked to remember)" } else { "" },
                );
                for old in &against {
                    body.push_str(&format!("- {at}: supersedes [[{}]]\n", old.title()));
                }
                if !related.is_empty() {
                    body.push_str(&format!("\n## Related\n\n{}", related.concat()));
                }
                let mut head = Head::new([
                    ("jarvis_kind", "memory".into()),
                    ("category", SPACE.into()),
                    ("type", "preference".into()),
                    ("memory_domain", DOMAIN.into()),
                    ("subject", liking.subject.into()),
                    ("stance", word.into()),
                    ("topic", liking.topic.as_str().into()),
                    ("phrase", phrase.as_str().into()),
                    ("status", "active".into()),
                    ("confidence", liking.confidence.into()),
                    ("source", "owner".into()),
                    ("created", at.as_str().into()),
                ]);
                if let Some(old) = against.first() {
                    head.set("supersedes", old.title());
                }
                let id = format!("{DOMAIN}|{}|{}|{word}|{at}", liking.subject, key(&liking.topic));
                self.notes
                    .vault
                    .write(&vault, &path, &number_of("pref", &id), &head, &body)?;
                let expected = Expected::now(format!("{ROOT}/{path}"), "active");
                written.push(expected.with("stance", word).with("topic", &liking.topic));
                new = true;
                let now = if against.is_empty() { "" } else { "now " };
                about = format!("you {now}{word} {phrase}");
                name
            };
            let mut owners = Vec::new();
            for old in &against {
                let head = old
                    .head
                    .clone()
                    .with("status", "superseded")
                    .with("superseded_by", current.as_str());
                let words = first(&liking.words, 200);
                let line = format!("- {at}: superseded by [[{current}]]: the owner said \"{words}\"");
                if !self.rewrite(&vault, old, head, &with_line(&old.body, &line))? {
                    owners.push(format!("\"{}\"", old.title()));
                    continue;
                }
                written.push(Expected::now(old.path.clone(), "superseded"));
                self.relink(&vault, old.title(), Some(&current))?;
                superseded = true;
            }
            if against.len() > owners.len() {
                let before = if liking.stance == Stance::Like {
                    "disliked"
                } else {
                    "liked"
                };
                about.push_str(&format!("; I retired the earlier note that you {before} them"));
            }
            if !owners.is_empty() {
                let owners = joined(&owners);
                about.push_str(&format!(
                    "; your own note {owners} says otherwise, and I left it unchanged"
                ));
            }
            said.push(about);
        }
        self.notes.begin();
        let verified = self.are_so(&vault, &written);
        let notes = written.into_iter().map(|e| Changed {
            path: e.path,
            status: e.status,
        });
        let notes = notes.collect();
        let said = said.join(". ");
        let (status, message) = if !verified {
            let unsure = "I wrote to my notes, sir, but could not confirm the result, so I cannot say it was saved.";
            ("failed", unsure.to_owned())
        } else if superseded || new {
            let space = self
                .notes
                .space(SPACE)
                .map_or("Preferences".into(), |space| space.title);
            let status = if superseded { "superseded" } else { "saved" };
            (status, format!("Noted, sir: {said}. Saved in {space}."))
        } else {
            ("unchanged", format!("{}, sir.", capital(&said)))
        };
        Ok(Learned {
            status,
            message,
            verified,
            notes,
        })
    }

    /// What counts for a subject, with what counts for all of them. What is said
    /// about the subject itself is stronger.
    pub fn view(&self, subject: &str) -> View {
        let Ok(vault) = self.notes.vault.open() else {
            return View::default();
        };
        let mut notes = self.active(&vault);
        notes.retain(|note| subject == GENERAL || is_about(note, subject) || is_about(note, GENERAL));
        let mut view = View::default();
        for (_, group) in groups(&notes, topic) {
            let own: Vec<&Note> = group.iter().copied().filter(|note| !is_about(note, GENERAL)).collect();
            let group = if own.is_empty() { group } else { own };
            let Some(first) = group.first() else { continue };
            let phrase = ["phrase", "topic"].into_iter().find_map(|name| first.head.get(name));
            let phrase = phrase.map_or_else(|| first.title().to_owned(), ToString::to_string);
            let like = group.iter().any(|note| stance(note) == Some(Stance::Like));
            let dislike = group.iter().any(|note| stance(note) == Some(Stance::Dislike));
            let list = match (like, dislike) {
                (true, true) => &mut view.unclear,
                (true, false) => &mut view.likes,
                _ => &mut view.dislikes,
            };
            if !list.contains(&phrase) {
                list.push(phrase);
            }
        }
        view
    }

    pub fn recall(&self, subject: &str) -> Learned {
        if let Err(away) = self.notes.vault.open() {
            let why = format!("My notes are not reachable, sir: {}.", away.why);
            return Learned::only("unavailable", why, false);
        }
        let (view, what) = (self.view(subject), plural(subject));
        if view == View::default() {
            let none = format!("You have no saved preferences for {what} yet, sir.");
            return Learned::only("recalled", none, true);
        }
        let mut parts = Vec::new();
        if !view.likes.is_empty() {
            parts.push(format!("you like {}", joined(&view.likes)));
        }
        if !view.dislikes.is_empty() {
            parts.push(format!("you dislike {}", joined(&view.dislikes)));
        }
        let parts = if parts.is_empty() {
            "nothing settled".into()
        } else {
            parts.join("; ")
        };
        let unclear = if view.unclear.is_empty() {
            String::new()
        } else {
            let about = joined(&view.unclear);
            format!(" Your notes disagree about {about}: one says you like it and one says you don't. Which is right?")
        };
        Learned::only("recalled", format!("For {what}, sir: {parts}.{unclear}"), true)
    }

    /// Marks them as forgotten; the notes stay in the vault.
    ///
    /// # Errors
    /// The vault refuses it.
    pub fn forget(&self, subject: &str, about: Option<&str>) -> Result<Learned, String> {
        let vault = match self.notes.vault.open() {
            Ok(vault) => vault,
            Err(away) => return Ok(cannot(&away.why)),
        };
        let what = plural(subject);
        let about = about.filter(|about| !about.is_empty());
        let mut notes = self.active(&vault);
        notes.retain(|note| {
            (subject == GENERAL || is_about(note, subject) || is_about(note, GENERAL))
                && about.is_none_or(|about| topic(note) == key(about))
        });
        if notes.is_empty() {
            let about = about
                .map(|about| format!("preference about {about} in "))
                .unwrap_or_default();
            let none = format!("I had no {about}{what} to forget, sir.");
            return Ok(Learned::only("unchanged", none, true));
        }
        let at = self.at();
        let (mut written, mut owners) = (Vec::new(), Vec::new());
        for note in &notes {
            let head = note
                .head
                .clone()
                .with("status", "forgotten")
                .with("forgotten_at", at.as_str());
            let line = format!("- {at}: forgotten at the owner's request");
            if !self.rewrite(&vault, note, head, &with_line(&note.body, &line))? {
                owners.push(format!("\"{}\"", note.title()));
                continue;
            }
            written.push(Expected::now(note.path.clone(), "forgotten"));
            self.relink(&vault, note.title(), None)?;
        }
        self.notes.begin();
        let verified = self.are_so(&vault, &written);
        let n = written.len();
        let notes = written.into_iter().map(|e| Changed {
            path: e.path,
            status: e.status,
        });
        let notes = notes.collect();
        if !verified {
            return Ok(Learned {
                notes,
                ..Learned::only(
                    "failed",
                    "I changed my notes, sir, but could not confirm the result.",
                    false,
                )
            });
        }
        let one = n == 1;
        let s = if one { "" } else { "s" };
        let them = if one { "it" } else { "them" };
        let which = match about {
            Some(about) => format!("preference{s} about {about}"),
            None => format!("{what} preference{s}"),
        };
        let owners = if owners.is_empty() {
            String::new()
        } else {
            let s = if owners.len() == 1 { "" } else { "s" };
            format!(" Your own note{s} {} I left unchanged.", joined(&owners))
        };
        Ok(Learned {
            status: if n > 0 { "forgotten" } else { "unchanged" },
            message: format!(
                "Done, sir: I will no longer use {n} {which}. The note{} in your Obsidian vault, marked forgotten; \
                 delete {them} there if you want {them} gone for good.{owners}",
                if one { " stays" } else { "s stay" }
            ),
            verified: true,
            notes,
        })
    }

    /// Of two notes that say the same, the newer one stays. Two that disagree are
    /// reported, and never decided here.
    ///
    /// # Errors
    /// The vault refuses it.
    pub fn tidy(&self) -> Result<Looked, String> {
        let Ok(vault) = self.notes.vault.open() else {
            return Ok(Looked::default());
        };
        let notes = self.active(&vault);
        let at = self.at();
        let mut duplicates = 0;
        let same = |note: &Note| format!("{}|{}", note.head.text("subject"), topic(note));
        for (_, mut group) in groups(&notes, |note| format!("{}|{}", same(note), note.head.text("stance"))) {
            group.sort_by(|a, b| {
                let created = |note: &Note| note.head.text("created");
                created(b).cmp(&created(a)).then(b.changed.cmp(&a.changed))
            });
            let Some((stays, rest)) = group.split_first() else {
                continue;
            };
            for old in rest {
                let stays = stays.title();
                let head = old
                    .head
                    .clone()
                    .with("status", "superseded")
                    .with("superseded_by", stays);
                let line = format!("- {at}: superseded by [[{stays}]] (a duplicate)");
                if self.rewrite(&vault, old, head, &with_line(&old.body, &line))? {
                    self.relink(&vault, old.title(), Some(stays))?;
                    duplicates += 1;
                }
            }
        }
        let mut conflicts = Vec::new();
        for (_, group) in groups(&notes, same) {
            let stances: HashSet<_> = group.iter().map(|note| note.head.text("stance")).collect();
            if stances.len() > 1 {
                conflicts.extend(group.first().map(|note| topic(note)));
            }
        }
        if duplicates > 0 {
            self.notes.begin();
        }
        Ok(Looked {
            checked: notes.len(),
            duplicates,
            conflicts,
        })
    }

    /// For the model that writes a story, a poem or a joke; empty when nothing is saved.
    pub fn for_a_model(&self, subject: &str) -> String {
        let view = self.view(subject);
        if view.likes.is_empty() && view.dislikes.is_empty() {
            return String::new();
        }
        let what = plural(subject);
        let mut text = format!("The owner's saved preferences for {what} (from their own notes):");
        for (name, list) in [("Likes", &view.likes), ("Dislikes", &view.dislikes)] {
            if !list.is_empty() {
                text.push_str(&format!("\n{name}: {}", list.join(", ")));
            }
        }
        untrusted("second_brain:preferences", &text, 1_000)
    }
}

fn cannot(why: &str) -> Learned {
    let message = format!("I could not use my notes, sir: {why}. Nothing was saved.");
    Learned::only("unavailable", message, false)
}
