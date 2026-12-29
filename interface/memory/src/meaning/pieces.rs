//! A text in the pieces the model knows, as BERT's own word splitter makes them:
//! small letters, no accents, words, and for a word that is not known the
//! longest parts of it that are.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde_json::Value;

/// The model reads no more at once, its two marks included.
pub const MOST: usize = 256;
/// A longer word is not known.
const LONGEST_WORD: usize = 100;

/// What becomes of single letters. Made by `tests/record/meaning.py` from the
/// program that made the vectors until now.
struct Letters {
    gone: Vec<(u32, u32)>,
    space: Vec<(u32, u32)>,
    alone: Vec<(u32, u32)>,
    sign: Vec<(u32, u32)>,
    becomes: HashMap<char, String>,
}

static LETTERS: LazyLock<Letters> = LazyLock::new(|| {
    let mut of: HashMap<&str, &str> = HashMap::new();
    of.extend(
        include_str!("letters.txt")
            .lines()
            .filter_map(|line| line.split_once(' ')),
    );
    let code = |text: &str| u32::from_str_radix(text, 16).unwrap_or(u32::MAX);
    let ranges = |kind: &str| {
        let all = of.get(kind).copied().unwrap_or_default().split(' ');
        let read = all.map(|one| {
            one.split_once('-')
                .map_or((code(one), code(one)), |(a, b)| (code(a), code(b)))
        });
        read.collect()
    };
    let becomes = of.get("becomes").copied().unwrap_or_default().split(' ');
    let becomes = becomes.filter_map(|one| {
        let (from, to) = one.split_once('=')?;
        let to: Option<String> = to.split('+').map(|one| char::from_u32(code(one))).collect();
        Some((char::from_u32(code(from))?, to?))
    });
    Letters {
        gone: ranges("gone"),
        space: ranges("space"),
        alone: ranges("alone"),
        sign: ranges("sign"),
        becomes: becomes.collect(),
    }
});

fn is_in(ranges: &[(u32, u32)], c: char) -> bool {
    let code = u32::from(c);
    let at = ranges.partition_point(|(_, last)| *last < code);
    ranges.get(at).is_some_and(|(first, _)| *first <= code)
}

/// A Korean syllable as its two or three letters.
fn korean(c: char) -> Option<[Option<char>; 3]> {
    let at = u32::from(c).checked_sub(0xAC00).filter(|at| *at < 11_172)?;
    let last = at % 28;
    Some([
        char::from_u32(0x1100 + at / 588),
        char::from_u32(0x1161 + at % 588 / 28),
        (last > 0).then(|| char::from_u32(0x11A7 + last)).flatten(),
    ])
}

/// Small letters without accents; what cannot be seen is gone.
fn plain(text: &str) -> String {
    let letters = &*LETTERS;
    let mut out = String::with_capacity(text.len());
    let mut add = |c: char| out.extend(c.to_lowercase());
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            add(c);
        } else if is_in(&letters.gone, c) {
        } else if is_in(&letters.space, c) {
            add(' ');
        } else if is_in(&letters.alone, c) {
            [' ', c, ' '].into_iter().for_each(&mut add);
        } else if let Some(to) = letters.becomes.get(&c) {
            to.chars().for_each(&mut add);
        } else if let Some(parts) = korean(c) {
            parts.into_iter().flatten().for_each(&mut add);
        } else {
            add(c);
        }
    }
    out
}

/// Words and single signs.
fn words(plain: &str) -> Vec<&str> {
    let mut words = Vec::new();
    for part in plain.split(char::is_whitespace) {
        let mut from = 0;
        for (at, c) in part.char_indices() {
            if is_in(&LETTERS.sign, c) {
                words.push(&part[from..at]);
                from = at + c.len_utf8();
                words.push(&part[at..from]);
            }
        }
        words.push(&part[from..]);
    }
    words.retain(|word| !word.is_empty());
    words
}

pub struct Pieces {
    known: HashMap<String, u32>,
    unknown: u32,
    begin: u32,
    end: u32,
    /// `[CLS]` and the others, when somebody writes them.
    marks: Vec<(String, u32)>,
}

impl Pieces {
    /// # Errors
    /// A mark the model needs is not in the list.
    pub fn new(known: HashMap<String, u32>) -> Result<Self, String> {
        let mark = |name: &str| {
            known
                .get(name)
                .copied()
                .ok_or_else(|| format!("the word list has no {name}"))
        };
        let marks = ["[PAD]", "[UNK]", "[CLS]", "[SEP]", "[MASK]"];
        Ok(Self {
            unknown: mark("[UNK]")?,
            begin: mark("[CLS]")?,
            end: mark("[SEP]")?,
            marks: marks
                .into_iter()
                .filter_map(|name| Some((name.to_owned(), known.get(name).copied()?)))
                .collect(),
            known,
        })
    }

    /// From the model's `tokenizer.json`.
    ///
    /// # Errors
    /// It is another kind of list.
    pub fn read(text: &str) -> Result<Self, String> {
        let whole: Value = serde_json::from_str(text).map_err(|e| format!("tokenizer.json: {e}"))?;
        let (model, normal) = (&whole["model"], &whole["normalizer"]);
        let is_known = model["type"] == "WordPiece"
            && model["continuing_subword_prefix"] == "##"
            && normal["type"] == "BertNormalizer"
            && normal["lowercase"] == true
            && whole["pre_tokenizer"]["type"] == "BertPreTokenizer";
        let words = model["vocab"].as_object().filter(|_| is_known);
        let words = words.ok_or("tokenizer.json is of a kind JARVIS does not know")?;
        let words = words
            .iter()
            .filter_map(|(word, id)| Some((word.clone(), u32::try_from(id.as_u64()?).ok()?)));
        Self::new(words.collect())
    }

    /// The numbers of the pieces, with a mark at each end.
    pub fn of(&self, text: &str) -> Vec<u32> {
        let mut ids = vec![self.begin];
        let mut rest = text.trim();
        while !rest.is_empty() && ids.len() < MOST {
            // The first mark in the text, if there is one.
            let mark = self
                .marks
                .iter()
                .filter_map(|(name, id)| Some((rest.find(name.as_str())?, name.len(), *id)))
                .min();
            let (before, id, after) = match mark {
                Some((at, length, id)) => (&rest[..at], Some(id), &rest[at + length..]),
                None => (rest, None, ""),
            };
            for word in words(&plain(before)) {
                if ids.len() >= MOST {
                    break;
                }
                self.split(word, &mut ids);
            }
            ids.extend(id);
            rest = after;
        }
        ids.truncate(MOST - 1);
        ids.push(self.end);
        ids
    }

    /// Each time the longest part that is known.
    fn split(&self, word: &str, ids: &mut Vec<u32>) {
        let before = ids.len();
        if word.chars().count() > LONGEST_WORD {
            ids.push(self.unknown);
            return;
        }
        let mut from = 0;
        while from < word.len() {
            let ends = word[from..].char_indices().map(|(at, c)| from + at + c.len_utf8());
            let ends: Vec<usize> = ends.collect();
            let found = ends.into_iter().rev().find_map(|end| {
                let part = &word[from..end];
                let id = if from == 0 {
                    self.known.get(part)
                } else {
                    self.known.get(&format!("##{part}"))
                };
                Some((*id?, end))
            });
            let Some((id, end)) = found else {
                // One part is not known, so the word is not.
                ids.truncate(before);
                ids.push(self.unknown);
                return;
            };
            ids.push(id);
            from = end;
        }
    }
}
