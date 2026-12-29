//! Which browser a request is for (`core/browserChoice.ts`): the one it names,
//! then the one of the task under way, then the saved one. Never another one in
//! silence: when the owner's everyday Chrome or Obscura is meant, a tool that
//! works only in JARVIS's Chrome does nothing and says so.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use jarvis_core::words::browser::{Browser, named_in};
use jarvis_guard::Who;
use serde_json::{Value, json};

pub const EVERYDAY_LIMIT: &str = "Your everyday Chrome is the browser for this, sir, and I can't read or control it \
                                  yet. Say \"in JARVIS Chrome\" to use mine instead.";
pub const OBSCURA_LIMIT: &str = "Obscura is the browser for this, sir, and that works only in JARVIS Chrome. Say \"in \
                                 JARVIS Chrome\" to use mine, or ask me to read the page with Obscura.";

pub struct Choice {
    /// The settings file, which the choice of models shares.
    file: PathBuf,
    /// Where JARVIS last opened a page, in this run.
    task: Mutex<Option<Browser>>,
}

impl Choice {
    pub fn new(data: &Path) -> Self {
        Self {
            file: data.join("models").join("model-selection.json"),
            task: Mutex::default(),
        }
    }

    /// The saved one, or the everyday Chrome.
    pub fn usual(&self) -> Browser {
        let saved = std::fs::read(&self.file).unwrap_or_default();
        let saved: Value = serde_json::from_slice(&saved).unwrap_or_default();
        serde_json::from_value(saved["browser"]["default"].clone()).unwrap_or_default()
    }

    pub fn task(&self) -> Option<Browser> {
        *self.task.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What names no browser goes on in this one.
    pub fn goes_on_in(&self, browser: Option<Browser>) {
        *self.task.lock().unwrap_or_else(PoisonError::into_inner) = browser;
    }

    /// The browser of this request. `None`: there is no request, as in the background.
    pub fn of(&self, who: &Who) -> Option<Browser> {
        let words = who.request.as_deref()?;
        Some(named_in(words).or_else(|| self.task()).unwrap_or_else(|| self.usual()))
    }

    /// A page for the owner's eyes: whether it goes to the everyday Chrome, and
    /// then whether Obscura was meant, which has no window. `None`: to JARVIS's own.
    pub fn everyday_screen(&self, who: &Who) -> Option<bool> {
        match self.of(who).filter(|_| who.agent.is_none())? {
            Browser::Jarvis => None,
            browser => Some(browser == Browser::Obscura),
        }
    }

    /// Saves which one is meant when nobody names one. Everything else in the file stays.
    ///
    /// # Errors
    /// The file could not be read or written, and is as it was.
    pub fn save_usual(&self, browser: Browser, by: &str, at: &str) -> Result<(), String> {
        let mut all = match std::fs::read(&self.file) {
            Ok(text) => serde_json::from_slice(&text)
                .ok()
                .filter(Value::is_object)
                .ok_or_else(|| format!("{} could not be read, so it was left as it is", self.file.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                json!({"schemaVersion": 1, "selections": {}, "changes": []})
            }
            Err(e) => return Err(e.to_string()),
        };
        all["browser"] = json!({"default": browser, "by": by, "at": at});
        let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
        jarvis_memory::files::replace(&self.file, &text).map_err(|e| e.to_string())?;
        // A new choice begins a new task.
        self.goes_on_in(None);
        Ok(())
    }

    /// Why a tool that works only in JARVIS's Chrome does nothing now.
    pub fn limit(&self, who: &Who) -> Option<&'static str> {
        match self.of(who)? {
            Browser::Everyday => Some(EVERYDAY_LIMIT),
            Browser::Obscura => Some(OBSCURA_LIMIT),
            Browser::Jarvis => None,
        }
    }
}
