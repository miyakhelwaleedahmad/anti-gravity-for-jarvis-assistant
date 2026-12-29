//! A patch as the model writes it, and what is looked at before anything of it
//! runs (`core/worktreeExecutor.ts`, `parseAuthorReply` of `core/codeRepair.ts`).

use jarvis_base::text::length;
use jarvis_base::{found, hits, pattern, replaced};
use serde::Serialize;
use serde_json::Value;

use crate::paths;

/// A longer file is changed by edits only: a long answer can be cut off, and the
/// rest of the file would be lost.
pub const MOST_WHOLE: usize = 20_000;

/// `old`, copied from the file and there once, becomes `new`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Edit {
    pub old: String,
    pub new: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    /// A new file, or a small one.
    Content(String),
    Edits(Vec<Edit>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    pub path: String,
    #[serde(flatten)]
    pub what: What,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Patch {
    pub files: Vec<Change>,
    /// The test that fails before and passes after.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub test_name: Option<String>,
    pub explanation: String,
}

/// The edits, each on what the ones before it left. A file with the line ends of
/// Windows also takes edits without them, and keeps its own.
///
/// # Errors
/// One of them has no place, or more than one.
pub fn apply(file: &str, text: &str, edits: &[Edit]) -> Result<String, String> {
    let mut out = text.to_owned();
    for (i, edit) in edits.iter().enumerate() {
        let which = format!("{file}: edit {}", i + 1);
        if edit.old.is_empty() {
            return Err(format!("{which} has empty old text"));
        }
        let (mut from, mut to) = (edit.old.clone(), edit.new.clone());
        if out.contains("\r\n") && !from.contains("\r\n") {
            from = from.replace('\n', "\r\n");
            to = to.replace("\r\n", "\n").replace('\n', "\r\n");
        }
        let Some(at) = out.find(&from) else {
            return Err(format!("{which}: the old text was not found in the file"));
        };
        let next = at + out[at..].chars().next().map_or(1, char::len_utf8);
        if out[next..].contains(&from) {
            return Err(format!(
                "{which}: the old text is found more than once; include more of the lines around it"
            ));
        }
        out.replace_range(at..at + from.len(), &to);
    }
    Ok(out)
}

/// As JavaScript makes a text of a value.
fn word(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// What is inside a fence of a model's answer.
pub fn unfenced(text: &str) -> &str {
    let text = text.trim();
    let text = text
        .strip_prefix("```json")
        .or_else(|| text.strip_prefix("```"))
        .unwrap_or(text);
    text.strip_suffix("```").unwrap_or(text).trim()
}

/// # Errors
/// The answer is no patch.
pub fn read(reply: &str) -> Result<Patch, String> {
    let body: Value = serde_json::from_str(unfenced(reply)).map_err(|e| format!("not JSON: {e}"))?;
    let files = body["files"].as_array().filter(|files| !files.is_empty());
    let files = files.ok_or("the author returned no files")?;
    let read = files.iter().enumerate().map(|(i, one)| {
        let path = word(&one["path"]);
        let what = if let Some(edits) = one["edits"].as_array() {
            let mut read = Vec::new();
            for (j, edit) in edits.iter().enumerate() {
                let old = word(&edit["old"]);
                if old.is_empty() {
                    return Err(format!("file {} ({path}): edit {} has empty old text", i + 1, j + 1));
                }
                let new = word(&edit["new"]);
                read.push(Edit { old, new });
            }
            What::Edits(read)
        } else if let Some(content) = one["content"].as_str() {
            What::Content(content.to_owned())
        } else {
            return Err(format!("file {} ({path}) has neither edits nor content", i + 1));
        };
        Ok(Change { path, what })
    });
    let files = read.collect::<Result<_, _>>()?;
    let test = word(&body["testName"]);
    let test = test.rsplit('/').next().unwrap_or_default();
    let test = test.trim_end_matches(".ts").trim_end_matches(".rs");
    Ok(Patch {
        files,
        test_name: (!test.is_empty()).then(|| test.to_owned()),
        explanation: word(&body["explanation"]),
    })
}

/// Whether a whole file may take the place of one that is there.
///
/// # Errors
/// It is too long for that.
pub fn may_be_whole(file: &str, now: &str) -> Result<(), String> {
    let size = length(now);
    if size > MOST_WHOLE {
        return Err(format!(
            "{file} has {size} characters; change an existing file this large with edits, not its whole content (a long answer can be cut off)"
        ));
    }
    Ok(())
}

/// A file git says is changed: "M", "A" or "D", and its path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Touched {
    pub status: String,
    pub path: String,
}

fn is_rust(file: &str) -> bool {
    file.to_lowercase().ends_with(".rs")
}

fn is_test(file: &str) -> bool {
    hits!(
        r"^tests/|(?:^|/)test_[^/]+\.py$|\.(?:test|spec)\.[jt]s$|^interface/(?:[^/]+/)?tests/",
        file
    )
}

/// Rust has tests in the files themselves, so every file is looked at.
fn has_tests(file: &str) -> bool {
    is_test(file) || is_rust(file)
}

fn checks(file: &str, line: &str) -> bool {
    if is_rust(file) {
        return hits!(r"\b(?:debug_)?assert\w*!|#\[(?:\w+::)?test\b|#\[should_panic", line);
    }
    hits!(r"\b(?:ok|assert\w*|expect|check)\s*\(|\bassert\b", line)
}

fn skips(file: &str, line: &str) -> bool {
    if is_rust(file) {
        return hits!(r"#!?\[(?:cfg_attr\([^)]*)?\s*ignore\b|process::exit\(\s*0\s*\)", line);
    }
    hits!(
        r"\.skip\s*\(|\bxit\s*\(|\bit\.only\b|\b(?:test|describe)\.skip\b|@pytest\.mark\.skip|\bSKIP\b|process\.exit\(\s*0\s*\)",
        line
    )
}

pattern!(NUMBER, r"\d[\d_]*", "g");

fn most(line: &str) -> f64 {
    let mut most = 0.0_f64;
    let _ = NUMBER.replace_with(line, |hit| {
        most = most.max(hit.text(0).replace('_', "").parse().unwrap_or(0.0));
        String::new()
    });
    most
}

/// The lines that went and came, for each file in the order of the patch.
struct Lines {
    file: String,
    gone: Vec<String>,
    come: Vec<String>,
}

fn lines(diff: &str) -> Vec<Lines> {
    let mut all: Vec<Lines> = Vec::new();
    // Before the first file, as after it: lines without a file belong to none.
    let mut in_head = true;
    for line in diff.split('\n') {
        if let Some(hit) = found!(r"^diff --git a/(.+?) b/", line) {
            all.push(Lines {
                file: hit.text(1).to_owned(),
                gone: Vec::new(),
                come: Vec::new(),
            });
            in_head = true;
            continue;
        }
        if line.starts_with("@@") {
            in_head = false;
            continue;
        }
        let Some(now) = all.last_mut().filter(|_| !in_head) else {
            continue;
        };
        if let Some(gone) = line.strip_prefix('-') {
            now.gone.push(gone.to_owned());
        } else if let Some(come) = line.strip_prefix('+') {
            now.come.push(come.to_owned());
        }
    }
    all
}

/// Ways in which a patch makes a test pass and repairs nothing, one line for
/// each. Nothing: the patch is clean.
pub fn look(files: &[Touched], diff: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for file in files {
        found.extend(paths::problem(&file.path));
        if file.status.starts_with('D') && is_test(&file.path) {
            found.push(format!("deletes the test file {}", file.path));
        }
    }
    let all = lines(diff);
    for Lines { file, gone, come } in all.iter().filter(|one| has_tests(&one.file)) {
        let is_moved = |line: &str| come.iter().any(|new| new.trim() == line.trim());
        let lost = gone.iter().filter(|line| checks(file, line) && !is_moved(line)).count();
        let new = come.iter().filter(|line| checks(file, line)).count();
        if lost > new {
            found.push(format!("{file}: removes {} assertion(s)", lost - new));
        }
        let was_there = |line: &str| gone.iter().any(|old| old.trim() == line.trim());
        if come.iter().any(|line| skips(file, line) && !was_there(line)) {
            found.push(format!("{file}: adds a skip or an early successful exit"));
        }
        if is_rust(file)
            && come
                .iter()
                .any(|line| hits!(r"\bunsafe\b|\ballow\([^)]*unsafe_code", line) && !was_there(line))
        {
            found.push(format!("{file}: adds unsafe code"));
        }
    }
    // The same line with a larger number.
    let shape = |line: &str| replaced!(line, r"\d[\d_]*", "g", "#").trim().to_owned();
    for Lines { file, gone, come } in &all {
        for old in gone.iter().filter(|line| {
            hits!("time.?out|_ms\\b|Ms\\b|deadline|wait", "i", line)
                || (is_rust(file) && hits!(r"Duration::from_|_LIMIT\b|\blimit\b", "i", line))
        }) {
            let before = most(old);
            for new in come.iter().filter(|new| shape(new) == shape(old)) {
                let after = most(new);
                if after > before {
                    found.push(format!(
                        "{file}: raises a time limit ({before} → {after}) without a finding that says why"
                    ));
                }
            }
        }
    }
    let mut once: Vec<String> = Vec::new();
    for one in found {
        if !once.contains(&one) {
            once.push(one);
        }
    }
    once
}
