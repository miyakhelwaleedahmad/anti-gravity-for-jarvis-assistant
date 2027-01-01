//! The model all-MiniLM-L6-v2: six layers of BERT, the mean of the words, and
//! the length made 1 (`memory/miniLm.py`). Without AVX, which the owner's PC does
//! not have.

use std::collections::HashMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use jarvis_base::settings::Settings;
use serde_json::Value;

use super::pieces::Pieces;

pub const NAMES: [&str; 2] = ["all-MiniLM-L6-v2", "sentence-transformers/all-MiniLM-L6-v2"];
const HEADS: usize = 12;
/// The first numbers for this text, as the model's makers published it.
const KNOWN_TEXT: &str = "The user's favourite food is biryani, sir.";
const KNOWN: [f32; 8] = [
    -0.01852, 0.01787, -0.01003, -0.02998, -0.06991, 0.01310, 0.14462, -0.02510,
];

/// Rows of numbers.
struct Table {
    width: usize,
    all: Vec<f32>,
}

impl Table {
    fn row(&self, at: usize) -> &[f32] {
        &self.all[at * self.width..][..self.width]
    }

    fn rows(&self) -> usize {
        self.all.len() / self.width
    }
}

/// Sixteen at once in four sums, which the compiler makes into one step each.
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut sums = [0.0_f32; 16];
    let (a16, b16) = (a.chunks_exact(16), b.chunks_exact(16));
    let rest: f32 = a16.remainder().iter().zip(b16.remainder()).map(|(x, y)| x * y).sum();
    for (x, y) in a16.zip(b16) {
        for ((sum, x), y) in sums.iter_mut().zip(x).zip(y) {
            *sum += x * y;
        }
    }
    sums.iter().sum::<f32>() + rest
}

/// `x` times the weights, and the bias to it.
struct Dense {
    weight: Table,
    bias: Vec<f32>,
}

impl Dense {
    /// One row of `out` for each row of `x`. By the rows of the weights, so each
    /// is read from the slow memory once for all words.
    fn of(&self, x: &Table) -> Table {
        let width = self.bias.len();
        let mut out = vec![0.0; x.rows() * width];
        for (to, bias) in self.bias.iter().enumerate() {
            let weights = self.weight.row(to);
            for at in 0..x.rows() {
                out[at * width + to] = dot(weights, x.row(at)) + bias;
            }
        }
        Table { width, all: out }
    }
}

struct Norm {
    weight: Vec<f32>,
    bias: Vec<f32>,
}

impl Norm {
    fn on(&self, x: &mut Table) {
        for row in x.all.chunks_exact_mut(x.width) {
            let count = row.len() as f32;
            let mean = row.iter().sum::<f32>() / count;
            row.iter_mut().for_each(|x| *x -= mean);
            let spread = (row.iter().map(|x| x * x).sum::<f32>() / count + 1e-12).sqrt();
            for ((x, weight), bias) in row.iter_mut().zip(&self.weight).zip(&self.bias) {
                *x = *x / spread * weight + bias;
            }
        }
    }
}

struct Layer {
    query: Dense,
    key: Dense,
    value: Dense,
    seen: Dense,
    after_seeing: Norm,
    wide: Dense,
    narrow: Dense,
    after_thinking: Norm,
}

/// The error function, to 1.5e-7 (Abramowitz and Stegun 7.1.26).
fn erf(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let tail = ((((1.061_405_4 * t - 1.453_152) * t + 1.421_413_7) * t - 0.284_496_74) * t + 0.254_829_6) * t;
    x.signum() * (1.0 - tail * (-x * x).exp())
}

fn add(x: &mut Table, more: &Table) {
    x.all.iter_mut().zip(&more.all).for_each(|(x, more)| *x += more);
}

impl Layer {
    fn on(&self, x: &mut Table, heads: usize) {
        let mut seen = self.look(x, heads);
        seen = self.seen.of(&seen);
        add(x, &seen);
        self.after_seeing.on(x);
        let mut wide = self.wide.of(x);
        for x in &mut wide.all {
            *x = *x * 0.5 * (1.0 + erf(*x / std::f32::consts::SQRT_2));
        }
        add(x, &self.narrow.of(&wide));
        self.after_thinking.on(x);
    }

    /// Each word looks at all the others.
    fn look(&self, x: &Table, heads: usize) -> Table {
        let (query, key, value) = (self.query.of(x), self.key.of(x), self.value.of(x));
        let (rows, width) = (x.rows(), query.width / heads);
        let mut out = vec![0.0; rows * query.width];
        let scale = (width as f32).sqrt();
        let mut scores = vec![0.0; rows];
        for head in 0..heads {
            let part = head * width..(head + 1) * width;
            for at in 0..rows {
                let asks = &query.row(at)[part.clone()];
                for (other, score) in scores.iter_mut().enumerate() {
                    *score = dot(asks, &key.row(other)[part.clone()]) / scale;
                }
                let most = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                scores.iter_mut().for_each(|score| *score = (*score - most).exp());
                let sum: f32 = scores.iter().sum();
                let to = &mut out[at * query.width..][part.clone()];
                for (other, score) in scores.iter().enumerate() {
                    let share = score / sum;
                    for (to, from) in to.iter_mut().zip(&value.row(other)[part.clone()]) {
                        *to += share * from;
                    }
                }
            }
        }
        Table {
            width: query.width,
            all: out,
        }
    }
}

/// The numbers of the model by their names.
pub type Weights = HashMap<String, (Vec<usize>, Vec<f32>)>;

/// The layers without the word list.
pub struct Net {
    words: Table,
    places: Table,
    kind: Vec<f32>,
    norm: Norm,
    layers: Vec<Layer>,
    heads: usize,
}

impl Net {
    /// # Errors
    /// Something is missing in the file, or does not fit together.
    pub fn new(mut weights: Weights, heads: usize) -> Result<Self, String> {
        let mut width = 0;
        let mut table = |name: &str, own_width: Option<usize>| -> Result<Table, String> {
            let (shape, all) = weights.remove(name).ok_or_else(|| format!("the model has no {name}"))?;
            let is_right = matches!(shape[..], [rows, columns]
                if columns > 0 && rows * columns == all.len() && own_width.is_none_or(|own| own == columns));
            if !is_right {
                return Err(format!("{name} has the shape {shape:?}"));
            }
            Ok(Table { width: shape[1], all })
        };
        let words = table("embeddings.word_embeddings.weight", None)?;
        width = width.max(words.width);
        let places = table("embeddings.position_embeddings.weight", Some(width))?;
        let kinds = table("embeddings.token_type_embeddings.weight", Some(width))?;
        if heads == 0 || width % heads != 0 {
            return Err(format!("{width} numbers cannot be split into {heads} parts"));
        }
        let kind = kinds.row(0).to_owned();
        let line = |weights: &mut Weights, name: String, length: usize| {
            let (_, all) = weights
                .remove(&name)
                .ok_or_else(|| format!("the model has no {name}"))?;
            if all.len() == length {
                Ok(all)
            } else {
                Err(format!("{name} has {} numbers", all.len()))
            }
        };
        let norm = |weights: &mut Weights, name: &str| {
            Ok::<_, String>(Norm {
                weight: line(weights, format!("{name}.weight"), width)?,
                bias: line(weights, format!("{name}.bias"), width)?,
            })
        };
        let dense = |weights: &mut Weights, name: &str, from: usize| {
            let own = format!("{name}.weight");
            let (shape, all) = weights.remove(&own).ok_or_else(|| format!("the model has no {own}"))?;
            if shape.len() != 2 || shape[1] != from || shape[0] * from != all.len() {
                return Err(format!("{own} has the shape {shape:?}"));
            }
            Ok(Dense {
                weight: Table { width: from, all },
                bias: line(weights, format!("{name}.bias"), shape[0])?,
            })
        };
        let first = norm(&mut weights, "embeddings.LayerNorm")?;
        let mut layers = Vec::new();
        while weights.contains_key(&format!("encoder.layer.{}.output.dense.weight", layers.len())) {
            let at = format!("encoder.layer.{}", layers.len());
            let mut part = |name: &str, from: usize| dense(&mut weights, &format!("{at}.{name}"), from);
            let query = part("attention.self.query", width)?;
            let key = part("attention.self.key", width)?;
            let value = part("attention.self.value", width)?;
            let seen = part("attention.output.dense", width)?;
            let wide = part("intermediate.dense", width)?;
            let narrow = part("output.dense", wide.bias.len())?;
            let fits = [&query, &key, &value, &seen, &narrow]
                .iter()
                .all(|one| one.bias.len() == width);
            if !fits {
                return Err(format!("{at} does not fit together"));
            }
            layers.push(Layer {
                query,
                key,
                value,
                seen,
                wide,
                narrow,
                after_seeing: norm(&mut weights, &format!("{at}.attention.output.LayerNorm"))?,
                after_thinking: norm(&mut weights, &format!("{at}.output.LayerNorm"))?,
            });
        }
        if layers.is_empty() {
            return Err("the model has no layers".into());
        }
        Ok(Self {
            words,
            places,
            kind,
            norm: first,
            layers,
            heads,
        })
    }

    /// The meaning of these pieces, of length 1. A piece the model does not have,
    /// or more than it has places for, counts as nothing.
    pub fn embed(&self, ids: &[u32]) -> Vec<f32> {
        let width = self.words.width;
        let ids = &ids[..ids.len().min(self.places.rows())];
        let mut all = Vec::with_capacity(ids.len() * width);
        for (place, id) in ids.iter().enumerate() {
            let id = *id as usize;
            if id >= self.words.rows() {
                continue;
            }
            let sum = self.words.row(id).iter().zip(self.places.row(place)).zip(&self.kind);
            all.extend(sum.map(|((word, place), kind)| word + place + kind));
        }
        let mut x = Table { width, all };
        if x.all.is_empty() {
            return vec![0.0; width];
        }
        self.norm.on(&mut x);
        for layer in &self.layers {
            layer.on(&mut x, self.heads);
        }
        let mut mean = vec![0.0; width];
        for row in x.all.chunks_exact(width) {
            mean.iter_mut().zip(row).for_each(|(sum, x)| *sum += x);
        }
        let length = dot(&mean, &mean).sqrt();
        if length > 0.0 {
            mean.iter_mut().for_each(|x| *x /= length);
        }
        mean
    }
}

/// How near two meanings are: 1 is the same.
pub fn nearness(a: &[f32], b: &[f32]) -> f32 {
    dot(a, b)
}

/// Turns a text into its meaning.
pub trait Meaning: Send + Sync {
    fn of(&self, text: &str) -> Vec<f32>;
}

pub struct MiniLm {
    pieces: Pieces,
    net: Net,
}

impl Meaning for MiniLm {
    fn of(&self, text: &str) -> Vec<f32> {
        self.net.embed(&self.pieces.of(text))
    }
}

/// Where Python's programs keep the model on this PC (`huggingface_hub`).
fn folder(settings: &Settings) -> Result<PathBuf, String> {
    let set = |name: &str| {
        let own = settings.text(name).map(str::to_owned);
        own.or_else(|| std::env::var(name).ok())
            .filter(|text| !text.trim().is_empty())
    };
    let home = || set(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let whole = |path: String| match path.strip_prefix('~') {
        Some(rest) => home().map(|home| home.join(rest.trim_start_matches(['/', '\\']))),
        None => Some(PathBuf::from(path)),
    };
    let hub = ["SENTENCE_TRANSFORMERS_HOME", "HF_HUB_CACHE", "HUGGINGFACE_HUB_CACHE"]
        .into_iter()
        .find_map(set);
    let hub = match hub {
        Some(hub) => whole(hub),
        None => {
            let own = set("HF_HOME").and_then(whole);
            let cache = || {
                set("XDG_CACHE_HOME")
                    .and_then(whole)
                    .or_else(|| Some(home()?.join(".cache")))
            };
            own.or_else(|| Some(cache()?.join("huggingface")))
                .map(|home| home.join("hub"))
        }
    };
    let own = hub
        .ok_or("nobody knows where the models are")?
        .join("models--sentence-transformers--all-MiniLM-L6-v2");
    let version = std::fs::read_to_string(own.join("refs").join("main"));
    let version = version.map_err(|_| "the model is not on this PC")?;
    let version = version.trim();
    if version.is_empty() || !version.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("the model's version has no usable name".into());
    }
    Ok(own.join("snapshots").join(version))
}

/// A `.safetensors` file: the length of the head, the head as JSON, the numbers.
///
/// # Errors
/// It is no such file, or it is not whole.
pub fn read_weights(file: &Path) -> Result<Weights, String> {
    const LONGEST_HEAD: u64 = 100_000_000;
    let not = |e: std::io::Error| format!("{}: {e}", file.display());
    let mut from = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(file).map_err(not)?);
    let mut length = [0; 8];
    from.read_exact(&mut length).map_err(not)?;
    let length = u64::from_le_bytes(length);
    if length > LONGEST_HEAD {
        return Err("this is no file of a model".into());
    }
    let mut head = vec![0; length as usize];
    from.read_exact(&mut head).map_err(not)?;
    let head: Value = serde_json::from_slice(&head).map_err(|e| format!("the head of the model: {e}"))?;
    let mut all = Vec::new();
    for (name, about) in head.as_object().into_iter().flatten() {
        let number = |value: &Value| value.as_u64().and_then(|n| usize::try_from(n).ok());
        let shape: Option<Vec<usize>> = about["shape"]
            .as_array()
            .and_then(|shape| shape.iter().map(number).collect());
        let place = (number(&about["data_offsets"][0]), number(&about["data_offsets"][1]));
        if name == "__metadata__" || about["dtype"] != "F32" {
            continue;
        }
        let (Some(shape), (Some(begin), Some(end))) = (shape, place) else {
            return Err(format!("{name} has no place in the file"));
        };
        let count = shape.iter().try_fold(4_usize, |all, one| all.checked_mul(*one));
        if count != end.checked_sub(begin) {
            return Err(format!("{name} does not fit its place"));
        }
        all.push((begin, end, name.clone(), shape));
    }
    // In the order of the file: a disk reads best straight on.
    all.sort_by_key(|(begin, ..)| *begin);
    let mut weights = Weights::new();
    let mut at = 0;
    for (begin, end, name, shape) in all {
        let gap = begin
            .checked_sub(at)
            .ok_or("two parts of the model have the same place")?;
        std::io::copy(&mut from.by_ref().take(gap as u64), &mut std::io::sink()).map_err(not)?;
        let mut numbers = Vec::new();
        let mut left = end - begin;
        let mut piece = vec![0; 1 << 18];
        // By pieces, so a head that lies about its size takes no memory.
        while left > 0 {
            let now = left.min(piece.len());
            from.read_exact(&mut piece[..now]).map_err(not)?;
            numbers.extend(
                piece[..now]
                    .chunks_exact(4)
                    .map(|four| f32::from_le_bytes([four[0], four[1], four[2], four[3]])),
            );
            left -= now;
        }
        weights.insert(name, (shape, numbers));
        at = end;
    }
    Ok(weights)
}

impl MiniLm {
    /// The model of this PC, tried on a text whose meaning is known.
    ///
    /// # Errors
    /// Another model is wished for, it is not here, or it gives something else.
    pub fn load(settings: &Settings) -> Result<Self, String> {
        let name = settings.text("EMBEDDING_MODEL").unwrap_or(NAMES[0]);
        if !NAMES.contains(&name) {
            return Err(format!("JARVIS runs only {} itself, and not {name}", NAMES[0]));
        }
        let folder = folder(settings)?;
        let words = std::fs::read_to_string(folder.join("tokenizer.json"));
        let words = words.map_err(|e| format!("tokenizer.json of the model: {e}"))?;
        let model = Self {
            pieces: Pieces::read(&words)?,
            net: Net::new(read_weights(&folder.join("model.safetensors"))?, HEADS)?,
        };
        let made = model.of(KNOWN_TEXT);
        let is_right = made.iter().zip(KNOWN).all(|(made, known)| (made - known).abs() <= 1e-3);
        if is_right && made.len() == 384 {
            Ok(model)
        } else {
            Err("the model gives something else for a known text".into())
        }
    }
}
