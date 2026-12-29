//! Likes and dislikes in a sentence of the owner: "I don't like scary stories
//! anymore", "what are my story preferences?", "forget my joke preferences"
//! (`memory/memoryIntelligence.ts`). Only finding them; keeping them is the
//! memory's work.

use std::sync::LazyLock;

use jarvis_base::numbers::trim;
use jarvis_base::pattern::Pattern;
use jarvis_base::secrets::has_secret;
use jarvis_base::text::length;
use jarvis_base::{found, hits, pattern, replaced};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stance {
    Like,
    Dislike,
}

impl Stance {
    pub fn word(self) -> &'static str {
        if self == Self::Like { "like" } else { "dislike" }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Liking {
    pub domain: &'static str,
    pub subject: &'static str,
    pub stance: Stance,
    /// The words that count ("funny", "science fiction"); empty for the subject in general.
    pub topic: String,
    /// As it is said ("funny stories", "stories about dragons").
    pub phrase: String,
    /// The owner asked to remember it.
    pub explicit: bool,
    /// "anymore", "no longer", "now": the owner says that this changed.
    pub changed: bool,
    pub confidence: f64,
    /// The owner's words.
    pub words: String,
}

/// What a sentence asks of the memory.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Asks {
    Save {
        candidates: Vec<Liking>,
    },
    Recall {
        domain: &'static str,
        subject: &'static str,
    },
    Forget {
        domain: &'static str,
        subject: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        topic: Option<String>,
    },
    Ask {
        question: String,
    },
    #[serde(rename = "none")]
    Nothing {
        reason: &'static str,
    },
}

impl Asks {
    pub fn is_nothing(&self) -> bool {
        matches!(self, Self::Nothing { .. })
    }
}

// Stories, poems and jokes. A later subject (work, how to talk) is added here.
const DOMAIN: &str = "creative";
/// What applies to all of them ("I love science fiction").
pub const GENERAL: &str = "creative";
struct Subject {
    id: &'static str,
    words: &'static str,
    plural: &'static str,
}
const SUBJECTS: [Subject; 3] = [
    Subject {
        id: "story",
        words: "stor(?:y|ies)|tales?|fables?",
        plural: "stories",
    },
    Subject {
        id: "poem",
        words: "poems?|poetry|verses?|haikus?|limericks?|rhymes?",
        plural: "poems",
    },
    Subject {
        id: "joke",
        words: "jokes?|puns?|riddles?",
        plural: "jokes",
    },
];
static SUBJECT_RULES: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    SUBJECTS
        .iter()
        .map(|s| Pattern::fixed(&format!(r"\b(?:{})\b", s.words), ""))
        .collect()
});
static NOUNS: LazyLock<String> = LazyLock::new(|| SUBJECTS.map(|s| s.words).join("|"));
pattern!(
    GENERAL_TOPICS,
    "^(?:science fiction|fantasy|mystery|horror|romance|adventure|comedy|fairy tales|thriller|myth|legend|historical fiction|western|detective fiction)$"
);
const OTHER_NAMES: [(&str, &str); 8] = [
    ("sci-fi", "science fiction"),
    ("scifi", "science fiction"),
    ("sci fi", "science fiction"),
    ("mysteries", "mystery"),
    ("thrillers", "thriller"),
    ("myths", "myth"),
    ("legends", "legend"),
    ("westerns", "western"),
];
/// Below this JARVIS asks first.
const SURE: f64 = 0.7;

#[rustfmt::skip]
const LIKE_VERBS: &[&str] = &[
    "like", "love", "enjoy", "prefer", "adore", "fancy", "am into", "am a fan of", "am a big fan of", "am fond of",
];
#[rustfmt::skip]
const DISLIKE_VERBS: &[&str] = &[
    "dislike", "hate", "detest", "loathe", "cannot stand", "do not like", "do not love", "do not enjoy",
    "do not want", "no longer like", "no longer enjoy", "no longer love", "no longer want", "am not into",
    "am not a fan of", "am tired of", "am sick of",
];
pattern!(REQUEST, r"^i (?:would|will|want|wanna|need|feel like|could)\b");
pattern!(
    HEDGES,
    r"\b(?:kind of|sort of|maybe|perhaps|probably|i think|i guess|sometimes)\s+|,?\s*(?:i am )?not (?:really )?sure\b",
    "g"
);
pattern!(SPECIFIC, r"^(?:this|that|these|those|your|it|them|the)\b");
pattern!(
    /// Something the owner does with stories ("writing stories", "reading stories to my kids"), not the kind they want told.
    ACTIVITY, r"^(?:writing|reading|telling|listening to|hearing|making|making up|creating|sharing|collecting)\b");
pattern!(
    CHANGED_TAIL,
    r"\s+(?:any ?more|now|these days|nowadays|from now on|any longer)$"
);
/// Words that start an action ("… and open notepad"): the preference ends before them (review finding on PR #23).
const ACTION_START: &str = r"open|close|play|tell|write|start|launch|search|show|set|turn|send|make|give|read|run|stop|check|find|look|put|create|delete|remind|call|email|take|go|pause|mute|minimi[sz]e|maximi[sz]e";
pattern!(
    CLAUSES,
    format!(r"\s*(?:[,;]|\.\s|\band then\b|\bthen\b|\band (?=(?:{ACTION_START})\b))\s*")
);
pattern!(VERB, {
    // The longest first: "do not like" before "like".
    let mut verbs: Vec<&str> = DISLIKE_VERBS.iter().chain(LIKE_VERBS).copied().collect();
    verbs.sort_by_key(|v| std::cmp::Reverse(v.len()));
    format!(
        "^i (?:really |also |still |actually |now |truly |do )*({}) (.+)$",
        verbs.join("|")
    )
});

/// The parts of one request: at a comma, "then", or "and" before an action.
pub fn clauses(text: &str) -> Vec<&str> {
    CLAUSES
        .split(text)
        .into_iter()
        .flatten()
        .map(trim)
        .filter(|part| !part.is_empty())
        .collect()
}

/// Small letters, short forms written out, without "Jarvis" and the last sign.
fn plain(text: &str) -> String {
    let mut t = replaced!(&text.to_lowercase(), "[‘’]", "g", "'");
    t = replaced!(&t, r"^(?:(?:hey|ok|okay)\s+)?jarvis[\s,.:!-]*", "", "");
    t = replaced!(&t, r"\b(?:do not|don'?t)\b", "g", "do not");
    t = replaced!(&t, r"\bdoesn'?t\b", "g", "does not");
    t = replaced!(&t, r"\b(?:can'?t|can not)\b", "g", "cannot");
    t = replaced!(&t, r"\bwon'?t\b", "g", "will not");
    t = replaced!(&t, r"^i'?m\b", "", "i am");
    t = replaced!(&t, r"^i'?d\b", "", "i would");
    t = replaced!(&t, r"^id like\b", "", "i would like");
    t = replaced!(&t, r"[.!?]+\s*$", "", "");
    trim(&replaced!(&t, r"\s+", "g", " ")).to_owned()
}

/// The subject a word names ("poems"), or the general one for "all".
pub fn subject(text: &str) -> Option<&'static str> {
    let t = plain(text);
    SUBJECTS
        .iter()
        .zip(SUBJECT_RULES.iter())
        .find(|(_, rule)| rule.hits(&t))
        .map(|(s, _)| s.id)
        .or_else(|| hits!(r"\b(?:creative|all|everything)\b", &t).then_some(GENERAL))
}

/// A subject as it is said: "stories", and all three for the general one.
pub fn plural(subject: &str) -> &str {
    if subject == GENERAL {
        return "stories, poems and jokes";
    }
    SUBJECTS.iter().find(|s| s.id == subject).map_or(subject, |s| s.plural)
}

enum Object {
    /// "this song", "writing stories": one thing, and nothing that lasts.
    Specific,
    Unknown,
    Known(Vec<Liking>),
}

fn joined(parts: &[&str]) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" ")
}

/// What is liked, from the words after the verb.
fn object(raw: &str, stance: Stance, words: &str, explicit: bool, changed_verb: bool) -> Object {
    let politeness_off = |t: &str| trim(&replaced!(t, r"\s+(?:please|very much|a lot|so much)$", "", "")).to_owned();
    let mut t = politeness_off(raw);
    let mut changed = changed_verb;
    while CHANGED_TAIL.hits(&t) {
        t = CHANGED_TAIL.replace(&t, "");
        changed = true;
    }
    t = politeness_off(&t);
    if t.is_empty() || SPECIFIC.hits(&t) || ACTIVITY.hits(&t) {
        return Object::Specific;
    }
    let make = |subject, topic: String, phrase: String, confidence| Liking {
        domain: DOMAIN,
        subject,
        stance,
        topic,
        phrase,
        explicit,
        changed,
        confidence: if explicit { 1.0 } else { confidence },
        words: words.to_owned(),
    };
    // The subject that stands first.
    let first = SUBJECTS
        .iter()
        .zip(SUBJECT_RULES.iter())
        .filter_map(|(s, rule)| rule.find(&t).map(|hit| (s, hit.start(), hit.end())))
        .min_by_key(|(_, start, _)| *start);
    if let Some((s, start, end)) = first {
        let before = replaced!(
            trim(&t[..start]),
            r"^(?:(?:a lot of|lots of|any more|no more|more|all|any|some|most|good|great|nice|a|an)\s+)+",
            "",
            ""
        );
        let after = trim(&t[end..]);
        let about = replaced!(
            after,
            r"^(?:about|with|of|that have|that are|where|set in|featuring|on)\s+",
            "",
            ""
        );
        pattern!(AND, r"\s*(?:,|\band\b|\bor\b)\s*");
        let kinds: Vec<&str> = if before.is_empty() {
            vec![""]
        } else {
            AND.split(&before)
                .into_iter()
                .flatten()
                .map(trim)
                .filter(|k| !k.is_empty())
                .collect()
        };
        let all: Vec<Liking> = kinds
            .iter()
            .map(|kind| {
                make(
                    s.id,
                    joined(&[kind, trim(&about)]),
                    joined(&[kind, s.plural, after]),
                    0.9,
                )
            })
            .collect();
        return if all.iter().all(|l| length(&l.topic) <= 60) {
            Object::Known(all)
        } else {
            Object::Unknown
        };
    }
    let genre = OTHER_NAMES
        .iter()
        .find(|(name, _)| *name == t)
        .map_or(t.as_str(), |(_, genre)| genre);
    if GENERAL_TOPICS.hits(genre) {
        Object::Known(vec![make(GENERAL, genre.to_owned(), genre.to_owned(), 0.75)])
    } else {
        Object::Unknown
    }
}

/// "What stories do I like", "what are my preferences for jokes", …
static RECALL: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    let nouns = &*NOUNS;
    [
        format!("^(?:what|which)(?: kinds? of| sorts? of| types? of)? ({nouns}) do i (?:like|love|enjoy|prefer)$"),
        format!(
            "^(?:what (?:are|is)|list|show(?: me)?|tell me) my (?:({nouns}|creative) )?(?:preferences?|likes and dislikes|likes|tastes?)(?: for ({nouns}))?$"
        ),
        format!("^what do i (?:like|prefer|enjoy) in ({nouns})$"),
        format!(
            "^(?:do you (?:remember|know)|what do you know about) my (?:({nouns}|creative) )?(?:preferences?|likes and dislikes|likes|tastes?)$"
        ),
    ]
    .map(|rule| Pattern::fixed(&rule, ""))
    .into()
});
pattern!(
    FORGET_ALL,
    format!(
        "^(?:please )?(?:forget|clear|erase|delete|remove|reset|wipe)(?: all)?(?: of)? (?:my|the) (?:({n}|creative) )?(?:preferences|likes and dislikes|likes|dislikes|tastes?)(?: for ({n}))?$",
        n = *NOUNS
    )
);

fn one(clause: &str, unsure: bool) -> Asks {
    let nothing = |reason| Asks::Nothing { reason };
    let mut t = trim(clause).to_owned();
    // "remember (this preference) that I …": asked for in so many words.
    let remember = found!(
        r"^(?:please )?(?:remember|note|keep in mind|never forget)(?: (?:this|my|the) preference)?(?: that| is)? (i .+)$",
        &t
    )
    .map(|hit| hit.text(1).to_owned());
    let explicit = remember.is_some();
    if let Some(rest) = remember {
        t = rest;
    }
    let named = |hit: &jarvis_base::pattern::Hit<'_>| {
        subject(hit.group(1).or_else(|| hit.group(2)).unwrap_or("")).unwrap_or(GENERAL)
    };
    if let Some(hit) = RECALL.iter().find_map(|rule| rule.find(&t)) {
        return Asks::Recall {
            domain: DOMAIN,
            subject: named(&hit),
        };
    }
    if let Some(hit) = FORGET_ALL.find(&t) {
        return Asks::Forget {
            domain: DOMAIN,
            subject: named(&hit),
            topic: None,
        };
    }
    let forget = found!(r"^(?:please )?forget (?:that )?(i .+)$", &t).or_else(|| {
        found!(
            r"^(?:please )?forget (?:about )?my (?:preference|like|dislike) for (.+)$",
            &t
        )
    });
    if let Some(hit) = forget {
        let what = hit.text(1);
        let inner = if what.starts_with("i ") {
            one(what, false)
        } else {
            nothing("")
        };
        let found = match inner {
            Asks::Save { candidates } => candidates.into_iter().next(),
            _ => match object(what, Stance::Like, clause, false, false) {
                Object::Known(all) => all.into_iter().next(),
                _ => None,
            },
        };
        return found.map_or(nothing("nothing to forget in this domain"), |l| Asks::Forget {
            domain: DOMAIN,
            subject: l.subject,
            topic: Some(l.topic).filter(|t| !t.is_empty()),
        });
    }
    if REQUEST.hits(&t) {
        return nothing("a request, not a preference");
    }
    if hits!(
        r"^i (?:like|love|enjoy) and (?:dislike|hate|do not like)\b|^i (?:dislike|hate) and (?:like|love|enjoy)\b",
        &t
    ) {
        let what = replaced!(&t, r"^i \w+ and (?:do not )?\w+ ", "", "");
        return Asks::Ask {
            question: format!("You said you both like and dislike {what}, sir. Which should I remember?"),
        };
    }
    let (stance, what, changed) = if let Some(hit) = VERB.find(&t) {
        let verb = hit.text(1);
        let stance = if DISLIKE_VERBS.contains(&verb) {
            Stance::Dislike
        } else {
            Stance::Like
        };
        (
            stance,
            hit.text(2).to_owned(),
            verb.starts_with("no longer") || hits!(r"^i (?:now|actually) ", &t),
        )
    } else if let Some(hit) = found!(
        r"^(?:no more|(?:please )?stop (?:telling|giving|writing) me|(?:please )?(?:do not|never) (?:tell|give|write) me) (.+)$",
        &t
    ) {
        (Stance::Dislike, hit.text(1).to_owned(), false)
    } else {
        return nothing("no lasting preference in these words");
    };
    let all = match object(&what, stance, clause, explicit, changed) {
        Object::Specific => return nothing("about one thing, not a lasting preference"),
        Object::Known(all) if !all.is_empty() => all,
        _ => return nothing("not a subject this memory knows yet"),
    };
    let weak = all.iter().find(|l| l.confidence < SURE);
    if unsure || weak.is_some() {
        let l = weak.unwrap_or(&all[0]);
        return Asks::Ask {
            question: format!("Should I remember that you {} {}, sir?", l.stance.word(), l.phrase),
        };
    }
    Asks::Save { candidates: all }
}

/// What the owner's sentence asks of the memory.
pub fn detect(text: &str) -> Asks {
    let nothing = |reason| Asks::Nothing { reason };
    if trim(text).is_empty() {
        return nothing("empty");
    }
    if has_secret(text) {
        return nothing("holds a credential");
    }
    let t = plain(text);
    let question = trim(text).ends_with('?') && hits!(r"^(?:do|does|did|are|is|can|could|would|will) ", &t);
    let unsure = HEDGES.hits(&t);
    let t = replaced!(&HEDGES.replace(&t, ""), r"\s+", "g", " ");
    let t = replaced!(&t, r"[,\s]+$", "", "");
    let mut found = Vec::new();
    for clause in clauses(&t) {
        let asks = one(clause, unsure);
        // "Do you like stories?" is no memory; "do you know my preferences?" asks for one.
        if question && !matches!(asks, Asks::Recall { .. }) {
            return nothing("a question");
        }
        match asks {
            Asks::Save { candidates } => found.extend(candidates),
            Asks::Nothing { .. } => {}
            other => return other,
        }
    }
    if found.is_empty() {
        return nothing("no memory in these words");
    }
    // The owner's own words, as they were said, go into the note.
    for liking in &mut found {
        trim(text).clone_into(&mut liking.words);
    }
    Asks::Save { candidates: found }
}
