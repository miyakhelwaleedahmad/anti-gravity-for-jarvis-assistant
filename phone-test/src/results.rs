//! What was proved and how. Kept in the test folder, so that the test goes on
//! after the PC was restarted, and written as a report.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// How something is known. The report never mixes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum How {
    /// This program looked at the PC itself.
    Pc,
    /// This program played a phone. No real phone had a part in it.
    MadeUp,
    /// The owner did it on the real phone, and JARVIS's own log or files show it.
    PhoneAndLog,
    /// The owner did it on the real phone and told what was to be seen.
    PhoneAndOwner,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Passed,
    Failed,
    LeftOut,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct One {
    pub how: How,
    pub state: State,
    pub note: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Results {
    /// "Android phone", "fingerprint": in the owner's words of the list.
    pub about: BTreeMap<String, String>,
    pub all: BTreeMap<String, One>,
    #[serde(skip)]
    file: PathBuf,
}

/// Everything there is to test, in order: a name to keep it by, and what it says.
pub type List = Vec<(How, &'static str, &'static str)>;

impl Results {
    /// # Errors
    /// The file is there and cannot be read. It is not touched.
    pub fn open(folder: &Path) -> Result<Self, String> {
        let file = folder.join("phone-test.json");
        let mut results: Self = match std::fs::read_to_string(&file) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{} cannot be read: {e}", file.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(format!("{} cannot be read: {e}", file.display())),
        };
        results.file = file;
        Ok(results)
    }

    /// Written at once: the next step may be to restart the PC.
    ///
    /// # Errors
    /// The disk refuses.
    pub fn keep(&mut self, name: &str, how: How, state: State, note: impl Into<String>) -> Result<(), String> {
        let note = note.into();
        self.all.insert(name.into(), One { how, state, note });
        self.save()
    }

    /// # Errors
    /// The disk refuses.
    pub fn save(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&self.file, text).map_err(|e| format!("The results cannot be written: {e}"))
    }

    pub fn passed(&self, name: &str) -> bool {
        self.all.get(name).is_some_and(|one| one.state == State::Passed)
    }

    /// No name of a phone, a person, a PC or an address is ever in it.
    pub fn report(&self, list: &List) -> String {
        let mut text = String::from("# JARVIS on the phone: what was tested on this PC\n");
        for (name, value) in &self.about {
            let _ = write!(text, "\n- {name}: {value}");
        }
        text.push('\n');
        let parts = [
            (
                How::Pc,
                "This PC, looked at by the test program",
                "The real PC. No phone had a part in it.",
            ),
            (
                How::MadeUp,
                "A made-up phone (simulated)",
                "The test program played the phone, on this PC, against the real running JARVIS. **This says nothing about a real phone.**",
            ),
            (
                How::PhoneAndLog,
                "The real phone, shown by JARVIS's own log or files",
                "The owner did it on the phone; the PC wrote it down by itself.",
            ),
            (
                How::PhoneAndOwner,
                "The real phone, as the owner saw it",
                "Only the owner could see it. The PC cannot prove it.",
            ),
        ];
        for (how, title, about) in parts {
            let _ = write!(
                text,
                "\n## {title}\n\n{about}\n\n| Test | Result | Note |\n|---|---|---|\n"
            );
            for (_, name, what) in list.iter().filter(|(of, ..)| *of == how) {
                let one = self.all.get(*name);
                let result = match one.map(|one| one.state) {
                    Some(State::Passed) => "passed",
                    Some(State::Failed) => "**FAILED**",
                    Some(State::LeftOut) => "left out",
                    None => "not done",
                };
                let note = one.map_or("", |one| &one.note).replace(['|', '\n', '\r'], " ");
                let _ = writeln!(text, "| {what} | {result} | {note} |");
            }
        }
        let open = list.iter().filter(|(_, name, _)| !self.passed(name)).count();
        let _ = match open {
            0 => write!(text, "\nEverything in this list passed.\n"),
            _ => write!(
                text,
                "\n**{open} of {} have not passed. The test on the real phone is not finished.**\n",
                list.len()
            ),
        };
        text.push_str(
            "\nThe phone decides what it takes as its lock: its PIN may have stood in for the fingerprint or the face, \
             and the PC cannot tell.\n",
        );
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("phone-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn the_report_says_what_is_simulated_and_what_is_not_done() {
        let list: List = vec![(How::MadeUp, "a", "Sent twice"), (How::PhoneAndLog, "b", "A yes")];
        let folder = folder("report");
        let mut results = Results::open(&folder).unwrap();
        results.keep("a", How::MadeUp, State::Passed, "401").unwrap();
        let text = results.report(&list);
        let (made_up, real) = text.split_once("## The real phone, shown").unwrap();
        assert!(made_up.contains("| Sent twice | passed | 401 |") && made_up.contains("(simulated)"));
        assert!(real.contains("| A yes | not done |") && real.contains("**1 of 2 have not passed."));
        assert!(!text.contains("Everything in this list passed"));
        // After a restart of the PC it goes on from there.
        let again = Results::open(&folder).unwrap();
        assert!(again.passed("a") && !again.passed("b"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn failed_and_left_out_are_not_passed() {
        let list: List = vec![(How::Pc, "a", "A"), (How::Pc, "b", "B")];
        let folder = folder("failed");
        let mut results = Results::open(&folder).unwrap();
        results.keep("a", How::Pc, State::Failed, "x | y").unwrap();
        results.keep("b", How::Pc, State::LeftOut, "").unwrap();
        let text = results.report(&list);
        assert!(text.contains("| A | **FAILED** | x   y |") && text.contains("**2 of 2 have not passed."));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_broken_file_is_not_written_over() {
        let folder = folder("broken");
        std::fs::write(folder.join("phone-test.json"), "{").unwrap();
        assert!(Results::open(&folder).is_err());
        assert_eq!(std::fs::read_to_string(folder.join("phone-test.json")).unwrap(), "{");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
