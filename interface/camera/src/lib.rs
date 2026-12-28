//! JARVIS's camera eyes.
//!
//! The camera is on only while this program runs, and it runs only when it is
//! asked to look: nothing starts it by itself. Pictures stay in memory, and
//! only the JARVIS window beside it gets them. One is written to the disk only
//! when the owner says "take my picture" (`photo`), and JARVIS gets one only for
//! `see`.

pub mod capture;
pub mod check;
pub mod live;
pub mod look;
pub mod photo;
pub mod picture;
pub mod things;
