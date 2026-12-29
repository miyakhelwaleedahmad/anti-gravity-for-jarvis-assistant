//! The secrets of the door. They are kept in `data/security`, made the first
//! time, and never written into a log.

use std::io::Write as _;
use std::path::Path;

use jarvis_base::chance::letters;
use jarvis_base::settings::Settings;
use sha2::{Digest as _, Sha256};

const SIGNS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// 32 signs nobody can guess.
pub fn secret() -> String {
    letters(SIGNS, 32)
}

/// The secret in a file; a new one the first time.
///
/// # Errors
/// The disk refuses.
fn kept(data: &Path, name: &str) -> std::io::Result<String> {
    let folder = data.join("security");
    let file = folder.join(name);
    let read = || std::fs::read_to_string(&file).map(|text| text.trim().to_owned());
    if let Ok(known) = read()
        && !known.is_empty()
    {
        return Ok(known);
    }
    std::fs::create_dir_all(&folder)?;
    let new = secret();
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    match options.open(&file) {
        Ok(mut file) => file.write_all(new.as_bytes()).map(|()| new),
        // Another one made it just now, or it is there and empty.
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => match read()? {
            known if known.is_empty() => std::fs::write(&file, &new).map(|()| new),
            known => Ok(known),
        },
        Err(e) => Err(e),
    }
}

/// What the owner types to open the door. `data`: JARVIS's data folder.
///
/// # Errors
/// The disk refuses.
pub fn owners(settings: &Settings, data: &Path) -> std::io::Result<String> {
    match settings.text("JARVIS_CONTROL_CENTER_TOKEN").map(str::trim) {
        Some(token) if !token.is_empty() => Ok(token.to_owned()),
        _ => kept(data, "control_center_token"),
    }
}

/// The key of the self-aware layer. It comes only from its file.
///
/// # Errors
/// The disk refuses.
pub fn layers(data: &Path) -> std::io::Result<String> {
    kept(data, "mind_key")
}

/// Compares two secrets without telling by the time it takes how much of them is the same.
pub fn is_same(a: &str, b: &str) -> bool {
    let (a, b) = (Sha256::digest(a.as_bytes()), Sha256::digest(b.as_bytes()));
    a.iter().zip(b.iter()).fold(0, |sum, (a, b)| sum | (a ^ b)) == 0
}
