//! What JARVIS writes down by himself: his security log and the paired phones.
//! Both are only read, and only what a proof needs is taken out of them.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

/// One line of `data/logs/security_audit.log` (`interface/guard/src/audit.rs`).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Event {
    pub event_type: String,
    pub decided_by: String,
    pub risk_level: String,
    pub tool_name: String,
    /// The start of the number of the phone that asked.
    pub phone: String,
}

/// A phone in `data/security/phones.json`, without its key and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paired {
    pub id: String,
    pub has_finger: bool,
}

pub struct Jarvis {
    data: PathBuf,
}

impl Jarvis {
    /// `folder`: what `JARVIS_DATA_ROOT` names.
    pub fn of(folder: &Path) -> Self {
        Self {
            data: folder.join("data"),
        }
    }

    fn log(&self) -> String {
        let file = self.data.join("logs").join("security_audit.log");
        std::fs::read(file).map_or_else(|_| String::new(), |all| String::from_utf8_lossy(&all).into_owned())
    }

    /// How many lines there are now.
    pub fn now(&self) -> usize {
        self.log().lines().count()
    }

    pub fn since(&self, lines: usize) -> Vec<Event> {
        let log = self.log();
        let new = log.lines().skip(lines);
        new.filter_map(|line| serde_json::from_str(line).ok()).collect()
    }

    /// # Errors
    /// The file is there and is not understood.
    pub fn phones(&self) -> Result<Vec<Paired>, String> {
        let file = self.data.join("security").join("phones.json");
        let Ok(text) = std::fs::read_to_string(file) else {
            return Ok(Vec::new());
        };
        let all: Vec<Value> = serde_json::from_str(&text).map_err(|e| format!("phones.json is not understood: {e}"))?;
        let all = all.iter().map(|phone| Paired {
            id: phone["id"].as_str().unwrap_or_default().to_owned(),
            has_finger: phone["finger"].is_object(),
        });
        Ok(all.collect())
    }
}
