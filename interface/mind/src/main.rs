// No black console window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::ExitCode;

use jarvis_link::{place, single};
use jarvis_mind::eyes;
use jarvis_mind::talk::{End, Limits, data_folder, follow};

/// JARVIS starts this program and does not wait for it. Nothing is shown;
/// written are the lock file and the counts, in JARVIS's data folder.
fn main() -> ExitCode {
    let data_root = std::env::var_os("JARVIS_DATA_ROOT").map(PathBuf::from);
    let Some(data) = data_folder(place::usual_places(), data_root) else {
        return ExitCode::from(2);
    };
    let single::Claim::First(_guard) = single::claim(&data.join("mind")) else {
        return ExitCode::SUCCESS;
    };
    let from_jarvis = std::env::var("JARVIS_CONTROL_CENTER_PORT").ok();
    let port = place::port(from_jarvis.as_deref(), place::DEFAULT_PORT);
    // Said by JARVIS, unless JARVIS_EYES=off.
    let sight = eyes::Sight::default();
    if std::env::args().any(|a| a == "--eyes") {
        eyes::open(&data, port, &sight);
    }
    match follow(&data, port, &Limits::default(), &sight) {
        End::JarvisGone => ExitCode::SUCCESS,
        End::OtherVersion => ExitCode::from(3),
    }
}
