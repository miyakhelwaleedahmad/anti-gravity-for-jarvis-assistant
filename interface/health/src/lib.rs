//! How JARVIS is. `ledger` counts what each part did, `problems` keeps every
//! failure under one name (`data/repairs`), `relations` looks what may be behind
//! several of them, `improve` watches whether a repair helped.

pub mod check;
pub mod first;
pub mod hand;
pub mod heal;
pub mod improve;
pub mod ledger;
pub mod mirror;
pub mod now;
pub mod own;
pub mod picture;
pub mod place;
pub mod problems;
pub mod relations;

use std::sync::Arc;

use jarvis_base::text::first;

/// The clock, so that a test can turn it.
pub type Time = Arc<dyn Fn() -> i64 + Send + Sync>;

fn clip(text: &str, most: usize) -> String {
    first(text, most).to_owned()
}

fn iso(at: i64) -> String {
    jarvis_base::time::iso(u64::try_from(at).unwrap_or_default())
}

/// "2026-12-28T12:00:00.000Z" in milliseconds since 1970.
fn moment(text: &str) -> Option<i64> {
    let at: jiff::Timestamp = text.parse().ok()?;
    Some(at.as_millisecond())
}
