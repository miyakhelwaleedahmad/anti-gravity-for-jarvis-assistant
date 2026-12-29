//! The code before a repair and after it, by tests that no repair may change
//! (`core/compareVersions.ts`): what passed before must pass after. Each
//! version runs in a copy of its own.
//!
//! For the TypeScript and Python part that is the list of `tests/fixed-set.json`;
//! for the Rust part it is every test that was there before.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use jarvis_base::stop::Stop;
use jarvis_base::text::first;
use jarvis_base::{chance, hits, pattern};
use serde_json::Value;

use crate::copy::{git, link_packages, remove};
use crate::tries::{Check, Shells, is_rust};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    pub tests: usize,
    pub worse: Vec<String>,
    pub better: Vec<String>,
    /// Files of the fixed tests that the repair changes.
    pub touched: Vec<String>,
    /// Why it could not be compared.
    pub problem: Option<String>,
}

impl Comparison {
    /// For the owner.
    pub fn told(&self) -> String {
        if let Some(why) = &self.problem {
            return format!("I could not compare it with the version before: {why}. Compare it before you merge.");
        }
        if !self.touched.is_empty() {
            return format!(
                "Do not merge it: it changes the fixed test set ({}).",
                self.touched.join(", ")
            );
        }
        if !self.worse.is_empty() {
            return format!(
                "Do not merge it: {} of {} fixed tests passed before and fail with it ({}).",
                self.worse.len(),
                self.tests,
                self.worse.join(", ")
            );
        }
        let better = match self.better.len() {
            0 => String::new(),
            n => format!(", and {n} better"),
        };
        format!(
            "Compared with the version before: none of the {} fixed tests is worse{better}.",
            self.tests
        )
    }
}

pattern!(TYPESCRIPT, r"^ {2}([A-Z]+) +([A-Za-z0-9]+Test) +(?:(\d+)ms)?", "gm");
pattern!(
    RUST,
    r"^test (\S+)(?: - should panic)? \.\.\. (ok|FAILED|ignored)",
    "gm"
);

/// Each test and what became of it: "PASS", "FAIL" …
pub fn outcomes(output: &str) -> BTreeMap<String, (String, u64)> {
    let mut found = BTreeMap::new();
    let _ = TYPESCRIPT.replace_with(output, |hit| {
        let ms = hit.group(3).and_then(|ms| ms.parse().ok()).unwrap_or(0);
        found.insert(hit.text(2).to_owned(), (hit.text(1).to_owned(), ms));
        String::new()
    });
    found
}

/// The same of cargo. A name that several programs have counts as passed only
/// when it passed in all of them.
fn of_cargo(output: &str) -> BTreeMap<String, bool> {
    let mut found = BTreeMap::new();
    let _ = RUST.replace_with(output, |hit| {
        let passed = hit.text(2) == "ok";
        if hit.text(2) != "ignored" {
            found
                .entry(hit.text(1).to_owned())
                .and_modify(|all: &mut bool| *all &= passed)
                .or_insert(passed);
        }
        String::new()
    });
    found
}

/// The fixed tests of the code that runs now.
///
/// # Errors
/// The list is not there, or is no list of tests.
pub fn fixed(jarvis: &Path) -> Result<Vec<String>, String> {
    let bad = "tests/fixed-set.json is not a list of tests";
    let text = std::fs::read(jarvis.join("tests/fixed-set.json")).map_err(|e| format!("tests/fixed-set.json: {e}"))?;
    let list: Value = serde_json::from_slice(&text).map_err(|_| bad)?;
    let names = list["tests"].as_array().ok_or(bad)?;
    let names = names
        .iter()
        .map(|name| name.as_str().filter(|name| hits!("^[A-Za-z0-9]+Test$", name)));
    let names: Option<Vec<String>> = names.map(|name| name.map(str::to_owned)).collect();
    names.filter(|names| !names.is_empty()).ok_or_else(|| bad.into())
}

/// The folders of the two copies, which go at the end.
struct Two<'a> {
    jarvis: &'a Path,
    folder: PathBuf,
}

impl Two<'_> {
    async fn lay_out(&self, name: &str, commit: &str, stop: &Stop) -> Result<PathBuf, String> {
        let at = self.folder.join(name);
        let to = at.to_string_lossy();
        git(self.jarvis, &["worktree", "add", "--detach", &to, commit], stop)
            .await
            .map_err(|_| format!("the version {name} could not be laid out"))?;
        Ok(at)
    }

    async fn clear(&self) {
        // Also when JARVIS is ending: a copy must not stay in git's books.
        let stop = Stop::new();
        for name in ["before", "after"] {
            let at = self.folder.join(name);
            if at.exists() {
                remove(self.jarvis, &at, &stop).await;
            }
        }
        // Empty now; if not, a door may still be in it.
        let _ = std::fs::remove_dir(&self.folder);
    }
}

/// Compares two commits.
pub async fn compare(jarvis: &Path, before: &str, after: &str, shells: &Shells, stop: &Stop) -> Comparison {
    let two = Two {
        jarvis,
        folder: std::env::temp_dir().join(format!("jarvis-compare-{}", chance::letters(b"0123456789abcdef", 8))),
    };
    let done = both(&two, before, after, shells, stop).await;
    two.clear().await;
    done.unwrap_or_else(|why| Comparison {
        problem: Some(first(&why, 200).to_owned()),
        ..Comparison::default()
    })
}

async fn both(two: &Two<'_>, before: &str, after: &str, shells: &Shells, stop: &Stop) -> Result<Comparison, String> {
    for commit in [before, after] {
        let name = format!("{commit}^{{commit}}");
        let is_there =
            hits!("^[0-9a-f]{7,64}$", commit) && git(two.jarvis, &["cat-file", "-e", &name], stop).await.is_ok();
        if !is_there {
            return Err(format!("there is no commit {}", first(commit, 40)));
        }
    }
    let changed = git(
        two.jarvis,
        &["diff", "--name-status", "--no-renames", before, after],
        stop,
    )
    .await
    .map_err(|_| "git could not compare the two")?;
    let changed: Vec<(&str, &str)> = changed.lines().filter_map(|line| line.split_once('\t')).collect();
    let mut all = Comparison::default();
    if changed.iter().any(|(_, file)| !is_rust(file)) {
        let names = fixed(two.jarvis)?;
        all.tests += names.len();
        let is_fixed = |file: &str| {
            ["tests/fixed-set.json", "tests/runAll.ts"].contains(&file)
                || file.starts_with("tests/fixtures/")
                || names.iter().any(|name| file == format!("tests/{name}.ts"))
        };
        let touched = changed.iter().filter(|(_, file)| is_fixed(file));
        all.touched.extend(touched.map(|(_, file)| (*file).to_owned()));
    }
    let has_rust = changed.iter().any(|(_, file)| is_rust(file));
    if has_rust {
        // Every test file that was there, and what they are held against.
        let is_fixed = |file: &str| hits!(r"^interface/(?:[^/]+/)?tests/|^tests/recordings/", file);
        let touched = changed.iter().filter(|(how, file)| *how != "A" && is_fixed(file));
        all.touched.extend(touched.map(|(_, file)| (*file).to_owned()));
    }
    if !all.touched.is_empty() {
        return Ok(all);
    }
    let folders = [
        two.lay_out("before", before, stop).await?,
        two.lay_out("after", after, stop).await?,
    ];
    if all.tests > 0 {
        let names = fixed(two.jarvis)?;
        typescript(two.jarvis, &folders, &names, shells, stop, &mut all).await?;
    }
    if has_rust {
        rust(&folders, shells, stop, &mut all).await?;
    }
    Ok(all)
}

async fn typescript(
    jarvis: &Path,
    folders: &[PathBuf; 2],
    names: &[String],
    shells: &Shells,
    stop: &Stop,
    all: &mut Comparison,
) -> Result<(), String> {
    let mut seen = Vec::new();
    // One after the other: two at once would slow each other down on a slow PC.
    for folder in folders {
        link_packages(jarvis, folder, stop).await?;
        // An older version may not have a test yet.
        let there = names
            .iter()
            .filter(|name| folder.join("tests").join(format!("{name}.ts")).is_file());
        let there: Vec<&str> = there.map(String::as_str).collect();
        let mut found = BTreeMap::new();
        if !there.is_empty() {
            let check = Check {
                label: "fixed tests".into(),
                line: format!("npx tsx tests/runAll.ts --ci --only={}", there.join(",")),
                folder: "",
            };
            let ran = shells.run(folder, &[check], stop).await?;
            found = outcomes(&ran[0].output);
        }
        if seen.is_empty() && !found.values().any(|(how, _)| how == "PASS") {
            return Err("no test passes on the version before, so nothing can be compared".into());
        }
        seen.push(found);
    }
    for name in names {
        let passed = |at: usize| seen[at].get(name).is_some_and(|(how, _)| how == "PASS");
        match (passed(0), passed(1)) {
            (true, false) => all.worse.push(name.clone()),
            (false, true) => all.better.push(name.clone()),
            _ => {}
        }
    }
    Ok(())
}

async fn rust(folders: &[PathBuf; 2], shells: &Shells, stop: &Stop, all: &mut Comparison) -> Result<(), String> {
    let mut seen = Vec::new();
    for folder in folders {
        // The window needs a screen for some of its tests, and is no part of the brain.
        let check = Check {
            label: "all Rust tests".into(),
            line: "cargo test --locked --no-fail-fast --workspace --exclude jarvis-interface".into(),
            folder: "interface",
        };
        let ran = shells.run(folder, &[check], stop).await?;
        let found = of_cargo(&ran[0].output);
        if seen.is_empty() && !found.values().any(|passed| *passed) {
            return Err("no Rust test passes on the version before, so nothing can be compared".into());
        }
        seen.push(found);
    }
    all.tests += seen[0].len();
    for (name, passed) in &seen[0] {
        match (*passed, seen[1].get(name) == Some(&true)) {
            (true, false) => all.worse.push(name.clone()),
            (false, true) => all.better.push(name.clone()),
            _ => {}
        }
    }
    Ok(())
}
