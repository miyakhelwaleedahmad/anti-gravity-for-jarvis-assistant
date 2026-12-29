//! JARVIS's agents (`core/agents/`): seven specialists and the helpers they take
//! for a while. `crew` makes them and runs their work within its limits,
//! `scope` says what each may use, `split` whether a helper is worth it, `work`
//! is what each kind does, `told` is what the owner hears of it.

pub mod board;
pub mod crew;
pub mod hand;
pub mod limits;
mod places;
pub mod roles;
pub mod scope;
pub mod split;
pub mod task;
pub mod told;
pub mod work;

pub use crew::{Answer, Crew, Hands, Models, Order};

/// So many signs that nobody can guess.
fn random(length: usize) -> String {
    jarvis_base::chance::letters(b"0123456789abcdef", length)
}

// So that the bench of the tests can be used inside too.
#[cfg(test)]
extern crate self as jarvis_agents;

#[cfg(test)]
mod tests;
