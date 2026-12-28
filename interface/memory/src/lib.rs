//! What JARVIS remembers. It reads and writes the same files as the old brain,
//! in the same form, so that either of them can go on where the other stopped.

pub mod context;
pub mod diary;
mod files;
pub mod index;
pub mod keeper;
pub mod polarity;
pub mod rules;
pub mod store;
