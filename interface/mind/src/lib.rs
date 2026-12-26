//! JARVIS's self-aware layer. JARVIS tells it what was observed about its own
//! parts and tools; it keeps count, also over restarts, and gives back a
//! picture: what works, what worked before, what fails, what is blocked, what
//! was never tried. Its eyes (`eyes.rs`) see which program is in front and
//! whether the owner is there. It uses no AI model and can change nothing in
//! JARVIS (docs/implementation/JARVIS_SELF_AWARE_PLAN.md).

pub mod attention;
pub mod eyes;
pub mod facts;
pub mod improve;
pub mod judge;
pub mod keep;
#[cfg(windows)]
mod looking;
pub mod talk;
