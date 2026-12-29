//! `files`: list, search, compare, make, change, rename, move, delete and
//! restore, only in the approved folders (`tools/fsTools.ts`). Nothing is lost:
//! what is deleted or changed goes to JARVIS's trash first, and every change is
//! looked at on the disk afterwards.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use jarvis_base::chance::bits;
use jarvis_base::numbers::trim;
use jarvis_base::text::{first, length};
use jarvis_base::time::{iso, now_ms};
use jarvis_guard::files::{Files, SECRET_REFUSAL, is_secret, runs};
use jarvis_guard::risk::Args;
use jarvis_models::talk::Later;
use jarvis_tools::{Look, Tool, Work};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::report::{Report, between, check, looked, said};

const SKIPPED: [&str; 10] = [
    "node_modules",
    ".git",
    "dist",
    "build",
    ".venv",
    "venv",
    "__pycache__",
    ".next",
    ".cache",
    ".turbo",
];
const MOST_LISTED: usize = 300;
const MOST_FOUND: f64 = 100.0;
const MOST_LOOKED_AT: usize = 20_000;
const LARGEST_TEXT: u64 = 1024 * 1024;
const DEEPEST: usize = 8;
const DIFF_LINES: usize = 200;
const LONGEST_DIFF: usize = 2_000;

/// JARVIS's trash is `trash` in its data folder.
pub struct FilesTool {
    trash: PathBuf,
}

impl FilesTool {
    /// `data`: JARVIS's data folder.
    pub fn new(data: &Path) -> Self {
        Self {
            trash: data.join("trash"),
        }
    }
}

impl Tool for FilesTool {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let desk = Desk {
                    files: work.guard().files(),
                    trash: &self.trash,
                    is_stopped: &|| work.stop.is_stopped(),
                };
                desk.does(&work.args).pretty()
            })
            .await
            .map_err(|_| "the files tool broke".into())
        })
    }

    fn look<'a>(&'a self, _: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            let look = looked(output);
            Some(Ok(
                look.unwrap_or_else(|| Look::Unverifiable("reading changes nothing".into()))
            ))
        })
    }
}

/// What is not done, and why. `Broke`: the disk said no.
enum No {
    Not(String),
    Broke(String),
}

impl From<String> for No {
    fn from(why: String) -> Self {
        Self::Not(why)
    }
}

impl From<&str> for No {
    fn from(why: &str) -> Self {
        Self::Not(why.to_owned())
    }
}

impl From<io::Error> for No {
    fn from(why: io::Error) -> Self {
        Self::Broke(why.to_string())
    }
}

type Done = Result<Report, No>;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrashNote {
    id: String,
    /// "deleted" or "previous-version"
    kind: String,
    original_path: String,
    name: String,
    at: String,
}

const DELETED: &str = "deleted";
const BEFORE: &str = "previous-version";

struct Desk<'a> {
    files: Files<'a>,
    trash: &'a Path,
    is_stopped: &'a dyn Fn() -> bool,
}

fn is_there(path: &str) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn is_folder(path: &str) -> bool {
    fs::symlink_metadata(path).is_ok_and(|about| about.is_dir())
}

fn is_file(path: &str) -> bool {
    fs::symlink_metadata(path).is_ok_and(|about| about.is_file())
}

fn text_of(args: &Args, name: &str) -> Option<String> {
    args.get(name).and_then(Value::as_str).map(str::to_owned)
}

/// Text with a zero in its beginning is none.
fn is_text(bytes: &[u8]) -> bool {
    !bytes[..bytes.len().min(8_192)].contains(&0)
}

/// Also to another drive: copied, and then taken away.
fn shift(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            if let Err(e) = copy_all(from, to) {
                // Half a copy helps nobody; the original is untouched.
                let _ = remove(to);
                return Err(e);
            }
            remove(from)
        }
        done => done,
    }
}

fn copy_all(from: &Path, to: &Path) -> io::Result<()> {
    if fs::symlink_metadata(from)?.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_all(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        fs::copy(from, to).map(|_| ())
    }
}

fn remove(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Entries of a folder by name.
fn entries(folder: &Path) -> Vec<(String, PathBuf, fs::Metadata)> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut entries: Vec<_> = entries
        .filter_map(|e| {
            Some((
                e.file_name().to_string_lossy().into_owned(),
                e.path(),
                e.metadata().ok()?,
            ))
        })
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
}

fn from_folder(folder: &str, path: &Path) -> String {
    path.strip_prefix(folder).unwrap_or(path).display().to_string()
}

fn lines(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect()
}

/// Splits like JavaScript: a last `\r` without `\n` stays.
fn lines_of(text: &str) -> Vec<&str> {
    let mut lines = lines(text);
    if let (Some(last), Some(whole)) = (lines.last_mut(), text.split('\n').next_back()) {
        *last = whole;
    }
    lines
}

impl Desk<'_> {
    fn does(&self, args: &Args) -> Report {
        let action = text_of(args, "action").unwrap_or_default().to_lowercase();
        let done = match action.as_str() {
            "list" => self.list(args),
            "search" => self.search(args),
            "compare" => self.compare(args),
            "trash" => Ok(Report::default().with("items", json!(self.notes()))),
            "create" => self.create(args),
            "modify" => self.modify(args),
            "rename" | "move" => self.relocate(&action, args),
            "delete" => self.delete(args),
            "restore" => self.restore(args),
            "empty_trash" => self.empty(),
            _ => Err(No::Not(format!("Unknown files action \"{action}\"."))),
        };
        let bad = |why: String| {
            Report::default()
                .with("success", false)
                .with("action", action.as_str())
                .with("error", why)
        };
        match done {
            Ok(report) => Report::good(&action).and(report),
            Err(No::Not(why)) => bad(why),
            Err(No::Broke(why)) => bad(format!("The {action} failed: {why}")),
        }
    }

    // ── Paths ────────────────────────────────────────────────────────────────

    fn path(&self, args: &Args, name: &str) -> Result<String, No> {
        self.allowed(&text_of(args, name).unwrap_or_default())
    }

    fn allowed(&self, raw: &str) -> Result<String, No> {
        Ok(self.files.check(raw)?.path)
    }

    fn name<'p>(&self, path: &'p str) -> &'p str {
        self.files.folders.style.name(path)
    }

    fn no_program(&self, path: &str) -> Result<(), No> {
        if runs(path) {
            let ending = self.files.folders.style.ending(path);
            return Err(format!("JARVIS does not create or change files that run when opened ({ending}).").into());
        }
        Ok(())
    }

    /// Where something new is, in the owner's words.
    fn place(&self, path: &str) -> String {
        let style = self.files.folders.style;
        let parent = style.parent(path).unwrap_or_default();
        let home = |name: &str| style.is_same(&parent, &style.join(&self.files.folders.home, name));
        if home("Desktop") {
            " on your Desktop".into()
        } else if let Some(name) = ["Documents", "Downloads"].into_iter().find(|name| home(name)) {
            format!(" in your {name}")
        } else if style.is_same(&parent, &self.files.folders.jarvis) {
            " in the JARVIS folder".into()
        } else {
            format!(" in {parent}")
        }
    }

    fn read(&self, path: &str, most: u64) -> Result<Vec<u8>, No> {
        let Ok(about) = fs::symlink_metadata(path) else {
            return Err(format!("{path} does not exist.").into());
        };
        let name = self.name(path);
        if !about.is_file() {
            return Err(format!("{name} is not a file.").into());
        }
        if about.len() > most {
            return Err(format!("{name} is larger than {} KB.", most / 1024).into());
        }
        let bytes = fs::read(path)?;
        if !is_text(&bytes) {
            return Err(format!("{name} is not a text file.").into());
        }
        Ok(bytes)
    }

    // ── The trash ────────────────────────────────────────────────────────────

    fn throw_away(&self, path: &str, kind: &str) -> Result<TrashNote, No> {
        let at = iso(now_ms());
        let id = format!("{}-{:06x}", at.replace([':', '.'], "-"), bits() >> 40);
        let folder = self.trash.join(&id);
        let note = TrashNote {
            id,
            kind: kind.to_owned(),
            original_path: path.to_owned(),
            name: self.name(path).to_owned(),
            at,
        };
        fs::create_dir_all(&folder)?;
        // The note first: whatever lies in the trash can be brought back.
        let text = serde_json::to_string_pretty(&note).map_err(|e| No::Broke(e.to_string()))?;
        fs::write(folder.join("trash-note.json"), text)?;
        let kept = folder.join(&note.name);
        let done = if kind == DELETED {
            shift(Path::new(path), &kept)
        } else {
            fs::copy(path, &kept).map(|_| ())
        };
        // A copy that is there may be the only whole one left.
        if done.is_err() && fs::symlink_metadata(&kept).is_err() {
            let _ = fs::remove_dir_all(&folder);
        }
        done?;
        Ok(note)
    }

    /// The latest first.
    fn notes(&self) -> Vec<TrashNote> {
        let notes = entries(self.trash).into_iter().filter_map(|(_, folder, _)| {
            let text = fs::read_to_string(folder.join("trash-note.json")).ok()?;
            serde_json::from_str::<TrashNote>(&text).ok()
        });
        let mut notes: Vec<TrashNote> = notes.collect();
        notes.sort_by(|a, b| b.at.cmp(&a.at));
        notes
    }

    // ── Reading ──────────────────────────────────────────────────────────────

    fn folder(&self, args: &Args) -> Result<String, No> {
        let folder = self.path(args, "path")?;
        if is_folder(&folder) {
            return Ok(folder);
        }
        Err(format!("{} is not a folder.", said(args.get("path"))).into())
    }

    fn list(&self, args: &Args) -> Done {
        fn walk(root: &str, folder: &Path, deep: usize, out: &mut Vec<Value>) -> bool {
            for (name, path, about) in entries(folder) {
                if out.len() >= MOST_LISTED {
                    return false;
                }
                let is_folder = about.is_dir();
                let kind = if about.is_symlink() {
                    "link"
                } else if is_folder {
                    "folder"
                } else {
                    "file"
                };
                let mut entry = json!({"path": from_folder(root, &path), "type": kind});
                if kind == "file" {
                    entry["size"] = about.len().into();
                }
                let changed = about
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
                entry["modified"] = iso(changed.map_or(0, |t| t.as_millis() as u64)).into();
                out.push(entry);
                if is_folder && deep > 1 && !SKIPPED.contains(&&*name) && !walk(root, &path, deep - 1, out) {
                    return false;
                }
            }
            true
        }
        let folder = self.folder(args)?;
        let deep = between(args.get("depth"), 1.0, 1.0, 3.0) as usize;
        let mut found = Vec::new();
        let whole = walk(&folder, Path::new(&folder), deep, &mut found);
        Ok(Report::default()
            .with("folder", folder)
            .with("entries", found)
            .with("truncated", !whole))
    }

    fn search(&self, args: &Args) -> Done {
        let folder = self.folder(args)?;
        let wanted = |name: &str| trim(&text_of(args, name).unwrap_or_default()).to_lowercase();
        let mut search = Search {
            desk: self,
            root: &folder,
            name: wanted("name"),
            text: wanted("text"),
            most: between(args.get("max"), 50.0, 1.0, MOST_FOUND) as usize,
            found: Vec::new(),
            looked_at: 0,
        };
        if search.name.is_empty() && search.text.is_empty() {
            return Err("Say what to look for: part of a file name, a text, or both.".into());
        }
        let whole = search.walk(Path::new(&folder), 1);
        let (found, looked_at) = (search.found, search.looked_at);
        Ok(Report::default()
            .with("folder", folder)
            .with("results", found)
            .with("scanned", looked_at)
            .with("truncated", !whole))
    }

    fn compare(&self, args: &Args) -> Done {
        let (a, b) = (self.path(args, "path")?, self.path(args, "other")?);
        // A comparison shows what is in them.
        let style = self.files.folders.style;
        if is_secret(style, &a) || is_secret(style, &b) {
            return Err(SECRET_REFUSAL.into());
        }
        let read = |path: &str| {
            let bytes = self.read(path, LARGEST_TEXT)?;
            Ok::<_, No>(String::from_utf8_lossy(&bytes).into_owned())
        };
        let (left, right) = (read(&a)?, read(&b)?);
        if left == right {
            return Ok(Report::default().with("same", true).with("diff", ""));
        }
        let (diff, changed, whole) = diff(&left, &right, self.name(&a), self.name(&b), DIFF_LINES)?;
        Ok(Report::default()
            .with("same", false)
            .with("diff", diff)
            .with("changed", changed)
            .with("truncated", !whole))
    }

    // ── Changing ─────────────────────────────────────────────────────────────

    fn create(&self, args: &Args) -> Done {
        let path = self.path(args, "path")?;
        if is_there(&path) {
            return Err(format!("{} already exists.", said(args.get("path"))).into());
        }
        let (name, place) = (self.name(&path), self.place(&path));
        if args.get("folder") == Some(&Value::Bool(true)) {
            fs::create_dir_all(&path)?;
            let check = if is_folder(&path) {
                check(true, &format!("the folder {name} is{place}"))
            } else {
                check(false, "the folder is not there")
            };
            return Ok(Report::default()
                .with("path", path.as_str())
                .with("did", format!("created the folder {name}{place}"))
                .with("check", check));
        }
        self.no_program(&path)?;
        let text = text_of(args, "content").unwrap_or_default();
        if let Some(parent) = Path::new(&path).parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
        file.write_all(text.as_bytes())?;
        drop(file);
        let check = if fs::read(&path)? == text.as_bytes() {
            check(true, &format!("{name} holds the {} characters written", length(&text)))
        } else {
            check(false, &format!("{name} holds different text"))
        };
        Ok(Report::default()
            .with("path", path.as_str())
            .with("did", format!("created {name}{place}"))
            .with("check", check))
    }

    fn modify(&self, args: &Args) -> Done {
        let path = self.path(args, "path")?;
        self.no_program(&path)?;
        let name = self.name(&path);
        let old = self.read(&path, 2 * LARGEST_TEXT)?;
        let (new, what) = match (
            text_of(args, "find").filter(|find| !find.is_empty()),
            text_of(args, "content"),
        ) {
            (Some(find), _) => {
                let Some(replace) = text_of(args, "replace") else {
                    return Err("Say what to put in place of the text (replace).".into());
                };
                // The old brain wrote signs it could not read back as "?".
                let Ok(old) = String::from_utf8(old) else {
                    let why = "is not in UTF-8, so a part of it cannot be changed safely";
                    return Err(format!("{name} {why}.").into());
                };
                let all = args.get("all") == Some(&Value::Bool(true));
                let count = old.matches(&find).count();
                if count == 0 {
                    return Err(format!("The text to replace is not in {name}.").into());
                }
                if count > 1 && !all {
                    let more = "give more of it, or set all to true";
                    return Err(format!("The text appears {count} times in {name}: {more}.").into());
                }
                let s = if count == 1 { "" } else { "s" };
                (old.replace(&find, &replace), format!("replaced {count} occurrence{s}"))
            }
            (None, Some(content)) => (content, "replaced the whole text".to_owned()),
            (None, None) => {
                return Err("Say what to change: find and replace, or the new content.".into());
            }
        };
        let backup = self.throw_away(&path, BEFORE)?.id;
        fs::write(&path, &new)?;
        let check = if fs::read(&path)? == new.as_bytes() {
            check(true, &format!("{name} holds the new text"))
        } else {
            check(false, &format!("{name} does not hold the new text"))
        };
        let did = format!("{what} in {name} (the previous version is in the JARVIS trash as {backup})");
        Ok(Report::default()
            .with("path", path.as_str())
            .with("did", did)
            .with("backup", backup)
            .with("check", check))
    }

    fn relocate(&self, action: &str, args: &Args) -> Done {
        let style = self.files.folders.style;
        let source = self.files.check(&text_of(args, "path").unwrap_or_default())?;
        if self.files.is_root(&source.real) {
            return Err("JARVIS does not move or rename a whole approved folder.".into());
        }
        let source = source.path;
        if !is_there(&source) {
            return Err(format!("{} does not exist.", said(args.get("path"))).into());
        }
        let to = text_of(args, "to").unwrap_or_default();
        let to = trim(&to);
        let renames = action == "rename";
        if to.is_empty() {
            let why = if renames {
                "Say the new name."
            } else {
                "Say where to move it."
            };
            return Err(why.into());
        }
        let name = self.name(&source);
        let target = if renames {
            if to.contains(['\\', '/']) || to == "." || to == ".." {
                return Err("A new name has no folder in it; use move to put it elsewhere.".into());
            }
            style.join(&style.parent(&source).unwrap_or_default(), to)
        } else {
            let target = self.allowed(to)?;
            if is_folder(&target) {
                style.join(&target, name)
            } else {
                target
            }
        };
        self.allowed(&target)?;
        if is_there(&target) {
            return Err(format!("{target} already exists.").into());
        }
        if is_file(&source) {
            self.no_program(&target)?;
        }
        if style.is_inside(&source, &target) {
            return Err("A folder cannot be moved into itself.".into());
        }
        if let Some(parent) = Path::new(&target).parent() {
            fs::create_dir_all(parent)?;
        }
        shift(Path::new(&source), Path::new(&target))?;
        let check = if is_there(&target) && !is_there(&source) {
            let new = self.name(&target);
            check(true, &format!("{new} is there and {name} is gone from where it was"))
        } else {
            check(false, "the item is not where it should be")
        };
        let did = if renames { "renamed" } else { "moved" };
        Ok(Report::default()
            .with("path", source.as_str())
            .with("to", target.as_str())
            .with("did", format!("{did} {name} to {target}"))
            .with("check", check))
    }

    fn delete(&self, args: &Args) -> Done {
        let place = self.files.check(&text_of(args, "path").unwrap_or_default())?;
        if self.files.is_root(&place.real) {
            return Err("JARVIS does not delete a whole approved folder.".into());
        }
        let trash = self.trash.display().to_string();
        let style = self.files.folders.style;
        if style.is_inside(&trash, &place.path) || style.is_inside(&self.files.real(&trash), &place.real) {
            return Err("Use empty_trash for what is in the trash.".into());
        }
        // A folder with the trash in it cannot be moved into the trash.
        if style.is_inside(&place.path, &trash) || style.is_inside(&place.real, &self.files.real(&trash)) {
            return Err("The JARVIS trash is in this folder, so it cannot be deleted.".into());
        }
        if !is_there(&place.path) {
            return Err(format!("{} does not exist.", said(args.get("path"))).into());
        }
        let note = self.throw_away(&place.path, DELETED)?;
        let (id, name) = (&note.id, &note.name);
        let gone = !is_there(&place.path);
        let kept = fs::symlink_metadata(self.trash.join(id).join(name)).is_ok();
        let check = match (gone, kept) {
            (true, true) => check(true, &format!("{name} is gone from its folder and kept in the trash")),
            (true, false) => check(false, "the trash copy is missing"),
            _ => check(false, &format!("{name} is still there")),
        };
        Ok(Report::default()
            .with("path", place.path.as_str())
            .with("trashId", id.as_str())
            .with(
                "did",
                format!("moved {name} to the JARVIS trash (restore with id {id})"),
            )
            .with("check", check))
    }

    fn restore(&self, args: &Args) -> Done {
        let id = text_of(args, "id").unwrap_or_default();
        let id = trim(&id);
        let Some(note) = self.notes().into_iter().find(|note| note.id == id) else {
            return Err(format!("Nothing in the JARVIS trash has the id \"{id}\".").into());
        };
        let target = self.allowed(&note.original_path)?;
        // A name out of a file is not trusted to be one.
        let folder = self.trash.join(&note.id);
        let kept = folder.join(self.name(&note.name));
        if note.kind == DELETED {
            if is_there(&target) {
                return Err(format!("Something is already at {target}.").into());
            }
            if let Some(parent) = Path::new(&target).parent() {
                fs::create_dir_all(parent)?;
            }
            shift(&kept, Path::new(&target))?;
        } else {
            if is_there(&target) {
                self.throw_away(&target, BEFORE)?;
            }
            fs::copy(&kept, &target)?;
        }
        fs::remove_dir_all(&folder)?;
        let name = &note.name;
        let check = if is_there(&target) {
            check(true, &format!("{name} is back at {target}"))
        } else {
            check(false, &format!("{name} is not back"))
        };
        Ok(Report::default()
            .with("path", target.as_str())
            .with("did", format!("restored {name} to {target}"))
            .with("check", check))
    }

    fn empty(&self) -> Done {
        let count = self.notes().len();
        for (_, path, _) in entries(self.trash) {
            // What cannot be removed is counted below.
            let _ = remove(&path);
        }
        let left = entries(self.trash).len();
        let check = if left == 0 {
            check(true, "the trash is empty")
        } else {
            check(false, &format!("{left} items are still in the trash"))
        };
        let s = if count == 1 { "" } else { "s" };
        Ok(Report::default()
            .with("did", format!("emptied the JARVIS trash ({count} item{s})"))
            .with("check", check))
    }
}

struct Search<'a> {
    desk: &'a Desk<'a>,
    root: &'a str,
    name: String,
    text: String,
    most: usize,
    found: Vec<Value>,
    looked_at: usize,
}

impl Search<'_> {
    /// `false`: not everything was looked at.
    fn walk(&mut self, folder: &Path, deep: usize) -> bool {
        for (name, path, about) in entries(folder) {
            if self.found.len() >= self.most || self.looked_at >= MOST_LOOKED_AT || (self.desk.is_stopped)() {
                return false;
            }
            // A link may lead out of the folder.
            if about.is_symlink() {
                continue;
            }
            self.looked_at += 1;
            if about.is_dir() {
                if deep < DEEPEST && !SKIPPED.contains(&&*name) && !self.walk(&path, deep + 1) {
                    return false;
                }
                continue;
            }
            if !self.name.is_empty() && !name.to_lowercase().contains(&self.name) {
                continue;
            }
            let shown = from_folder(self.root, &path);
            if self.text.is_empty() {
                self.found.push(json!({"path": shown}));
                continue;
            }
            // Files with keys are found by their names only.
            let secret = is_secret(self.desk.files.folders.style, &path.display().to_string());
            if secret || about.len() > LARGEST_TEXT {
                continue;
            }
            let Some(bytes) = fs::read(&path).ok().filter(|bytes| is_text(bytes)) else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            let hits = lines_of(&text).into_iter().enumerate();
            let hits = hits
                .filter(|(_, line)| line.to_lowercase().contains(&self.text))
                .take(3);
            let hits: Vec<Value> = hits
                .map(|(i, line)| json!({"line": i + 1, "text": first(trim(line), 160)}))
                .collect();
            if !hits.is_empty() {
                self.found.push(json!({"path": shown, "lines": hits}));
            }
        }
        true
    }
}

// ── Comparing ────────────────────────────────────────────────────────────────

/// A line that is in both, only in the first (`-`) or only in the second (`+`),
/// and how many lines of each come before it.
struct Step<'t> {
    sign: char,
    text: &'t str,
    a: usize,
    b: usize,
}

/// The steps from one text to the other, by the longest row of lines they share.
fn steps<'t>(a: &[&'t str], b: &[&'t str]) -> Vec<Step<'t>> {
    let wide = b.len() + 1;
    // How many lines they still share from here to the end.
    let mut shared = vec![0u16; (a.len() + 1) * wide];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            shared[i * wide + j] = if a[i] == b[j] {
                shared[(i + 1) * wide + j + 1] + 1
            } else {
                shared[(i + 1) * wide + j].max(shared[i * wide + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut steps = Vec::new();
    while i < a.len() || j < b.len() {
        let (left, right) = (a.get(i), b.get(j));
        let sign = if left.is_some() && left == right {
            ' '
        } else if right.is_some() && (left.is_none() || shared[i * wide + j + 1] >= shared[(i + 1) * wide + j]) {
            '+'
        } else {
            '-'
        };
        let text = if sign == '+' { right } else { left };
        steps.push(Step {
            sign,
            text: text.copied().unwrap_or_default(),
            a: i,
            b: j,
        });
        i += usize::from(sign != '+');
        j += usize::from(sign != '-');
    }
    steps
}

/// The differences with three lines around them, at most `most` lines; how many
/// lines changed, and whether that is all of it.
///
/// # Errors
/// They are too long to compare.
pub fn diff(a: &str, b: &str, name_a: &str, name_b: &str, most: usize) -> Result<(String, usize, bool), String> {
    let (a, b) = (lines_of(a), lines_of(b));
    if a.len() > LONGEST_DIFF || b.len() > LONGEST_DIFF {
        return Err(format!("The files are longer than {LONGEST_DIFF} lines."));
    }
    let steps = steps(&a, &b);
    let changed = steps.iter().filter(|step| step.sign != ' ').count();
    let mut out = vec![format!("--- {name_a}"), format!("+++ {name_b}")];
    let mut at = 0;
    while at < steps.len() {
        if steps[at].sign == ' ' {
            at += 1;
            continue;
        }
        let start = at.saturating_sub(3);
        let mut end = at;
        while end < steps.len() {
            if steps[end].sign != ' ' {
                end += 1;
                continue;
            }
            let same = steps[end..].iter().take_while(|step| step.sign == ' ').count();
            if end + same >= steps.len() || same > 6 {
                end = steps.len().min(end + 3);
                break;
            }
            end += same;
        }
        let part = &steps[start..end];
        let count = |other: char| part.iter().filter(|step| step.sign != other).count();
        let (from, to) = (part[0].a + 1, part[0].b + 1);
        out.push(format!("@@ -{from},{} +{to},{} @@", count('+'), count('-')));
        out.extend(part.iter().map(|step| format!("{}{}", step.sign, step.text)));
        at = end;
    }
    let whole = out.len() <= most;
    out.truncate(most);
    Ok((out.join("\n"), changed, whole))
}
