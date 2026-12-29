//! JARVIS's brain in Rust (docs/implementation/JARVIS_RUST_BRAIN.md).
//!
//! It puts JARVIS's parts together, starts them and ends them in order. The old
//! brain stays the one that works until the owner says otherwise.
//!
//! ```text
//! jarvis-brain check   what it finds on this PC, without starting
//! jarvis-brain models  whether the addresses, keys and models are right; costs nothing
//! jarvis-brain try     starts, waits a moment, stops
//! jarvis-brain what …  what it would make of a sentence; does nothing with it
//! jarvis-brain memory …  what it finds in the memory about a question; changes nothing
//! jarvis-brain         starts, when JARVIS_BRAIN_ENGINE says so
//! ```

mod engine;
mod house;
mod life;
mod memory;
mod place;
mod what;

use std::io::Write as _;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use engine::Engine;
use jarvis_base::log::{self, Log};
use jarvis_base::settings::{KNOWN, Settings};
use jarvis_models::choices;
use jarvis_models::providers::Providers;
use jarvis_models::router::Router;
use jarvis_models::wire::{Internet, Wire};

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
    if let (Some("what"), true) = (word, words.len() > 1) {
        say!("{}", what::what(&words[1..].join(" ")));
        return ExitCode::SUCCESS;
    }
    let asks_memory = word == Some("memory") && words.len() > 1;
    if !asks_memory && !matches!((word, words.len()), (None, 0) | (Some("check" | "models" | "try"), 1)) {
        say!("jarvis-brain check   what it finds on this PC, without starting");
        say!("jarvis-brain models  whether the addresses, keys and models are right; costs nothing");
        say!("jarvis-brain try     starts, waits a moment, stops");
        say!("jarvis-brain what …  what it would make of a sentence; does nothing with it");
        say!("jarvis-brain memory …  what it finds in the memory about a question; changes nothing");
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
    if word == Some("models") {
        return models(&settings, &place::data(&jarvis, &settings));
    }
    if asks_memory {
        let data = place::data(&jarvis, &settings);
        let root = data.parent().unwrap_or(&jarvis);
        return match memory::memory(root, &settings, &words[1..].join(" ")) {
            Ok(text) => {
                say!("{text}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                say!("The memory cannot be read: {e}");
                ExitCode::FAILURE
            }
        };
    }
    if log::start(Log::new(std::io::stdout(), &settings)).is_err() {
        say!("[Brain] The log could not be started.");
        return ExitCode::FAILURE;
    }
    let (engine, note) = Engine::of(&settings);
    if let Some(note) = note {
        tracing::warn!("{note}");
    }
    let what = match (word, engine) {
        (Some(_), _) => life::For::ATry(TRY),
        (None, Engine::Legacy) => {
            tracing::info!("The old brain is the one that works (JARVIS_BRAIN_ENGINE). Nothing to do.");
            return ExitCode::SUCCESS;
        }
        (None, Engine::Shadow) => {
            tracing::error!("Working beside the old brain is not built. Set JARVIS_BRAIN_ENGINE=legacy.");
            return ExitCode::from(NOT_STARTED);
        }
        (None, Engine::Rust) => {
            tracing::warn!("The Rust brain works now. It is new: it cannot repair JARVIS's own code yet.");
            life::For::Jarvis(&jarvis)
        }
    };
    ExitCode::from(life::live(&place::data(&jarvis, &settings), &settings, what))
}

/// The models of the owner's settings and choices, each with an answer.
fn models(settings: &Settings, data: &std::path::Path) -> ExitCode {
    let (settings, notes) = choices::chosen(settings.clone(), data);
    for note in notes.iter().chain(&Providers::of(&settings).notes) {
        say!("Note: {note}");
    }
    let wire: Arc<dyn Wire> = match Internet::new() {
        Ok(internet) => Arc::new(internet),
        Err(fault) => {
            say!("The internet cannot be used: {fault}");
            return ExitCode::FAILURE;
        }
    };
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
    let Ok(runtime) = runtime else {
        say!("The check could not be started.");
        return ExitCode::FAILURE;
    };
    let mut good = true;
    for checked in runtime.block_on(Router::check(&settings, &wire)) {
        let models = checked.models.join(", ");
        match checked.result {
            Ok(()) => say!("{}: OK ({models})", checked.title),
            Err(fault) => {
                good = false;
                say!("{}: {fault} ({models})", checked.title);
            }
        }
    }
    if good { ExitCode::SUCCESS } else { ExitCode::FAILURE }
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
