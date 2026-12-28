//! What became of every try of a tool: the numbers a plan is judged by, and the
//! last two hundred calls. Nothing in it has a key in it.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_base::secrets::{redact, redact_value};
use jarvis_core::plan::Past;
use jarvis_guard::risk::Args;
use serde::Serialize;
use serde_json::Value;

const KEPT: usize = 200;
/// Failures in a row before a tool counts as broken.
const BROKEN: u32 = 5;

/// One try.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tried {
    pub tool: String,
    pub args: Value,
    pub success: bool,
    pub duration_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub attempt_number: u32,
    /// Milliseconds since 1970.
    pub timestamp: u64,
}

#[derive(Default)]
struct Pages {
    past: HashMap<String, Past>,
    tried: VecDeque<Tried>,
}

#[derive(Default)]
pub(crate) struct Books(Mutex<Pages>);

impl Books {
    fn open(&self) -> MutexGuard<'_, Pages> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn past(&self, tool: &str) -> Past {
        self.open().past.get(tool).cloned().unwrap_or_default()
    }

    pub fn latest(&self, most: usize) -> Vec<Tried> {
        let pages = self.open();
        pages
            .tried
            .iter()
            .skip(pages.tried.len().saturating_sub(most))
            .cloned()
            .collect()
    }

    /// Writes a try down, and gives back what was written.
    pub fn note(&self, tool: &str, args: &Args, took: Duration, error: Option<&str>, attempt: u32) -> Tried {
        let ms = took.as_millis() as u64;
        let tried = Tried {
            tool: tool.to_owned(),
            args: redact_value(Value::Object(args.clone())),
            success: error.is_none(),
            duration_ms: ms,
            error: error.map(redact),
            attempt_number: attempt,
            timestamp: jarvis_base::time::now_ms(),
        };
        let mut pages = self.open();
        let past = pages.past.entry(tool.to_owned()).or_default();
        let before = f64::from(past.calls);
        past.calls += 1;
        past.usual_ms = (past.usual_ms.mul_add(before, ms as f64) / f64::from(past.calls)).round();
        if error.is_none() {
            past.good += 1;
            past.failed_in_a_row = 0;
            if std::mem::take(&mut past.broken) {
                tracing::info!("{tool} works again");
            }
        } else {
            past.failed_in_a_row += 1;
            past.last_failure.clone_from(&tried.error);
            if past.failed_in_a_row >= BROKEN && !past.broken {
                tracing::warn!("{tool} failed {} times in a row", past.failed_in_a_row);
                past.broken = true;
            }
        }
        if pages.tried.len() >= KEPT {
            pages.tried.pop_front();
        }
        pages.tried.push_back(tried.clone());
        tried
    }
}
