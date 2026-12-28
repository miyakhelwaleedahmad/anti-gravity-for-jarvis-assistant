//! Every word rule of the TypeScript brain, held against what V8 answered
//! (tests/recordings/patterns.jsonl, made by tests/record/patterns.ts).

use std::collections::HashSet;
use std::path::PathBuf;

use jarvis_base::pattern::Pattern;
use serde_json::Value;

fn recording(file: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/recordings")
        .join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}

/// The texts in the order `tests/record/patterns.ts` takes them.
fn texts() -> (Vec<String>, Vec<String>) {
    let json = |file| serde_json::from_str::<Value>(&recording(file)).unwrap();
    let (own, inputs) = (json("texts.json"), json("inputs.json"));
    let mut all = strings(&own["hard"]);
    all.extend(strings(&json("phrases.json")));
    for part in ["commands", "addresses", "apps", "paths"] {
        all.extend(strings(&inputs[part]));
    }
    let mut seen = HashSet::new();
    all.retain(|t| seen.insert(t.clone()) && t.chars().all(|c| c < '\u{10000}'));
    (all, strings(&own["pictures"]))
}

fn own_words(rule: &str) -> Vec<String> {
    let mut text = rule.to_owned();
    for (from, to) in [
        (r"\s+", " "),
        (r"\s*", " "),
        (r"\d+", "12"),
        (r"\d", "7"),
        (r"\b", ""),
        ("(?:", ""),
        ("[a-z]", "q"),
        (".*", " z "),
        (".+", " z "),
        ("(", ""),
        (")", ""),
        ("?", ""),
        ("^", ""),
        ("$", ""),
        ("\\", ""),
    ] {
        text = text.replace(from, to);
    }
    text.split('|').map(str::to_owned).collect()
}

fn add(sum: &mut u32, text: &str) {
    for b in text.bytes() {
        *sum = (*sum ^ u32::from(b)).wrapping_mul(0x0100_0193);
    }
}

#[test]
fn every_rule_finds_what_it_found_before() {
    let (plain, pictures) = texts();
    let mut different = Vec::new();
    let mut rules = 0;
    for line in recording("patterns.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let (rule, flags) = (case["in"][0].as_str().unwrap(), case["in"][1].as_str().unwrap());
        rules += 1;
        let pattern = match Pattern::new(rule, flags) {
            Ok(pattern) => pattern,
            Err(e) => {
                different.push(e.to_string());
                continue;
            }
        };
        let (mut hits, mut sum) = (0u64, 0x811c_9dc5u32);
        let own = own_words(rule);
        let whole = pictures.iter().filter(|_| flags.contains('u'));
        for text in plain.iter().chain(whole).chain(&own) {
            let mut found = String::new();
            for hit in pattern.all(text).take(if flags.contains('g') { usize::MAX } else { 1 }) {
                let groups: Vec<String> = (0..=hit.groups())
                    .map(|n| hit.group(n).map_or_else(|| "-".to_owned(), |g| format!("+{g}")))
                    .collect();
                found.push_str(&groups.join("\u{1}"));
                found.push('\u{2}');
            }
            if !found.is_empty() {
                hits += 1;
                add(&mut sum, &format!("{text}\u{3}{found}"));
            }
        }
        if (Some(hits), Some(u64::from(sum))) != (case["out"][0].as_u64(), case["out"][1].as_u64()) {
            different.push(format!("/{rule}/{flags}: {hits} texts, recorded {}", case["out"]));
        }
    }
    assert!(rules > 1_400, "only {rules} rules were read");
    assert!(
        different.is_empty(),
        "{} of {rules} differ:\n{}",
        different.len(),
        different.join("\n")
    );
}
