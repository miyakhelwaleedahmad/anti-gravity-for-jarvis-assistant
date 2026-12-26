//! Where JARVIS is on this PC.

use std::path::{Path, PathBuf};

pub const DEFAULT_PORT: u16 = 7790;

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub folder: Option<PathBuf>,
    pub port: u16,
}

pub fn is_jarvis_folder(folder: &Path) -> bool {
    folder.join("jarvis.ts").is_file() && folder.join("system").join("controlCenter.ts").is_file()
}

/// The JARVIS folder at or above one of `starts`.
pub fn find_folder(starts: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    starts
        .into_iter()
        .find_map(|start| start.ancestors().find(|f| is_jarvis_folder(f)).map(Path::to_path_buf))
}

/// The port JARVIS names when it starts this program, else the one in the settings.
pub fn port(from_jarvis: Option<&str>, settings: u16) -> u16 {
    from_jarvis
        .and_then(|p| p.trim().parse().ok())
        .filter(|p| *p != 0)
        .unwrap_or(settings)
}

/// Around this program and the folder it was started from.
pub fn usual_places() -> Vec<PathBuf> {
    [std::env::current_exe().ok(), std::env::current_dir().ok()]
        .into_iter()
        .flatten()
        .collect()
}

/// Where JARVIS keeps its data: `JARVIS_DATA_ROOT`, or its own folder.
pub fn data_folder(jarvis: &Path, data_root: Option<PathBuf>) -> PathBuf {
    data_root.unwrap_or_else(|| jarvis.to_path_buf()).join("data")
}

/// A login that JARVIS keeps in a file of its own. Never shown, logged or saved.
pub fn secret(data: &Path, name: &str) -> Option<String> {
    let text = std::fs::read_to_string(data.join("security").join(name)).ok()?;
    Some(text.trim().to_owned()).filter(|t| !t.is_empty())
}
