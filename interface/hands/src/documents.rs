//! The owner's documents, found by their meaning (`rag/`): `ingest_documents`
//! and `search_documents`. A text is kept in pieces, each with the file it is
//! from; what has no source is never given as an answer.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use jarvis_base::numbers::trim;
use jarvis_base::replaced;
use jarvis_base::time::now_ms;
use jarvis_guard::files::is_secret;
use jarvis_guard::risk::Args;
use jarvis_memory::files::replace;
use jarvis_memory::index::Index;
use jarvis_models::talk::Later;
use jarvis_tools::{Tool, Work};
use serde::{Deserialize, Serialize};

use crate::report::{as_number, said};

/// About 512 words' worth, with a part of the piece before.
const PIECE: usize = 2_048;
const OVERLAP: usize = 256;
const LARGEST: u64 = 16 * 1024 * 1024;
const MOST_FILES: usize = 2_000;
/// Farther away than this it is no answer.
const NEAR: f64 = 0.25;
const KEYS: &str =
    "JARVIS does not read, index or send files that hold keys, tokens or passwords (judged by the name).";

/// A text in pieces, cut between its paragraphs where that is possible.
pub fn pieces(text: &str) -> Vec<String> {
    let plain = text.replace("\r\n", "\n");
    let plain = trim(&plain);
    let units = |text: &str| -> Vec<u16> { text.encode_utf16().collect() };
    let whole = |units: &[u16]| trim(&String::from_utf16_lossy(units)).to_owned();
    let mut all: Vec<String> = Vec::new();
    let mut now: Vec<u16> = Vec::new();
    for part in jarvis_base::pattern::Pattern::fixed(r"\n{2,}", "").split(plain) {
        let part = units(trim(part.unwrap_or_default()));
        if part.is_empty() {
            continue;
        }
        let ends = |all: &mut Vec<String>, now: &mut Vec<u16>| {
            let body = whole(now);
            if !body.is_empty() {
                let body_units = units(&body);
                *now = body_units[body_units.len().saturating_sub(OVERLAP)..].to_vec();
                all.push(body);
            }
        };
        if part.len() > PIECE {
            ends(&mut all, &mut now);
            for at in (0..part.len()).step_by(PIECE - OVERLAP) {
                all.push(whole(&part[at..part.len().min(at + PIECE)]));
            }
            now.clear();
            continue;
        }
        if !now.is_empty() && now.len() + part.len() + 2 > PIECE {
            ends(&mut all, &mut now);
        }
        if !now.is_empty() {
            now.extend([10, 10]);
        }
        now.extend(part);
    }
    all.push(whole(&now));
    all.retain(|piece| !piece.is_empty());
    all
}

/// SHA-1, only to give a file the same name as before. Nothing is protected by it.
fn sha1(text: &str) -> String {
    let mut bytes = text.as_bytes().to_vec();
    let bits = (bytes.len() as u64) * 8;
    bytes.push(0x80);
    while bytes.len() % 64 != 56 {
        bytes.push(0);
    }
    bytes.extend(bits.to_be_bytes());
    let mut sum: [u32; 5] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    for block in bytes.chunks_exact(64) {
        let mut words: Vec<u32> = block
            .chunks_exact(4)
            .map(|four| four.iter().fold(0, |word, byte| (word << 8) | u32::from(*byte)))
            .collect();
        for i in 16..80 {
            words.push((words[i - 3] ^ words[i - 8] ^ words[i - 14] ^ words[i - 16]).rotate_left(1));
        }
        let [mut a, mut b, mut c, mut d, mut e] = sum;
        for (i, word) in words.iter().enumerate() {
            let (mix, add) = match i / 20 {
                0 => ((b & c) | (!b & d), 0x5A82_7999),
                1 => (b ^ c ^ d, 0x6ED9_EBA1),
                2 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6_u32),
            };
            let next = a
                .rotate_left(5)
                .wrapping_add(mix)
                .wrapping_add(e)
                .wrapping_add(add)
                .wrapping_add(*word);
            (a, b, c, d, e) = (next, a, b.rotate_left(30), c, d);
        }
        for (sum, now) in sum.iter_mut().zip([a, b, c, d, e]) {
            *sum = sum.wrapping_add(now);
        }
    }
    sum.iter().map(|word| format!("{word:08x}")).collect()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Piece {
    fact_id: String,
    source: String,
    chunk_index: usize,
    text: String,
    ingested_at: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    version: u32,
    chunks: BTreeMap<String, Piece>,
}

pub struct Documents {
    index: Arc<dyn Index>,
    /// `data/rag/manifest.json`, which the old brain reads too.
    file: PathBuf,
    turn: std::sync::Mutex<()>,
}

/// What became of taking documents in.
#[derive(Default)]
struct Taken {
    files: usize,
    pieces: usize,
    left_out: Vec<(String, String)>,
}

fn ending(path: &Path) -> String {
    let ending = path.extension().map(|ending| ending.to_string_lossy().to_lowercase());
    ending.map(|ending| format!(".{ending}")).unwrap_or_default()
}

fn is_text(path: &Path) -> bool {
    matches!(
        ending(path).as_str(),
        ".txt" | ".md" | ".markdown" | ".json" | ".csv" | ".log"
    )
}

/// The documents in a folder and below. A link is not followed: it can lead out of JARVIS's folder.
fn found(folder: &Path, all: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(kind) = entry.file_type() else { continue };
        if name.starts_with('.') || name == "node_modules" || all.len() >= MOST_FILES {
            continue;
        }
        if kind.is_dir() {
            found(&entry.path(), all);
        } else if kind.is_file() && is_text(&entry.path()) {
            all.push(entry.path());
        }
    }
}

fn read(path: &Path) -> Result<String, String> {
    let ending = ending(path);
    if matches!(ending.as_str(), ".pdf" | ".docx" | ".doc" | ".pptx" | ".xlsx") {
        return Err(format!(
            "{ending} is not supported — no parser for it is installed. Convert the file to .txt or .md first."
        ));
    }
    if !is_text(path) {
        let ending = if ending.is_empty() { "(none)" } else { &ending };
        return Err(format!("Unsupported file type \"{ending}\"."));
    }
    let not = |e: std::io::Error| format!("Could not read the file: {e}");
    if std::fs::metadata(path).map_err(not)?.len() > LARGEST {
        return Err(format!("larger than {} MB", LARGEST >> 20));
    }
    let bytes = std::fs::read(path).map_err(not)?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(if ending == ".md" || ending == ".markdown" {
        let text = replaced!(&text, r"```[\s\S]*?```", "g", " ");
        replaced!(&text, r"^#{1,6}\s+", "gm", "")
    } else {
        text
    })
}

impl Documents {
    /// `data`: JARVIS's data folder.
    pub fn new(index: Arc<dyn Index>, data: &Path) -> Self {
        Self {
            index,
            file: data.join("rag").join("manifest.json"),
            turn: std::sync::Mutex::default(),
        }
    }

    fn kept(&self) -> Kept {
        let text = std::fs::read(&self.file).unwrap_or_default();
        let kept: Kept = serde_json::from_slice(&text).unwrap_or_default();
        if kept.version == 1 { kept } else { Kept::default() }
    }

    fn keep(&self, pieces: Vec<Piece>) -> Result<(), String> {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        let mut kept = self.kept();
        kept.version = 1;
        kept.chunks
            .extend(pieces.into_iter().map(|piece| (piece.fact_id.clone(), piece)));
        let text = serde_json::to_string_pretty(&kept).map_err(|e| e.to_string())?;
        replace(&self.file, &text).map_err(|e| e.to_string())
    }

    async fn take_in(&self, work: &Work, raw: &str) -> Result<Taken, String> {
        let (path, jarvis, style) = {
            let files = work.guard().files();
            let path = files.in_jarvis(raw, false)?;
            // Where it really is, too.
            if !files
                .folders
                .style
                .is_inside(&files.real(&files.folders.jarvis), &files.real(&path))
            {
                return Err("Path is outside the project workspace.".into());
            }
            (
                PathBuf::from(path),
                PathBuf::from(&files.folders.jarvis),
                files.folders.style,
            )
        };
        let Ok(about) = std::fs::metadata(&path) else {
            return Err(format!("Nothing at \"{raw}\"."));
        };
        let mut files = Vec::new();
        if about.is_dir() {
            let folder = path.clone();
            let look = tokio::task::spawn_blocking(move || {
                let mut all = Vec::new();
                found(&folder, &mut all);
                all
            });
            files = look.await.map_err(|e| e.to_string())?;
        } else {
            files.push(path);
        }
        if files.is_empty() {
            return Err("No supported documents found (.txt, .md, .json, .csv, .log).".into());
        }
        let mut taken = Taken::default();
        for file in files {
            let source = file.strip_prefix(&jarvis).unwrap_or(&file);
            let source = source.to_string_lossy().replace('\\', "/");
            let text = if is_secret(style, &file.to_string_lossy()) {
                Err(KEYS.to_owned())
            } else {
                let file = file.clone();
                let text = tokio::task::spawn_blocking(move || read(&file)).await;
                text.map_err(|e| e.to_string())?
            };
            let pieces = match text {
                Err(why) => {
                    taken.left_out.push((source, why));
                    continue;
                }
                Ok(text) => pieces(&text),
            };
            if pieces.is_empty() {
                taken.left_out.push((source, "empty after parsing".into()));
                continue;
            }
            let id = first_12(&sha1(&source));
            let mut done = Vec::new();
            for (n, text) in pieces.into_iter().enumerate() {
                if work.stop.is_stopped() {
                    taken.left_out.push((source.clone(), "stopped before its end".into()));
                    break;
                }
                let fact_id = format!("doc:{id}:{n}");
                match self.index.add(&text, &fact_id).await {
                    Err(why) => taken
                        .left_out
                        .push((format!("{source}#{n}"), format!("embedding failed: {why}"))),
                    Ok(()) => done.push(Piece {
                        fact_id,
                        source: source.clone(),
                        chunk_index: n,
                        text,
                        ingested_at: now_ms(),
                    }),
                }
            }
            if !done.is_empty() {
                let n = done.len();
                self.keep(done)
                    .map_err(|why| format!("what was read could not be kept: {why}"))?;
                taken.files += 1;
                taken.pieces += n;
            }
            if work.stop.is_stopped() {
                break;
            }
        }
        Ok(taken)
    }

    async fn find(&self, question: &str, most: usize) -> Result<String, String> {
        let near = self.index.search(question, most * 3).await?;
        let kept = self.kept();
        let passages = near
            .iter()
            .filter(|near| near.score >= NEAR)
            .filter_map(|near| Some((kept.chunks.get(near.id.as_deref()?)?, near.score)))
            .take(most);
        let shown: Vec<String> = passages
            .enumerate()
            .map(|(i, (piece, score))| {
                let (source, n) = (&piece.source, piece.chunk_index);
                format!("[{}] {source} (chunk {n}, score {score:.2})\n{}", i + 1, piece.text)
            })
            .collect();
        if !shown.is_empty() {
            return Ok(format!(
                "Found {} relevant passage(s):\n\n{}",
                shown.len(),
                shown.join("\n\n")
            ));
        }
        let mut sources: Vec<&str> = kept.chunks.values().map(|piece| piece.source.as_str()).collect();
        sources.sort_unstable();
        sources.dedup();
        Ok(match sources.len() {
            0 => "No documents have been ingested yet, sir. Use ingest_documents with a file or folder path first."
                .into(),
            n => format!("Nothing in the {n} ingested document(s) matched that, sir."),
        })
    }
}

fn first_12(text: &str) -> String {
    text.chars().take(12).collect()
}

fn text_of(args: &Args, name: &str) -> String {
    let value = args.get(name).filter(|value| !value.is_null());
    trim(&value.map(|value| said(Some(value))).unwrap_or_default()).to_owned()
}

/// `ingest_documents`
pub struct TakeIn(pub Arc<Documents>);

impl Tool for TakeIn {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let path = text_of(&work.args, "path");
            if path.is_empty() {
                return Ok("Error: ingest_documents requires a path.".into());
            }
            let taken = match self.0.take_in(&work, &path).await {
                Ok(taken) => taken,
                Err(why) => return Ok(format!("Error: {why}")),
            };
            let left_out = &taken.left_out;
            if taken.pieces == 0 {
                // One file was named: then the reason is the answer.
                return Ok(match left_out.as_slice() {
                    [(source, why)] => format!("Error: {source}: {why}"),
                    _ => "Error: nothing could be ingested.".into(),
                });
            }
            let mut told = vec![format!(
                "Ingested {} chunk(s) from {} file(s), sir.",
                taken.pieces, taken.files
            )];
            if !left_out.is_empty() {
                told.push(format!("Skipped {}:", left_out.len()));
                told.extend(left_out.iter().take(5).map(|(path, why)| format!("  - {path}: {why}")));
            }
            Ok(told.join("\n"))
        })
    }

    /// Each piece takes a moment on a slow PC.
    fn needs(&self, _: &Args) -> Option<Duration> {
        Some(Duration::from_secs(300))
    }
}

/// `search_documents`
pub struct FindIn(pub Arc<Documents>);

impl Tool for FindIn {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let question = text_of(&work.args, "query");
            if question.is_empty() {
                return Ok("Error: search_documents requires a query.".into());
            }
            let most = work.args.get("topK").map_or(4.0, |n| as_number(Some(n)));
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let most = if most > 0.0 { most.min(20.0).ceil() as usize } else { 4 };
            // Nobody answers is not "nothing matched".
            Ok(self.0.find(&question, most).await.unwrap_or_else(|why| {
                format!("Error: document search is unavailable right now — {why}. Try again in a moment, sir.")
            }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::sha1;

    #[test]
    fn a_file_has_the_same_name_as_before() {
        assert_eq!(sha1("abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(sha1(""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        let long = "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        assert_eq!(sha1(long), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
    }
}
