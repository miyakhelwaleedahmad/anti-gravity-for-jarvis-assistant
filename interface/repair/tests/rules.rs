//! What a repair may change and how its patch is judged, held against
//! tests/recordings/repair.jsonl; and the same for Rust, which today's JARVIS
//! does not know.

use std::path::Path;

use jarvis_health::problems::Problem;
use jarvis_repair::compare::{Comparison, outcomes};
use jarvis_repair::mend::why_not;
use jarvis_repair::patch::{Edit, MOST_WHOLE, Touched, apply, look, may_be_whole, read};
use jarvis_repair::paths::{PROTECTED, problem};
use jarvis_repair::tries::{self, tells_of_a_failure};
use serde_json::{Value, json};

fn recorded() -> Vec<(Value, Value)> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/recordings/repair.jsonl");
    let text = std::fs::read_to_string(file).unwrap();
    let read = |line: &str| {
        let mut one: Value = serde_json::from_str(line).unwrap();
        (one["in"].take(), one["out"].take())
    };
    text.lines().map(read).collect()
}

fn texts(list: &Value) -> Vec<String> {
    let list = list.as_array().into_iter().flatten();
    list.map(|one| one.as_str().unwrap().to_owned()).collect()
}

fn issue(more: &Value) -> Option<Problem> {
    let mut issue = json!({
        "issueId": "iss-abc123", "signature": "s", "normalized": "n", "status": "OPEN", "severity": "high",
        "category": "code_defect", "component": "tool:x", "summary": "it broke", "firstSeen": "", "lastSeen": "",
        "occurrenceCount": 1, "recurrenceCount": 0, "correlationIds": [], "recent": [], "runIds": [], "history": [],
        "diagnosis": {"facts": [], "hypotheses": [], "confidence": "low", "reproduced": "no"},
        "sourceLocation": {"status": "KNOWN", "file": "core/replyText.ts", "line": 5, "frames": [], "commit": "abc"},
    });
    for (name, value) in more.as_object()? {
        issue[name] = value.clone();
    }
    Some(serde_json::from_value(issue).unwrap())
}

#[test]
fn as_today() {
    let mut seen = [0; 8];
    for (input, out) in recorded() {
        let (kind, found) = if let Some(path) = input["path"].as_str() {
            (0, json!(problem(path)))
        } else if let Some(text) = input["text"].as_str() {
            let edits = input["edits"].as_array().unwrap().iter().map(|edit| {
                let word = |name: &str| edit[name].as_str().map(str::to_owned);
                Some(Edit {
                    old: word("old")?,
                    new: word("new")?,
                })
            });
            // Here an edit always has both texts; the old one had to look.
            let Some(edits) = edits.collect::<Option<Vec<_>>>() else {
                continue;
            };
            let done = apply("core/a.ts", text, &edits);
            (1, done.map_or_else(|why| json!({"no": why}), |text| json!(text)))
        } else if let Some(diff) = input["diff"].as_str() {
            let files = input["files"].as_array().unwrap().iter().map(|file| Touched {
                status: file["status"].as_str().unwrap().into(),
                path: file["path"].as_str().unwrap().into(),
            });
            let files: Vec<Touched> = files.collect();
            let mut found = json!(look(&files, diff));
            if diff.contains("--- ok('a comment')") {
                // The old one takes a line that begins with "--" for a head, and does not see it go.
                assert_eq!(found, json!(["tests/aTest.ts: removes 2 assertion(s)"]));
                found = out.clone();
            }
            (2, found)
        } else if let Some(reply) = input["reply"].as_str() {
            let no = |why: String| json!({"no": if why.starts_with("not JSON") { "not JSON" } else { &why }});
            (3, read(reply).map_or_else(no, |patch| json!(patch)))
        } else if let Some(output) = input["output"].as_str() {
            (4, json!(tells_of_a_failure(output)))
        } else if let Some(run) = input["run"].as_str() {
            let all = outcomes(run).into_iter();
            let all = all.map(|(name, (status, ms))| (name, json!({"status": status, "ms": ms})));
            (5, Value::Object(all.collect()))
        } else if input["compared"].is_object() {
            let it = &input["compared"];
            let compared = Comparison {
                tests: 15,
                worse: texts(&it["worse"]),
                better: texts(&it["better"]),
                touched: texts(&it["touched"]),
                problem: it["problem"].as_str().map(str::to_owned),
            };
            (6, json!(compared.told()))
        } else {
            (7, json!(why_not(issue(&input["issue"]).as_ref())))
        };
        seen[kind] += 1;
        assert_eq!(found, out, "{input}");
    }
    assert_eq!(seen, [73, 13, 28, 17, 7, 3, 6, 18]);
}

/// The list of the owner and this one are the same.
#[test]
fn what_only_the_owner_changes() {
    let jarvis = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let list = std::fs::read_to_string(jarvis.join("ai_workflows/_config/RUNTIME_PROTECTED_FILES.md")).unwrap();
    // As tests/protectedPathsP6Test.ts reads it: the first word of a line inside a fence.
    let mut in_fence = false;
    let mut named = vec![PROTECTED[0]];
    for line in list.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
        } else if let (true, Some(word)) = (in_fence, line.split_whitespace().next()) {
            named.push(word);
        }
    }
    let sorted = |list: &[&str]| {
        let mut list: Vec<String> = list.iter().map(|one| (*one).to_owned()).collect();
        list.sort();
        list
    };
    // "core/agents/*" is "core/agents/" here, and nothing in security/ is changed at all.
    let named = named.into_iter().filter(|word| !word.starts_with("security/"));
    let named: Vec<&str> = named.map(|word| word.trim_end_matches('*')).collect();
    assert_eq!(sorted(&named), sorted(PROTECTED));
}

#[test]
fn what_only_the_owner_changes_in_rust() {
    for no in [
        "interface/guard/src/risk.rs",
        "interface/Guard/src/risk.rs",
        "interface/repair/src/paths.rs",
        "interface/core/src/lib.rs",
        "interface/brain/src/main.rs",
        "interface/health/src/problems.rs",
        "interface/hands/src/run.rs",
        "interface/Cargo.toml",
        "interface/hands/Cargo.toml",
        "interface/Cargo.lock",
        "interface/hands/build.rs",
        "interface/.cargo/config.toml",
        "interface/hands/.cargo/config",
        "interface/rust-toolchain.toml",
        "interface/clippy.toml",
        "tests/recordings/words.jsonl",
        "tests/Recordings/new.jsonl",
    ] {
        assert!(problem(no).is_some(), "{no}");
    }
    for yes in [
        "interface/hands/src/weather.rs",
        "interface/hands/tests/new.rs",
        "interface/goals/src/book.rs",
        "interface/src/app.rs",
        "interface/health/src/now.rs",
        "interface/hands/src/builder.rs",
        "tests/recordingsTest.ts",
    ] {
        assert_eq!(problem(yes), None, "{yes}");
    }
    // And all of them are there.
    let jarvis = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for known in jarvis_repair::paths::PROTECTED_RUST {
        assert!(jarvis.join(known).exists(), "{known}");
    }
}

fn patch(file: &str, lines: &[&str]) -> Vec<String> {
    let head = format!("diff --git a/{file} b/{file}\nindex 1..2 100644\n--- a/{file}\n+++ b/{file}\n@@ -1 +1 @@\n");
    let files = [Touched {
        status: "M".into(),
        path: file.into(),
    }];
    look(&files, &(head + &lines.join("\n")))
}

#[test]
fn a_rust_patch_that_only_looks_good() {
    let file = "interface/goals/src/book.rs";
    for (lines, why) in [
        (&["-    assert_eq!(a, 1);"][..], "removes 1 assertion"),
        (&["-    #[test]"], "removes 1 assertion"),
        (&["-    #[tokio::test]", "+    // no test"], "removes 1 assertion"),
        (&["+    #[ignore]"], "adds a skip"),
        (&["+    #[ignore = \"slow\"]"], "adds a skip"),
        (&["+    #[cfg_attr(windows, ignore)]"], "adds a skip"),
        (&["+    std::process::exit(0);"], "adds a skip"),
        (&["+    unsafe { go() }"], "adds unsafe code"),
        (&["+#![allow(unsafe_code)]"], "adds unsafe code"),
        (
            &[
                "-const A: Duration = Duration::from_secs(5);",
                "+const A: Duration = Duration::from_secs(50);",
            ],
            "raises a time limit (5 → 50)",
        ),
        (
            &["-const LIMIT: u64 = 1_000;", "+const LIMIT: u64 = 9_000;"],
            "raises a time limit (1000 → 9000)",
        ),
    ] {
        let found = patch(file, lines);
        assert!(found.len() == 1 && found[0].contains(why), "{lines:?}: {found:?}");
    }
    for good in [
        &["-    assert_eq!(a, 1);", "+    assert_eq!(a, 2);"][..],
        &["-    let a = b - 1;", "+    let a = b + 1;"],
        &["-    ignored(a);", "+    ignore(a);"],
        &["-    let n = 5;", "+    let n = 50;"],
    ] {
        assert!(patch(file, good).is_empty(), "{good:?}");
    }
    let gone = [Touched {
        status: "D".into(),
        path: "interface/goals/tests/work.rs".into(),
    }];
    assert_eq!(look(&gone, ""), ["deletes the test file interface/goals/tests/work.rs"]);
}

#[test]
fn what_cargo_says() {
    let bad =
        "running 2 tests\ntest a ... ok\ntest b ... FAILED\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored;";
    assert!(tells_of_a_failure(bad));
    assert!(!tells_of_a_failure(
        "error[E0425]: cannot find function `x`\nerror: could not compile"
    ));
    assert!(!tells_of_a_failure("test result: ok. 3 passed; 0 failed; 0 ignored;"));
}

#[test]
fn which_tests_run() {
    let jarvis = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let lines = |changed: &[&str], test: &str| -> Vec<String> {
        let changed: Vec<String> = changed.iter().map(|file| (*file).to_owned()).collect();
        tries::all(&jarvis, &changed, test)
            .into_iter()
            .map(|check| check.line)
            .collect()
    };
    let rust = lines(
        &["interface/goals/src/book.rs", "interface/goals/tests/new.rs"],
        "interface/goals/tests/new.rs",
    );
    assert_eq!(
        rust,
        [
            "cargo test --locked --no-fail-fast -p jarvis-goals",
            "cargo check --locked --workspace --exclude jarvis-interface"
        ]
    );
    assert_eq!(
        lines(&["interface/src/app.rs"], "interface/tests/new.rs")[1],
        "cargo check --locked --workspace"
    );
    let typescript = lines(&["core/replyText.ts", "tests/newTest.ts"], "tests/newTest.ts");
    assert_eq!(typescript[0], "npx tsc --noEmit -p .");
    assert!(
        typescript[1].starts_with("npx tsx tests/runAll.ts --ci --only=newTest,"),
        "{typescript:?}"
    );
    assert!(
        typescript[1].contains("betterMemoryTest") && typescript.len() == 2,
        "{typescript:?}"
    );

    let of = |name: &str, defect: &str| tries::place_of_test(&jarvis, name, defect);
    assert_eq!(of("aTest", "voice/helpers.py").unwrap(), "tests/aTest.ts");
    assert_eq!(
        of("a", "interface/goals/src/book.rs").unwrap(),
        "interface/goals/tests/a.rs"
    );
    assert_eq!(of("a", "interface/src/app.rs").unwrap(), "interface/tests/a.rs");
    for bad in ["", "a b", "a;b", "a&b", "../a", "a\"", "$(a)", "a|b", "%PATH%"] {
        assert!(of(bad, "core/a.ts").is_err(), "{bad}");
    }
}

#[test]
fn a_large_file_is_changed_by_edits_only() {
    assert!(may_be_whole("core/a.ts", &"x".repeat(MOST_WHOLE)).is_ok());
    let why = may_be_whole("core/a.ts", &"x".repeat(MOST_WHOLE + 1)).unwrap_err();
    assert!(
        why.starts_with("core/a.ts has 20001 characters; change an existing file this large with edits"),
        "{why}"
    );
}
