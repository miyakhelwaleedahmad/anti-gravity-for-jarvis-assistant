//! Files that must never be lost: written beside the old one and put in its
//! place in one step, so that a power cut leaves the old one or the new one.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

fn beside(file: &Path, end: &str) -> PathBuf {
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push(end);
    file.with_file_name(name)
}

pub fn replace(file: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = beside(file, ".new");
    let mut out = fs::File::create(&new)?;
    out.write_all(text.as_bytes())?;
    out.sync_all()?;
    drop(out);
    // Another program may look into the old one for a moment.
    fs::rename(&new, file).or_else(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        fs::rename(&new, file)
    })
}

/// A copy as it was before the Rust brain wrote it the first time. It is made
/// once and never touched again.
pub fn keep_the_old(file: &Path) -> io::Result<()> {
    let copy = beside(file, ".before-rust");
    if copy.exists() || !file.exists() {
        return Ok(());
    }
    let new = beside(file, ".before-rust.new");
    fs::copy(file, &new)?;
    fs::rename(&new, &copy)
}
