//! JARVIS's own Chrome (`perception/cdpClient.ts`, `control/browserAgent.ts` and
//! what is around them). JARVIS reads and acts only there, never in the owner's
//! everyday Chrome.

pub mod act;
pub mod choice;
pub mod chrome;
pub mod everyday;
pub mod line;
pub mod page;
pub mod refs;
pub mod search;
pub mod tabs;
pub mod tools;
pub mod youtube;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use jarvis_base::settings::Settings;

use choice::Choice;
use chrome::Chrome;
use refs::Refs;

/// What the browser tools share.
pub struct Browser {
    pub chrome: Chrome,
    pub choice: Arc<Choice>,
    pub refs: Refs,
    /// One thing at a time in a tab.
    turns: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Two closes at once could each see another tab, and Chrome would end with the last one.
    closing: tokio::sync::Mutex<()>,
    to_load: Duration,
    /// How long YouTube has to show results, and a video to begin.
    pub to_fill: Duration,
    pub to_begin: Duration,
    /// YouTube's address. Only the tests have another one.
    youtube: String,
    pictures: PathBuf,
    downloads: PathBuf,
}

impl Browser {
    /// `data`: JARVIS's data folder. `home`: the owner's.
    pub fn new(settings: &Settings, data: &Path, home: &Path, choice: Arc<Choice>) -> Self {
        let to_load = settings.amount("JARVIS_PAGE_LOAD_MS", 15_000.0);
        let to_load = if (1_000.0..=120_000.0).contains(&to_load) {
            to_load
        } else {
            15_000.0
        };
        let youtube = settings.text("JARVIS_YOUTUBE_URL").unwrap_or("https://www.youtube.com");
        let named = settings.text("JARVIS_DOWNLOAD_DIR").map(PathBuf::from);
        Self {
            chrome: Chrome::new(settings, home),
            choice,
            refs: Refs::default(),
            turns: Mutex::default(),
            closing: tokio::sync::Mutex::default(),
            to_load: Duration::from_millis(to_load as u64),
            to_fill: Duration::from_secs(8),
            to_begin: Duration::from_secs(10),
            youtube: youtube.trim_end_matches('/').to_owned(),
            pictures: data.join("screenshots"),
            downloads: named
                .filter(|dir| dir.is_absolute())
                // On Windows Chrome wants the signs of Windows, and the owner may write "C:/x".
                .map(|dir| dir.components().collect())
                .unwrap_or_else(|| home.join("Downloads").join("jarvis")),
        }
    }

    /// Waits until nobody else works in this tab.
    async fn turn(&self, tab: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let turn = {
            let mut turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
            // Only the list itself holds those nobody waits for.
            turns.retain(|_, turn| Arc::strong_count(turn) > 1);
            Arc::clone(turns.entry(tab.to_owned()).or_default())
        };
        turn.lock_owned().await
    }
}
