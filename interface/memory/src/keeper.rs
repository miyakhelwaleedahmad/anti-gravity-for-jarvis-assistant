//! The memory as a request sees it: the talk, the facts and the diary together.

use std::sync::Arc;

use jarvis_base::text::first;
use jarvis_core::request::around::{End, Memory, Said, World};
use jarvis_models::talk::{Later, Role};
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use crate::context::{Wish, context};
use crate::diary::{Diary, day};
use crate::store::Store;

pub struct Keeper {
    pub store: Arc<Store>,
    pub diary: Arc<Diary>,
    /// For the clock and the owner's time zone.
    world: Arc<dyn World>,
}

impl Keeper {
    pub fn new(store: Arc<Store>, diary: Arc<Diary>, world: Arc<dyn World>) -> Self {
        Self { store, diary, world }
    }

    fn zone(&self) -> TimeZone {
        TimeZone::get(&self.world.clock().zone).unwrap_or(TimeZone::UTC)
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
            context(&self.store, "", &self.world.clock(), input, wish).await.whole
        })
    }

    fn happened(&self, kind: &'static str, what: &str, weight: u8) {
        self.diary.write(kind, what, Value::Null, weight);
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
        let (kind, outcome, why, weight) = match end {
            End::Done => ("task_complete", "success", "", 4),
            End::AskedBack => return,
            End::Failed(why) => ("task_failed", "failure", why.as_str(), 8),
            End::Blocked(why) => ("task_failed", "blocked", why.as_str(), 8),
        };
        let what = format!("[{}] {words}: {}", outcome.to_uppercase(), first(why, 200));
        self.diary
            .write(kind, &what, json!({"goal": words, "outcome": outcome}), weight);
    }
}
