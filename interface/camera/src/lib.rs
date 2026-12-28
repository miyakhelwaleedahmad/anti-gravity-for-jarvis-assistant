//! JARVIS's camera eyes.
//!
//! The camera is on only while this program runs, and it runs only when it is
//! asked to look: nothing starts it by itself. Pictures stay in memory; none
//! is written to the disk, and only the JARVIS window beside it gets them.

pub mod capture;
pub mod check;
pub mod live;
pub mod look;
pub mod picture;
pub mod things;
