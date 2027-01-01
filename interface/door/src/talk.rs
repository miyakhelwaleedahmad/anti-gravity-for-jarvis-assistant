//! What was asked on a phone and answered there. A fixed command leaves no line
//! in JARVIS's memory, and its answer is not said aloud at the PC; here the
//! phone finds both. Kept until JARVIS ends, and never on the disk.

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};

const KEPT: usize = 100;
/// The same words within so many milliseconds are the same line.
const SAME: i64 = 5 * 60_000;

struct Line {
    phone: String,
    number: u64,
    by_owner: bool,
    text: String,
    at: i64,
}

#[derive(Default)]
pub struct Lines(Mutex<(u64, VecDeque<Line>)>);

impl Lines {
    fn add(&self, phone: &str, by_owner: bool, text: &str, at: i64) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (number, lines) = &mut *all;
        // JARVIS shows a reply whole and then says its first sentences.
        let last = lines.iter().rfind(|line| line.phone == phone);
        if !by_owner && last.is_some_and(|last| !last.by_owner && last.text.contains(text)) {
            return;
        }
        *number += 1;
        if lines.len() == KEPT {
            lines.pop_front();
        }
        lines.push_back(Line {
            phone: phone.to_owned(),
            number: *number,
            by_owner,
            text: text.to_owned(),
            at,
        });
    }

    pub fn asked(&self, phone: &str, text: &str, at: i64) {
        self.add(phone, true, text, at);
    }

    pub fn answered(&self, phone: &str, text: &str, at: i64) {
        self.add(phone, false, text, at);
    }

    /// What was said on this phone.
    pub fn forget_of(&self, phone: &str) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.1.retain(|line| line.phone != phone);
    }

    pub fn forget(&self) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).1.clear();
    }

    /// The talk as JARVIS remembers it, with the lines of this phone, by time and each once.
    pub fn with(&self, phone: &str, remembered: Vec<Value>) -> Vec<Value> {
        let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mine: Vec<&Line> = all.1.iter().filter(|line| line.phone == phone).collect();
        let at = |one: &Value| one["at"].as_i64().unwrap_or_default();
        let is_mine = |one: &Value| {
            mine.iter().any(|line| {
                line.by_owner == (one["from"] == "user")
                    && line.at.abs_diff(at(one)) < SAME.unsigned_abs()
                    && one["text"] == *line.text
            })
        };
        let mut talk: Vec<Value> = remembered.into_iter().filter(|one| !is_mine(one)).collect();
        talk.extend(mine.iter().map(|line| {
            json!({
                "id": format!("phone-{}", line.number), "from": if line.by_owner { "user" } else { "assistant" },
                "at": line.at, "text": line.text,
            })
        }));
        talk.sort_by_key(at);
        talk
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_line_stands_there_once_and_only_on_its_phone() {
        let lines = Lines::default();
        lines.asked("a", "open notepad", 10);
        lines.answered("a", "Opening Notepad, sir. It is there.", 20);
        lines.answered("a", "Opening Notepad, sir.", 21);
        lines.asked("b", "secret of the other one", 30);
        let told = |phone: &str| -> Vec<(i64, String)> {
            let remembered = vec![
                json!({"id": "m1", "from": "user", "at": 1, "text": "hello"}),
                json!({"id": "m2", "from": "user", "at": 11, "text": "open notepad"}),
                json!({"id": "m3", "from": "assistant", "at": 15, "text": "open notepad"}),
                json!({"id": "m4", "from": "user", "at": 400_000, "text": "open notepad"}),
            ];
            let all = lines.with(phone, remembered);
            let of = |one: &Value| (one["at"].as_i64().unwrap(), one["id"].as_str().unwrap().to_owned());
            all.iter().map(of).collect()
        };
        let want = [(1, "m1"), (10, "phone-1"), (15, "m3"), (20, "phone-2"), (400_000, "m4")];
        assert_eq!(told("a"), want.map(|(at, id)| (at, id.to_owned())));
        assert_eq!(told("c").len(), 4);
        lines.forget();
        assert_eq!(told("a").len(), 4);
        (0..250).for_each(|n| lines.asked("a", "x", n));
        assert_eq!(lines.with("a", Vec::new()).len(), KEPT);
    }
}
