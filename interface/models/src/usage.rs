//! What every call was: which model, how long, how many tokens, what it cost
//! as an estimate (`bridge/modelCategories.ts`, `bridge/usageLedger.ts`).
//!
//! One line of JSON for each call in `data/usage/model_usage.jsonl`, the file
//! the brain in TypeScript writes: never a question, an answer or a key. A full
//! disk loses the line, never the call.

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use jarvis_base::hits;
use jarvis_base::settings::Settings;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const BIGGEST: u64 = 2 * 1024 * 1024;
const OLD_FILES: usize = 10;
/// Remembered for the summary.
const KEPT: usize = 500;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Record {
    /// The kind of work, or "unspecified".
    pub category: String,
    pub provider: String,
    /// What was asked for.
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<String>,
    pub latency_ms: u64,
    pub ok: bool,
    /// Another provider than the first one answered.
    pub fallback_used: bool,
    pub streamed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_role: Option<String>,
    /// What answered, as the provider says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub served_model: Option<String>,
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_cost_usd: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sum {
    pub calls: u64,
    pub failed: u64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    /// Calls the provider gave no numbers for.
    pub unknown_token_calls: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_cost_usd: Option<f64>,
}

/// To a millionth of a dollar.
fn cents(cost: f64) -> f64 {
    (cost * 1e6).round() / 1e6
}

#[derive(Debug)]
pub struct Usage {
    /// `None`: nothing is written or read (`JARVIS_USAGE_LEDGER=off`).
    file: Option<PathBuf>,
    prices: Value,
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    records: VecDeque<Record>,
    loaded: bool,
    told: bool,
    moved: u32,
}

impl Usage {
    /// `data`: the folder of JARVIS's data.
    pub fn new(data: &Path, settings: &Settings) -> Self {
        let off = settings
            .text("JARVIS_USAGE_LEDGER")
            .is_some_and(|v| v.eq_ignore_ascii_case("off"));
        let prices = settings
            .text("JARVIS_MODEL_PRICES")
            .and_then(|text| serde_json::from_str(text).ok());
        Self {
            file: (!off).then(|| data.join("usage").join("model_usage.jsonl")),
            prices: prices.unwrap_or_default(),
            inner: Mutex::default(),
        }
    }

    /// For a million tokens, by the owner's list: what goes in, what comes out.
    fn price(&self, model: &str) -> Option<(f64, f64)> {
        let price = self.prices.get(model)?;
        Some((price["input"].as_f64()?, price["output"].as_f64()?))
    }

    pub fn note(&self, mut record: Record) {
        if let (Some((input, output)), Some(prompt), Some(completion)) = (
            self.price(&record.model),
            record.prompt_tokens,
            record.completion_tokens,
        ) {
            record.estimated_cost_usd = Some(cents(
                (prompt as f64 * input + completion as f64 * output) / 1_000_000.0,
            ));
        }
        let mut inner = self.lock();
        self.load(&mut inner);
        if let Some(file) = &self.file
            && let Err(e) = append(file, &record, &mut inner.moved)
            && !std::mem::replace(&mut inner.told, true)
        {
            tracing::warn!("usage records are not being saved: {e}");
        }
        inner.records.push_back(record);
        if inner.records.len() > KEPT {
            inner.records.pop_front();
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// What was written before this start, when it is first needed.
    fn load(&self, inner: &mut Inner) {
        if !std::mem::replace(&mut inner.loaded, true)
            && let Some(file) = &self.file
        {
            inner.records = newest(file, KEPT);
        }
    }

    /// The newest records, the oldest of them first.
    pub fn latest(&self, most: usize) -> Vec<Record> {
        let mut inner = self.lock();
        self.load(&mut inner);
        let skipped = inner.records.len().saturating_sub(most);
        inner.records.iter().skip(skipped).cloned().collect()
    }

    pub fn summary(&self) -> BTreeMap<String, Sum> {
        let mut sums: BTreeMap<String, Sum> = BTreeMap::new();
        for r in self.latest(KEPT) {
            let sum = sums.entry(r.category).or_default();
            sum.calls += 1;
            sum.failed += u64::from(!r.ok);
            match (r.prompt_tokens, r.completion_tokens) {
                (Some(prompt), Some(completion)) => {
                    sum.prompt_tokens += prompt;
                    sum.completion_tokens += completion;
                }
                _ => sum.unknown_token_calls += 1,
            }
            if let Some(cost) = r.estimated_cost_usd {
                sum.estimated_cost_usd = Some(cents(sum.estimated_cost_usd.unwrap_or(0.0) + cost));
            }
        }
        sums
    }
}

fn append(file: &Path, record: &Record, moved: &mut u32) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
        if fs::metadata(file).is_ok_and(|m| m.len() > BIGGEST) {
            // Another program may have moved it first: the line is written all the same.
            let _ = put_away(file, folder, moved);
        }
    }
    let line = serde_json::to_string(record)? + "\n";
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?
        .write_all(line.as_bytes())
}

fn old_files(folder: &Path) -> Vec<PathBuf> {
    let names = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok());
    let mut names: Vec<String> = names.filter(|n| hits!(r"^model_usage-\d+(-\d+)?\.jsonl$", n)).collect();
    names.sort_unstable();
    names.into_iter().map(|name| folder.join(name)).collect()
}

fn put_away(file: &Path, folder: &Path, moved: &mut u32) -> std::io::Result<()> {
    fs::rename(
        file,
        folder.join(format!("model_usage-{}-{moved:04}.jsonl", jarvis_base::time::now_ms())),
    )?;
    *moved += 1;
    let old = old_files(folder);
    for file in &old[..old.len().saturating_sub(OLD_FILES)] {
        fs::remove_file(file)?;
    }
    Ok(())
}

fn newest(file: &Path, most: usize) -> VecDeque<Record> {
    let mut found = VecDeque::new();
    let old = file.parent().map(old_files).unwrap_or_default();
    for file in std::iter::once(file.to_owned()).chain(old.into_iter().rev()) {
        let Ok(text) = fs::read_to_string(file) else { continue };
        for line in text.lines().rev() {
            if found.len() == most {
                return found;
            }
            // A torn line or one of another program is passed over.
            if let Ok(record) = serde_json::from_str::<Record>(line)
                && !(record.provider.is_empty() || record.model.is_empty() || record.at.is_empty())
            {
                found.push_front(record);
            }
        }
    }
    found
}
