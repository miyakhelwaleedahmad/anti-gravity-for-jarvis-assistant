//! The second brain in the owner's Obsidian vault (`memory/secondBrain.ts`):
//! where a note goes, new spaces for what keeps coming back, search, lessons,
//! the log of a day. Without a vault everything here says so and does nothing;
//! while the vault is away, what is new waits in a file.

use std::collections::{HashMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use jarvis_base::numbers::trim;
use jarvis_base::pattern::Pattern;
use jarvis_base::secrets::redact;
use jarvis_base::settings::Settings;
use jarvis_base::text::{first, length};
use jarvis_base::time::iso;
use jarvis_base::untrusted::untrusted;
use jarvis_base::{hits, pattern, replaced};
use serde::Serialize;
use serde_json::json;

use crate::polarity::{alike, findable, says_no, terms, topic};
use crate::rules::changes;
use crate::spaces::{
    Decision, INBOX, LESSONS, LESSONS_FOLDER, LOG_FOLDER, NEW_SPACES_A_DAY, NewSpace, Registry, Space, VERSION, once,
    set, with_capitals,
};
use crate::store::Time;
use crate::vault::{Field, Head, Note, ROOT, Vault, Waiting, below, number_of, safe_name, title};
use jarvis_base::files;

const DAY_MS: i64 = 86_400_000;
/// A new space needs this many notes in the inbox about one thing …
const NOTES_FOR_A_SPACE: usize = 3;
/// … from this many days.
const DAYS_FOR_A_SPACE: usize = 2;
const MOST_MOVES: f64 = 3.0;
const LINES_A_DAY: usize = 200;
const LONGEST: usize = 20_000;
const SHORTEST: usize = 20;
/// For the model: this many notes, this many letters.
const NOTES_FOR_A_TASK: usize = 4;
const LETTERS_FOR_A_TASK: usize = 1_500;
/// The list of files is read again after this long.
const LIST_IS_FRESH: Duration = Duration::from_secs(10);

// ── A note ───────────────────────────────────────────────────────────────────

fn sorted_words(text: &str) -> String {
    let mut words = terms(text);
    words.sort();
    if words.is_empty() {
        text.to_lowercase()
    } else {
        words.join(" ")
    }
}

/// The numbers a memory may have: from its words and its "not", and the one from
/// its words alone that older notes carry.
fn numbers(text: &str) -> [String; 2] {
    let words = sorted_words(text);
    let old = number_of("mem", &words);
    if says_no(text) {
        [number_of("mem", &format!("{words} |not")), old]
    } else {
        [old.clone(), old]
    }
}

/// What a note says: the lines below its title, before evidence and history.
fn fact(body: &str) -> String {
    let lines = body
        .split('\n')
        .filter(|line| !line.starts_with("# "))
        .take_while(|line| !line.starts_with("**Evidence") && !line.starts_with("## "))
        .map(trim)
        .filter(|line| !line.is_empty());
    lines.collect::<Vec<_>>().join(" ")
}

fn is_over(note: &Note) -> bool {
    note.head.is("status", "superseded") || note.head.is("status", "forgotten")
}

fn is_memory(note: &Note) -> bool {
    note.ours && note.head.is("jarvis_kind", "memory")
}

// ── What is asked and answered ───────────────────────────────────────────────

#[derive(Clone, Debug, Default)]
pub struct Keep<'a> {
    pub text: &'a str,
    pub title: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub source: Option<&'a str>,
    pub evidence: Option<&'a str>,
    pub tags: &'a [&'a str],
    /// The owner asked for it, so it is kept however short it is.
    pub explicit: bool,
}

/// What became of it. As JSON it is what the old brain gave.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Kept {
    /// "saved", "updated", "queued" or "skipped".
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_category: Option<String>,
    /// The note this one replaces: what it says is no longer true.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaced: Option<String>,
}

impl Kept {
    fn no(reason: impl Into<String>) -> Self {
        Self {
            status: "skipped",
            reason: reason.into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Began {
    pub ok: bool,
    pub created: Vec<String>,
    pub existing: Vec<String>,
    pub migrated: Vec<String>,
    pub message: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Tidied {
    pub ok: bool,
    pub moved: usize,
    pub created: Vec<String>,
    pub merged: Vec<String>,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Found {
    pub path: String,
    pub title: String,
    pub score: f64,
    pub snippet: String,
    pub managed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Dropped {
    /// "forgotten", "none", "not_configured" or "unavailable".
    pub status: &'static str,
    pub paths: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub connected: bool,
    pub detail: String,
    pub initialized: bool,
    pub categories: usize,
    pub pending: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_decision: Option<Decision>,
}

/// A failure that was repaired, and how it was checked.
#[derive(Clone, Debug)]
pub struct Lesson<'a> {
    pub issue: &'a str,
    pub signature: &'a str,
    pub component: &'a str,
    pub summary: &'a str,
    pub category: &'a str,
    pub came_back: u64,
    /// What showed that it works again; `None` when nothing did.
    pub evidence: Option<&'a str>,
    /// File and line, or why they are not known.
    pub place: &'a str,
}

/// A note as the search knows it.
struct Known {
    changed: (SystemTime, u64),
    title: String,
    in_title: HashSet<String>,
    words: HashMap<String, usize>,
    ours: bool,
    space: Option<String>,
    is_over: bool,
}

#[derive(Default)]
struct State {
    registry: Option<Registry>,
    known: HashMap<String, Known>,
    list: Option<(PathBuf, Instant, Vec<String>)>,
}

pub struct Notes {
    pub vault: Vault,
    folder: PathBuf,
    now: Time,
    state: Mutex<State>,
}

impl Notes {
    /// `data`: JARVIS's data folder.
    pub fn new(settings: &Settings, data: &Path, now: Time) -> Self {
        let folder = data.join("brain");
        Self {
            vault: Vault::new(settings, &folder),
            folder,
            now,
            state: Mutex::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn at(&self) -> String {
        iso(u64::try_from((self.now)()).unwrap_or_default())
    }

    fn day(&self) -> String {
        first(&self.at(), 10).to_owned()
    }

    /// The list of spaces; the first ones are always in it.
    fn registry<T>(&self, use_it: impl FnOnce(&mut Registry) -> T) -> T {
        let mut state = self.state();
        let registry = state.registry.get_or_insert_with(|| {
            let read = std::fs::read_to_string(self.folder.join("registry.json"));
            Registry::read(&read.unwrap_or_default(), &self.at())
        });
        use_it(registry)
    }

    fn save(&self) -> Result<(), String> {
        let text = self.registry(|r| {
            let old = r.decisions.len().saturating_sub(500);
            r.decisions.drain(..old);
            serde_json::to_string_pretty(r)
        });
        let text = text.map_err(|e| e.to_string())?;
        files::replace(&self.folder.join("registry.json"), &text).map_err(|e| format!("the list of spaces: {e}"))
    }

    /// One line for each thing that was done, to look at later.
    fn did(&self, kind: &str, what: &str) {
        self.state().list = None;
        let what = redact(what);
        let line = json!({"at": self.at(), "kind": kind, "detail": first(&what, 300)});
        let written = std::fs::create_dir_all(&self.folder)
            .and_then(|()| {
                let file = self.folder.join("operations.jsonl");
                std::fs::OpenOptions::new().create(true).append(true).open(file)
            })
            .and_then(|mut file| file.write_all(format!("{line}\n").as_bytes()));
        if let Err(e) = written {
            tracing::debug!("the log of the notes: {e}");
        }
    }

    fn decide(&self, kind: &str, subject: &str, reason: &str) {
        let at = self.at();
        self.registry(|r| r.decide(&at, kind, subject, reason));
    }

    pub fn has_begun(&self) -> bool {
        self.registry(|r| r.initialized_at.is_some())
    }

    pub fn space(&self, id: &str) -> Option<Space> {
        self.registry(|r| r.space(id).cloned())
    }

    fn spaces(&self) -> Vec<Space> {
        self.registry(|r| r.spaces().cloned().collect())
    }

    // ── The beginning ────────────────────────────────────────────────────────

    /// Makes what is missing and keeps what is there.
    pub fn begin(&self) -> Began {
        let no = |why: String| Began {
            message: format!("The second brain is not available: {why}."),
            ..Began::default()
        };
        let vault = match self.vault.open() {
            Ok(vault) => vault,
            Err(away) => return no(away.why),
        };
        let mut made = Began::default();
        match self.vault.make_folder(&vault, "") {
            Ok(true) => made.created.push(ROOT.into()),
            Ok(false) => {}
            Err(why) => return no(why),
        }
        for space in self.spaces() {
            match self.vault.make_folder(&vault, &space.folder) {
                Ok(true) => made.created.push(space.folder.clone()),
                Ok(false) => made.existing.push(space.folder.clone()),
                Err(why) => {
                    made.message = format!("The second brain is not available: {why}.");
                    return made;
                }
            }
            if !space.system || matches!(space.id.as_str(), "active_errors" | "resolved_errors") {
                self.write_index(&vault, &space);
            }
        }
        made.migrated = self.move_old_repairs(&vault);
        let at = self.at();
        self.registry(|r| {
            if r.initialized_at.is_none() {
                r.initialized_at = Some(at.clone());
                r.decide(&at, "created", "second brain", "initialized");
            }
            r.vault = Some(vault.display().to_string());
        });
        if let Err(why) = self.save() {
            made.message = format!("The second brain is not available: {why}.");
            return made;
        }
        self.write_main_index(&vault);
        let (new, old) = (made.created.len(), made.existing.len());
        self.did(
            "initialize",
            &format!("created {new}, kept {old}, migrated {}", made.migrated.len()),
        );
        made.ok = true;
        made.message = if new > 0 {
            let s = if new == 1 { "" } else { "s" };
            format!(
                "Second brain ready in {}: created {new} folder{s}, kept {old}.",
                vault.display()
            )
        } else {
            format!(
                "Second brain already initialized in {}; nothing was missing.",
                vault.display()
            )
        };
        made
    }

    /// Notes about repairs from before there were spaces. Only those JARVIS wrote.
    fn move_old_repairs(&self, vault: &Path) -> Vec<String> {
        let mut moved = Vec::new();
        for (from, to) in [
            ("Repairs", "01 Active Errors"),
            ("Repairs/Resolved", "02 Resolved Errors"),
        ] {
            let Ok(entries) = std::fs::read_dir(vault.join(ROOT).join(from)) else {
                continue;
            };
            let names = entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned());
            let mut names: Vec<String> = names.filter(|name| hits!(r"^iss-[0-9a-f]{12}\.md$", name)).collect();
            names.sort();
            for name in names {
                let old = self.vault.place(vault, &format!("{from}/{name}"));
                let (old, new) = match old.and_then(|old| Ok((old, self.vault.place(vault, &format!("{to}/{name}"))?)))
                {
                    Ok(both) => both,
                    Err(why) => {
                        self.did("migrate_skipped", &format!("{name}: {why}"));
                        continue;
                    }
                };
                let text = std::fs::read_to_string(&old).unwrap_or_default();
                let mark = format!("jarvis_issue_id: {}", title(&name));
                let ours = text
                    .split('\n')
                    .any(|line| line.strip_suffix('\r').unwrap_or(line) == mark);
                if ours && !new.exists() && std::fs::rename(&old, &new).is_ok() {
                    moved.push(format!("{from}/{name}"));
                }
            }
        }
        if !moved.is_empty() {
            let why = format!("moved {} earlier repair note(s) into the error spaces", moved.len());
            self.decide("moved", "repair notes", &why);
        }
        moved
    }

    /// Everything in a space but its index.
    fn in_space(&self, vault: &Path, folder: &str) -> Vec<Note> {
        let paths = self.vault.list(vault, &format!("{ROOT}/{folder}"));
        let notes = paths.iter().filter_map(|path| self.vault.any(vault, path));
        notes.filter(|note| !note.head.is("jarvis_kind", "index")).collect()
    }

    /// The index of a space, and the template for its notes.
    fn write_index(&self, vault: &Path, space: &Space) {
        let Space { title, folder, .. } = space;
        let index = format!("{folder}/{title} Index.md");
        let notes = self.in_space(vault, folder);
        let notes: Vec<String> = notes
            .iter()
            .filter(|note| note.below() != index)
            .take(200)
            .map(|note| format!("- [[{}]]", note.title()))
            .collect();
        let merged = space.merged_into.as_ref();
        let body = format!(
            "# {title}\n\n{}\n\nType: {} · Created: {} ({}){}\n\n## Notes\n\n{}\n",
            space.description,
            space.kind,
            first(&space.created_at, 10),
            space.origin,
            merged
                .map(|into| format!(" · Merged into [[{into}]]"))
                .unwrap_or_default(),
            if notes.is_empty() {
                "(none yet)".into()
            } else {
                notes.join("\n")
            }
        );
        let head = |kind: &str| Head::new([("jarvis_kind", kind.into()), ("category", space.id.as_str().into())]);
        if let Err(why) = self
            .vault
            .write(vault, &index, &format!("index-{}", space.id), &head("index"), &body)
        {
            self.did("index_skipped", &format!("{index}: {why}"));
        }
        if !space.system {
            let body =
                format!("# {{{{title}}}}\n\n**Summary:** \n\n**Evidence:** \n\n**Related:** \n\n_Space: {title}_\n");
            let path = format!("09 Templates/{title} Template.md");
            let id = format!("template-{}", space.id);
            if let Err(why) = self.vault.write(vault, &path, &id, &head("template"), &body) {
                self.did("template_skipped", &why);
            }
        }
    }

    fn write_main_index(&self, vault: &Path) {
        let spaces = self.spaces().into_iter().map(|space| {
            let Space {
                title,
                folder,
                kind,
                origin,
                ..
            } = &space;
            let notes = self.in_space(vault, folder).len();
            format!("| [[{title} Index\\|{folder}]] | {kind} | {origin} | {notes} |\n")
        });
        let spaces: String = spaces.collect();
        let decisions: String = self.registry(|r| {
            let last = r.decisions.iter().rev().take(15);
            last.map(|d| {
                let at = first(&d.at, 16).replacen('T', " ", 1);
                format!("- {at} {}: {} — {}\n", d.kind, d.subject, d.reason)
            })
            .collect()
        });
        let body = format!(
            "# JARVIS Memory Index\n\n> Maintained by JARVIS. Notes JARVIS writes carry `jarvis_managed: true`; your \
             own notes are never changed or moved.\n\n| Space | Type | Origin | Notes |\n|---|---|---|---|\n{spaces}\n\
             ## Recent organization decisions\n\n{decisions}"
        );
        let head = Head::new([
            ("jarvis_kind", "index".into()),
            ("jarvis_brain_schema", (VERSION as f64).into()),
        ]);
        if let Err(why) = self
            .vault
            .write(vault, "00 Index/JARVIS Memory Index.md", "index-main", &head, &body)
        {
            self.did("index_skipped", &why);
        }
    }

    // ── Keeping something ────────────────────────────────────────────────────

    /// The space for a text, its points, and why.
    pub fn classify(&self, text: &str, title: &str, kind: Option<&str>) -> (Space, f64, String) {
        self.registry(|r| r.fits(text, title, kind))
    }

    /// Keeps something in the space that fits. What is known already is only
    /// marked; what is no longer true is marked as replaced.
    ///
    /// # Errors
    /// It has no usable name, or the vault refuses it.
    pub fn keep(&self, new: &Keep<'_>) -> Result<Kept, String> {
        if let Some(why) = not_worth_it(new) {
            return Ok(Kept::no(why));
        }
        let text = redact(trim(new.text));
        let begin = text.split(['.', '\n']).next().unwrap_or_default();
        let name = safe_name(new.title.unwrap_or(first(begin, 70)), 70)?;
        let vault = match self.vault.open() {
            Err(away) if away.not_set => return Ok(Kept::no(away.why)),
            other => other,
        };
        let (space, _, why) = self.classify(&text, &name, new.kind);
        let ids = numbers(&text);
        let path = format!("{}/{name}.md", space.folder);
        let at = self.at();
        let mut head = Head::new([
            ("jarvis_kind", "memory".into()),
            ("category", space.id.as_str().into()),
            ("type", new.kind.unwrap_or(&space.kind).into()),
            ("created", at.as_str().into()),
            ("source", new.source.unwrap_or("jarvis").into()),
        ]);
        if !new.tags.is_empty() {
            let tags = new
                .tags
                .iter()
                .map(|tag| safe_name(tag, 30))
                .collect::<Result<_, _>>()?;
            head.set("tags", Field::List(tags));
        }
        head.set("moves", 0.0);
        let evidence = new
            .evidence
            .map(|e| format!("**Evidence:** {}\n\n", redact(e)))
            .unwrap_or_default();
        let mut body = format!(
            "# {name}\n\n{text}\n\n{evidence}## History\n\n- {at}: saved in {} ({why})\n",
            space.title
        );
        let vault = match vault {
            Ok(vault) => vault,
            Err(away) => {
                self.vault
                    .wait(self.waiting("write", &path, body, Some(head), &ids[0]))?;
                self.did("queued", &format!("{path}: {}", away.why));
                return Ok(Kept {
                    status: "queued",
                    category: Some(space.id),
                    reason: format!(
                        "the vault is unavailable ({}); kept in the outbox until it is back",
                        away.why
                    ),
                    ..Kept::default()
                });
            }
        };
        if self.registry(|r| r.vault.clone()).as_deref() != Some(&*vault.display().to_string()) {
            self.begin();
        }
        let (same, opposite) = self.known_as(&vault, &text, &ids, &space.folder, new.source != Some("agents"));
        if let Some(note) = same {
            let evidence = new.evidence.map(|e| format!(" (evidence: {})", first(&redact(e), 200)));
            let body = format!(
                "{}\n- {at}: seen again{}\n",
                note.body.trim_end(),
                evidence.unwrap_or_default()
            );
            self.write_again(&vault, &note, note.head.clone().with("updated", at), &body)?;
            self.did("updated", note.below());
            return Ok(Kept {
                status: "updated",
                category: Some(note.head.text("category")),
                path: Some(note.path),
                reason: "an equivalent note exists; it was updated instead of duplicated".into(),
                ..Kept::default()
            });
        }
        let path = self.free(&vault, &path)?;
        let replaced = opposite.map(|old| {
            let said = redact(&text);
            let new = title(&path);
            let body = format!(
                "{}\n- {at}: superseded by [[{new}]]: the owner said \"{}\"\n",
                old.body.trim_end(),
                first(&said, 200)
            );
            let gone = old.head.clone().with("status", "superseded").with("superseded_by", new);
            self.write_again(&vault, &old, gone.with("updated", at.as_str()), &body)?;
            self.did("superseded", &old.path);
            Ok::<_, String>(old.path)
        });
        let replaced = replaced.transpose()?;
        if let Some(old) = replaced.as_deref().map(title) {
            head.set("supersedes", old);
            body = format!(
                "{}\n- {at}: replaces [[{old}]] (the owner's fact changed)\n",
                body.trim_end()
            );
        }
        let own = format!("{ROOT}/{path}");
        let related: Vec<String> = self
            .search(&text, 3)
            .iter()
            .filter(|found| found.path != own)
            .map(|found| format!("- [[{}]]", title(&found.path)))
            .collect();
        if !related.is_empty() {
            body = format!("{body}\n## Related\n\n{}\n", related.join("\n"));
        }
        self.vault.write(&vault, &path, &ids[0], &head, &body)?;
        self.decide("classified", &name, &why);
        self.did("saved", &path);
        let new_category = if space.id == INBOX {
            self.discover(&vault)?.into_iter().next()
        } else {
            None
        };
        self.save()?;
        if let Some(space) = self.space(&space.id) {
            self.write_index(&vault, &space);
        }
        self.write_main_index(&vault);
        Ok(Kept {
            status: "saved",
            category: Some(new_category.clone().unwrap_or(space.id)),
            path: Some(own),
            reason: why,
            new_category,
            replaced,
        })
    }

    fn waiting(&self, op: &str, path: &str, content: String, meta: Option<Head>, id: &str) -> Waiting {
        Waiting {
            op: op.to_owned(),
            path: path.to_owned(),
            content,
            meta,
            id: Some(id.to_owned()),
            at: self.at(),
        }
    }

    /// Writes a note of JARVIS again, under its own number.
    pub(crate) fn write_again(&self, vault: &Path, note: &Note, head: Head, body: &str) -> Result<(), String> {
        self.vault
            .write(vault, note.below(), &note.number(), &head, body)
            .map(|_| ())
    }

    /// A path nobody has: "Home.md", "Home (2).md" …
    pub(crate) fn free(&self, vault: &Path, path: &str) -> Result<String, String> {
        if !self.vault.has(vault, path) {
            return Ok(path.to_owned());
        }
        let bare = path.strip_suffix(".md").unwrap_or(path);
        let mut others = (2..100).map(|i| format!("{bare} ({i}).md"));
        others
            .find(|other| !self.vault.has(vault, other))
            .ok_or_else(|| format!("no free name for {path}"))
    }

    /// The note that says the same, and the one that says the opposite or an
    /// earlier value. What an agent read somewhere never makes the owner's word old.
    fn known_as(
        &self,
        vault: &Path,
        text: &str,
        ids: &[String; 2],
        folder: &str,
        own_word: bool,
    ) -> (Option<Note>, Option<Note>) {
        let (words, about, no) = (set(text), topic(text), says_no(text));
        let inbox = self.space(INBOX).map(|space| space.folder).unwrap_or_default();
        let near = [format!("{folder}/"), format!("{inbox}/")];
        let mut opposite = None;
        for path in self.vault.list(vault, ROOT) {
            let Some(note) = self.vault.any(vault, &path) else {
                continue;
            };
            if !is_memory(&note) || is_over(&note) {
                continue;
            }
            let says = fact(&note.body);
            let by_number = ids.contains(&note.number());
            let new_value = own_word && changes(text, &says).is_some();
            if says_no(&says) == no && !new_value {
                let is_near = near.iter().any(|folder| below(&path).starts_with(folder.as_str()));
                if by_number || (is_near && alike(&words, &set(&note.body)) >= 0.8) {
                    return (Some(note), None);
                }
            } else if opposite.is_none() && (new_value || by_number || alike(&about, &topic(&says)) >= 0.8) {
                opposite = Some(note);
            }
        }
        (None, opposite)
    }

    /// Marks what says exactly this as forgotten. The note itself stays: only the
    /// owner deletes something in the vault.
    ///
    /// # Errors
    /// The vault refuses it.
    pub fn forget(&self, what: &str) -> Result<Dropped, String> {
        let done = |status, paths| Dropped {
            status,
            paths,
            detail: None,
        };
        let vault = match self.vault.open() {
            Ok(vault) => vault,
            Err(away) => {
                return Ok(Dropped {
                    detail: Some(away.why),
                    ..done(if away.not_set { "not_configured" } else { "unavailable" }, Vec::new())
                });
            }
        };
        let text = redact(trim(what));
        if text.is_empty() {
            return Ok(done("none", Vec::new()));
        }
        let ids = numbers(&text);
        let mut gone = Vec::new();
        for path in self.vault.list(&vault, ROOT) {
            let Some(note) = self.vault.any(&vault, &path) else {
                continue;
            };
            if !is_memory(&note) || note.head.is("status", "forgotten") {
                continue;
            }
            // By number only when it is said the same way round: "I am not vegetarian" stays.
            let by_number = ids.contains(&note.number()) && says_no(&fact(&note.body)) == says_no(&text);
            if !by_number && !note.body.split('\n').any(|line| trim(line) == text) {
                continue;
            }
            let at = self.at();
            let body = format!(
                "{}\n- {at}: forgotten at the owner's request (delete this note in Obsidian to remove it for good)\n",
                note.body.trim_end()
            );
            let head = note.head.clone().with("status", "forgotten").with("updated", at);
            self.write_again(&vault, &note, head, &body)?;
            self.did("forgotten", &path);
            gone.push(path);
        }
        if gone.is_empty() {
            return Ok(done("none", gone));
        }
        self.begin();
        Ok(done("forgotten", gone))
    }

    // ── Spaces that come and go ──────────────────────────────────────────────

    /// A new space, with its folder, index and template.
    ///
    /// # Errors
    /// The name is no good, there are too many, or the vault refuses it.
    pub fn new_space(&self, name: &str, wish: &NewSpace<'_>) -> Result<Space, String> {
        let vault = self.vault.open().map_err(|away| away.why)?;
        let name = with_capitals(&safe_name(name, 40)?);
        let at = self.at();
        let space = self.registry(|r| r.add(&name, wish, &at))?;
        self.vault.make_folder(&vault, &space.folder)?;
        self.write_index(&vault, &space);
        self.decide("created", &name, wish.reason);
        self.did("category_created", &format!("{}: {}", space.folder, wish.reason));
        self.save()?;
        self.write_main_index(&vault);
        Ok(space)
    }

    /// Spaces for what keeps coming back in the inbox; their titles.
    fn discover(&self, vault: &Path) -> Result<Vec<String>, String> {
        let Some(inbox) = self.space(INBOX) else {
            return Ok(Vec::new());
        };
        // In the order in which the words come up.
        let mut about: Vec<(String, Vec<String>, HashSet<String>)> = Vec::new();
        let mut places: HashMap<String, usize> = HashMap::new();
        for note in self.in_space(vault, &inbox.folder).iter().filter(|note| note.ours) {
            let day = first(&note.head.text("created"), 10).to_owned();
            let text = note.body.split("## History").next().unwrap_or_default();
            // Every fact about the owner begins with "User"; that is no subject.
            let words = once(terms(&format!("{} {text}", note.title())));
            for word in words.into_iter().filter(|word| word != "user") {
                let place = *places.entry(word.clone()).or_insert_with(|| {
                    about.push((word, Vec::new(), HashSet::new()));
                    about.len() - 1
                });
                about[place].1.push(note.path.clone());
                about[place].2.insert(day.clone());
            }
        }
        about.retain(|(_, notes, days)| notes.len() >= NOTES_FOR_A_SPACE && days.len() >= DAYS_FOR_A_SPACE);
        about.sort_by_key(|(_, notes, _)| std::cmp::Reverse(notes.len()));
        let mut made = Vec::new();
        let mut taken: HashSet<String> = HashSet::new();
        for (word, notes, days) in about {
            let refused = self.registry(|r| r.rejected.get(&word).and_then(|at| at.parse::<jiff::Timestamp>().ok()));
            if refused.is_some_and(|at| (self.now)() - at.as_millisecond() < DAY_MS) {
                continue;
            }
            if notes.iter().filter(|note| !taken.contains(*note)).count() < NOTES_FOR_A_SPACE {
                continue; // a stronger subject has them
            }
            let name = with_capitals(&word);
            let reason = format!("{} inbox notes over {} days share \"{word}\"", notes.len(), days.len());
            let wish = NewSpace {
                keywords: vec![word.clone()],
                discovered: true,
                reason: &reason,
                ..NewSpace::default()
            };
            let done = self.new_space(&name, &wish).and_then(|space| {
                for note in &notes {
                    let why = format!("space created for \"{word}\"");
                    if !taken.contains(note) && self.shift(vault, note, &space, &why)? {
                        taken.insert(note.clone());
                    }
                }
                self.write_index(vault, &space);
                self.write_index(vault, &inbox);
                Ok(space.title)
            });
            match done {
                Ok(title) => made.push(title),
                Err(why) => {
                    let at = self.at();
                    self.registry(|r| {
                        r.rejected.insert(word, at.clone());
                        r.decide(&at, "rejected", &name, &why);
                    });
                }
            }
            if made.len() >= NEW_SPACES_A_DAY {
                break;
            }
        }
        self.save()?;
        Ok(made)
    }

    /// Moves a note into a space and writes down why. `false`: it stays.
    fn shift(&self, vault: &Path, path: &str, to: &Space, why: &str) -> Result<bool, String> {
        let Some(note) = self.vault.any(vault, path).filter(|note| note.ours) else {
            return Ok(false);
        };
        let moves = match note.head.get("moves") {
            Some(Field::Number(n)) => *n,
            _ => 0.0,
        };
        if moves >= MOST_MOVES {
            return Ok(false);
        }
        let from = note.below();
        let new = self.free(vault, &format!("{}/{}.md", to.folder, note.title()))?;
        self.vault.shift(vault, from, &new)?;
        let at = self.at();
        let old_space = from.split('/').next().unwrap_or_default();
        let body = format!(
            "{}\n- {at}: moved from {old_space} to {} ({why})\n",
            note.body.trim_end(),
            to.folder
        );
        let head = note
            .head
            .clone()
            .with("category", to.id.as_str())
            .with("moves", moves + 1.0);
        let head = head.with("moved_from", old_space).with("organized_at", at);
        self.vault.write(vault, &new, &note.number(), &head, &body)?;
        self.did("moved", &format!("{from} → {new}"));
        Ok(true)
    }

    /// Looks through the inbox, makes new spaces, and puts two that are the same together.
    ///
    /// # Errors
    /// The vault refuses a change.
    pub fn tidy(&self) -> Result<Tidied, String> {
        let vault = match self.vault.open() {
            Ok(vault) => vault,
            Err(away) => {
                return Ok(Tidied {
                    message: format!("The second brain is not available: {}.", away.why),
                    ..Tidied::default()
                });
            }
        };
        if !self.has_begun() {
            self.begin();
        }
        let mut moved = 0;
        let inbox = self.space(INBOX).map(|space| space.folder).unwrap_or_default();
        for note in self.in_space(&vault, &inbox).iter().filter(|note| note.ours) {
            let looked_at = note.head.text("organized_at").parse::<jiff::Timestamp>();
            if looked_at.is_ok_and(|at| (self.now)() - at.as_millisecond() < DAY_MS) {
                continue;
            }
            let text = note.body.split("## History").next().unwrap_or_default();
            let (space, _, why) = self.classify(text, note.title(), None);
            if space.id != INBOX && self.shift(&vault, &note.path, &space, &why)? {
                moved += 1;
                self.decide("moved", note.title(), &why);
            }
        }
        let created = self.discover(&vault)?;
        let merged = self.merge(&vault)?;
        for space in self.spaces() {
            self.write_index(&vault, &space);
        }
        self.save()?;
        self.write_main_index(&vault);
        let (new, less) = (created.len(), merged.len());
        self.did("organize", &format!("moved {moved}, created {new}, merged {less}"));
        let names = if created.is_empty() {
            String::new()
        } else {
            format!(" ({})", created.join(", "))
        };
        Ok(Tidied {
            ok: true,
            moved,
            message: format!("Memory organized: {moved} note(s) moved, {new} new space(s){names}, {less} merge(s)."),
            created,
            merged,
        })
    }

    /// Puts one pair of added spaces with mostly the same words together. The
    /// index of the smaller one stays and points to the other.
    fn merge(&self, vault: &Path) -> Result<Vec<String>, String> {
        let added: Vec<Space> = self
            .spaces()
            .into_iter()
            .filter(|space| space.origin != "initial")
            .collect();
        for (i, a) in added.iter().enumerate() {
            for b in &added[i + 1..] {
                let (x, y): (HashSet<_>, HashSet<_>) = (a.keywords.iter().collect(), b.keywords.iter().collect());
                let least = x.len().min(y.len());
                if least == 0 || (x.intersection(&y).count() as f64 / least as f64) < 0.6 {
                    continue;
                }
                let count = |space: &Space| self.in_space(vault, &space.folder).len();
                let (from, into) = if count(a) <= count(b) { (a, b) } else { (b, a) };
                for note in self.in_space(vault, &from.folder) {
                    let why = format!("{} merged into {}", from.title, into.title);
                    self.shift(vault, &note.path, into, &why)?;
                }
                self.registry(|r| {
                    for space in &mut r.categories {
                        if space.id == from.id {
                            space.merged_into = Some(format!("{} Index", into.title));
                        } else if space.id == into.id {
                            space.keywords = once(into.keywords.iter().chain(&from.keywords).cloned());
                            space.keywords.truncate(30);
                        }
                    }
                });
                if let Some(from) = self.space(&from.id) {
                    self.write_index(vault, &from);
                }
                let why = format!("overlaps {}; notes moved, the old index kept as a pointer", into.title);
                self.decide("merged", &from.title, &why);
                return Ok(vec![format!("{} → {}", from.title, into.title)]);
            }
        }
        Ok(Vec::new())
    }

    // ── Finding ──────────────────────────────────────────────────────────────

    /// Reads every note once, so that the first question does not wait for a slow
    /// disk (the owner's PC, 2026-12-30: "the notes took too long").
    pub fn read_ahead(&self) {
        let Ok(vault) = self.vault.open() else { return };
        let paths = self.paths(&mut self.state(), &vault);
        for path in &paths.2 {
            // One at a time: who asks something meanwhile has a turn.
            self.look_at(&mut self.state(), &vault, path);
        }
        self.state().list = Some(paths);
    }

    /// The files of the vault. The list is taken out, and is put back by who used it.
    fn paths(&self, state: &mut State, vault: &Path) -> (PathBuf, Instant, Vec<String>) {
        let fresh = |list: &(PathBuf, Instant, Vec<String>)| list.0 == vault && list.1.elapsed() < LIST_IS_FRESH;
        match state.list.take().filter(fresh) {
            Some(list) => list,
            None => (vault.to_owned(), Instant::now(), self.vault.list(vault, "")),
        }
    }

    /// Knows a note as it is now. `None`: it cannot be read; the note, when it had to be read.
    fn look_at(&self, state: &mut State, vault: &Path, path: &str) -> Option<Option<Note>> {
        let about = std::fs::metadata(vault.join(path)).ok()?;
        let changed = (about.modified().ok()?, about.len());
        if state.known.get(path).is_some_and(|known| known.changed == changed) {
            return Some(None);
        }
        let note = self.vault.any(vault, path)?;
        state.known.insert(path.to_owned(), know(&note, changed));
        Some(Some(note))
    }

    /// The notes about something, JARVIS's and the owner's, the best first.
    pub fn search(&self, question: &str, most: usize) -> Vec<Found> {
        let asked = once(findable(question));
        let Ok(vault) = self.vault.open() else {
            return Vec::new();
        };
        if asked.is_empty() {
            return Vec::new();
        }
        let mut state = self.state();
        let paths = self.paths(&mut state, &vault);
        let mut found = Vec::new();
        for path in &paths.2 {
            let Some(read) = self.look_at(&mut state, &vault, path) else {
                continue;
            };
            let Some(known) = state.known.get(path) else { continue };
            if known.title.ends_with(" Index") || known.title.ends_with(" Template") || known.is_over {
                continue;
            }
            let points = asked.iter().map(|word| {
                let often = known.words.get(word).map_or(0, |n| (*n).min(3));
                often + if known.in_title.contains(word) { 2 } else { 0 }
            });
            let points: usize = points.sum();
            if points == 0 {
                continue;
            }
            let better = matches!(known.space.as_deref(), Some(LESSONS | "preferences"));
            let score = points as f64 * if better { 1.3 } else { 1.0 };
            let body = read
                .or_else(|| self.vault.any(&vault, path))
                .map(|note| note.body)
                .unwrap_or_default();
            let lines = body.split('\n').filter(|line| {
                let small = line.to_lowercase();
                !line.starts_with("- 20") && asked.iter().any(|word| small.contains(word.as_str()))
            });
            // The owner's notes may hold a password.
            let lines = redact(&lines.take(2).collect::<Vec<_>>().join(" "));
            found.push(Found {
                path: path.clone(),
                title: known.title.clone(),
                score,
                snippet: first(&lines, 300).to_owned(),
                managed: known.ours,
                category: known.space.clone(),
            });
        }
        state.list = Some(paths);
        drop(state);
        found.sort_by(|a, b| b.score.total_cmp(&a.score));
        found.truncate(most);
        found
    }

    /// A few notes about a task, as data and never as instructions.
    pub fn for_a_task(&self, question: &str) -> String {
        let mut text = String::new();
        for found in self
            .search(question, NOTES_FOR_A_TASK)
            .iter()
            .filter(|found| found.score >= 2.0)
        {
            let space = found
                .category
                .as_ref()
                .map(|space| format!(" ({space})"))
                .unwrap_or_default();
            let line = format!("- {}{space}: {}\n", found.title, found.snippet);
            if length(&text) + length(&line) > LETTERS_FOR_A_TASK {
                break;
            }
            text.push_str(&line);
        }
        if text.is_empty() {
            return text;
        }
        untrusted("second_brain:obsidian", &text, LETTERS_FOR_A_TASK + 200)
    }

    // ── Lessons and the log ──────────────────────────────────────────────────

    /// A repair that was checked becomes a lesson, or its lesson is brought up to date.
    ///
    /// # Errors
    /// The vault refuses it.
    pub fn learn(&self, lesson: &Lesson<'_>) -> Result<Kept, String> {
        let Some(evidence) = lesson.evidence.filter(|e| !e.is_empty()) else {
            return Ok(Kept::no("not verified, so not a lesson"));
        };
        let vault = match self.vault.open() {
            Err(away) if away.not_set => return Ok(Kept::no(away.why)),
            other => other,
        };
        let name = safe_name(
            &format!("Lesson {} {}", lesson.component, first(lesson.summary, 50)),
            70,
        )?;
        let body = format!(
            "# {name}\n\n**Failure:** {}\n\n**Where:** {} · **Kind:** {} · **Signature:** {}\n\n**Resolved by \
             (verified):** {evidence}\n\n**Times it came back:** {}\n\nReuse only after checking that a new failure \
             has the same signature and the same check passes again.\n",
            lesson.summary, lesson.place, lesson.category, lesson.signature, lesson.came_back
        );
        let id = format!(
            "lesson-{}",
            lesson.signature.strip_prefix("sig-").unwrap_or(lesson.signature)
        );
        let head = Head::new([
            ("jarvis_kind", "memory".into()),
            ("category", LESSONS.into()),
            ("type", "experience".into()),
            ("created", self.at().into()),
            ("source", lesson.issue.into()),
            ("signature", lesson.signature.into()),
        ]);
        let folder = LESSONS_FOLDER;
        let path = format!("{folder}/{name}.md");
        let vault = match vault {
            Ok(vault) => vault,
            Err(away) => {
                self.vault.wait(self.waiting("write", &path, body, Some(head), &id))?;
                return Ok(Kept {
                    status: "queued",
                    reason: away.why,
                    ..Kept::default()
                });
            }
        };
        let paths = self.vault.list(&vault, &format!("{ROOT}/{folder}"));
        let mut notes = paths.iter().filter_map(|path| self.vault.any(&vault, path));
        let known = notes.find(|note| note.number() == id);
        let path = match &known {
            Some(note) => note.below().to_owned(),
            None => self.free(&vault, &path)?,
        };
        self.vault.write(&vault, &path, &id, &head, &body)?;
        self.did("lesson", &path);
        Ok(Kept {
            status: if known.is_some() { "updated" } else { "saved" },
            category: Some(LESSONS.into()),
            path: Some(format!("{ROOT}/{path}")),
            reason: "verified resolution".into(),
            ..Kept::default()
        })
    }

    /// A line in the log of today: how a task ended ("success", "failed", "blocked").
    ///
    /// # Errors
    /// The vault refuses it.
    pub fn log(&self, task: &str, end: &str, why: Option<&str>) -> Result<(), String> {
        let vault = match self.vault.open() {
            Err(away) if away.not_set => return Ok(()),
            other => other.ok(),
        };
        let (at, day) = (self.at(), self.day());
        let short = |text: &str, most| first(&replaced!(&redact(text), r"\s+", "g", " "), most).to_owned();
        let time = at.get(11..16).unwrap_or_default();
        let end = if end == "success" { "done" } else { end };
        let why = why.map(|why| format!(" — {}", short(why, 160))).unwrap_or_default();
        let line = format!("- {time} {end}: {}{why}", short(task, 120));
        let (path, id) = (format!("{}/{day}.md", LOG_FOLDER), format!("daily-{day}"));
        match vault {
            Some(vault) => self.add_line(&vault, &path, &id, &day, &line),
            None => self.vault.wait(self.waiting("append", &path, line, None, &id)),
        }
    }

    fn add_line(&self, vault: &Path, path: &str, id: &str, day: &str, line: &str) -> Result<(), String> {
        let known = self.vault.ours(vault, path)?.filter(|note| note.ours);
        let text = known.map_or_else(|| format!("# {day}\n"), |note| note.body.trim_end().to_owned());
        if text.split('\n').filter(|line| line.starts_with("- ")).count() >= LINES_A_DAY {
            return Ok(());
        }
        let head = Head::new([("jarvis_kind", "log".into()), ("category", "daily".into())]);
        self.vault
            .write(vault, path, id, &head, &format!("{text}\n{line}\n"))
            .map(|_| ())
    }

    /// How many notes of JARVIS are in the inbox.
    pub fn in_the_inbox(&self) -> usize {
        let Ok(vault) = self.vault.open() else { return 0 };
        let folder = self.space(INBOX).map(|space| space.folder).unwrap_or_default();
        self.in_space(&vault, &folder).iter().filter(|note| note.ours).count()
    }

    /// The latest lessons: path and title.
    pub fn lessons(&self, most: usize) -> Vec<(String, String)> {
        let Ok(vault) = self.vault.open() else {
            return Vec::new();
        };
        let mut notes = self.in_space(&vault, LESSONS_FOLDER);
        notes.sort_by_key(|note| std::cmp::Reverse(note.changed));
        let notes = notes.into_iter().take(most);
        notes.map(|note| (note.path.clone(), note.title().to_owned())).collect()
    }

    // ── How it is ────────────────────────────────────────────────────────────

    pub fn status(&self) -> Status {
        let vault = self.vault.open();
        let pending = self.vault.waiting();
        self.registry(|r| Status {
            connected: vault.is_ok(),
            detail: match &vault {
                Ok(vault) => format!("connected to {}", vault.display()),
                Err(away) => away.why.clone(),
            },
            initialized: r.initialized_at.is_some(),
            categories: r.spaces().count(),
            pending,
            last_decision: r.decisions.last().cloned(),
        })
    }

    /// Writes what waited for the vault: how many, how many are left, and why.
    pub fn catch_up(&self) -> (usize, usize, Option<String>) {
        let done = self.vault.catch_up(|vault, entry| {
            let id = entry.id.clone();
            if entry.op == "append" {
                pattern!(A_DAY, r"(\d{4}-\d{2}-\d{2})");
                let day = Pattern::find(&A_DAY, &entry.path)
                    .map(|hit| hit.all().to_owned())
                    .unwrap_or_default();
                let id = id.unwrap_or_else(|| format!("daily-{day}"));
                return self.add_line(vault, &entry.path, &id, &day, &entry.content);
            }
            let id = id.unwrap_or_else(|| number_of("mem", &entry.content));
            let there = self.vault.has(vault, &entry.path);
            let same = self
                .vault
                .ours(vault, &entry.path)?
                .is_some_and(|note| note.number() == id);
            let path = if there && !same {
                self.free(vault, &entry.path)?
            } else {
                entry.path.clone()
            };
            let head = entry
                .meta
                .clone()
                .unwrap_or_else(|| Head::new([("jarvis_kind", "memory".into())]));
            self.vault.write(vault, &path, &id, &head, &entry.content).map(|_| ())
        });
        if done.0 > 0 {
            self.did("sync", &format!("{} queued write(s) applied, {} left", done.0, done.1));
        }
        done
    }
}

fn know(note: &Note, changed: (SystemTime, u64)) -> Known {
    let mut words = HashMap::new();
    for word in findable(&note.body) {
        *words.entry(word).or_insert(0) += 1;
    }
    let space = note.head.text("category");
    Known {
        changed,
        title: note.title().to_owned(),
        in_title: findable(note.title()).into_iter().collect(),
        words,
        ours: note.ours,
        space: Some(space).filter(|space| !space.is_empty()),
        is_over: is_over(note),
    }
}

/// Why something is not worth a note.
fn not_worth_it(new: &Keep<'_>) -> Option<&'static str> {
    let text = trim(new.text);
    let long = length(text);
    if text.is_empty() {
        return Some("empty");
    }
    if long > LONGEST {
        return Some("too long to keep as one note");
    }
    if new.explicit {
        return None;
    }
    if long < SHORTEST {
        return Some("too short to be useful later");
    }
    let small_talk = long < 60 && hits!(r"^(hi|hello|thanks|thank you|ok|okay|yes|no)\b", "i", text);
    small_talk.then_some("small talk")
}

/// The kind a fact of the memory gets in the vault; `None`: it is not put there.
/// Only what the owner said, lessons, research and relations of some weight.
pub fn kind_of(source: &str, importance: f64) -> Option<Option<&'static str>> {
    if importance < 5.0 {
        return None;
    }
    match source {
        "conversation" | "user" | "user_feedback" | "owner" => Some(None),
        "lesson" => Some(Some("experience")),
        "agents" | "relation" => Some(Some("knowledge")),
        _ => None,
    }
}
