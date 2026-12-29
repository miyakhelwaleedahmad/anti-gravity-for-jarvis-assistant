//! The texts and their meanings, in the two files the Python program made
//! (`data/vector/texts.json`, `embeddings.npy`), so either of them can read what
//! the other wrote.

use std::path::{Path, PathBuf};

use jarvis_base::files;
use jarvis_base::settings::Settings;
use jarvis_base::text::first;
use serde_json::{Value, json};

use super::model::{Meaning, NAMES, nearness};
use crate::index::Near;
use crate::polarity::says_no;

/// One text that is kept.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub text: String,
    /// The fact it is, or the part of a document ("doc:…").
    pub id: Option<String>,
    meaning: Vec<f32>,
}

/// What became of a text that was to be kept.
#[derive(Clone, Debug, PartialEq)]
pub enum Added {
    New,
    /// It is there already.
    Same,
    /// This one says nearly the same, the same way round.
    Near(String),
}

pub struct Store {
    folder: PathBuf,
    name: String,
    is_kept: bool,
    /// The same text is kept once.
    once: bool,
    /// So near is the same.
    same: f32,
    least: f32,
    all: Vec<Kept>,
    is_read: bool,
    pub is_changed: bool,
}

fn number(settings: &Settings, name: &str, usual: f32) -> f32 {
    settings
        .text(name)
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(usual)
}

impl Store {
    /// `folder`: `data/vector`, unless the owner named another.
    pub fn new(data: &Path, settings: &Settings) -> Self {
        let own = settings.text("JARVIS_VECTOR_STORE_DIR").map(PathBuf::from);
        let is = |name: &str| settings.raw(name).is_none_or(|text| text.eq_ignore_ascii_case("true"));
        Self {
            folder: own.unwrap_or_else(|| data.join("vector")),
            name: settings.text("EMBEDDING_MODEL").unwrap_or(NAMES[0]).to_owned(),
            is_kept: is("JARVIS_VECTOR_PERSIST"),
            once: is("VECTOR_EXACT_DEDUP"),
            same: number(settings, "VECTOR_NEAR_DEDUP_THRESHOLD", 0.97),
            least: number(settings, "VECTOR_MIN_SCORE", 0.0),
            all: Vec::new(),
            is_read: false,
            is_changed: false,
        }
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn all(&self) -> &[Kept] {
        &self.all
    }

    /// The nearest first.
    pub fn search(&self, meaning: &[f32], most: usize) -> Vec<Near> {
        let mut found: Vec<(f32, &Kept)> = self
            .all
            .iter()
            .filter(|one| one.meaning.len() == meaning.len())
            .map(|one| (nearness(&one.meaning, meaning), one))
            .filter(|(score, _)| *score >= self.least)
            .collect();
        found.sort_by(|(a, _), (b, _)| b.total_cmp(a));
        let found = found.into_iter().take(most);
        found
            .map(|(score, one)| Near {
                text: one.text.clone(),
                id: one.id.clone(),
                score: f64::from(score),
            })
            .collect()
    }

    pub fn add(&mut self, text: &str, id: Option<&str>, model: &dyn Meaning) -> Added {
        if self.once && self.all.iter().any(|one| one.text == text) {
            return Added::Same;
        }
        let meaning = model.of(text);
        // A fact and its opposite are close to the model, and not the same.
        let is_no = says_no(text);
        let same = self
            .all
            .iter()
            .filter(|one| one.meaning.len() == meaning.len() && says_no(&one.text) == is_no)
            .map(|one| (nearness(&one.meaning, &meaning), one))
            .filter(|(score, _)| *score >= self.same)
            .max_by(|(a, _), (b, _)| a.total_cmp(b));
        if let Some((_, one)) = same {
            return Added::Near(one.text.clone());
        }
        self.all.push(Kept {
            text: text.to_owned(),
            id: id.map(str::to_owned),
            meaning,
        });
        self.is_changed = true;
        Added::New
    }

    pub fn remove(&mut self, text: &str) -> bool {
        let Some(at) = self.all.iter().position(|one| one.text == text) else {
            return false;
        };
        self.all.remove(at);
        self.is_changed = true;
        true
    }

    /// Reads what was kept, once. Nothing is taken when anything does not fit:
    /// then the facts are added anew, and no fact is lost.
    pub fn open(&mut self) {
        if self.is_read {
            return;
        }
        self.is_read = true;
        match self.read() {
            Ok(count) => tracing::debug!("{count} meanings were kept"),
            Err(why) => tracing::info!("no meanings were read: {why}"),
        }
    }

    /// Lets go of the meanings of another model.
    pub fn fit(&mut self, width: usize) {
        let before = self.all.len();
        self.all.retain(|one| one.meaning.len() == width);
        if self.all.len() < before {
            tracing::info!("the meanings were of another model; they are made anew");
            self.is_changed = true;
        }
    }

    fn read(&mut self) -> Result<usize, String> {
        if !self.is_kept {
            return Err("nothing is kept (JARVIS_VECTOR_PERSIST)".into());
        }
        let file = |name: &str| std::fs::read(self.folder.join(name));
        let (Ok(texts), Ok(numbers)) = (file("texts.json"), file("embeddings.npy")) else {
            return Err("nothing was kept yet".into());
        };
        let texts: Value = serde_json::from_slice(&texts).map_err(|e| format!("texts.json: {e}"))?;
        let list = texts["texts"].as_array().ok_or("texts.json has no texts")?;
        let ids = texts["fact_ids"].as_array().filter(|ids| !ids.is_empty());
        let (rows, own, numbers) = numbers_of(&numbers)?;
        if rows != list.len() || ids.is_some_and(|ids| ids.len() != rows) {
            return Err(format!("{} texts and {rows} meanings do not fit together", list.len()));
        }
        let mut all = Vec::with_capacity(rows);
        for (at, text) in list.iter().enumerate() {
            all.push(Kept {
                text: text
                    .as_str()
                    .ok_or("texts.json holds something that is no text")?
                    .to_owned(),
                id: ids.and_then(|ids| ids[at].as_str()).map(str::to_owned),
                meaning: numbers[at * own..][..own].to_owned(),
            });
        }
        self.all = all;
        Ok(rows)
    }

    /// Both files, each whole or not at all.
    ///
    /// # Errors
    /// The disk says no.
    pub fn save(&mut self, now_ms: u64) -> std::io::Result<()> {
        if !self.is_kept {
            self.is_changed = false;
            return Ok(());
        }
        std::fs::create_dir_all(&self.folder)?;
        let width = self.all.first().map_or(0, |one| one.meaning.len());
        let texts: Vec<&str> = self.all.iter().map(|one| one.text.as_str()).collect();
        let ids: Vec<Option<&str>> = self.all.iter().map(|one| one.id.as_deref()).collect();
        let about = json!({
            "version": 1, "model": self.name, "dim": width, "count": texts.len(),
            "texts": texts, "fact_ids": ids, "saved_at": now_ms as f64 / 1_000.0,
        });
        let numbers = self.folder.join("embeddings.npy");
        files::replace(&self.folder.join("texts.json"), &about.to_string())?;
        if self.all.is_empty() {
            match std::fs::remove_file(&numbers) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        } else {
            let fresh = self.folder.join("embeddings.npy.tmp");
            let all = self.all.iter().flat_map(|one| &one.meaning);
            std::fs::write(&fresh, as_numbers(self.all.len(), width, all))?;
            std::fs::rename(&fresh, &numbers)?;
        }
        self.is_changed = false;
        Ok(())
    }
}

const MAGIC: &[u8] = b"\x93NUMPY";

/// A table in NumPy's own form, version 1.0.
fn as_numbers<'a>(rows: usize, width: usize, all: impl Iterator<Item = &'a f32>) -> Vec<u8> {
    let mut head = format!("{{'descr': '<f4', 'fortran_order': False, 'shape': ({rows}, {width}), }}");
    // The numbers begin at a multiple of 64.
    let length = MAGIC.len() + 4 + head.len() + 1;
    head.extend(std::iter::repeat_n(' ', length.next_multiple_of(64) - length));
    head.push('\n');
    let mut out = Vec::with_capacity(128 + rows * width * 4);
    out.extend(MAGIC);
    out.extend([1, 0]);
    out.extend((head.len() as u16).to_le_bytes());
    out.extend(head.as_bytes());
    out.extend(all.flat_map(|x| x.to_le_bytes()));
    out
}

/// Rows, columns and the numbers of a NumPy file.
fn numbers_of(bytes: &[u8]) -> Result<(usize, usize, Vec<f32>), String> {
    let not = || "embeddings.npy is of a kind JARVIS does not know".to_owned();
    let is_one = bytes.starts_with(MAGIC) && bytes.len() > 12;
    let (from, length) = match bytes.get(6).filter(|_| is_one) {
        Some(1) => (10_usize, usize::from(u16::from_le_bytes([bytes[8], bytes[9]]))),
        Some(2 | 3) => (
            12,
            u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize,
        ),
        _ => return Err(not()),
    };
    let head = bytes.get(from..from.saturating_add(length)).ok_or_else(not)?;
    let head = String::from_utf8_lossy(head);
    let shape = jarvis_base::found!(r"'shape': \((\d+), (\d+)\)", &head).ok_or_else(not)?;
    if !head.contains("'<f4'") || !head.contains("'fortran_order': False") {
        return Err(not());
    }
    let of = |text: &str| text.parse::<usize>().map_err(|_| not());
    let (rows, width) = (of(shape.text(1))?, of(shape.text(2))?);
    let numbers = &bytes[from + length..];
    let size = rows.checked_mul(width).and_then(|count| count.checked_mul(4));
    if size != Some(numbers.len()) {
        return Err(format!("embeddings.npy is not whole ({})", first(&head, 80).trim()));
    }
    let numbers = numbers.chunks_exact(4);
    Ok((
        rows,
        width,
        numbers.map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]])).collect(),
    ))
}
