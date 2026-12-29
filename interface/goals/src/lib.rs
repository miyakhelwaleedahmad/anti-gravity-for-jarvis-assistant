//! What JARVIS works on in the background (`core/goal*.ts`): a goal, the tasks it
//! is made of, when it runs, what is done when something fails, and what is
//! learnt from it. The specialists do the work (`jarvis-agents`).
//!
//! `life` is what a goal is, `book` where they are kept, `run` works on them,
//! `plan`, `check`, `recover`, `learn` and `when` each decide one thing, `work`
//! gives a task to the specialists, and `hand` holds the owner's three tools.

pub mod book;
pub mod check;
pub mod hand;
pub mod learn;
pub mod life;
pub mod plan;
pub mod recover;
pub mod run;
pub mod told;
pub mod when;
pub mod work;

pub use book::Book;
pub use run::Runner;

use jarvis_base::text::first;

/// `clip("abcdef", 3)` is "abc".
fn clip(text: &str, most: usize) -> String {
    first(text, most).to_owned()
}

/// Milliseconds since 1970, as today's files and lines write them.
fn iso(at: i64) -> String {
    jarvis_base::time::iso(u64::try_from(at).unwrap_or_default())
}

#[allow(clippy::trivially_copy_pass_by_ref, reason = "serde asks for it")]
fn is_not(yes: &bool) -> bool {
    !yes
}
