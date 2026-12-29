//! Where in JARVIS's own code an error came from (`core/sourceLocation.ts`), read
//! from what a program printed of its way there: Python, Node, or a panic of
//! Rust. Nothing is guessed: a text without such lines has no place.

use std::path::{Path, PathBuf};

use jarvis_base::{found, hits, paths, replaced};
use serde::{Deserialize, Serialize};

const FRAMES: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Where {
    Known,
    /// It failed in somebody else's code.
    External,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    pub file: String,
    pub line: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    /// In JARVIS's code, and not in a package.
    #[serde(default)]
    pub in_repo: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub status: Where,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    /// Why there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default)]
    pub frames: Vec<Frame>,
    /// The lines are those of this commit.
    #[serde(default)]
    pub commit: String,
}

impl Place {
    /// The file in JARVIS's code, when it is known.
    pub fn known(&self) -> Option<&str> {
        self.file
            .as_deref()
            .filter(|file| self.status == Where::Known && !file.is_empty())
    }

    /// "voice/tts.py:12", or `None`.
    pub fn line_of(&self) -> Option<String> {
        Some(format!("{}:{}", self.known()?, self.line.unwrap_or_default()))
    }

    pub fn status(&self) -> &'static str {
        match self.status {
            Where::Known => "KNOWN",
            Where::External => "EXTERNAL",
            Where::Unknown => "UNKNOWN",
        }
    }
}

/// JARVIS's code on this PC.
pub struct Code {
    root: String,
    commit: String,
}

impl Code {
    pub fn at(root: &Path) -> Self {
        Self {
            root: root.to_string_lossy().into_owned(),
            commit: commit_of(root).map_or("unknown".into(), |commit| commit.chars().take(12).collect()),
        }
    }

    pub fn commit(&self) -> &str {
        &self.commit
    }

    /// The path from JARVIS's folder on, and whether it is JARVIS's own code.
    fn own(&self, file: &str) -> (String, bool) {
        let file = file.strip_prefix("file://").unwrap_or(file);
        // "file:///C:/…"
        let file = if hits!(r"^/[A-Za-z]:", file) { &file[1..] } else { file };
        let style = paths::HERE;
        if !style.is_absolute(file) || style.is_same(&self.root, file) || !style.is_inside(&self.root, file) {
            return (file.to_owned(), false);
        }
        let whole = style.resolve(&self.root, file);
        let from = style.resolve(&self.root, ".");
        let rest = whole.get(from.len()..).unwrap_or_default().replace('\\', "/");
        let rest = rest.trim_start_matches('/').to_owned();
        let is_ours = !rest.split('/').any(|part| part == "node_modules");
        (rest, is_ours)
    }

    fn frames(&self, text: &str) -> Vec<Frame> {
        let mut frames = Vec::new();
        for line in text.split('\n').map(str::trim) {
            let mut add = |file: &str, line: &str, column: Option<&str>, symbol: Option<&str>| {
                let (file, in_repo) = self.own(file);
                frames.push(Frame {
                    file,
                    line: line.parse().unwrap_or_default(),
                    column: column.and_then(|column| column.parse().ok()),
                    symbol: symbol.filter(|name| !name.is_empty()).map(str::to_owned),
                    in_repo,
                });
            };
            if let Some(hit) = found!(r"^at (?:async )?(.*?) \((.+):(\d+):(\d+)\)$", line) {
                add(hit.text(2), hit.text(3), hit.group(4), hit.group(1));
            } else if let Some(hit) =
                found!(r"^at (?:async )?(.+):(\d+):(\d+)$", line).filter(|hit| !hit.text(1).contains(' '))
            {
                add(hit.text(1), hit.text(2), hit.group(3), None);
            } else if let Some(hit) = found!(r#"^File "(.+)", line (\d+)(?:, in (.+))?$"#, line) {
                add(hit.text(1), hit.text(2), None, hit.group(3));
            } else if let Some(hit) = found!(r"panicked at (.+?\.rs):(\d+):(\d+)(?::|$)", line) {
                // The compiler writes the path from the folder of the Rust code on.
                let file = hit.text(1).replace('\\', "/");
                let is_ours = !file.starts_with('/') && !hits!(r"^[A-Za-z]:|(?:^|/)\.cargo/|^library/", &file);
                frames.push(Frame {
                    file: if is_ours { format!("interface/{file}") } else { file },
                    line: hit.text(2).parse().unwrap_or_default(),
                    column: hit.text(3).parse().ok(),
                    symbol: None,
                    in_repo: is_ours,
                });
            }
        }
        // Python tells the last step last.
        if text.contains("Traceback (most recent call last)") {
            frames.reverse();
        }
        frames
    }

    /// Where an error with this text came from.
    pub fn place(&self, text: &str) -> Place {
        let frames = self.frames(text);
        let commit = self.commit.clone();
        let Some(top) = frames.first() else {
            return Place {
                reason: Some("the error was reported as text, without a stack trace".into()),
                commit,
                ..Place::default()
            };
        };
        let first = frames.iter().find(|frame| frame.in_repo).cloned();
        let reason = format!("every frame is outside JARVIS's source (first: {})", top.file);
        let frames = frames.into_iter().take(FRAMES).collect();
        let Some(first) = first else {
            return Place {
                status: Where::External,
                reason: Some(reason),
                frames,
                commit,
                ..Place::default()
            };
        };
        Place {
            status: Where::Known,
            file: Some(first.file),
            line: Some(first.line),
            column: first.column,
            symbol: first.symbol,
            reason: None,
            frames,
            commit,
        }
    }
}

/// The commit that is checked out, read without git.
fn commit_of(root: &Path) -> Option<String> {
    let read = |path: PathBuf| std::fs::read_to_string(path).ok();
    let mut git = root.join(".git");
    if git.is_file() {
        // A second folder of the same repository: the file names the real place.
        let text = read(git.clone())?;
        git = root.join(found!(r"gitdir:\s*(.+)", &text)?.text(1).trim());
    }
    let head = read(git.join("HEAD"))?;
    let head = head.trim();
    let is_commit = |text: &str| hits!(r"^[0-9a-f]{40}$", text);
    if is_commit(head) {
        return Some(head.to_owned());
    }
    let name = found!(r"^ref:\s*(.+)$", head)?.text(1).to_owned();
    let shared = read(git.join("commondir")).map_or(git.clone(), |text| git.join(text.trim()));
    if let Some(commit) = read(git.join(&name)).or_else(|| read(shared.join(&name))) {
        return Some(commit.trim().to_owned());
    }
    let packed = read(shared.join("packed-refs"))?;
    let commit = packed.lines().find_map(|line| line.strip_suffix(&format!(" {name}")))?;
    is_commit(commit).then(|| commit.to_owned())
}

/// Folds what is written on several lines, for one line.
pub(crate) fn one_line(text: &str) -> String {
    replaced!(text, r"\s+", "g", " ").trim().to_owned()
}
