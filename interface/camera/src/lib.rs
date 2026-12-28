//! JARVIS's camera eyes.
//!
//! The camera is on only while this program runs, and it runs only when it is
//! asked to look: nothing starts it by itself. Pictures stay in memory, and
//! only the JARVIS window beside it gets them. One is written to the disk only
//! when the owner says "take my picture" (`photo`), and JARVIS gets one only for
//! `see`. The owner's face is kept only as numbers, only after "learn my face"
//! (`owner`).

pub mod capture;
pub mod check;
pub mod face;
pub mod live;
pub mod look;
pub mod owner;
pub mod photo;
pub mod picture;
pub mod things;
