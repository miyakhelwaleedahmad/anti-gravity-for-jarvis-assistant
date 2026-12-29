//! How a patch is tried in its copy: which tests, by which command, and what
//! they said. The programs know no key and write into a folder of their own.

use std::path::{Path, PathBuf};
use std::time::Duration;

use jarvis_base::secrets::redact;
use jarvis_base::stop::Stop;
use jarvis_base::text::first;
use jarvis_base::{chance, found, hits, pattern};
use jarvis_hands::run::{Line, Shell};
use serde::Serialize;

/// The type check and the tests of the TypeScript part.
const TYPESCRIPT: Duration = Duration::from_secs(15 * 60);
/// The first time everything is built, on a slow disk.
const RUST: Duration = Duration::from_secs(90 * 60);
const MOST_TESTS: usize = 10;

pub fn is_rust(file: &str) -> bool {
    file.starts_with("interface/")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    /// Shown to the owner.
    pub label: String,
    /// For the shell. Only names that were looked at are in it.
    pub line: String,
    /// In the copy.
    pub folder: &'static str,
}

impl Check {
    fn is_rust(&self) -> bool {
        self.folder == "interface"
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Checked {
    pub label: String,
    pub passed: bool,
    pub exit_code: Option<i32>,
    /// Its last lines, without keys.
    pub tail: String,
    #[serde(skip)]
    pub output: String,
}

fn is_name(name: &str) -> bool {
    hits!(r"^[A-Za-z0-9_-]{1,80}$", name)
}

/// The Rust part a file belongs to, as cargo calls it, and its folder.
pub fn part_of(copy: &Path, file: &str) -> Option<(String, String)> {
    let rest = file.strip_prefix("interface/")?;
    let (folder, _) = rest.split_once('/')?;
    let of = |folder: String| {
        let text = std::fs::read_to_string(copy.join(&folder).join("Cargo.toml")).ok()?;
        let after = &text[text.find("[package]")?..];
        let name = found!(r#"^name = "([^"]+)""#, "m", after)?.text(1).to_owned();
        is_name(&name).then_some((name, folder))
    };
    of(format!("interface/{folder}")).or_else(|| of("interface".into()))
}

/// Where the new test of a repair belongs, or why it may not have this name.
///
/// # Errors
/// The name is no name, or the Rust part is not known.
pub fn place_of_test(copy: &Path, name: &str, defect: &str) -> Result<String, String> {
    if !is_name(name) {
        return Err(format!("\"{}\" is no name for a test", first(name, 40)));
    }
    if !is_rust(defect) {
        return Ok(format!("tests/{name}.ts"));
    }
    let (_, folder) = part_of(copy, defect).ok_or_else(|| format!("{defect} belongs to no Rust part"))?;
    Ok(format!("{folder}/tests/{name}.rs"))
}

/// The tests that use a changed file, by its name.
fn touching(copy: &Path, changed: &[String]) -> Vec<String> {
    let names = changed
        .iter()
        .filter(|file| !file.starts_with("tests/") && !is_rust(file));
    let names = names.filter_map(|file| {
        let name = file.rsplit('/').next()?;
        let name = [".ts", ".js"].iter().find_map(|end| name.strip_suffix(end));
        Some(name.unwrap_or(file.rsplit('/').next()?).to_owned())
    });
    let names: Vec<String> = names.collect();
    let Ok(all) = std::fs::read_dir(copy.join("tests")) else {
        return Vec::new();
    };
    let files = all.flatten().filter_map(|one| one.file_name().into_string().ok());
    let mut files: Vec<String> = files.filter(|file| file.ends_with("Test.ts")).collect();
    files.sort();
    let uses = |file: &String| {
        let text = std::fs::read_to_string(copy.join("tests").join(file)).unwrap_or_default();
        names.iter().any(|name| {
            text.match_indices(name.as_str()).any(|(at, _)| {
                let before = text[..at].ends_with(['\'', '"', '/']);
                let after = &text[at + name.len()..];
                before && after.strip_prefix(".js").unwrap_or(after).starts_with(['\'', '"'])
            })
        })
    };
    files.retain(uses);
    files.truncate(MOST_TESTS);
    files
        .iter()
        .map(|file| file.trim_end_matches(".ts").to_owned())
        .filter(|name| is_name(name))
        .collect()
}

/// All that has to pass, the new test first.
pub fn all(copy: &Path, changed: &[String], test: &str) -> Vec<Check> {
    let mut checks = Vec::new();
    let is_ts_test = test.starts_with("tests/");
    if is_ts_test || changed.iter().any(|file| !is_rust(file)) {
        checks.push(Check {
            label: "type check".into(),
            line: "npx tsc --noEmit -p .".into(),
            folder: "",
        });
        let own = test
            .strip_prefix("tests/")
            .map(|name| name.trim_end_matches(".ts").to_owned());
        let mut names: Vec<String> = own.into_iter().collect();
        for name in touching(copy, changed) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        if !names.is_empty() {
            checks.push(Check {
                label: format!("tests: {}", names.join(", ")),
                line: format!("npx tsx tests/runAll.ts --ci --only={}", names.join(",")),
                folder: "",
            });
        }
    }
    let mut parts: Vec<String> = Vec::new();
    for file in changed.iter().filter(|file| is_rust(file)) {
        if let Some((name, _)) = part_of(copy, file)
            && !parts.contains(&name)
        {
            parts.push(name);
        }
    }
    if !parts.is_empty() {
        let with: Vec<String> = parts.iter().map(|name| format!("-p {name}")).collect();
        checks.push(Check {
            label: format!("Rust tests: {}", parts.join(", ")),
            line: format!("cargo test --locked --no-fail-fast {}", with.join(" ")),
            folder: "interface",
        });
        // The window is large, and is built only when it is what changed.
        let window = "jarvis-interface";
        let without = if parts.iter().any(|part| part == window) {
            String::new()
        } else {
            format!(" --exclude {window}")
        };
        checks.push(Check {
            label: "Rust: all parts still fit".into(),
            line: format!("cargo check --locked --workspace{without}"),
            folder: "interface",
        });
    }
    checks
}

/// Only the new test.
pub fn alone(copy: &Path, test: &str) -> Option<Check> {
    let name = test.rsplit('/').next()?;
    let label = format!(
        "{} before the fix",
        name.trim_end_matches(".ts").trim_end_matches(".rs")
    );
    let (line, folder) = if test.starts_with("tests/") {
        (format!("npx tsx {test}"), "")
    } else {
        let (part, _) = part_of(copy, test)?;
        let name = name.trim_end_matches(".rs");
        (format!("cargo test --locked -p {part} --test {name}"), "interface")
    };
    Some(Check { label, line, folder })
}

pattern!(TYPESCRIPT_RESULT, r"=== Results: (\d+) passed, (\d+) failed ===", "g");
pattern!(RUST_RESULT, r"^test result: \w+\. (\d+) passed; (\d+) failed;", "gm");

/// Whether a test came to its end and found something wrong. One that stopped on
/// the way, or could not be built, shows nothing.
pub fn tells_of_a_failure(output: &str) -> bool {
    let mut last = 0;
    for rule in [&TYPESCRIPT_RESULT, &RUST_RESULT] {
        let _ = rule.replace_with(output, |hit| {
            last = hit.text(2).parse().unwrap_or(u64::MAX);
            String::new()
        });
    }
    last > 0
}

/// Who tries a patch. In JARVIS it is `Shells`.
pub struct Shells {
    /// What cargo builds stays here from one repair to the next.
    pub built: PathBuf,
}

/// A folder that goes when it is not needed any more.
struct Own(PathBuf);

impl Drop for Own {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            tracing::warn!("{} could not be removed: {e}", self.0.display());
        }
    }
}

impl Shells {
    /// Runs the checks one after the other, all of them.
    ///
    /// # Errors
    /// JARVIS is ending, or there is no place for their data.
    pub async fn run(&self, copy: &Path, checks: &[Check], stop: &Stop) -> Result<Vec<Checked>, String> {
        let data = std::env::temp_dir().join(format!(
            "jarvis-repair-data-{}",
            chance::letters(b"0123456789abcdef", 8)
        ));
        std::fs::create_dir_all(&data).map_err(|e| format!("no place for the data of the tests: {e}"))?;
        let data = Own(data);
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let (data, root, built) = (text(&data.0), text(copy), text(&self.built));
        let mut all = Vec::new();
        for check in checks {
            let mut with = vec![
                ("JARVIS_DATA_ROOT", data.as_str()),
                ("JARVIS_WORKSPACE_ROOT", root.as_str()),
                ("CI", "1"),
            ];
            if check.is_rust() {
                with.extend([
                    ("CARGO_TARGET_DIR", built.as_str()),
                    ("CARGO_INCREMENTAL", "0"),
                    ("CARGO_TERM_COLOR", "never"),
                ]);
            }
            let folder = copy.join(check.folder);
            let line = Line {
                line: &check.line,
                by: Shell::Cmd,
                folder: &folder,
                with: &with,
            };
            let limit = if check.is_rust() { RUST } else { TYPESCRIPT };
            let ran = line.run(limit, stop).await;
            if stop.is_stopped() {
                return Err("JARVIS is ending".into());
            }
            all.push(checked(check, ran, limit));
        }
        Ok(all)
    }
}

fn checked(check: &Check, ran: Result<jarvis_hands::run::Told, String>, limit: Duration) -> Checked {
    let (code, output) = match ran {
        // The errors first: the tests say their result on the other way.
        Ok(told) if check.is_rust() => (told.code, format!("{}\n{}", told.err, told.out)),
        Ok(told) => (told.code, format!("{}\n{}", told.out, told.err)),
        Err(why) => (None, why),
    };
    let mut lines: Vec<&str> = output.trim().split('\n').collect();
    let kept = if check.is_rust() { 40 } else { 15 };
    lines.drain(..lines.len().saturating_sub(kept));
    let slow = format!("it took longer than {} minutes", limit.as_secs() / 60);
    if code.is_none() {
        lines.push(&slow);
    }
    Checked {
        label: check.label.clone(),
        passed: code == Some(0),
        exit_code: code,
        tail: first(&redact(&lines.join("\n")), if check.is_rust() { 4_000 } else { 2_000 }).to_owned(),
        output,
    }
}
