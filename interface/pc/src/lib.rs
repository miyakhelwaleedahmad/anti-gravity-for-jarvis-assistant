//! What Windows knows about this PC, asked directly. The old brain started a
//! PowerShell for it, which took seconds on a slow PC.
//!
//! This is where the hands talk to Windows, and nothing here decides anything:
//! the guard did that before.

pub mod cage;
pub mod clip;
pub mod desk;
pub mod elements;
pub mod holders;
pub mod input;
pub mod machine;
pub mod microphone;
pub mod parts;
pub mod picture;
pub mod programs;
pub mod speak;
pub mod stopword;
#[cfg(windows)]
mod win;

/// Why Windows did not say it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotRead {
    /// JARVIS runs on Windows. Elsewhere the rest can still be built and tested.
    OnlyWindows,
    /// With Windows' own words.
    Refused(String),
}

impl std::fmt::Display for NotRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OnlyWindows => write!(f, "This needs Windows."),
            Self::Refused(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for NotRead {}

impl From<std::io::Error> for NotRead {
    fn from(e: std::io::Error) -> Self {
        Self::Refused(e.to_string())
    }
}

pub type Read<T> = Result<T, NotRead>;
