//! The index in JARVIS itself (`memory/vectorMemorySupervisor.ts`, the end of
//! `memory/memoryManager.ts`). The model is read in the background, after what
//! the owner waits for; until then facts are found by their words.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_base::text::first;
use jarvis_base::time::now_ms;
use jarvis_models::talk::Later;
use tokio::sync::Notify;

use super::model::{Meaning, MiniLm};
use super::store::{Added, Store};
use crate::index::{Index, Near, Service};

/// Writing waits for a quiet moment.
const QUIET: Duration = Duration::from_secs(5);

pub struct Own {
    model: OnceLock<Result<Arc<dyn Meaning>, String>>,
    store: Mutex<Store>,
    news: Notify,
}

/// A fact to be found, and whether something contradicts it now.
pub struct Facts {
    /// Text and name, the weightiest first.
    pub current: Vec<(String, String)>,
    /// Facts that were replaced.
    pub old: Vec<String>,
}

impl Own {
    /// Nothing is read yet.
    pub fn new(data: &Path, settings: &Settings) -> Arc<Self> {
        Arc::new(Self {
            model: OnceLock::new(),
            store: Mutex::new(Store::new(data, settings)),
            news: Notify::new(),
        })
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The model could not be read. It is not tried again in this run.
    pub fn is_off(&self) -> bool {
        matches!(self.model.get(), Some(Err(_)))
    }

    /// What it says of itself: ready with so many texts, or why not.
    pub fn told(&self) -> Result<usize, String> {
        match self.model.get() {
            None => Err("the model is not read yet".into()),
            Some(Err(why)) => Err(why.clone()),
            Some(Ok(_)) => Ok(self.store().len()),
        }
    }

    /// Reads the model of this PC and what was kept. Takes seconds on a slow disk.
    pub async fn begin(self: &Arc<Self>, settings: &Settings) {
        let settings = settings.clone();
        self.begin_with(move || MiniLm::load(&settings).map(|model| Arc::new(model) as Arc<dyn Meaning>))
            .await;
    }

    /// The same with another model.
    pub async fn begin_with(
        self: &Arc<Self>,
        load: impl FnOnce() -> Result<Arc<dyn Meaning>, String> + Send + 'static,
    ) {
        let me = self.clone();
        let begun = tokio::task::spawn_blocking(move || {
            let model = load();
            if let Ok(model) = &model {
                let width = model.of("").len();
                let mut store = me.store();
                store.open();
                store.fit(width);
                tracing::info!("the search by meaning is ready, with {} texts", store.len());
            }
            let _ = me.model.set(model);
        });
        if begun.await.is_err() {
            let _ = self.model.set(Err("reading the model broke".into()));
        }
        if let Some(Err(why)) = self.model.get() {
            tracing::warn!("no search by meaning ({why}); facts are found by their words");
        }
    }

    /// Something with the model and the store, away from what must be quick.
    async fn with<T: Send + 'static>(
        self: Arc<Self>,
        work: impl FnOnce(&dyn Meaning, &Mutex<Store>) -> T + Send + 'static,
    ) -> Result<T, String> {
        let model = match self.model.get() {
            None => return Err("the model is not read yet".into()),
            Some(Err(why)) => return Err(why.clone()),
            Some(Ok(model)) => model.clone(),
        };
        let done = tokio::task::spawn_blocking(move || {
            let done = work(&*model, &self.store);
            if self.store().is_changed {
                self.news.notify_one();
            }
            done
        });
        done.await.map_err(|_| "it broke while it searched".into())
    }

    /// Adds the facts that are missing, and takes away what is not true any more.
    /// Parts of documents stay. Gives how many came and went.
    pub async fn follow(
        self: &Arc<Self>,
        facts: Facts,
        opposite: fn(&str, &str) -> bool,
        stop: &Stop,
    ) -> (usize, usize) {
        let (mut came, mut went) = (0, 0);
        for (text, id) in &facts.current {
            let (text, id) = (text.clone(), id.clone());
            if stop.is_stopped() {
                return (came, went);
            }
            let add = self
                .clone()
                .with(move |model, store| lock(store).add(&text, Some(&id), model));
            came += usize::from(add.await == Ok(Added::New));
            // Others may ask in between.
            tokio::task::yield_now().await;
        }
        let all: Vec<(String, Option<String>)> = {
            let store = self.store();
            store
                .all()
                .iter()
                .map(|one| (one.text.clone(), one.id.clone()))
                .collect()
        };
        for (text, id) in all {
            let is_current = facts.current.iter().any(|(fact, _)| *fact == text);
            if is_current || id.is_some_and(|id| id.starts_with("doc:")) {
                continue;
            }
            let is_old = facts.old.contains(&text) || facts.current.iter().any(|(fact, _)| opposite(fact, &text));
            if is_old && self.store().remove(&text) {
                went += 1;
                tracing::info!(
                    "\"{}\" is no current fact any more, and is not found any more",
                    first(&text, 80)
                );
            }
        }
        self.news.notify_one();
        (came, went)
    }

    /// Writes what changed, when it is quiet, and once more at the end.
    pub async fn keep(self: &Arc<Self>, stop: &Stop) {
        while stop.unless(self.news.notified()).await.is_ok() {
            while tokio::time::timeout(QUIET, self.news.notified()).await.is_ok() && !stop.is_stopped() {}
            self.write().await;
        }
        self.write().await;
    }

    async fn write(self: &Arc<Self>) {
        let me = self.clone();
        let written = tokio::task::spawn_blocking(move || {
            let mut store = me.store();
            if store.is_changed { store.save(now_ms()) } else { Ok(()) }
        });
        if let Ok(Err(why)) = written.await {
            tracing::warn!("the meanings could not be written: {why}");
        }
    }
}

fn lock(store: &Mutex<Store>) -> MutexGuard<'_, Store> {
    store.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The index as the memory knows it.
pub struct Ours(pub Arc<Own>);

impl Index for Ours {
    fn search<'a>(&'a self, question: &'a str, most: usize) -> Later<'a, Result<Vec<Near>, String>> {
        let (own, question) = (self.0.clone(), question.to_owned());
        Box::pin(async move {
            if question.trim().is_empty() {
                return Ok(Vec::new());
            }
            own.with(move |model, store| {
                let meaning = model.of(&question);
                lock(store).search(&meaning, most)
            })
            .await
        })
    }

    fn add<'a>(&'a self, text: &'a str, id: &'a str) -> Later<'a, Result<(), String>> {
        let (own, text, id) = (self.0.clone(), text.to_owned(), id.to_owned());
        Box::pin(async move {
            if text.trim().is_empty() {
                return Err("an empty text has no meaning".into());
            }
            own.with(move |model, store| lock(store).add(&text, Some(&id), model))
                .await
                .map(|_| ())
        })
    }

    fn remove<'a>(&'a self, text: &'a str) -> Later<'a, String> {
        let own = self.0.clone();
        let text = text.to_owned();
        Box::pin(async move {
            // It needs no model: what the owner wants forgotten goes at once.
            let gone = tokio::task::spawn_blocking(move || {
                let mut store = own.store();
                store.open();
                store.remove(&text);
                drop(store);
                own.news.notify_one();
            });
            match gone.await {
                // Also when it was not there: it is not found any more.
                Ok(()) => "deleted".into(),
                Err(_) => "error: it broke".into(),
            }
        })
    }
}

/// JARVIS's own index; and when its model cannot be read, the program on port
/// 8000, if the owner runs it (another model, `EMBEDDING_MODEL`).
pub struct OursOrElse {
    ours: Ours,
    service: Arc<Service>,
}

impl OursOrElse {
    pub fn new(own: Arc<Own>, service: Arc<Service>) -> Self {
        Self {
            ours: Ours(own),
            service,
        }
    }

    fn who(&self) -> &dyn Index {
        if self.ours.0.is_off() {
            &*self.service
        } else {
            &self.ours
        }
    }
}

impl Index for OursOrElse {
    fn search<'a>(&'a self, question: &'a str, most: usize) -> Later<'a, Result<Vec<Near>, String>> {
        self.who().search(question, most)
    }

    fn add<'a>(&'a self, text: &'a str, id: &'a str) -> Later<'a, Result<(), String>> {
        self.who().add(text, id)
    }

    fn remove<'a>(&'a self, text: &'a str) -> Later<'a, String> {
        Box::pin(async move {
            let done = self.who().remove(text).await;
            if done == "deleted" {
                return done;
            }
            // Nobody has the files open: what the owner wants forgotten goes from them.
            self.ours.remove(text).await
        })
    }
}
