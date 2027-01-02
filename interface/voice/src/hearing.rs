//! JARVIS hears without the two Python programs, when the owner wants that
//! (`JARVIS_HEARING=rust`): then `voice/wakeWords.py` and `voice/stt.py` are not started.
//! Google writes down what was said, as today. When Google cannot be asked, the small Whisper
//! on this PC does it: worse, but without internet.
//!
//! Without a key for Google's service Python hears as before. A microphone that does not open is
//! tried again and again, as today, but Python does not take over then.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use jarvis_base::secrets::Secret;
use jarvis_base::settings::Settings;

use crate::ears::{GOOGLE, Text, Understands, WHISPER};
use crate::google::Google;
use crate::programs::Which;
use crate::whisper::Whisper;

/// The programs that are not needed then.
const INSTEAD_OF: [&str; 2] = ["STT", "WakeWord"];
/// After so many failures in a row Google is left alone for a while: who waits for it each
/// time gets every answer late.
const FAILS: u32 = 2;
const RESTS: Duration = Duration::from_secs(30);

type Loads = Box<dyn Fn() -> Result<Box<dyn Understands>, String> + Send + Sync>;

/// Who helps when Google cannot.
enum Second {
    /// It takes a second and some memory, so it comes only when it is needed. `Some`: it could
    /// not be loaded, and is tried again then.
    NotYet(Option<Instant>),
    Here(Box<dyn Understands>),
}

#[derive(Default)]
struct Asked {
    fails: u32,
    until: Option<Instant>,
}

pub struct Hearing {
    google: Google,
    state: Mutex<Asked>,
    /// One phrase at a time: it takes all the power of an old PC.
    second: Mutex<Second>,
    loads: Loads,
    rests: Duration,
}

fn open<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Hearing {
    pub fn new(google: Google, loads: Loads, rests: Duration) -> Self {
        Self {
            google,
            state: Mutex::default(),
            second: Mutex::new(Second::NotYet(None)),
            loads,
            rests,
        }
    }

    fn is_left_alone(&self) -> bool {
        open(&self.state).until.is_some_and(|until| Instant::now() < until)
    }

    fn answered(&self) {
        let before = std::mem::take(&mut *open(&self.state));
        if before.until.is_some() {
            tracing::info!("Google writes down what is said again");
        }
    }

    fn failed(&self, why: &str) {
        let mut state = open(&self.state);
        state.fails += 1;
        if state.fails >= FAILS {
            if state.until.is_none() {
                tracing::warn!(
                    "Google is asked again in {} s; until then Whisper hears",
                    self.rests.as_secs()
                );
            }
            state.until = Some(Instant::now() + self.rests);
        }
        tracing::warn!("Google did not write down what was said: {why}");
    }

    fn second(&self, sound: &[i16]) -> Text {
        let mut second = open(&self.second);
        if let Second::NotYet(again) = &*second
            && again.is_none_or(|again| Instant::now() >= again)
        {
            *second = match (self.loads)() {
                Ok(here) => Second::Here(here),
                Err(why) => {
                    tracing::error!("without Google JARVIS does not hear: Whisper cannot help ({why})");
                    Second::NotYet(Some(Instant::now() + self.rests))
                }
            };
        }
        match &*second {
            Second::Here(whisper) => whisper.understand(sound),
            Second::NotYet(_) => Text {
                words: String::new(),
                by: WHISPER,
            },
        }
    }
}

impl Understands for Hearing {
    /// For a thread of tokio's that may wait, as `ears::listen` has for this.
    fn understand(&self, sound: &[i16]) -> Text {
        if self.is_left_alone() {
            return self.second(sound);
        }
        match tokio::runtime::Handle::current().block_on(self.google.write_down(sound)) {
            Ok(words) => {
                self.answered();
                Text { words, by: GOOGLE }
            }
            Err(why) => {
                self.failed(&why.to_string());
                self.second(sound)
            }
        }
    }
}

/// Whether the owner wants it, and it can be. `None`: Python hears, as always.
pub fn wanted(settings: &Settings, jarvis: &Path) -> Option<Hearing> {
    match settings.text("JARVIS_HEARING").map(str::to_lowercase).as_deref() {
        Some("rust") => {}
        None | Some("python" | "off") => return None,
        Some(_) => {
            tracing::warn!("JARVIS_HEARING is neither \"rust\" nor \"python\", so Python hears");
            return None;
        }
    }
    let Some(key) = key(settings, &places(jarvis)) else {
        tracing::warn!(
            "JARVIS_HEARING=rust: there is no key for Google's speech service (JARVIS_GOOGLE_SPEECH_API_KEY, or the \
             Python package SpeechRecognition), so Python hears"
        );
        return None;
    };
    match Google::new(&key) {
        Ok(google) => {
            let settings = settings.clone();
            let whisper = move || Whisper::load(&settings).map(|one| Box::new(one) as Box<dyn Understands>);
            Some(Hearing::new(google, Box::new(whisper), RESTS))
        }
        Err(why) => {
            tracing::warn!("JARVIS_HEARING=rust: {why}; so Python hears");
            None
        }
    }
}

/// Without those that Rust replaces.
pub fn without_python(mut programs: Vec<Which>) -> Vec<Which> {
    programs.retain(|one| !INSTEAD_OF.contains(&one.name));
    programs
}

/// Where the packages of JARVIS's Python are (`programs.rs` says which Python that is).
fn places(jarvis: &Path) -> Vec<PathBuf> {
    let own = jarvis.join(".venv");
    if own.join("Scripts").join("python.exe").exists() {
        return vec![own.join("Lib").join("site-packages")];
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let usual = std::env::split_paths(&path).find(|folder| folder.join("python.exe").exists());
    let of_the_user = std::env::var_os("APPDATA").map(|folder| PathBuf::from(folder).join("Python"));
    let of_the_user = of_the_user.and_then(|folder| std::fs::read_dir(folder).ok());
    let of_the_user = of_the_user.into_iter().flatten().filter_map(Result::ok);
    let mut all: Vec<PathBuf> = of_the_user.map(|one| one.path().join("site-packages")).collect();
    all.extend(usual.map(|folder| folder.join("Lib").join("site-packages")));
    all
}

/// The owner's own key, or else the one the Python package brings along, which today's programs
/// use. It is read there on this PC and stands nowhere in JARVIS: it is not ours, and Google can
/// end it at any time.
fn key(settings: &Settings, places: &[PathBuf]) -> Option<Secret> {
    let own = settings.secret("JARVIS_GOOGLE_SPEECH_API_KEY");
    if !own.is_empty() {
        return Some(own);
    }
    places.iter().find_map(|place| {
        let file = place.join("speech_recognition").join("recognizers").join("google.py");
        let text = std::fs::read_to_string(file).ok()?;
        let is_key = |word: &&str| word.starts_with("AIza") && word.len() == 39;
        text.split('"').find(is_key).map(Secret::new)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programs;

    #[test]
    fn it_is_off_until_the_owner_wants_it() {
        let nowhere = std::env::temp_dir().join("jarvis-hearing-nowhere");
        let with = |more: &[(&str, &str)]| {
            let settings = Settings::of(more.iter().copied());
            wanted(&settings, &nowhere).is_some()
        };
        let key = ("JARVIS_GOOGLE_SPEECH_API_KEY", "a-key");
        assert!(!with(&[key]));
        for other in ["python", "off", "", "on", "google"] {
            assert!(!with(&[key, ("JARVIS_HEARING", other)]), "{other}");
        }
        assert!(with(&[key, ("JARVIS_HEARING", "Rust")]));
    }

    #[test]
    fn only_the_two_hearing_programs_are_left_out() {
        let all = programs::all(&Settings::default());
        let names = |all: &[Which]| all.iter().map(|one| one.name).collect::<Vec<_>>();
        assert_eq!(names(&all), ["TTS", "STT", "WakeWord"]);
        assert_eq!(names(&without_python(all)), ["TTS"]);
    }

    #[test]
    fn the_key_is_read_where_todays_program_has_it() {
        let folder = std::env::temp_dir().join(format!("jarvis-hearing-key-{}", std::process::id()));
        let package = folder.join("speech_recognition").join("recognizers");
        std::fs::create_dir_all(&package).unwrap();
        // In two halves, so that nobody takes it for a real one.
        let made_up = format!("AI{}{}", "za", "x".repeat(35));
        let text = format!("    \"\"\"key=\"awesome-key\"\"\"\"\n    if key is None:\n        key = \"{made_up}\"\n");
        std::fs::write(package.join("google.py"), text).unwrap();
        let places = [folder.join("nowhere"), folder.clone()];
        let none = Settings::default();
        assert_eq!(key(&none, &places).unwrap().reveal(), made_up);
        assert!(key(&none, &places[..1]).is_none());
        let own = Settings::of([("JARVIS_GOOGLE_SPEECH_API_KEY", "the-owners")]);
        assert_eq!(key(&own, &places).unwrap().reveal(), "the-owners");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
