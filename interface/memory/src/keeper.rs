//! The memory as a request sees it: the talk, the facts, the diary and the notes
//! in the vault together.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use jarvis_base::stop::Stop;
use jarvis_base::text::first;
use jarvis_core::request::around::{End, Memory, Said, World};
use jarvis_models::talk::{Later, Role};
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::context::{Wish, context};
use crate::diary::{Diary, day};
use crate::likings::Likings;
use crate::notes::{Keep, Notes, kind_of};
use crate::store::{New, Store};

/// An answer waits this long for the notes. The search goes on, and is quicker
/// the next time.
const NOTES_TAKE: Duration = Duration::from_secs(2);
/// So long after the start the notes are read for the first question. The voice
/// programs need the slow disk first.
const READ_AHEAD: Duration = Duration::from_secs(10);
/// How often what waits for the vault is tried again.
const TRY_AGAIN: Duration = Duration::from_secs(15 * 60);

/// For the notes, when there is time.
enum Job {
    Fact {
        text: String,
        source: String,
        kind: Option<&'static str>,
    },
    Ended {
        task: String,
        end: &'static str,
        why: String,
    },
}

pub struct Keeper {
    pub store: Arc<Store>,
    pub diary: Arc<Diary>,
    pub notes: Arc<Notes>,
    pub likings: Arc<Likings>,
    /// For the clock and the owner's time zone.
    world: Arc<dyn World>,
    jobs: mpsc::UnboundedSender<Job>,
    todo: Mutex<Option<mpsc::UnboundedReceiver<Job>>>,
}

impl Keeper {
    pub fn new(
        store: Arc<Store>,
        diary: Arc<Diary>,
        notes: Arc<Notes>,
        likings: Arc<Likings>,
        world: Arc<dyn World>,
    ) -> Self {
        let (jobs, todo) = mpsc::unbounded_channel();
        Self {
            store,
            diary,
            notes,
            likings,
            world,
            jobs,
            todo: Mutex::new(Some(todo)),
        }
    }

    /// Remembers a fact, and puts it into the vault when it is one for there.
    ///
    /// # Errors
    /// There is nothing to remember in it.
    pub fn remember(&self, new: &New<'_>) -> Result<(), String> {
        self.store.remember(new)?;
        if let Some(kind) = kind_of(new.source, new.importance) {
            let _ = self.jobs.send(Job::Fact {
                text: new.fact.trim().to_owned(),
                source: new.source.to_owned(),
                kind,
            });
        }
        Ok(())
    }

    /// Keeps the notes in the vault up to date until `stop`. What is asked for
    /// before the end is still written.
    pub async fn keep_notes(&self, stop: &Stop) {
        let Some(mut todo) = self.todo.lock().unwrap_or_else(PoisonError::into_inner).take() else {
            return;
        };
        let mut again = tokio::time::interval(TRY_AGAIN);
        let ahead = tokio::time::sleep(READ_AHEAD);
        tokio::pin!(ahead);
        let mut is_ahead = false;
        loop {
            let notes = self.notes.clone();
            let work = tokio::select! {
                () = stop.stopped() => break,
                Some(job) = todo.recv() => tokio::task::spawn_blocking(move || do_job(&notes, job)),
                _ = again.tick() => tokio::task::spawn_blocking(move || look_after(&notes)),
                () = &mut ahead, if !is_ahead => {
                    is_ahead = true;
                    tokio::task::spawn_blocking(move || notes.read_ahead())
                }
            };
            if work.await.is_err() {
                tracing::error!("the notes: a job broke off");
            }
        }
        while let Ok(job) = todo.try_recv() {
            let notes = self.notes.clone();
            let _ = tokio::task::spawn_blocking(move || do_job(&notes, job)).await;
        }
    }

    async fn for_a_task(&self, input: &str) -> String {
        let (notes, input) = (self.notes.clone(), input.to_owned());
        let found = tokio::task::spawn_blocking(move || notes.for_a_task(&input));
        match tokio::time::timeout(NOTES_TAKE, found).await {
            Ok(found) => found.unwrap_or_default(),
            Err(_) => {
                tracing::warn!("the notes took too long; this answer is made without them");
                String::new()
            }
        }
    }

    /// The owner's.
    pub fn zone(&self) -> TimeZone {
        TimeZone::get(&self.world.clock().zone).unwrap_or(TimeZone::UTC)
    }
}

fn do_job(notes: &Notes, job: Job) {
    let done = match job {
        Job::Fact { text, source, kind } => {
            let new = Keep {
                text: &text,
                kind,
                source: Some(&source),
                ..Keep::default()
            };
            notes.keep(&new).map(|_| ())
        }
        Job::Ended { task, end, why } => notes.log(&task, end, Some(why.as_str()).filter(|why| !why.is_empty())),
    };
    if let Err(why) = done {
        tracing::warn!("not in the notes: {why}");
    }
}

/// Makes the folders when the vault is there for the first time, and writes what waited.
fn look_after(notes: &Notes) {
    let away = match notes.vault.open() {
        Err(away) if away.not_set => return,
        other => other.err(),
    };
    if let Some(away) = away {
        tracing::warn!("{}; what is new waits until the vault is back", away.why);
        return;
    }
    if !notes.has_begun() {
        tracing::info!("{}", notes.begin().message);
    }
    let (written, left, why) = notes.catch_up();
    if written + left > 0 {
        tracing::info!(
            "the notes: {written} written that waited, {left} left {}",
            why.unwrap_or_default()
        );
    }
}

impl Memory for Keeper {
    fn lines(&self, most: usize) -> Vec<Said> {
        let lines = self.store.lines(most).into_iter().map(|line| Said {
            role: match line.role.as_str() {
                "assistant" => Role::Assistant,
                "system" => Role::System,
                _ => Role::User,
            },
            from_tools: line.is_from_tools(),
            at: line.timestamp,
            text: line.content,
        });
        lines.collect()
    }

    fn add(&self, role: Role, text: &str, from_tools: bool) {
        let role = match role {
            Role::Assistant => "assistant",
            Role::System => "system",
            _ => {
                self.diary
                    .write("user_input", &format!("User: {}", first(text, 200)), Value::Null, 3);
                "user"
            }
        };
        self.store.say(role, text, from_tools);
    }

    fn context<'a>(&'a self, input: &'a str, long: bool) -> Later<'a, String> {
        Box::pin(async move {
            let wish = Wish {
                facts: long,
                ..Wish::default()
            };
            let notes = if long {
                self.for_a_task(input).await
            } else {
                String::new()
            };
            context(&self.store, &notes, &self.world.clock(), input, wish)
                .await
                .whole
        })
    }

    fn happened(&self, kind: &'static str, what: &str, weight: u8) {
        self.diary.write(kind, what, Value::Null, weight);
    }

    fn likings(&self, of: &str) -> String {
        self.likings.for_a_model(of)
    }

    fn tasks(&self, asked: &str) -> Vec<String> {
        let zone = self.zone();
        let Some(day) = day(asked, self.world.clock().now_ms, &zone) else {
            return Vec::new();
        };
        let tasks = self.diary.tasks(Some(&day), None, 50, &zone);
        tasks.into_iter().map(|task| task.asked).collect()
    }

    /// A line for every task. The old brain left out those that went well at once.
    fn ended(&self, words: &str, end: &End) {
        let (kind, outcome, in_notes, why, weight) = match end {
            End::Done => ("task_complete", "success", "success", "", 4),
            End::AskedBack => return,
            End::Failed(why) => ("task_failed", "failure", "failed", why.as_str(), 8),
            End::NotApproved(why) => ("task_failed", "cancelled", "cancelled", why.as_str(), 5),
            End::Blocked(why) => ("task_failed", "blocked", "blocked", why.as_str(), 8),
        };
        let _ = self.jobs.send(Job::Ended {
            task: words.to_owned(),
            end: in_notes,
            why: why.to_owned(),
        });
        let what = format!("[{}] {words}: {}", outcome.to_uppercase(), first(why, 200));
        self.diary
            .write(kind, &what, json!({"goal": words, "outcome": outcome}), weight);
    }
}
