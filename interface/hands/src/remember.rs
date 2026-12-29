//! `search_memory`, `save_relation` and `forget_memory`
//! (`core/tools/memoryTool.ts`). A fact is kept only after the owner said yes to
//! exactly this one: what a model chose, or read on a page, is never stored by itself.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use jarvis_base::numbers::trim;
use jarvis_base::pattern::Pattern;
use jarvis_base::secrets::has_secret;
use jarvis_base::text::{first, length};
use jarvis_base::{hits, pattern, replaced};
use jarvis_core::say::results::relation;
use jarvis_core::say::spoken::plain;
use jarvis_guard::question::{About, Question, Source, Undo};
use jarvis_guard::risk::Args;
use jarvis_memory::keeper::Keeper;
use jarvis_memory::polarity::{alike, says_no, terms};
use jarvis_memory::rules::{fits, subjects};
use jarvis_memory::store::{Forgotten, Gone, New, Origin};
use jarvis_models::talk::Later;
use jarvis_tools::{Look, Tool, Work};
use jiff::Timestamp;
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::report::{Report, as_number, said};

fn text(args: &Args, name: &str) -> String {
    args.get(name).map(|value| said(Some(value))).unwrap_or_default()
}

// ── search_memory ────────────────────────────────────────────────────────────

pub struct SearchMemory(pub Arc<Keeper>);

const NOTHING_KNOWN: &str = "No relevant facts found in memory. Say that you do not know it; do not guess.";

pattern!(
    /// A question about how it was, and not how it is.
    ASKS_BEFORE,
    r"\b(?:before|earlier|previous(?:ly)?|former(?:ly)?|used to|in the past|history|was|were|changed?|until)\b",
    "i"
);

impl Tool for SearchMemory {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let query = text(&work.args, "query");
            if trim(&query).is_empty() {
                return Ok("Error: search_memory requires a query argument.".into());
            }
            let most = work.args.get("top_k").map_or(5.0, |most| as_number(Some(most)));
            let most = if most.is_nan() {
                5
            } else {
                most.clamp(0.0, 20.0) as usize
            };
            let store = &self.0.store;
            let facts = store.search(&query, most).await;
            // What was true earlier: when that is asked for, or when nothing is known
            // now. An agent that compares facts gets only those of today.
            let request = work.who.request.as_deref().unwrap_or_default();
            let wants_before = facts.is_empty() || ASKS_BEFORE.hits(&format!("{query} {request}"));
            let before = if work.who.agent_ids.is_none() && wants_before {
                store.before(&query, 3)
            } else {
                Vec::new()
            };
            let now = facts.iter().map(|(fact, _)| {
                let from = match fact.origin() {
                    Origin::User => "from you",
                    Origin::Agent => "inferred by JARVIS",
                    Origin::External => "from research, unverified",
                };
                format!(
                    "[importance: {}, id: {}, {from}] {}",
                    fact.importance, fact.id, fact.fact
                )
            });
            let zone = self.0.zone();
            let day = |at: i64| {
                let at = Timestamp::from_millisecond(at).unwrap_or_default();
                at.to_zoned_datetime(zone.clone()).date().to_string()
            };
            let then = before.iter().map(|b| {
                let (from, until) = (day(b.from), day(b.until));
                format!(
                    "[importance: 0, id: {}, before: known from {from} until {until}] {}",
                    b.id, b.fact
                )
            });
            let lines = now
                .chain(then)
                .enumerate()
                .map(|(i, line)| format!("{}. {line}", i + 1));
            let lines: Vec<String> = lines.collect();
            if lines.is_empty() {
                return Ok(NOTHING_KNOWN.into());
            }
            Ok(lines.join("\n"))
        })
    }
}

// ── What can be shown ────────────────────────────────────────────────────────

/// The console shows the target of a question up to 160 signs on one line.
const LONGEST_FACT: usize = 150;
/// A voice says about 60.
const LONGEST_SAID: usize = 56;

pattern!(
    /// Signs a question would not show: line ends, control signs, fillers, the empty Braille sign.
    HIDDEN, r"[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}\u2800]", "u");
pattern!(LETTER, r"^\p{L}$", "u");
pattern!(MARK, r"^\p{M}$", "u");
pattern!(MONGOLIAN, r"^\p{Script=Mongolian}$", "u");
/// Writings that need a joiner between two letters. From the third on, one may
/// also end a word, after a mark that silences a letter.
static WITH_JOINERS: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    [
        "Arabic",
        "Syriac",
        "Devanagari",
        "Bengali",
        "Gurmukhi",
        "Gujarati",
        "Oriya",
        "Tamil",
        "Telugu",
        "Kannada",
        "Malayalam",
        "Sinhala",
    ]
    .iter()
    .map(|name| Pattern::fixed(&format!(r"^\p{{Script={name}}}$"), "u"))
    .collect()
});

fn hits(rule: &Pattern, sign: char) -> bool {
    rule.hits(sign.encode_utf8(&mut [0; 4]))
}

fn writing(sign: char) -> Option<usize> {
    WITH_JOINERS.iter().position(|rule| hits(rule, sign))
}

/// The text without the hidden signs that ordinary text needs, each only where
/// it belongs. Anywhere else they stay, and are refused.
fn without_needed(text: &str) -> String {
    const FLAG: char = '\u{1F3F4}';
    let mut t = text.to_owned();
    // England, Scotland and Wales: a black flag, hidden letters, an end sign.
    for land in ["gbeng", "gbsct", "gbwls"] {
        let hidden = land.chars().filter_map(|c| char::from_u32(0xE_0000 + c as u32));
        let flag: String = [FLAG].into_iter().chain(hidden).chain(['\u{E007F}']).collect();
        t = t.replace(&flag, "\u{1F3F4}");
    }
    t = replaced!(&t, r"(\p{Extended_Pictographic})[\uFE0E\uFE0F]", "gu", "$1");
    t = replaced!(&t, r"([0-9#*])\uFE0F(?=\u20E3)", "g", "$1");
    t = replaced!(
        &t,
        r"(?<=[\p{Extended_Pictographic}\p{Emoji_Modifier}])\u200D(?=\p{Extended_Pictographic})",
        "gu",
        ""
    );
    let signs: Vec<char> = t.chars().collect();
    let stays = |i: usize| {
        let before = i.checked_sub(1).map(|at| signs[at]);
        match signs[i] {
            joiner @ ('\u{200C}' | '\u{200D}') => {
                let Some(letter) = signs[..i].iter().rev().find(|sign| !hits(&MARK, **sign)) else {
                    return true;
                };
                let Some(own) = writing(*letter).filter(|_| hits(&LETTER, *letter)) else {
                    return true;
                };
                let next = signs.get(i + 1);
                let goes_on = next.is_some_and(|n| (hits(&LETTER, *n) || hits(&MARK, *n)) && writing(*n) == Some(own));
                let silences = before.is_some_and(|b| hits(&MARK, b) && writing(b) == Some(own));
                !(goes_on || (joiner == '\u{200D}' && own >= 2 && silences))
            }
            '\u{180B}'..='\u{180D}' | '\u{180F}' => !before.is_some_and(|b| hits(&LETTER, b) && hits(&MONGOLIAN, b)),
            _ => true,
        }
    };
    (0..signs.len()).filter(|i| stays(*i)).map(|i| signs[i]).collect()
}

/// Why a fact cannot be shown to the owner exactly as it would be kept.
pub fn not_shown(parts: &[&str], fact: &str) -> Option<String> {
    if parts.iter().any(|part| HIDDEN.hits(&without_needed(part))) {
        return Some("the fact has a line break, a control or an invisible character".into());
    }
    if hits!(r"\s{2,}", fact) {
        return Some("the fact has a run of spaces".into());
    }
    let long = length(fact);
    (long > LONGEST_FACT).then(|| format!("the fact is {long} characters; keep it under {LONGEST_FACT}"))
}

// ── save_relation ────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Answered {
    Yes,
    Stored,
    No,
}

/// What the owner said to a fact in one request, and when.
type Slot = Arc<tokio::sync::Mutex<Option<Answered>>>;

const ANSWERS_HOLD: Duration = Duration::from_secs(60 * 60);
const MOST_ANSWERS: usize = 500;

pub struct SaveRelation {
    keeper: Arc<Keeper>,
    /// By the request and the fact. Two calls about the same fact at once: the
    /// second waits here for the answer to the first.
    slots: Mutex<HashMap<String, (Instant, Slot)>>,
}

const SECRET: &str = "Error: save_relation refused by memory policy - I don't store passwords, keys or tokens, sir.";
const STOPPED: &str = "Error: save_relation stopped by memory policy - this request was stopped before your answer \
                       counted, so nothing was stored. Ask me again.";

/// Reported as the registry reports a no: a plan does not try it again.
fn not_confirmed() -> String {
    Report::bad("APPROVAL_DENIED")
        .with(
            "message",
            "save_relation cancelled by user - the fact was not confirmed, so nothing was stored.",
        )
        .line()
}

/// The three parts as one fact: "User LIVES_IN Lahore".
fn fact(args: &Args) -> String {
    let part = |name: &str| trim(&text(args, name)).to_owned();
    format!(
        "{} {} {}",
        part("entity1"),
        part("relation").to_uppercase(),
        part("entity2")
    )
}

impl SaveRelation {
    pub fn new(keeper: Arc<Keeper>) -> Self {
        Self {
            keeper,
            slots: Mutex::default(),
        }
    }

    fn slot(&self, key: String) -> Slot {
        let mut slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
        slots.retain(|_, (at, _)| at.elapsed() < ANSWERS_HOLD);
        if slots.len() >= MOST_ANSWERS
            && let Some(oldest) = slots.iter().min_by_key(|(_, (at, _))| *at).map(|(key, _)| key.clone())
        {
            slots.remove(&oldest);
        }
        let slot = slots.entry(key).or_insert_with(|| (Instant::now(), Slot::default()));
        Arc::clone(&slot.1)
    }

    async fn confirmed(&self, fact: &str, work: &Work) -> bool {
        // The owner's own "remember that …" is the yes, when the fact says just that.
        if work.guard().owner_said(fact, &work.who) {
            return true;
        }
        let source = work.who.source.unwrap_or_default();
        // A fact that is not spoken exactly as it is kept has to be answered by typing.
        let is_said = length(fact) <= LONGEST_SAID && plain(fact) == fact;
        let risk = if source == Source::Voice && !is_said {
            work.guard().gate.voice_limit().above().min(4)
        } else {
            1
        };
        let question = Question::new(About {
            tool: Some("save_relation"),
            title: Some("Keep in long-term memory"),
            target: &format!("\"{fact}\""),
            request: work.who.request.as_deref().unwrap_or_default(),
            effect: "Only what you confirm is kept in long-term memory. Say no unless you said it yourself or have \
                     checked it.",
            risk,
            undo: Undo::Partial,
            source,
            agent: work.who.agent.as_deref(),
            agent_ids: work.who.agent_ids.clone(),
            ..About::default()
        });
        work.ask(question).await.approved
    }

    async fn save(&self, work: &Work) -> Result<String, String> {
        let parts = ["entity1", "relation", "entity2"].map(|name| text(&work.args, name));
        if parts.iter().any(String::is_empty) {
            return Ok("Error: save_relation requires entity1, relation, and entity2.".into());
        }
        let fact = fact(&work.args);
        if parts.iter().any(|part| has_secret(part)) || has_secret(&fact) {
            return Ok(SECRET.into());
        }
        if let Some(goal) = &work.who.goal {
            return Ok(format!(
                "Error: save_relation refused - inside the goal \"{}\" facts come from other agents' results, which are \
                 not verified, so nothing was stored (the result stays in the goal's record). Say the fact yourself to \
                 keep it.",
                first(&goal.title, 80)
            ));
        }
        if work.stop.is_stopped() {
            return Err("ABORTED".into());
        }
        if let Some(why) = not_shown(&parts.each_ref().map(String::as_str), &fact) {
            return Ok(format!(
                "Error: save_relation refused by memory policy - {why}; nothing was stored."
            ));
        }
        // Without a request nobody is there to ask, and nothing counts as confirmed.
        let Some(request) = &work.who.request else {
            return self.keep(&fact, false).await;
        };
        let of = work.who.agent_ids.as_ref().map(|ids| &ids.root_task);
        let of = of.or(work.who.trace.as_ref()).unwrap_or(request);
        let slot = self.slot(format!("{of}\0{fact}"));
        let waits = work.stop.unless(work.while_the_owner_answers(slot.lock()));
        let Ok(mut answered) = waits.await else {
            return Ok(STOPPED.into());
        };
        if answered.is_none() {
            let yes = self.confirmed(&fact, work).await;
            // A yes that comes after the end stores nothing.
            if work.stop.is_stopped() {
                return Ok(STOPPED.into());
            }
            *answered = Some(if yes { Answered::Yes } else { Answered::No });
        }
        match *answered {
            Some(Answered::Stored) => Ok(format!(
                "Already kept in long-term memory: \"{fact}\". Not stored again."
            )),
            Some(Answered::Yes) => {
                let done = self.keep(&fact, true).await?;
                *answered = Some(Answered::Stored);
                Ok(done)
            }
            _ => Ok(not_confirmed()),
        }
    }

    async fn keep(&self, fact: &str, confirmed: bool) -> Result<String, String> {
        let new = New {
            fact,
            source: "relation",
            importance: 6.0,
            confirmed,
        };
        let kept = self.keeper.remember(&new);
        kept.map_err(|why| format!("save_relation failed: {why}"))?;
        // It is on the disk before the owner hears that it will be remembered.
        self.keeper.store.write().await;
        let aloud = relation(fact).unwrap_or_else(|| fact.to_owned());
        Ok(format!("I will remember, sir: {aloud}."))
    }
}

impl Tool for SaveRelation {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move { self.save(&work).await })
    }

    fn look<'a>(&'a self, args: &'a Args, _: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            let fact = fact(args);
            let words = |text: &str| terms(text).into_iter().collect();
            let known = self.keeper.store.all().0;
            // The same in other words counts: the older one was made stronger.
            let is_it = |known: &str| {
                known == fact || (says_no(known) == says_no(&fact) && alike(&words(known), &words(&fact)) >= 0.8)
            };
            Some(Ok(if known.iter().any(|known| is_it(&known.fact)) {
                Look::Verified("it is in long-term memory".into())
            } else {
                Look::Failed("it is not in long-term memory".into())
            }))
        })
    }
}

// ── forget_memory ────────────────────────────────────────────────────────────

pub struct ForgetMemory(pub Arc<Keeper>);

const MOST_FORGOTTEN: usize = 5;

impl ForgetMemory {
    async fn forget(&self, args: &Args) -> Result<Vec<Gone>, String> {
        let word = |name: &str| args.get(name).and_then(Value::as_str).unwrap_or_default();
        let (fact, id) = (word("fact"), Some(word("id")).filter(|id| !id.is_empty()));
        if id.is_none() && length(trim(fact)) < 3 {
            return Err("Say which fact to forget (at least 3 characters), or give its id.".into());
        }
        let store = &self.0.store;
        let gone = match store.forget(id, fact, MOST_FORGOTTEN).await {
            Forgotten::Gone(gone) => gone,
            Forgotten::TooMany(n) => {
                return Err(format!(
                    "{n} facts match; use more specific words or an id from search_memory."
                ));
            }
        };
        const NOTHING: &str = "Nothing in memory matches that.";
        if !gone.is_empty() {
            return Ok(gone);
        }
        if id.is_some() || subjects(fact).is_empty() {
            return Err(NOTHING.into());
        }
        // "my favourite colour" is kept as "User FAVOURITE_COLOUR green". Only the one
        // fact with everything the owner named is meant; of several none is removed.
        let known = store.facts(usize::MAX).into_iter().map(|known| (known.id, known.fact));
        let before = store
            .before(fact, 50)
            .into_iter()
            .map(|before| (before.id, before.fact));
        let meant: Vec<(String, String)> = known
            .chain(before)
            .filter(|(_, known)| fits(fact, known) >= 0.9)
            .collect();
        match meant.as_slice() {
            [] => Err(NOTHING.into()),
            [(id, _)] => match store.forget(Some(id), "", MOST_FORGOTTEN).await {
                Forgotten::Gone(gone) if !gone.is_empty() => Ok(gone),
                _ => Err(NOTHING.into()),
            },
            several => {
                let names = several
                    .iter()
                    .take(5)
                    .map(|(_, fact)| format!("\"{}\"", first(fact, 80)));
                let names = names.collect::<Vec<_>>().join(", ");
                Err(format!("More than one fact fits: {names}. Say which one."))
            }
        }
    }

    /// Its copy in the vault too: what is planned is planned with the notes.
    fn in_the_vault(&self, fact: &str) -> String {
        match self.0.notes.forget(fact) {
            Err(why) => format!("not reachable: {}", first(&why, 120)),
            Ok(done) => match done.status {
                "forgotten" => format!("marked forgotten: {}", done.paths.join(", ")),
                "none" => "no note".into(),
                "not_configured" => "not configured".into(),
                _ => format!("not reachable: {}", first(&done.detail.unwrap_or_default(), 120)),
            },
        }
    }
}

impl Tool for ForgetMemory {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let gone = match self.forget(&work.args).await {
                Ok(gone) => gone,
                Err(why) => return Ok(Report::bad(&why).line()),
            };
            let facts: Vec<String> = gone.iter().map(|gone| gone.fact.clone()).collect();
            let vault = tokio::task::spawn_blocking(move || {
                facts.iter().map(|fact| self.in_the_vault(fact)).collect::<Vec<_>>()
            });
            let vault = vault.await.map_err(|_| "the notes broke")?;
            Ok(forgotten(&gone, &vault))
        })
    }

    fn look<'a>(&'a self, _: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            let Ok(report) = serde_json::from_str::<Value>(output) else {
                return Some(Ok(Look::Unverifiable("the result was not JSON".into())));
            };
            let gone = report["removed"].as_array().map_or(&[][..], Vec::as_slice);
            if gone.is_empty() {
                return Some(Ok(Look::Failed("nothing was removed".into())));
            }
            let (now, before) = self.0.store.all();
            let is_there = |gone: &Value| now.iter().chain(&before).any(|known| gone["id"] == known.id.as_str());
            let index = report["vectorIndex"].as_array().into_iter().flatten();
            Some(Ok(if gone.iter().any(is_there) {
                Look::Failed("a removed fact is still in the fact store".into())
            } else if index.into_iter().all(|did| did == "deleted") {
                let n = gone.len();
                Look::Verified(format!("{n} fact(s) gone from the fact store and the search index"))
            } else {
                Look::Failed("the fact is gone from the fact store, but the search index was not updated".into())
            }))
        })
    }
}

/// What each part of the memory did. What is left somewhere is never said to be gone.
fn forgotten(gone: &[Gone], vault: &[String]) -> String {
    let n = gone.len();
    let mut message = match gone.iter().find(|gone| gone.index != "deleted") {
        None => format!("Forgotten: {n} fact(s), from the fact store and the search index."),
        Some(gone) => format!(
            "Removed {n} fact(s) from the fact store, but the search index could not be updated ({}); it may still find \
             them until it is cleared.",
            gone.index
        ),
    };
    let marked = vault.iter().filter(|did| did.starts_with("marked forgotten")).count();
    if marked > 0 {
        let s = if marked == 1 { "" } else { "s" };
        message.push_str(&format!(
            " Its copy in the Obsidian vault is marked forgotten ({marked} note{s}; delete it there to remove it for \
             good)."
        ));
    } else if let Some(why) = vault.iter().find_map(|did| did.strip_prefix("not reachable: ")) {
        message.push_str(&format!(
            " The Obsidian vault could not be reached ({why}), so a copy there is not marked yet."
        ));
    }
    let removed = gone.iter().map(|gone| json!({"id": gone.id, "fact": gone.fact}));
    let index = gone.iter().map(|gone| gone.index.as_str());
    Report::default()
        .with("success", true)
        .with("removed", removed.collect::<Value>())
        .with("factStore", "deleted")
        .with("vectorIndex", index.collect::<Vec<_>>())
        .with("vault", vault.to_vec())
        .with("message", message)
        .line()
}
