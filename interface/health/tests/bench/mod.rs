//! The real list of tools and the real guard, with a folder of its own.

#![allow(dead_code, reason = "each test uses its part of it")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

use jarvis_base::settings::Settings;
use jarvis_guard::files::{Folders, ThisDisk};
use jarvis_guard::gate::Front;
use jarvis_guard::projects::Scripts;
use jarvis_guard::question::Source;
use jarvis_guard::risk::{PageElement, Seen, WindowElement};
use jarvis_guard::{Guard, Who};
use jarvis_tools::about::catalogue;
use jarvis_tools::{Registry, Tool};

/// The owner, who says yes to every question.
#[derive(Default)]
struct Owner(Mutex<Weak<Guard>>);

impl Front for Owner {
    fn show(&self, text: &str) {
        let guard = self.0.lock().unwrap().upgrade();
        if let Some(guard) = guard.filter(|_| text.contains("WHY")) {
            tokio::spawn(async move { while !guard.gate.typed("yes") && guard.gate.waiting().is_some() {} });
        }
    }
    fn say(&self, _: &str) {}
}

struct Nothing;

impl Seen for Nothing {
    fn page_element(&self, _: &str) -> Option<PageElement> {
        None
    }
    fn window_element(&self, _: &str) -> Option<WindowElement> {
        None
    }
    fn served(&self, _: u16) -> bool {
        false
    }
    fn is_own_server(&self, _: u64) -> bool {
        false
    }
    fn push_target(&self, _: &str) -> String {
        "origin/main".into()
    }
    fn scripts(&self, _: &str) -> Scripts {
        Scripts::new()
    }
    fn script_ran(&self, _: &str, _: &str) -> bool {
        false
    }
}

pub struct Place(pub PathBuf);

impl Place {
    pub fn new(name: &str) -> Self {
        let place = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("health-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(&place).unwrap();
        Self(place)
    }

    pub fn guard(&self) -> Arc<Guard> {
        let text = |name: &str| self.0.join(name).to_str().unwrap().to_owned();
        let folders = Folders {
            style: jarvis_base::paths::HERE,
            temp: text("temp"),
            jarvis: text(""),
            home: text("home"),
        };
        let settings = Settings::default();
        let owner = Arc::new(Owner::default());
        let guard = Guard::new(folders, Arc::new(ThisDisk), owner.clone(), &self.0, &settings);
        let guard = Arc::new(guard);
        guard.gate.has_console(true);
        *owner.0.lock().unwrap() = Arc::downgrade(&guard);
        guard
    }

    pub fn registry(&self) -> Registry {
        Registry::new(self.guard(), Arc::new(Nothing), &self.0, &Settings::default(), true)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The owner at the keyboard.
pub fn owner() -> Who {
    Who {
        source: Some(Source::Cli),
        request: Some("a goal".into()),
        ..Who::default()
    }
}

pub fn add(registry: &mut Registry, name: &str, tool: Arc<dyn Tool>) {
    let about = catalogue()
        .unwrap()
        .into_iter()
        .find(|about| about.name == name)
        .unwrap();
    registry.add(about, tool).unwrap();
}
