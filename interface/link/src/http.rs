//! Plain HTTP to JARVIS on this PC, and nowhere else.

use std::time::Duration;

const MAX_ANSWER: u64 = 2 * 1024 * 1024;

pub type Answer = Result<ureq::http::Response<ureq::Body>, ureq::Error>;

/// Why JARVIS could not be reached.
#[derive(Clone, Debug, PartialEq)]
pub enum Lost {
    NotRunning,
    /// It is there, but no answer came in time.
    Silent,
    Trouble(String),
}

/// `silent`: how long an answer may take.
pub fn agent(silent: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(silent))
        .timeout_connect(Some(Duration::from_secs(3)))
        // Only ever this PC: no proxy from the system, and no being sent elsewhere.
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into()
}

pub fn base(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

pub fn read_text(answer: &mut ureq::http::Response<ureq::Body>) -> Result<String, ureq::Error> {
    answer.body_mut().with_config().limit(MAX_ANSWER).read_to_string()
}

pub fn lost(err: &ureq::Error) -> Lost {
    match err {
        ureq::Error::Timeout(_) => Lost::Silent,
        ureq::Error::ConnectionFailed | ureq::Error::Protocol(_) => Lost::NotRunning,
        ureq::Error::Io(e) => match e.kind() {
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => Lost::Silent,
            // The last four: JARVIS stopped while the question was open.
            std::io::ErrorKind::ConnectionRefused
            | std::io::ErrorKind::ConnectionReset
            | std::io::ErrorKind::ConnectionAborted
            | std::io::ErrorKind::BrokenPipe
            | std::io::ErrorKind::UnexpectedEof => Lost::NotRunning,
            kind => Lost::Trouble(kind.to_string()),
        },
        _ => Lost::Trouble("unexpected answer".into()),
    }
}
