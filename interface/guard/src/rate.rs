//! How often a tool may run in a minute, by the risk of the call. Counted for
//! each level alone: ten plain clicks do not use up the limit of a payment.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use jarvis_base::settings::Settings;
use tokio::time::Instant;

const MINUTE: Duration = Duration::from_secs(60);
/// Calls in a minute at risk 0 to 4.
const USUAL: [f64; 5] = [120.0, 60.0, 20.0, 10.0, 10.0];

pub(crate) struct Rates {
    /// 0: no limit.
    limits: [f64; 5],
    times: Mutex<HashMap<(String, u8), Vec<Instant>>>,
}

impl Rates {
    pub fn new(settings: &Settings) -> Self {
        let set = settings.raw("JARVIS_TOOL_RATE_LIMITS").unwrap_or_default();
        let mut limits = USUAL;
        for (limit, set) in limits.iter_mut().zip(set.split(',')) {
            if let Some(set) = set.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0) {
                *limit = set;
            }
        }
        Self {
            limits,
            times: Mutex::default(),
        }
    }

    /// What to say when the tool ran too often.
    pub fn over(&self, tool: &str, level: u8) -> Option<String> {
        let limit = self.limits[usize::from(level.min(4))];
        if limit <= 0.0 {
            return None;
        }
        let mut times = self.times.lock().unwrap_or_else(PoisonError::into_inner);
        let recent = times.get_mut(&(tool.to_owned(), level))?;
        recent.retain(|at| at.elapsed() < MINUTE);
        (recent.len() as f64 >= limit).then(|| {
            format!(
                "Rate limit: {tool} ran {} times in the last minute (limit {limit} at risk level {level}). Try again in a minute.",
                recent.len()
            )
        })
    }

    pub fn note(&self, tool: &str, level: u8) {
        let mut times = self.times.lock().unwrap_or_else(PoisonError::into_inner);
        times.entry((tool.to_owned(), level)).or_default().push(Instant::now());
    }
}
