//! The owner's Obsidian vault (`memory/vault.ts`). JARVIS writes only below its
//! own folder in it, only notes that carry its mark, and never through a link
//! that leads out. Every other note is read and left alone.

use std::fs;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use jarvis_base::numbers::{number, trim};
use jarvis_base::secrets::redact;
use jarvis_base::settings::Settings;
use jarvis_base::text::{first, length};
use jarvis_base::{hits, pattern, replaced};
use serde::de::{Deserialize, Deserializer, MapAccess, Visitor};
use serde::ser::{Serialize, SerializeMap as _, Serializer};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use jarvis_base::files;

/// JARVIS's folder in the vault.
pub const ROOT: &str = "JARVIS";
const LARGEST_NOTE: usize = 512 * 1024;
const LARGEST_READ: u64 = 256 * 1024;
const MOST_FILES: usize = 5_000;
const SKIPPED: [&str; 4] = [".obsidian", ".trash", ".git", "node_modules"];

pattern!(OF_WINDOWS, r"^(con|prn|aux|nul|com[1-9]|lpt[1-9])$", "i");
pattern!(NOT_IN_A_NAME, r#"[\\/:*?"<>|#^[\]\u0000-\u001f]"#, "g");
pattern!(HEAD, r"^---\r?\n([\s\S]*?)\r?\n---\r?\n?");
pattern!(FIELD, r"^([A-Za-z_][\w-]*):\s*(.*)$");
pattern!(WITH_QUOTES, r#"[:#\[\]{}"'\n]|^\s|\s$"#);

// ── Names ────────────────────────────────────────────────────────────────────

/// A name for a file or folder, without the signs Windows and Obsidian refuse.
///
/// # Errors
/// Nothing usable is left.
pub fn safe_name(name: &str, most: usize) -> Result<String, String> {
    let clean = NOT_IN_A_NAME.replace(name, " ");
    let clean = replaced!(&clean, r"\s+", "g", " ");
    let clean = trim(&clean).trim_start_matches('.').trim_end_matches(['.', ' ']);
    let clean = trim(first(clean, most));
    if clean.is_empty() || OF_WINDOWS.hits(clean) {
        return Err(format!("\"{name}\" is not a usable name"));
    }
    Ok(clean.to_owned())
}

/// What is wrong with a path below JARVIS's folder.
pub fn path_problem(path: &str) -> Option<String> {
    let p = path.replace('\\', "/");
    if p.is_empty() || p.starts_with('/') || hits!("^[A-Za-z]:", &p) {
        let p = if p.is_empty() { "(empty)" } else { &p };
        return Some(format!("{p} is not a relative path"));
    }
    if p.split('/').any(|part| matches!(part, "" | "." | "..")) {
        return Some(format!("{p} leaves the JARVIS folder"));
    }
    let refused = |part: &str| {
        let bare = replaced!(part, r"\.[^.]*$", "", "");
        OF_WINDOWS.hits(&bare) || hits!(r#"[:*?"<>|\u0000-\u001f]"#, part)
    };
    if p.split('/').any(refused) {
        return Some(format!("{p} has a name Windows does not allow"));
    }
    (length(&p) > 200).then(|| format!("{p} is too long"))
}

/// A short number for a text, always the same one.
pub fn number_of(prefix: &str, text: &str) -> String {
    let sum: String = Sha256::digest(text)
        .iter()
        .take(6)
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("{prefix}-{sum}")
}

/// The name of a note, without folder and `.md`.
pub fn title(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".md").unwrap_or(name)
}

// ── The head of a note ───────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub enum Field {
    Text(String),
    Number(f64),
    Is(bool),
    List(Vec<String>),
}

impl From<&str> for Field {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for Field {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<f64> for Field {
    fn from(n: f64) -> Self {
        Self::Number(n)
    }
}

impl std::fmt::Display for Field {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text(text) => f.write_str(text),
            Self::Number(n) => write!(f, "{n}"),
            Self::Is(yes) => write!(f, "{yes}"),
            Self::List(list) => f.write_str(&list.join(",")),
        }
    }
}

/// The fields at the head of a note, in their order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Head(Vec<(String, Field)>);

impl Head {
    pub fn new<const N: usize>(fields: [(&str, Field); N]) -> Self {
        Self(
            fields
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
        )
    }

    /// A field that is there keeps its place.
    pub fn set(&mut self, name: &str, value: impl Into<Field>) {
        let value = value.into();
        match self.0.iter_mut().find(|(known, _)| known == name) {
            Some((_, old)) => *old = value,
            None => self.0.push((name.to_owned(), value)),
        }
    }

    #[must_use]
    pub fn with(mut self, name: &str, value: impl Into<Field>) -> Self {
        self.set(name, value);
        self
    }

    pub fn get(&self, name: &str) -> Option<&Field> {
        self.0.iter().find(|(known, _)| known == name).map(|(_, value)| value)
    }

    /// A field as text, empty when it is missing.
    pub fn text(&self, name: &str) -> String {
        self.get(name).map(ToString::to_string).unwrap_or_default()
    }

    pub fn is(&self, name: &str, value: &str) -> bool {
        matches!(self.get(name), Some(Field::Text(text)) if text == value)
    }
}

impl Serialize for Field {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Text(text) => to.serialize_str(text),
            #[allow(clippy::cast_possible_truncation)]
            Self::Number(n) if n.fract() == 0.0 && n.abs() < 9e15 => to.serialize_i64(*n as i64),
            Self::Number(n) => to.serialize_f64(*n),
            Self::Is(yes) => to.serialize_bool(*yes),
            Self::List(list) => list.serialize(to),
        }
    }
}

impl Serialize for Head {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let mut map = to.serialize_map(Some(self.0.len()))?;
        for (name, value) in &self.0 {
            map.serialize_entry(name, value)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for Head {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Fields;
        impl<'de> Visitor<'de> for Fields {
            type Value = Head;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("the head of a note")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Head, A::Error> {
                let mut head = Head::default();
                while let Some((name, value)) = map.next_entry::<String, Value>()? {
                    let value = match value {
                        Value::String(text) => Field::Text(text),
                        Value::Bool(yes) => Field::Is(yes),
                        Value::Number(n) => Field::Number(n.as_f64().unwrap_or_default()),
                        Value::Array(list) => {
                            Field::List(list.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                        }
                        Value::Null | Value::Object(_) => continue,
                    };
                    head.set(&name, value);
                }
                Ok(head)
            }
        }
        from.deserialize_map(Fields)
    }
}

fn unquoted(text: &str) -> String {
    let Some(inside) = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')) else {
        return text.to_owned();
    };
    // Exactly as `render` writes it: read back as it was. The old brain left the
    // signs in ("a \"b\""), more of them with each writing.
    match serde_json::from_str::<String>(text) {
        Ok(plain) if quoted(&plain) == text => plain,
        _ => inside.to_owned(),
    }
}

fn quoted(text: &str) -> String {
    Value::from(text).to_string()
}

/// The head (`name: value`, lists as `[a, b]`) and the text below it.
pub fn parse(text: &str) -> (Head, String) {
    let Some(hit) = HEAD.find(text) else {
        return (Head::default(), text.to_owned());
    };
    let mut head = Head::default();
    for line in hit.text(1).split('\n') {
        let Some(field) = FIELD.find(line.strip_suffix('\r').unwrap_or(line)) else {
            continue;
        };
        let value = trim(field.text(2));
        let value = if let Some(list) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            let list = list.split(',').map(|one| {
                let one = trim(one);
                let bare = one.strip_prefix('"').and_then(|t| t.strip_suffix('"'));
                bare.unwrap_or(one).to_owned()
            });
            Field::List(list.filter(|one| !one.is_empty()).collect())
        } else if matches!(value, "true" | "false") {
            Field::Is(value == "true")
        } else if hits!(r"^-?\d+(\.\d+)?$", value) {
            Field::Number(number(value))
        } else {
            Field::Text(unquoted(value))
        };
        head.set(field.text(1), value);
    }
    (head, text[hit.end()..].to_owned())
}

pub fn render(head: &Head, body: &str) -> String {
    let mut text = String::from("---\n");
    for (name, value) in &head.0 {
        let value = match value {
            Field::List(list) => {
                let list: Vec<String> = list.iter().map(|one| quoted(one)).collect();
                format!("[{}]", list.join(", "))
            }
            Field::Text(text) if WITH_QUOTES.hits(text) => quoted(text),
            other => other.to_string(),
        };
        text.push_str(&format!("{name}: {value}\n"));
    }
    text.push_str("---\n");
    text.push_str(body.trim_start_matches('\n'));
    text
}

// ── The vault ────────────────────────────────────────────────────────────────

/// Why there is no vault now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Away {
    /// No vault was ever named: the notes are switched off.
    pub not_set: bool,
    pub why: String,
}

#[derive(Clone, Debug)]
pub struct Note {
    /// From the vault on, with `/`.
    pub path: String,
    pub head: Head,
    pub body: String,
    /// JARVIS wrote it.
    pub ours: bool,
    pub changed: SystemTime,
}

impl Note {
    pub fn title(&self) -> &str {
        title(&self.path)
    }

    pub fn number(&self) -> String {
        self.head.text("jarvis_id")
    }

    /// Its path below JARVIS's folder.
    pub fn below(&self) -> &str {
        below(&self.path)
    }
}

/// A path of the vault as one below JARVIS's folder.
pub fn below(path: &str) -> &str {
    path.strip_prefix(ROOT)
        .and_then(|p| p.strip_prefix('/'))
        .unwrap_or(path)
}

/// Something to write when the vault is back.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Waiting {
    /// "write" or "append".
    pub op: String,
    pub path: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Head>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default)]
    pub at: String,
}

pub struct Vault {
    named: Option<String>,
    waiting: PathBuf,
}

/// A path as people write it: Windows puts `\\?\` before a real one.
fn plain(path: PathBuf) -> PathBuf {
    let Some(text) = path.to_str() else { return path };
    match text.strip_prefix(r"\\?\UNC\") {
        Some(share) => PathBuf::from(format!(r"\\{share}")),
        None => text.strip_prefix(r"\\?\").map(PathBuf::from).unwrap_or(path),
    }
}

fn real(path: &Path) -> std::io::Result<PathBuf> {
    fs::canonicalize(path).map(plain)
}

/// With `/`, from `root` on.
fn from_root(root: &Path, path: &Path) -> String {
    let rest = path.strip_prefix(root).unwrap_or(path);
    let parts: Vec<_> = rest
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    parts.join("/")
}

/// What was done with a note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    Now,
    /// It said this already.
    Same,
}

impl Vault {
    /// `data`: the folder for what waits (`data/brain`).
    pub fn new(settings: &Settings, data: &Path) -> Self {
        Self {
            named: settings.text("JARVIS_OBSIDIAN_VAULT").map(str::to_owned),
            waiting: data.join("outbox.jsonl"),
        }
    }

    /// The folder of the vault, looked at anew each time. Never a guess.
    ///
    /// # Errors
    /// Why it cannot be used now.
    pub fn open(&self) -> Result<PathBuf, Away> {
        let away = |why: String| Away { not_set: false, why };
        let Some(named) = &self.named else {
            return Err(Away {
                not_set: true,
                why: "JARVIS_OBSIDIAN_VAULT is not set; set it in .env to your Obsidian vault folder".into(),
            });
        };
        let vault = std::path::absolute(named).unwrap_or_else(|_| PathBuf::from(named));
        let vault: PathBuf = vault.components().collect();
        let shown = vault.display();
        let Ok(about) = fs::metadata(&vault) else {
            return Err(away(format!(
                "the vault folder {shown} does not exist (is the drive connected?)"
            )));
        };
        if !about.is_dir() {
            // Often the path of a note. The vault above it is named, and never used without being asked.
            let above = vault.ancestors().skip(1).find(|up| up.join(".obsidian").exists());
            let hint = match above {
                Some(up) => {
                    let up = up.display();
                    format!("; the vault that holds it is {up}: set JARVIS_OBSIDIAN_VAULT={up}")
                }
                None => "; set JARVIS_OBSIDIAN_VAULT to the vault folder (the one that holds .obsidian)".into(),
            };
            return Err(away(format!("{shown} is a file, not a folder{hint}")));
        }
        if !vault.join(".obsidian").exists() {
            return Err(away(format!(
                "{shown} has no .obsidian folder, so it is not an Obsidian vault; open it once in Obsidian, or \
                 correct JARVIS_OBSIDIAN_VAULT"
            )));
        }
        // On a folder of Windows this mark means something else.
        if cfg!(unix) && about.permissions().readonly() {
            return Err(away(format!("JARVIS cannot write to {shown} (permissions)")));
        }
        real(&vault).map_err(|e| away(format!("the vault folder {shown} cannot be read: {e}")))
    }

    /// The place of a path below JARVIS's folder, after every check.
    ///
    /// # Errors
    /// It is no such path, or a link leads out.
    pub fn place(&self, vault: &Path, path: &str) -> Result<PathBuf, String> {
        if let Some(problem) = path_problem(path) {
            return Err(problem);
        }
        let root = self.root(vault)?;
        let place = path
            .replace('\\', "/")
            .split('/')
            .fold(root.clone(), |at, part| at.join(part));
        let there = place.ancestors().skip(1).find(|up| up.exists());
        if let Some(there) = there.filter(|there| there.starts_with(&root)) {
            let inside = real(there).ok().zip(real(&root).ok());
            if !inside.is_some_and(|(there, root)| there.starts_with(root)) {
                return Err(format!("{path} is reached through a link out of the JARVIS folder"));
            }
        }
        Ok(place)
    }

    /// JARVIS's folder, whether it is there or not.
    fn root(&self, vault: &Path) -> Result<PathBuf, String> {
        let root = vault.join(ROOT);
        if fs::symlink_metadata(&root).is_ok() {
            let inside = real(vault).ok().zip(real(&root).ok());
            if !inside.is_some_and(|(vault, root)| root.starts_with(vault)) {
                return Err(format!(
                    "{ROOT} is a link out of the vault; nothing is written through it"
                ));
            }
        }
        Ok(root)
    }

    /// Makes a folder; empty: JARVIS's own. `true` when it was not there.
    ///
    /// # Errors
    /// It is not allowed there, or the disk refuses.
    pub fn make_folder(&self, vault: &Path, path: &str) -> Result<bool, String> {
        let folder = if path.is_empty() {
            self.root(vault)?
        } else {
            self.place(vault, path)?
        };
        if folder.exists() {
            return Ok(false);
        }
        fs::create_dir_all(&folder).map_err(|e| format!("{path}: {e}"))?;
        Ok(true)
    }

    pub fn has(&self, vault: &Path, path: &str) -> bool {
        self.place(vault, path).is_ok_and(|place| place.exists())
    }

    /// A note below JARVIS's folder.
    ///
    /// # Errors
    /// The path is not allowed.
    pub fn ours(&self, vault: &Path, path: &str) -> Result<Option<Note>, String> {
        Ok(read(vault, &self.place(vault, path)?))
    }

    /// Any note of the vault, by its path in it.
    pub fn any(&self, vault: &Path, path: &str) -> Option<Note> {
        let plain = Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
        let file = vault.join(path);
        let inside = plain && real(&file).ok()?.starts_with(real(vault).ok()?);
        inside.then(|| read(vault, &file)).flatten()
    }

    /// Writes a note of JARVIS. What JARVIS did not write is never overwritten.
    ///
    /// # Errors
    /// It is not allowed there, or the disk refuses.
    pub fn write(&self, vault: &Path, path: &str, id: &str, head: &Head, body: &str) -> Result<Written, String> {
        let file = self.place(vault, path)?;
        let there = fs::symlink_metadata(&file).is_ok();
        // A file that is too large or cannot be read is not ours either. The old
        // brain took it for a missing one and wrote over it.
        let ours = |note: Note| note.ours && note.number() == id;
        if there && !read(vault, &file).is_some_and(ours) {
            return Err(format!("{path} is a note JARVIS did not write; it is left unchanged"));
        }
        let mut head = head.clone();
        head.set("jarvis_managed", Field::Is(true));
        head.set("jarvis_id", id);
        let text = redact(&render(&head, body));
        if text.len() > LARGEST_NOTE {
            return Err(format!("{path} would be larger than {} KB", LARGEST_NOTE / 1024));
        }
        if there && fs::read(&file).is_ok_and(|old| old == text.as_bytes()) {
            return Ok(Written::Same);
        }
        files::replace(&file, &text).map_err(|e| format!("{path}: {e}"))?;
        Ok(Written::Now)
    }

    /// Moves a note of JARVIS to a free place.
    ///
    /// # Errors
    /// It is not JARVIS's, or something is there.
    pub fn shift(&self, vault: &Path, from: &str, to: &str) -> Result<(), String> {
        let (old, new) = (self.place(vault, from)?, self.place(vault, to)?);
        if !read(vault, &old).is_some_and(|note| note.ours) {
            return Err(format!("{from} is not a JARVIS note; it is not moved"));
        }
        if new.exists() {
            return Err(format!("{to} already exists; nothing moved"));
        }
        let folder = new.parent().map_or(Ok(()), fs::create_dir_all);
        folder
            .and_then(|()| fs::rename(&old, &new))
            .map_err(|e| format!("{to}: {e}"))
    }

    /// Every note below a folder of the vault (empty: all), JARVIS's and the owner's.
    pub fn list(&self, vault: &Path, under: &str) -> Vec<String> {
        fn walk(vault: &Path, folder: &Path, out: &mut Vec<String>) {
            let Ok(entries) = fs::read_dir(folder) else { return };
            let mut entries: Vec<_> = entries.flatten().collect();
            entries.sort_by_key(fs::DirEntry::file_name);
            for entry in entries {
                if out.len() >= MOST_FILES {
                    return;
                }
                let name = entry.file_name();
                let name = name.to_string_lossy();
                match entry.file_type() {
                    Ok(kind) if kind.is_symlink() => {}
                    Ok(kind) if kind.is_dir() => {
                        if !name.starts_with('.') && !SKIPPED.contains(&&*name) {
                            walk(vault, &entry.path(), out);
                        }
                    }
                    Ok(_) if name.ends_with(".md") => out.push(from_root(vault, &entry.path())),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        let start = under
            .split('/')
            .filter(|part| !part.is_empty())
            .fold(vault.to_owned(), |at, part| at.join(part));
        walk(vault, &start, &mut out);
        out
    }

    // ── What waits for the vault ─────────────────────────────────────────────

    /// # Errors
    /// The disk refuses.
    pub fn wait(&self, mut entry: Waiting) -> Result<(), String> {
        entry.content = redact(&entry.content);
        let line = serde_json::to_string(&entry).map_err(|e| e.to_string())?;
        let folder = self.waiting.parent().map_or(Ok(()), fs::create_dir_all);
        folder
            .and_then(|()| fs::OpenOptions::new().create(true).append(true).open(&self.waiting))
            .and_then(|mut file| file.write_all(format!("{line}\n").as_bytes()))
            .map_err(|e| format!("the note cannot be kept until the vault is back: {e}"))
    }

    fn lines(&self) -> Vec<String> {
        let text = fs::read_to_string(&self.waiting).unwrap_or_default();
        text.lines()
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// How many notes wait.
    pub fn waiting(&self) -> usize {
        self.lines().len()
    }

    /// Writes what waits with `write`. What fails goes on waiting, a damaged line too.
    /// How many were written, how many are left, and why.
    pub fn catch_up(
        &self,
        mut write: impl FnMut(&Path, &Waiting) -> Result<(), String>,
    ) -> (usize, usize, Option<String>) {
        let lines = self.lines();
        if lines.is_empty() {
            return (0, 0, None);
        }
        let vault = match self.open() {
            Ok(vault) => vault,
            Err(away) => return (0, lines.len(), Some(away.why)),
        };
        let (mut written, mut left, mut why) = (0, String::new(), None);
        for line in &lines {
            let done = serde_json::from_str(line)
                .map_err(|e| format!("a waiting note is damaged: {e}"))
                .and_then(|entry| write(&vault, &entry));
            match done {
                Ok(()) => written += 1,
                Err(e) => {
                    left.push_str(line);
                    left.push('\n');
                    why = Some(e);
                }
            }
        }
        if let Err(e) = files::replace(&self.waiting, &left) {
            why = Some(e.to_string());
        }
        (written, lines.len() - written, why)
    }
}

fn read(vault: &Path, file: &Path) -> Option<Note> {
    let about = fs::metadata(file).ok()?;
    if !about.is_file() || about.len() > LARGEST_READ {
        return None;
    }
    let text = String::from_utf8_lossy(&fs::read(file).ok()?).into_owned();
    let (head, body) = parse(&text);
    Some(Note {
        path: from_root(vault, file),
        ours: head.get("jarvis_managed") == Some(&Field::Is(true))
            && matches!(head.get("jarvis_id"), Some(Field::Text(_))),
        head,
        body,
        changed: about.modified().unwrap_or(SystemTime::UNIX_EPOCH),
    })
}
