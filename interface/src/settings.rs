//! What the window remembers between starts. Never a token, key or password.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::orb::Quality;

pub use jarvis_link::place::DEFAULT_PORT;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The JARVIS folder, when the owner had to name it.
    pub jarvis_folder: Option<PathBuf>,
    pub port: u16,
    /// `None`: chosen automatically.
    pub quality: Option<Quality>,
    pub movement: bool,
    pub small_orb: bool,
    /// Where the owner put the small orb.
    pub orb_place: Option<[f32; 2]>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            jarvis_folder: None,
            port: DEFAULT_PORT,
            quality: None,
            movement: true,
            small_orb: true,
            orb_place: None,
        }
    }
}

impl Settings {
    /// Missing or damaged settings are no reason not to start.
    pub fn load(file: &Path) -> Self {
        std::fs::read_to_string(file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Written next to the old file first, so a power cut leaves one of the two whole.
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let new = file.with_extension("new");
        std::fs::write(&new, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(new, file)
    }
}

pub fn default_file() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.map(|b| b.join("JarvisInterface").join("settings.json"))
}
