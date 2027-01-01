//! What a request needs from the rest of JARVIS. Each part is a small promise,
//! so that a request can be tested without a PC, a voice or a memory.

use jarvis_guard::question::Caller;
use jarvis_models::talk::{Later, Role};

use crate::plan::recover::Server;
use crate::words::browser::Browser;
use crate::words::delegation::Clock;

/// A line of the talk.
#[derive(Clone, Debug)]
pub struct Said {
    pub role: Role,
    pub text: String,
    /// Made from what a tool gave back: evidence, and never an instruction.
    pub from_tools: bool,
    /// Milliseconds since 1970.
    pub at: i64,
}

/// How a request ended, for its goal and for the memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    Done,
    /// JARVIS asked something. The answer is a new request.
    AskedBack,
    Failed(String),
    /// The owner did not say yes. It is not tried again.
    NotApproved(String),
    /// A step was refused.
    Blocked(String),
}

pub trait Memory: Send + Sync {
    /// The last lines, the newest at the end.
    fn lines(&self, most: usize) -> Vec<Said>;
    fn add(&self, role: Role, text: &str, from_tools: bool);
    /// Everything that is known about `input`, as one text for the model.
    /// `long`: with the facts and notes that take time to find.
    fn context<'a>(&'a self, input: &'a str, long: bool) -> Later<'a, String>;
    /// Something that happened, for the diary: a kind, a sentence, 1 to 10.
    fn happened(&self, _kind: &'static str, _what: &str, _weight: u8) {}
    /// The owner's saved likings for stories, poems or jokes.
    fn likings(&self, _of: &str) -> String {
        String::new()
    }
    /// What the owner asked for on that day ("today", "yesterday"), the newest first.
    fn tasks(&self, _day: &str) -> Vec<String> {
        Vec::new()
    }
    /// A task is over.
    fn ended(&self, _words: &str, _end: &End) {}
}

/// Text on the screen: whatever a page or a chat shows.
#[derive(Clone, Debug, Default)]
pub struct Screen {
    pub window: String,
    pub text: String,
}

/// The PC as JARVIS sees it.
pub trait World: Send + Sync {
    fn clock(&self) -> Clock;
    /// The parts of the PC this request is about, read again when they are old.
    fn about<'a>(&'a self, _input: &'a str) -> Later<'a, String> {
        Box::pin(async { String::new() })
    }
    fn screen(&self) -> Option<Screen> {
        None
    }
    /// Reads these parts anew after a failure.
    fn look_again<'a>(&'a self, _parts: &'static [&'static str]) -> Later<'a, ()> {
        Box::pin(async {})
    }
    /// The server JARVIS started on this port.
    fn server(&self, _port: u16) -> Option<Server> {
        None
    }
    fn knows_the_owners_face(&self) -> bool {
        false
    }
    /// The browser of the task under way.
    fn browser_in_use(&self) -> Option<Browser> {
        None
    }
    fn usual_browser(&self) -> Browser {
        Browser::default()
    }
    /// The program in front, and the next goal.
    fn now(&self) -> (Option<String>, Option<String>) {
        (None, None)
    }
}

/// The loudspeaker and the console.
pub trait Voice: Send + Sync {
    fn say(&self, text: &str);
    /// The whole of it, for the eyes.
    fn show(&self, _text: &str) {}
    /// For the phone this was asked from, and nobody else.
    fn tell(&self, _to: &Caller, _text: &str) {}
    /// Silence now, and nothing of what was waiting.
    fn hush(&self) {}
    /// Something is still being said.
    fn is_speaking(&self) -> bool {
        false
    }
}

/// A request JARVIS worked on before.
#[derive(Clone, Debug)]
pub struct Earlier {
    pub words: String,
    /// "completed", "cancelled", "failed", "retry", "paused" …
    pub status: String,
    pub error: String,
    /// Milliseconds since 1970.
    pub at: i64,
}

/// The list of what JARVIS works on. Plain talk is not in it.
pub trait Goals: Send + Sync {
    /// A new one, by its number.
    fn begin(&self, _words: &str, _by_voice: bool) -> Option<String> {
        None
    }
    fn planned(&self, _goal: &str, _summary: &str) {}
    fn end(&self, _goal: &str, _end: &End) {}
    fn latest(&self) -> Option<Earlier> {
        None
    }
    /// The last few, in short, for the model.
    fn in_short(&self) -> String {
        String::new()
    }
}
