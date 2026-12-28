//! What went wrong, in a form the brain can decide on: the kind for the
//! program, one sentence for the log and the owner. The sentence never holds a
//! key: it is redacted when the fault is made.

use std::fmt;

use crate::secrets::redact;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The owner or the end of JARVIS stopped it. Not a mistake.
    Stopped,
    /// It took longer than it may.
    TooSlow,
    /// The guard or the owner said no. Never tried again by itself.
    Refused,
    /// The thing asked for is not there.
    Missing,
    /// A service or program does not answer. May work later.
    Unreachable,
    /// The request itself makes no sense.
    Wrong,
    /// A mistake inside JARVIS, or an answer nobody can read.
    Broken,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub kind: Kind,
    what: String,
}

impl Fault {
    pub fn new(kind: Kind, what: impl AsRef<str>) -> Self {
        Self {
            kind,
            what: redact(what.as_ref()),
        }
    }

    pub fn what(&self) -> &str {
        &self.what
    }

    /// The same fault, with where it happened in front.
    #[must_use]
    pub fn in_part(self, part: &str) -> Self {
        Self {
            kind: self.kind,
            what: format!("{part}: {}", self.what),
        }
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.what)
    }
}

impl std::error::Error for Fault {}

impl From<std::io::Error> for Fault {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind as Io;
        let kind = match e.kind() {
            Io::NotFound => Kind::Missing,
            Io::PermissionDenied => Kind::Refused,
            Io::TimedOut => Kind::TooSlow,
            Io::ConnectionRefused | Io::ConnectionReset | Io::ConnectionAborted | Io::NotConnected | Io::BrokenPipe => {
                Kind::Unreachable
            }
            Io::InvalidInput => Kind::Wrong,
            _ => Kind::Broken,
        };
        Self::new(kind, e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_never_holds_a_key() {
        let fault = Fault::new(Kind::Unreachable, "401 for https://me:hunter22@example.com/").in_part("models");
        assert_eq!(
            fault.to_string(),
            "models: 401 for https://[REDACTED:url-credentials]@example.com/"
        );
        assert!(!format!("{fault:?}").contains("hunter22"));
    }
}
