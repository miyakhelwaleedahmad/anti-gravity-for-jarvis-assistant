//! The folder `furnish` of tests/record/guard.ts makes, as Windows has it.

use jarvis_base::paths::Style;
use jarvis_guard::files::{Disk, Folders};
use serde_json::Value;

pub const TEMP: &str = r"C:\rec-temp";
pub const WORK: &str = r"C:\rec-temp\jarvis-rec-1";
pub const HOME: &str = r"C:\Users\rec-owner";

pub fn folders() -> Folders {
    Folders {
        style: Style::Windows,
        jarvis: WORK.into(),
        temp: TEMP.into(),
        home: HOME.into(),
    }
}

/// What exists, in any mix of large and small letters.
pub struct Furnished;

const FILES: [&str; 8] = [
    "notes.txt",
    r"src\app.ts",
    ".env",
    r"keys\id_rsa",
    r"projects\app\package.json",
    r"projects\bare\readme.md",
    "package.json",
    r"data\logs\security_audit.log",
];
const IN_WORK: [&str; 10] = [
    "",
    "src",
    "keys",
    "projects",
    r"projects\app",
    r"projects\app\.git",
    r"projects\bare",
    "memory",
    "data",
    r"data\logs",
];

impl Disk for Furnished {
    fn real(&self, path: &str) -> Option<String> {
        let path = path.trim_end_matches('\\');
        let in_work = FILES.iter().chain(&IN_WORK).map(|f| format!(r"{WORK}\{f}"));
        let own = ["", r"\Desktop", r"\Documents", r"\Downloads"].map(|f| format!("{HOME}{f}"));
        let others = [
            r"C:",
            r"C:\Users",
            r"C:\Users\Public",
            r"C:\Windows",
            r"C:\Windows\win.ini",
            TEMP,
        ]
        .map(str::to_owned);
        in_work
            .chain(own)
            .chain(others)
            .map(|f| f.trim_end_matches('\\').to_owned())
            .find(|f| f.eq_ignore_ascii_case(path))
            .map(|f| if f == "C:" { r"C:\".into() } else { f })
    }

    fn file_size(&self, path: &str) -> Option<u64> {
        FILES
            .iter()
            .any(|f| format!(r"{WORK}\{f}").eq_ignore_ascii_case(path))
            .then_some(6)
    }
}

/// `<work>` and the like in an input, as places.
pub fn here(value: &Value) -> Value {
    walk(value, &|s| {
        s.replace("<work>", WORK).replace("<tmp>", TEMP).replace("<home>", HOME)
    })
}

/// And back, in an answer.
pub fn plain(value: &Value) -> Value {
    walk(value, &|s| {
        [(WORK, "<work>"), (HOME, "<home>"), (TEMP, "<tmp>")]
            .iter()
            .fold(s.to_owned(), |text, (place, name)| {
                let mut out = String::new();
                let mut rest = text.as_str();
                while let Some(at) = rest.to_ascii_lowercase().find(&place.to_ascii_lowercase()) {
                    out.push_str(&rest[..at]);
                    out.push_str(name);
                    rest = &rest[at + place.len()..];
                }
                out + rest
            })
    })
}

fn walk(value: &Value, change: &dyn Fn(&str) -> String) -> Value {
    match value {
        Value::String(s) => change(s).into(),
        Value::Array(list) => list.iter().map(|v| walk(v, change)).collect(),
        Value::Object(fields) => fields.iter().map(|(k, v)| (k.clone(), walk(v, change))).collect(),
        other => other.clone(),
    }
}
