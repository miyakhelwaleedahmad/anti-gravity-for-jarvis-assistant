//! JARVIS's brain in Rust (docs/implementation/JARVIS_RUST_BRAIN.md).
//!
//! It puts JARVIS's parts together, starts them and ends them in order. The old
//! brain stays the one that works until the owner says otherwise.
//!
//! ```text
//! jarvis-brain check   what it finds on this PC, without starting
//! jarvis-brain models  whether the addresses, keys and models are right; costs nothing
//! jarvis-brain try     starts, waits a moment, stops
//! jarvis-brain microphone  whether JARVIS hears you while he speaks; keeps no sound
//! jarvis-brain listen  what JARVIS hears without Python; only writes it here
//! jarvis-brain what …  what it would make of a sentence; does nothing with it
//! jarvis-brain memory …  what it finds in the memory about a question; changes nothing
//! jarvis-brain copies  the copies of the memory and the goals that are there
//! jarvis-brain back …  puts the files of one of them back; JARVIS must not run
//! jarvis-brain         starts, when JARVIS_BRAIN_ENGINE says so
//! ```

mod ear;
mod engine;
mod house;
mod life;
mod listen;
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
    let is_one = matches!(
        (word, words.len()),
        (None, 0) | (Some("check" | "models" | "try" | "copies" | "microphone" | "listen"), 1) | (Some("back"), 2)
    );
    if !asks_memory && !is_one {
        say!("jarvis-brain check   what it finds on this PC, without starting");
        say!("jarvis-brain models  whether the addresses, keys and models are right; costs nothing");
        say!("jarvis-brain try     starts, waits a moment, stops");
        say!("jarvis-brain microphone  whether JARVIS hears you while he speaks; keeps no sound");
        say!("jarvis-brain listen  what JARVIS hears without Python; only writes it here");
        say!("jarvis-brain what …  what it would make of a sentence; does nothing with it");
        say!("jarvis-brain memory …  what it finds in the memory about a question; changes nothing");
        say!("jarvis-brain copies  the copies of the memory and the goals that are there");
        say!("jarvis-brain back …  puts the files of one of them back; JARVIS must not run");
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
    if word == Some("microphone") {
        return match ear::hear(&mut |text| say!("{text}")) {
            Ok(()) => ExitCode::SUCCESS,
            Err(why) => {
                say!("It does not work on this PC: {why}");
                ExitCode::FAILURE
            }
        };
    }
    if word == Some("listen") {
        return match listen::listen(&settings, &mut |text| say!("{text}")) {
            Ok(()) => ExitCode::SUCCESS,
            Err(why) => {
                say!("It does not work on this PC: {why}");
                ExitCode::FAILURE
            }
        };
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
    if let Some("copies" | "back") = word {
        let data = place::data(&jarvis, &settings);
        return copies(data.parent().unwrap_or(&jarvis), &settings, words.get(1));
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
            tracing::warn!(
                "The Rust brain works now. It is new, and the old one is still there (JARVIS_BRAIN_ENGINE=legacy)."
            );
            life::For::Jarvis(&jarvis)
        }
    };
    ExitCode::from(life::live(&place::data(&jarvis, &settings), &settings, what))
}

/// The copies that are there, or one of them put back.
fn copies(root: &std::path::Path, settings: &Settings, back: Option<&String>) -> ExitCode {
    use house::rounds;
    let Some(name) = back else {
        for name in rounds::copies(root) {
            say!("{name}");
        }
        return ExitCode::SUCCESS;
    };
    // Whoever has this port is JARVIS, the old one or this one.
    let port = settings.whole("BRIDGE_PORT", 9_000, 0, 65_535) as u16;
    if std::net::TcpListener::bind(("127.0.0.1", port)).is_err() {
        say!("JARVIS runs, and would write over the files. Stop JARVIS first.");
        return ExitCode::FAILURE;
    }
    match rounds::bring_back(root, name) {
        Ok(back) if back.is_empty() => say!("There was nothing in this copy."),
        Ok(back) => say!("Put back: {}. What was there is beside it, as .bak.", back.join(", ")),
        Err(why) => {
            say!("Not done: {why}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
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
    let begun = std::time::Instant::now();
    say!(
        "Hears without Python: {}",
        match jarvis_voice::whisper::Whisper::load(settings) {
            Ok(_) => format!("it could (ready after {:.1} s)", begun.elapsed().as_secs_f32()),
            Err(why) => format!("it could not ({why})"),
        }
    );
    // Made, and not played: whether JARVIS could speak without its voice program.
    #[cfg(windows)]
    say!(
        "Windows' own voice:  {}",
        match jarvis_pc::speak::make("Good evening, sir.") {
            Ok(sound) => format!("there ({} KB for a short sentence)", sound.len() / 1024),
            Err(why) => format!("not there ({why})"),
        }
    );
    #[cfg(windows)]
    {
        let of = |text| understands(text).unwrap_or_else(|why| format!("cannot be heard ({why})"));
        say!("\"Jarvis, stop\":      {}", of("Jarvis, stop."));
        say!(
            "Something else:      {}",
            of("Good evening. The weather in London is fine today.")
        );
    }
}

/// Windows says it into a file and listens to that file: no microphone, no loudspeaker.
#[cfg(windows)]
fn understands(text: &str) -> Result<String, String> {
    use jarvis_pc::stopword::{Came, Listener, To};
    use jarvis_voice::stopword::PHRASES;
    let told = |why: jarvis_pc::NotRead| why.to_string();
    let file = std::env::temp_dir().join(format!("jarvis-stop-word-{}.wav", std::process::id()));
    let sound = jarvis_pc::speak::make(text).map_err(told)?;
    std::fs::write(&file, sound).map_err(|e| e.to_string())?;
    let listened = || {
        let listener = Listener::new(&PHRASES, To::File(&file)).map_err(told)?;
        listener.listen(true).map_err(told)?;
        let end = std::time::Instant::now() + Duration::from_secs(15);
        while std::time::Instant::now() < end {
            match listener.wait(500).map_err(told)? {
                Came::Phrase { sure: true, .. } => return Ok("understood as an order to stop".to_owned()),
                Came::Phrase { sure: false, .. } => return Ok("understood, but not sure enough".to_owned()),
                Came::End => return Ok("not taken for an order to stop".to_owned()),
                Came::Nothing => {}
            }
        }
        Ok("no answer within 15 s".to_owned())
    };
    let heard = listened();
    let _ = std::fs::remove_file(&file);
    heard
}
