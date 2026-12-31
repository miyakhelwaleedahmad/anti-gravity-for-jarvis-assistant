//! The owner's rule: JARVIS is Rust first. What is not Rust under `interface/`, or is
//! carried in one of its programs, stands in `docs/implementation/NOT_RUST.md`.

use std::fs;
use std::path::{Path, PathBuf};

/// Every file of the programs, without the tests and what was built.
fn files(folder: &Path, all: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with('.') || ["dist", "target", "tests", "benches"].contains(&name.as_str()) {
            continue;
        }
        if path.is_dir() {
            files(&path, all);
        } else {
            all.push(path);
        }
    }
}

#[test]
fn what_is_not_rust_is_written_down() {
    let interface = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let page = fs::read_to_string(interface.join("../docs/implementation/NOT_RUST.md")).unwrap();
    let is_there = |name: &str| page.contains(&format!("`{name}`")) || page.contains(&format!("/{name}`"));
    let mut all = Vec::new();
    files(interface, &mut all);
    assert!(all.len() > 100, "the files are found");
    let mut missing = Vec::new();
    for file in &all {
        let name = file.file_name().unwrap().to_string_lossy();
        let kind = file.extension().unwrap_or_default().to_string_lossy();
        if !["rs", "toml", "lock", "md"].contains(&&*kind) && !is_there(&name) {
            missing.push(file.display().to_string());
        }
        if kind == "rs" {
            // Carried in the program from somewhere else.
            let text = fs::read_to_string(file).unwrap();
            for line in text.lines().filter(|line| line.contains("include_str!(\"../../../")) {
                let name = line.split('"').nth(1).unwrap().rsplit('/').next().unwrap();
                if !is_there(name) {
                    missing.push(format!("{name}, in {}", file.display()));
                }
            }
        }
    }
    assert!(
        missing.is_empty(),
        "Not Rust, and not in docs/implementation/NOT_RUST.md with its purpose, size and need: {missing:#?}"
    );
}
