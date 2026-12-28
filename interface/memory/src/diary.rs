//! What happened, a line for each thing, in `data/episodes.jsonl`
//! (`memory/agentMemory.ts`). Lines are only added. The tasks of a day are read
//! from it.

use std::fs::OpenOptions;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};

use jarvis_base::chance::{bits, in_36};
use jarvis_base::secrets::{redact, redact_value};
use jarvis_base::text::first;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan as _};
use serde_json::{Value, json};

use crate::rules::{fits, least_fit};
use crate::store::Time;

/// Of a long diary only the latest part is read: about 3000 tasks.
const READ: u64 = 1_500_000;

/// Something the owner asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub at: i64,
    pub asked: String,
    /// "success", "partial", "failure"
    pub ended: String,
}

pub struct Diary {
    file: PathBuf,
    now: Time,
}

/// "today", "yesterday" or "2026-12-24" as a day of the owner. `None`: no day.
pub fn day(text: &str, now: i64, zone: &TimeZone) -> Option<String> {
    let text = text.trim().to_lowercase();
    let today = Timestamp::from_millisecond(now)
        .ok()?
        .to_zoned_datetime(zone.clone())
        .date();
    match text.as_str() {
        "today" => Some(today.to_string()),
        "yesterday" => Some(today.checked_sub(1.day()).ok()?.to_string()),
        _ => Some(text.parse::<jiff::civil::Date>().ok()?.to_string()),
    }
}

fn day_of(at: i64, zone: &TimeZone) -> Option<String> {
    let at = Timestamp::from_millisecond(at).ok()?;
    Some(at.to_zoned_datetime(zone.clone()).date().to_string())
}

impl Diary {
    /// `data`: JARVIS's data folder.
    pub fn new(data: &Path, now: Time) -> Self {
        Self {
            file: data.join("episodes.jsonl"),
            now,
        }
    }

    /// Without keys. A diary that cannot be written stops nothing.
    pub fn write(&self, kind: &str, what: &str, more: Value, weight: u8) {
        let now = (self.now)();
        let line = json!({
            "id": format!("ep_{now}_{}", first(&in_36(bits() >> 40), 4)), "timestamp": now, "type": kind,
            "summary": redact(what), "data": redact_value(more), "importance": weight,
        });
        let written = self
            .file
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| OpenOptions::new().create(true).append(true).open(&self.file))
            .and_then(|mut file| file.write_all(format!("{line}\n").as_bytes()));
        if let Err(e) = written {
            tracing::warn!("the diary cannot be written: {e}");
        }
    }

    fn latest(&self) -> std::io::Result<String> {
        let mut file = std::fs::File::open(&self.file)?;
        let from = file.metadata()?.len().saturating_sub(READ);
        file.seek(SeekFrom::Start(from))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        // The first line may be cut in half: then it is a damaged one.
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// The tasks of a day (`2026-12-24`) or about something, the latest first.
    /// A line that is damaged is left out.
    pub fn tasks(&self, day: Option<&str>, about: Option<&str>, most: usize, zone: &TimeZone) -> Vec<Task> {
        let text = self.latest().unwrap_or_default();
        let task = |line: &str| {
            let line: Value = serde_json::from_str(line).ok()?;
            let at = line["timestamp"].as_i64()?;
            let asked = line["data"]["goal"].as_str().filter(|goal| !goal.is_empty())?;
            let is_meant = day.is_none_or(|day| day_of(at, zone).as_deref() == Some(day))
                && about.is_none_or(|about| fits(about, asked) >= least_fit(about));
            is_meant.then(|| Task {
                at,
                asked: first(asked, 200).to_owned(),
                ended: line["data"]["outcome"].as_str().unwrap_or("unknown").to_owned(),
            })
        };
        text.lines().rev().filter_map(task).take(most).collect()
    }
}
