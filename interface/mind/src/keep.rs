//! The counts on disk, so that JARVIS still knows tomorrow what worked today.
//! Only names of JARVIS's own tools and parts, numbers and times.

use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::judge::Mind;

const VERSION: u32 = 1;
/// Far more than JARVIS's tools need; a larger file is not one of ours.
const MOST_BYTES: u64 = 1024 * 1024;

#[derive(Deserialize)]
struct Read {
    v: u32,
    mind: Mind,
}

#[derive(Serialize)]
struct Written<'a> {
    v: u32,
    mind: &'a Mind,
}

/// The mind, written down now and then.
pub struct Keeper {
    mind: Mind,
    file: PathBuf,
    saved: Mind,
    saved_at: Instant,
    every: Duration,
}

impl Keeper {
    /// A missing or damaged file is no reason not to start: counting begins again.
    pub fn open(data: &Path, every: Duration) -> Self {
        let file = data.join("mind").join("counts.json");
        let mind = read(&file).unwrap_or_default();
        Self {
            saved: mind.clone(),
            mind,
            file,
            saved_at: Instant::now(),
            every,
        }
    }

    pub fn save_now_and_then(&mut self) {
        if self.saved_at.elapsed() >= self.every {
            self.save();
        }
    }

    /// Written next to the old file first, so a power cut leaves one of the two
    /// whole. When it cannot be written, the counts stay in memory.
    pub fn save(&mut self) {
        if self.mind == self.saved {
            return;
        }
        self.saved_at = Instant::now();
        let written = Written {
            v: VERSION,
            mind: &self.mind,
        };
        let Ok(text) = serde_json::to_string(&written) else {
            return;
        };
        let new = self.file.with_extension("new");
        let folder = self.file.parent().unwrap_or(Path::new("."));
        let done = std::fs::create_dir_all(folder)
            .and_then(|()| std::fs::write(&new, text))
            .and_then(|()| std::fs::rename(&new, &self.file));
        if done.is_ok() {
            self.saved = self.mind.clone();
        }
    }
}

fn read(file: &Path) -> Option<Mind> {
    if std::fs::metadata(file).ok()?.len() > MOST_BYTES {
        return None;
    }
    let read: Read = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    (read.v == VERSION).then_some(read.mind)
}

impl Deref for Keeper {
    type Target = Mind;
    fn deref(&self) -> &Mind {
        &self.mind
    }
}

impl DerefMut for Keeper {
    fn deref_mut(&mut self) -> &mut Mind {
        &mut self.mind
    }
}
