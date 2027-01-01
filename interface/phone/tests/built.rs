//! `built/` is made by a tool and carried in the repository, so that the brain can
//! be built without that tool. This keeps it from being older than its source.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest as _, Sha256};

fn read(file: &Path) -> String {
    // Git may write other line ends on Windows.
    fs::read_to_string(file).unwrap().replace("\r\n", "\n")
}

#[test]
fn the_built_page_is_as_new_as_its_source() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files: Vec<PathBuf> = fs::read_dir(here.join("src"))
        .unwrap()
        .map(|one| one.unwrap().path())
        .collect();
    files.push(here.join("Cargo.toml"));
    files.sort();
    let mut sum = Sha256::new();
    for file in &files {
        sum.update(file.file_name().unwrap().as_encoded_bytes());
        sum.update(read(file).as_bytes());
    }
    let now = jarvis_phone::words::hex(&sum.finalize());
    let then = read(&here.join("built/made_from.txt"));
    assert_eq!(
        then.trim(),
        now,
        "the page was changed: build it again (interface/phone/README.md), then write the new number into built/made_from.txt"
    );
}
