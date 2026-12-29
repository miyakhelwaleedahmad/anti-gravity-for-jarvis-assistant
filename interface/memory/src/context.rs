//! What a model is told of the memory (`memory/unifiedContextBuilder.ts`): the
//! time, the last lines, the facts and the notes, each in its share of the room.
//! It is made anew for each request. The old brain gave the same text again for
//! the same words within a minute, without what was said since.

use jarvis_base::text::{first, length};
use jarvis_core::words::delegation::Clock;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::store::Store;

/// Tokens for all of it, about four letters each.
const ROOM: usize = 2_400;
/// Each part has at least this much.
const LEAST: usize = 80;

/// How the room is shared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Depth {
    /// Mostly the last lines.
    Fast,
    #[default]
    Balanced,
    /// Mostly the facts.
    Deep,
}

impl Depth {
    fn name(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Balanced => "balanced",
            Self::Deep => "deep",
        }
    }

    /// The talk, the facts, the relationships.
    fn shares(self) -> [f64; 3] {
        match self {
            Self::Fast => [0.65, 0.20, 0.15],
            Self::Balanced => [0.50, 0.30, 0.20],
            Self::Deep => [0.30, 0.55, 0.15],
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Wish {
    /// With facts and notes, which take time to find.
    pub facts: bool,
    pub depth: Depth,
    pub room: usize,
}

impl Default for Wish {
    fn default() -> Self {
        Self {
            facts: false,
            depth: Depth::default(),
            room: ROOM,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    pub talk: String,
    pub facts: String,
    /// All of it, as the model gets it.
    pub whole: String,
}

fn within(text: &str, tokens: usize) -> String {
    let most = tokens * 4;
    if length(text) > most {
        format!("{}... [TRUNCATED]", first(text, most))
    } else {
        text.to_owned()
    }
}

fn tokens(text: &str) -> usize {
    length(text).div_ceil(4)
}

/// The owner's own day and time, as a fact and not as an order: this line
/// stands among text from outside.
fn now(clock: &Clock, depth: Depth, room: usize) -> String {
    let zone = TimeZone::get(&clock.zone).unwrap_or(TimeZone::UTC);
    let at = Timestamp::from_millisecond(clock.now_ms).unwrap_or(Timestamp::UNIX_EPOCH);
    let at = at.to_zoned_datetime(zone);
    format!(
        "[SYS now={} local time (UTC{}, {}), read from this PC's clock for this request. depth={} budget={room}tok]",
        at.strftime("%A %Y-%m-%d %H:%M"),
        at.strftime("%:z"),
        clock.zone,
        depth.name()
    )
}

/// `notes`: from the vault, as data; empty when there is none.
pub async fn context(store: &Store, notes: &str, clock: &Clock, question: &str, wish: Wish) -> Context {
    let share = |part: f64| LEAST.max((wish.room as f64 * part).floor() as usize);
    let [talk, facts, _] = wish.depth.shares().map(share);

    let lines = store.lines(12);
    let lines = &lines[lines.len().saturating_sub(talk.div_ceil(60))..];
    let lines = lines.iter().map(|line| {
        let from = if line.is_from_tools() {
            ", from tool results"
        } else {
            ""
        };
        format!("[{}{from}] {}", line.role, line.content)
    });
    let talk = within(&lines.collect::<Vec<_>>().join("\n"), talk);
    let known = if wish.facts {
        let most = if wish.depth == Depth::Deep { 8 } else { 5 };
        store.for_planning(question, most).await
    } else {
        String::new()
    };
    let facts = within(&known, facts);

    let or = |text: &str, nothing: &str| {
        if !text.is_empty() {
            text.to_owned()
        } else if wish.facts {
            nothing.to_owned()
        } else {
            "Skipped (fast/simple query).".into()
        }
    };
    let system = now(clock, wish.depth, wish.room);
    let notes = if notes.is_empty() || !wish.facts {
        String::new()
    } else {
        format!("\n[SECOND BRAIN NOTES]\n{notes}\n")
    };
    let sum = tokens(&talk) + tokens(&facts) + tokens(&system);
    // Relationships are in the facts: the graph database is switched off.
    let whole = format!(
        "=== UNIFIED MEMORY CONTEXT ===\n\n{system}\n\n[SHORT-TERM MEMORY]\n{}\n\n[LONG-TERM FACTS]\n{}\n\n[GRAPH \
         RELATIONSHIPS]\n{}\n{notes}\n[CONTEXT BUDGET]\nSTM: {}tok | LTM: {}tok | Graph: 0tok | Total: {sum}/{}tok\n\
         ==============================",
        if talk.is_empty() { "No recent context." } else { &talk },
        or(&facts, "No relevant facts found."),
        or("", "No explicit relationships found."),
        tokens(&talk),
        tokens(&facts),
        wish.room
    );
    Context { talk, facts, whole }
}
