//! The same failure has the same name, whoever tells of it and whenever
//! (`core/failureSignature.ts`): what is another one each time is taken out.

use sha2::{Digest as _, Sha256};

use crate::text::first;
use crate::{hits, replaced};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Permission,
    /// The network, or somebody else's service.
    External,
    /// Something is not installed or not plugged in.
    Environment,
    /// A mistake in JARVIS.
    #[serde(rename = "code_defect")]
    Code,
    /// A program that ended, hung or was too slow.
    Runtime,
    Unknown,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Permission => "permission",
            Self::External => "external",
            Self::Environment => "environment",
            Self::Code => "code_defect",
            Self::Runtime => "runtime",
            Self::Unknown => "unknown",
        }
    }

    /// `code`: a word for machines, when there is one (`APPROVAL_DENIED`).
    pub fn of(message: &str, code: &str) -> Self {
        let text = format!("{code} {message}");
        // Rust's own word for a mistake in the code, whatever it speaks of.
        if hits!(r"\bpanicked at \S.*\.rs:\d+:\d+", &text) {
            Self::Code
        } else if hits!(
            r"\b(permission|denied|not approved|did not approve|approval|refused by|risk_refused|not_allowed|full control|policy)\b",
            "i",
            &text
        ) {
            Self::Permission
        } else if hits!(
            r"\b(401|403|unauthori[sz]ed|forbidden|api.?key|rate.?limit|429|50[0234]|overloaded|econnrefused|enotfound|eai_again|econnreset|fetch failed|socket hang up|network|dns|provider|quota|service unavailable)\b",
            "i",
            &text
        ) {
            Self::External
        } else if hits!(
            r"\b(no module named|module not found|cannot find module|enoent|not installed|command not found|is not recognized|no (?:audio|output) device|microphone|no default (?:input|output)|requires windows|needs windows|\.venv|pwsh)\b",
            "i",
            &text
        ) {
            Self::Environment
        } else if hits!(
            r"\b(typeerror|referenceerror|syntaxerror|rangeerror|cannot read propert(?:y|ies)|is not a function|is not defined|undefined is not|attributeerror|keyerror|indexerror|nameerror|assertion|unexpected token)\b",
            "i",
            &text
        ) {
            Self::Code
        } else if hits!(
            r"\b(crash|exited with code|exit code|killed|sigkill|sigterm|disconnected|websocket|epipe|timed? ?out|timeout|stalled|not ready|hung)\b",
            "i",
            &text
        ) {
            Self::Runtime
        } else {
            Self::Unknown
        }
    }
}

/// The line that says what went wrong. Of a report from Python it is the last one.
pub fn headline(message: &str) -> &str {
    let mut lines = message.lines().map(str::trim).filter(|line| !line.is_empty());
    let Some(top) = lines.next() else { return "" };
    if !top.contains("Traceback (most recent call last)") {
        return top;
    }
    let is_fault = |line: &&str| {
        !line.starts_with("File \"") && hits!(r"^[A-Za-z_.]+(Error|Exception|Exit|Interrupt|Warning)\b", line)
    };
    let last = lines.clone().next_back().unwrap_or(top);
    lines.rev().find(is_fault).unwrap_or(last)
}

/// Without numbers, names, addresses, folders and what stands in quotes.
pub fn plain(message: &str) -> String {
    let text = replaced!(message, "\u{1b}\\[[0-9;]*m", "g", "");
    let text = replaced!(&text, r"https?://\S+", "gi", "<url>");
    let text = replaced!(
        &text,
        r"\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b",
        "gi",
        "<id>"
    );
    let text = replaced!(
        &text,
        r#"(?:[A-Za-z]:\\|\\\\|/)(?:[^\s'"():,]+[\\/])+[^\s'"():,]*"#,
        "g",
        "<path>"
    );
    let text = replaced!(&text, r#""[^"\n]{0,200}"|'[^'\n]{0,200}'|`[^`\n]{0,200}`"#, "g", "<q>");
    let text = replaced!(&text, r"\b0x[0-9a-f]+\b", "gi", "<hex>");
    let text = replaced!(&text, r"\b[0-9a-f]{16,}\b", "gi", "<hex>");
    let text = replaced!(
        &text,
        r"\b(?:tts|req|call|goal|task|graph|node|ep|trace)[-_][0-9a-z_-]+",
        "gi",
        "<id>"
    );
    let text = replaced!(&text, r"\d+(?:\.\d+)?", "g", "<n>");
    let text = replaced!(&text, r"\s+", "g", " ");
    first(&text.trim().to_lowercase(), 240).to_owned()
}

/// "sig-" and 12 signs. `part`: "tool:open_app", "service:tts", "goal_task".
pub fn signature(part: &str, tool: &str, message: &str) -> String {
    let text = format!("{part}\n{tool}\n{}", plain(headline(message)));
    let digest = Sha256::digest(text.as_bytes());
    let signs: String = digest[..6].iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sig-{signs}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_changes_each_time_does_not_count() {
        let of = |message: &str| signature("service:tts", "", message);
        assert_eq!(
            of("tts-12 read C:\\Users\\a\\b.wav after 3.5 s: \"hello\""),
            of("tts-13 read D:\\x\\y\\c.wav after 11 s: \"bye\"")
        );
        assert_ne!(of("it broke"), signature("service:stt", "", "it broke"));
        assert_ne!(of("it broke"), signature("service:tts", "speak", "it broke"));
        assert_eq!(
            plain("\u{1b}[31mBad\u{1b}[0m 0xFF at https://a.example/x?y"),
            "bad <hex> at <url>"
        );
    }

    #[test]
    fn the_line_that_says_it() {
        let python =
            "Traceback (most recent call last):\n  File \"a.py\", line 3\n    x()\nValueError: no such voice\n";
        assert_eq!(headline(python), "ValueError: no such voice");
        assert_eq!(
            headline("Traceback (most recent call last):\n  File \"a.py\"\n odd"),
            "odd"
        );
        assert_eq!(headline("\n  one \n two"), "one");
        assert_eq!(headline(" \n"), "");
    }

    #[test]
    fn what_kind_it_is() {
        for (message, code, kind) in [
            ("no", "APPROVAL_DENIED approval", "permission"),
            ("fetch failed", "", "external"),
            ("No module named torch", "", "environment"),
            ("x is not a function", "", "code_defect"),
            ("it timed out", "", "runtime"),
            (
                "the tool broke while it ran: panicked at hands/src/web.rs:1:2: it timed out",
                "",
                "code_defect",
            ),
            ("they panicked at noon, access denied", "", "permission"),
            ("odd", "", "unknown"),
        ] {
            assert_eq!(Kind::of(message, code).name(), kind);
        }
    }
}
