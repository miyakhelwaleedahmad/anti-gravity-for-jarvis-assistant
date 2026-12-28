//! JARVIS's brain in Rust (docs/implementation/JARVIS_RUST_BRAIN.md).
//!
//! Phase 2: it reads its settings, starts, waits and stops in order. It does
//! nothing else yet, and the old brain stays the one that works.
//!
//! ```text
//! jarvis-brain check   what it finds on this PC, without starting
//! jarvis-brain try     starts, waits a moment, stops
//! jarvis-brain         starts, when JARVIS_BRAIN_ENGINE says so
//! ```

mod engine;
mod life;
mod place;

use std::io::Write as _;
use std::process::ExitCode;
use std::time::Duration;

use engine::Engine;
use jarvis_base::log::{self, Log};
use jarvis_base::settings::{KNOWN, Settings};

/// As the old brain ends when it must not start (system/startupGuard.ts).
const NOT_STARTED: u8 = 78;
const TRY: Duration = Duration::from_secs(2);

/// A console that is closed is no reason to break.
macro_rules! say {
    ($($text:tt)*) => {{
        let _ = writeln!(std::io::stdout(), $($text)*);
    }};
}

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let word = words.first().map(String::as_str);
    if !matches!((word, words.len()), (None, 0) | (Some("check" | "try"), 1)) {
        say!("jarvis-brain check   what it finds on this PC, without starting");
        say!("jarvis-brain try     starts, waits a moment, stops");
        say!("jarvis-brain         starts, when JARVIS_BRAIN_ENGINE says so");
        return ExitCode::from(2);
    }
    // Started by a server that JARVIS's own dev tool started: a second JARVIS nobody asked for.
    if std::env::var_os("JARVIS_DEV_SERVER_ID").is_some_and(|v| !v.is_empty()) {
        say!(
            "[Brain] Started by a server of JARVIS's dev tool (JARVIS_DEV_SERVER_ID is set): not starting a second JARVIS."
        );
        return ExitCode::from(NOT_STARTED);
    }
    let Some(jarvis) = place::find() else {
        say!("[Brain] JARVIS's folder was not found. Start this program from inside it.");
        return ExitCode::from(NOT_STARTED);
    };
    let settings = match Settings::load(&jarvis) {
        Ok(settings) => settings,
        Err(e) => {
            say!("[Brain] The settings cannot be read (.env: {}).", e.kind());
            return ExitCode::from(NOT_STARTED);
        }
    };
    if word == Some("check") {
        check(&jarvis, &settings);
        return ExitCode::SUCCESS;
    }
    if log::start(Log::new(std::io::stdout(), &settings)).is_err() {
        say!("[Brain] The log could not be started.");
        return ExitCode::FAILURE;
    }
    let (engine, note) = Engine::of(&settings);
    if let Some(note) = note {
        tracing::warn!("{note}");
    }
    let limit = match (word, engine) {
        (Some(_), _) => Some(TRY),
        (None, Engine::Legacy) => {
            tracing::info!("The old brain is the one that works (JARVIS_BRAIN_ENGINE). Nothing to do.");
            return ExitCode::SUCCESS;
        }
        (None, Engine::Shadow | Engine::Rust) => {
            tracing::error!("The Rust brain cannot think yet: phase 2 of 10. Set JARVIS_BRAIN_ENGINE=legacy.");
            return ExitCode::from(NOT_STARTED);
        }
    };
    ExitCode::from(life::live(&place::data(&jarvis, &settings), &settings, limit))
}

/// Names only. No value of a setting is ever shown.
fn check(jarvis: &std::path::Path, settings: &Settings) {
    let list = |names: Vec<&str>| {
        if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ")
        }
    };
    say!("JARVIS's folder:     {}", jarvis.display());
    say!("Its data:            {}", place::data(jarvis, settings).display());
    say!("Which brain works:   {:?}", Engine::of(settings).0);
    let set = KNOWN.iter().filter(|k| settings.text(k.name).is_some()).count();
    say!("Settings:            {set} of {} known ones are set", KNOWN.len());
    say!("Keys that are set:   {}", list(settings.keys_set()));
    say!("Names nobody knows:  {}", list(settings.unknown()));
    say!(
        "Built for AVX:       {}",
        if cfg!(target_feature = "avx") {
            "YES, this is wrong"
        } else {
            "no"
        }
    );
}
