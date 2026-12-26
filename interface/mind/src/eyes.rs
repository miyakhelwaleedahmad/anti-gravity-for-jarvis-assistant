//! What is going on at the PC, in a few words: the name of the program in
//! front, whether the owner is there, whether something fills the screen, and
//! for how long.
//!
//! No window title, no text, no picture, no key and no sound is read. The name
//! of a password manager is not told. Nothing of it is kept.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use jarvis_link::http;
use jarvis_link::place::secret;
use serde::Serialize;

use crate::facts::VERSION;
use crate::talk::{Talk, Trouble};

/// No key and no mouse for this long: the owner is not there.
const AWAY: Duration = Duration::from_secs(5 * 60);
const LONGEST_NAME: usize = 40;

/// Programs whose name is not told, by the start of their name.
const PRIVATE: [&str; 11] = [
    "keepass",
    "1password",
    "bitwarden",
    "lastpass",
    "dashlane",
    "enpass",
    "nordpass",
    "protonpass",
    "proton pass",
    "roboform",
    "keeper",
];

/// What Windows says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    /// The file name of the program in front, without ".exe".
    pub program: Option<String>,
    /// Since the last key or mouse movement.
    pub idle: Duration,
    pub locked: bool,
    pub full_screen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Owner {
    Here,
    Away,
    Locked,
}

/// What JARVIS is told.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scene {
    pub v: u32,
    pub app: Option<String>,
    /// There is a program in front whose name is not told.
    pub private: bool,
    pub owner: Owner,
    pub full_screen: bool,
}

impl Scene {
    pub fn of(look: &Look) -> Self {
        let owner = if look.locked {
            Owner::Locked
        } else if look.full_screen || look.idle < AWAY {
            // A film needs no key and no mouse.
            Owner::Here
        } else {
            Owner::Away
        };
        let name = look.program.as_deref().filter(|_| !look.locked).unwrap_or("").trim();
        let lower = name.to_lowercase();
        let private = PRIVATE.iter().any(|p| lower.starts_with(p));
        Self {
            v: VERSION,
            app: Some(plain(name)).filter(|n| !private && !n.is_empty()),
            private,
            owner,
            full_screen: look.full_screen && !look.locked,
        }
    }
}

/// A scene, and for how long its two main parts have been so.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Told {
    #[serde(flatten)]
    pub scene: Scene,
    pub app_seconds: u64,
    pub owner_seconds: u64,
}

/// Remembers since when. Only of the scene that is there now.
pub struct Clock {
    scene: Option<Scene>,
    app_since: Instant,
    owner_since: Instant,
}

impl Clock {
    pub fn new(now: Instant) -> Self {
        Self {
            scene: None,
            app_since: now,
            owner_since: now,
        }
    }

    pub fn tell(&mut self, scene: &Scene, now: Instant) -> Told {
        let before = self.scene.replace(scene.clone());
        let same = |f: fn(&Scene, &Scene) -> bool| before.as_ref().is_some_and(|b| f(b, scene));
        if !same(|a, b| a.app == b.app && a.private == b.private) {
            self.app_since = now;
        }
        if !same(|a, b| a.owner == b.owner) {
            // Away is noticed only after a while.
            let late = if scene.owner == Owner::Away {
                AWAY
            } else {
                Duration::ZERO
            };
            self.owner_since = now.checked_sub(late).unwrap_or(now);
        }
        Told {
            scene: scene.clone(),
            app_seconds: now.duration_since(self.app_since).as_secs(),
            owner_seconds: now.duration_since(self.owner_since).as_secs(),
        }
    }
}

/// What the eyes see now, for the rest of the program.
#[derive(Clone, Default)]
pub struct Sight(Arc<Mutex<Option<(Told, Instant)>>>);

impl Sight {
    pub fn set(&self, told: Told) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some((told, Instant::now()));
    }

    /// Nothing when the eyes are closed or have stopped.
    pub fn now(&self) -> Option<Told> {
        let last = self.0.lock().unwrap_or_else(PoisonError::into_inner).clone();
        last.filter(|(_, at)| at.elapsed() < Duration::from_secs(10))
            .map(|(told, _)| told)
    }
}

/// A file name can hold anything. JARVIS takes only letters, digits and a few signs.
fn plain(name: &str) -> String {
    let kept: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || " ._+-".contains(*c))
        .take(LONGEST_NAME)
        .collect();
    kept.trim().to_owned()
}

#[derive(Clone, Debug)]
pub struct Pace {
    /// Between two looks.
    pub look: Duration,
    /// JARVIS forgets a scene after 90 s, so it is told again before that.
    pub renew: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            look: Duration::from_secs(1),
            renew: Duration::from_secs(30),
        }
    }
}

/// Looks until JARVIS says that it does not know scenes.
pub fn watch(look: impl Fn() -> Look, data: &Path, port: u16, pace: &Pace, sight: &Sight) {
    let agent = http::agent(Duration::from_secs(4));
    let base = http::base(port);
    let mut before: Option<Scene> = None;
    let mut told: Option<(Scene, Instant)> = None;
    let mut clock = Clock::new(Instant::now());
    loop {
        let scene = Scene::of(&look());
        // Seen twice: passing through windows with Alt+Tab is no news.
        let settled = before.as_ref() == Some(&scene);
        let news = told
            .as_ref()
            .is_none_or(|(last, at)| *last != scene || at.elapsed() >= pace.renew);
        let message = settled.then(|| clock.tell(&scene, Instant::now()));
        if let Some(message) = &message {
            sight.set(message.clone());
        }
        if let Some(message) = message.filter(|_| news) {
            let key = secret(data, "mind_key");
            let sent = key.map(|key| {
                let talk = Talk {
                    agent: agent.clone(),
                    base: base.clone(),
                    key,
                };
                talk.send("scene", &message)
            });
            match sent {
                Some(Ok(())) => told = Some((scene.clone(), Instant::now())),
                Some(Err(Trouble::End(_))) => return,
                Some(Err(Trouble::Later)) | None => told = None,
            }
        }
        before = Some(scene);
        std::thread::sleep(pace.look);
    }
}

/// Opens the eyes beside the rest of the program. Only Windows has them.
pub fn open(data: &Path, port: u16, sight: &Sight) {
    let sight = sight.clone();
    let data: PathBuf = data.to_path_buf();
    #[cfg(windows)]
    let _ = std::thread::Builder::new()
        .name("jarvis-eyes".into())
        .spawn(move || watch(crate::looking::look, &data, port, &Pace::default(), &sight));
    #[cfg(not(windows))]
    let _ = (data, port, sight);
}
