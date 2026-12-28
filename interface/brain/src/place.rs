//! Where JARVIS and its data are on this PC.

use std::path::{Path, PathBuf};

use jarvis_base::settings::Settings;

pub fn is_jarvis(folder: &Path) -> bool {
    folder.join("package.json").is_file() && folder.join("skills").is_dir() && folder.join(".env.example").is_file()
}

/// `JARVIS_WORKSPACE_ROOT`, as for the old brain; else the JARVIS folder at or
/// above this program, or where it was started from.
pub fn find() -> Option<PathBuf> {
    if let Some(named) = std::env::var_os("JARVIS_WORKSPACE_ROOT").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(named));
    }
    [std::env::current_exe().ok(), std::env::current_dir().ok()]
        .into_iter()
        .flatten()
        .find_map(|start| start.ancestors().find(|f| is_jarvis(f)).map(Path::to_path_buf))
}

/// `JARVIS_DATA_ROOT` moves the data, for tests.
pub fn data(jarvis: &Path, settings: &Settings) -> PathBuf {
    settings
        .text("JARVIS_DATA_ROOT")
        .map_or_else(|| jarvis.to_owned(), PathBuf::from)
        .join("data")
}
