//! JARVIS's self-aware layer. JARVIS tells it what was observed about its own
//! parts and tools; it keeps count over JARVIS's restarts and gives back a
//! picture: what works, what worked before, what fails, what is blocked, what
//! was never tried. It uses no AI model, reads nothing else on this PC and
//! can change nothing in JARVIS (docs/implementation/JARVIS_SELF_AWARE_PLAN.md).

pub mod facts;
pub mod judge;
pub mod talk;
