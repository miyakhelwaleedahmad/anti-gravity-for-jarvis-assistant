//! JARVIS's tools: what each is (`tools.json`), and the one way in which a call
//! of one is let through, run, tried again and checked. No tool runs without
//! the guard's permit: what it needs to run can only be made from one.

pub mod about;
mod books;
mod budget;
mod lines;
pub mod registry;

pub use about::About;
pub use budget::Work;
pub use registry::{Look, Outcome, Registry, Tool};
