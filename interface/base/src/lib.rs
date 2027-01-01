//! What every part of the Rust brain stands on.

pub mod broken;
pub mod chance;
pub mod child;
pub mod ending;
pub mod events;
pub mod fault;
pub mod files;
pub mod hub;
pub mod log;
pub mod numbers;
pub mod only;
pub mod paths;
pub mod pattern;
pub mod secrets;
pub mod settings;
pub mod signature;
pub mod stop;
pub mod text;
pub mod time;
pub mod untrusted;

/// A web address, read as a browser reads it.
pub use reqwest::Url;
