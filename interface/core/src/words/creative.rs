//! A story, a poem, a joke: how long it is, for which mood, and how much of it
//! is read aloud (`core/creativeRequest.ts`). Other replies are cut after three
//! spoken sentences; "tell me a story" ended with a note about the console.

use std::sync::LazyLock;

use jarvis_base::numbers::trim;
use jarvis_base::pattern::Pattern;
use jarvis_base::text::first;
use jarvis_base::{found, hits, pattern, replaced};
use serde::Serialize;

use super::input::normal;
use super::tools::CREATIVE_REQUEST;

struct Mood {
    kind: &'static str,
    cue: Pattern,
    guidance: &'static str,
}

/// How the owner says how they are: "I'm so …", "I feel …".
const SELF: &str = r"(?:i am|i'm|im|i feel|i'm feeling|i am feeling|feeling|i was|i've been|i have been)\s+(?:(?:so|really|very|a bit|kind of|pretty|quite|too|a little|super)\s+)*";
static MOODS: LazyLock<Vec<Mood>> = LazyLock::new(|| {
    [
        (
            "low",
            format!(
                r"\b{SELF}(?:sad|down|low|upset|lonely|blue|heartbroken|depressed|unhappy|miserable|hurt)\b|\b(?:i had|i've had|i have had|had)\s+(?:a\s+|such a\s+)?(?:(?:really|very|pretty|so)\s+)?(?:bad|rough|hard|terrible|awful|tough|horrible)\s+day\b|\bcheer me up\b"
            ),
            "they seem low: make it gentle and warm, with a hopeful, comforting ending, and nothing that deepens the sadness",
        ),
        (
            "stressed",
            format!(r"\b{SELF}(?:stressed|anxious|worried|nervous|overwhelmed|tense|under pressure)\b"),
            "they seem stressed: make it calm and reassuring, at a slow pace, with a peaceful ending",
        ),
        (
            "sleep",
            format!(
                r"\b(?:cannot|can not|can't|cant)\s+sleep\b|\b{SELF}(?:tired|exhausted|sleepy|worn out)\b|\bbedtime\b|\bbefore (?:i go to )?(?:bed|sleep)\b|\bgoing to (?:bed|sleep)\b|\bhelp me (?:fall asleep|sleep)\b"
            ),
            "it is for sleep: make it soothing, quiet and slow, with no cliffhanger or excitement at the end",
        ),
        (
            "bored",
            format!(r"\b{SELF}bored\b"),
            "they are bored: make it lively and surprising, with a twist",
        ),
        (
            "happy",
            format!(
                r"\b{SELF}(?:happy|great|excited|cheerful|in a good mood)\b|\b(?:had|having) (?:a )?(?:great|good|wonderful) day\b"
            ),
            "they are in a good mood: make it upbeat and fun",
        ),
        (
            "frustrated",
            format!(r"\b{SELF}(?:angry|annoyed|frustrated|mad|irritated|furious)\b"),
            "they seem frustrated: make it light and funny, without heavy conflict",
        ),
        (
            "children",
            r"\b(?:for|to) (?:my |the |our )?(?:kids|children|son|daughter|child|toddler|little ones?|baby)\b".into(),
            "it is for children: simple words, kind characters, nothing frightening",
        ),
        // The owner's own situation, and not a subject ("a story about driving lessons").
        (
            "driving",
            r"\b(?:i'm|i am|im|while i'm|while i am|while)\s+(?:driving|in the car|on the road)\b|\bon my (?:commute|drive)\b"
                .into(),
            "they are driving: easy to follow by ear, simple and clear, nothing that needs close attention",
        ),
    ]
    .map(|(kind, cue, guidance)| Mood {
        kind,
        cue: Pattern::fixed(&cue, "g"),
        guidance,
    })
    .into()
});
pattern!(
    /// "not sad", "don't feel tired": a cue just after a "not" does not count.
    NEGATED,
    r"\b(?:not|never|no longer|n't|dont|do not)\s+(?:\w+\s+){0,2}$"
);
/// How long something the owner said still sets the mood.
const RECENT_MS: i64 = 20 * 60_000;

/// A line of the conversation.
#[derive(Clone, Debug)]
pub struct Line {
    pub by_owner: bool,
    pub text: String,
    /// Milliseconds since 1970.
    pub at: i64,
}

fn cues(text: &str) -> Vec<&'static Mood> {
    let t = replaced!(&text.to_lowercase(), r"[\u2018\u2019]", "g", "'");
    MOODS
        .iter()
        .filter(|mood| mood.cue.all(&t).any(|hit| !NEGATED.hits(&t[..hit.start()])))
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feeling {
    pub kinds: Vec<&'static str>,
    pub guidance: String,
    pub said: String,
}

/// The owner's mood for a story: from the request, or else from the latest that
/// they said in the last 20 minutes. Nothing of it is kept.
pub fn feeling(input: &str, recent: &[Line], now: i64) -> Option<Feeling> {
    let (mut found, mut said) = (cues(input), input);
    if found.is_empty() {
        let earlier = |line: &&Line| {
            line.by_owner
                && now - line.at <= RECENT_MS
                && trim(&line.text) != trim(input)
                && !cues(&line.text).is_empty()
        };
        let line = recent.iter().rev().find(earlier)?;
        (found, said) = (cues(&line.text), &line.text);
    }
    Some(Feeling {
        kinds: found.iter().map(|mood| mood.kind).collect(),
        guidance: found.iter().map(|mood| mood.guidance).collect::<Vec<_>>().join("; "),
        said: first(trim(said), 160).to_owned(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Creative {
    /// short, medium, full or sentences
    pub kind: &'static str,
    /// How many were asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sentences: Option<usize>,
    /// story, poem, joke …
    pub what: String,
    /// For the model: the length, and plain sentences for the ear.
    pub instruction: String,
    /// How many sentences are spoken; the rest goes to the console.
    #[serde(rename = "maxSpoken")]
    pub most_spoken: usize,
}

impl Creative {
    /// Which of the owner's likings count: for stories, poems or jokes.
    pub fn subject(&self) -> &'static str {
        match self.what.as_str() {
            "joke" | "riddle" => "joke",
            "poem" | "limerick" | "haiku" | "rhyme" | "song" => "poem",
            _ => "story",
        }
    }

    /// With the owner's saved likings behind it.
    pub fn follow(&mut self, likings: &str) {
        if !likings.is_empty() {
            self.instruction.push_str(
                " Follow the owner's saved preferences below where they fit; what was asked now comes first.\n",
            );
            self.instruction.push_str(likings);
        }
    }
}

/// Number words up to forty: "thirteen", "twenty five", and "twenty-five",
/// which normalizeVoiceInput turns into "twentyfive" (review finding on PR #22).
#[rustfmt::skip]
const UNITS: &[&str] = &[
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
];
#[rustfmt::skip]
const TEENS: &[&str] = &[
    "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen",
];
/// "thirteen", "twenty five", and "twentyfive", which is left of "twenty-five".
fn number_word(words: &str) -> usize {
    let unit = |word: &str| UNITS.iter().position(|u| *u == word).map_or(0, |n| n + 1);
    for (tens, value) in [("twenty", 20), ("thirty", 30), ("forty", 40)] {
        if let Some(rest) = words.strip_prefix(tens) {
            return value + unit(trim(rest));
        }
    }
    TEENS
        .iter()
        .position(|t| *t == words)
        .map_or_else(|| unit(words), |n| n + 10)
}

pattern!(COUNT, {
    let (teens, units) = (TEENS.join("|"), UNITS.join("|"));
    format!(
        r"\b(\d{{1,2}}|(?:twenty|thirty|forty)(?:[\s-]*(?:{units}))?|{teens}|{units})\s+(?:short\s+|long\s+)?(?:sentences?|lines?)\b"
    )
});

/// A word for the length counts only when it is said of the story: "a short
/// funny story", "a long one", "keep it short". "A story about a little girl" is
/// not short.
fn said_of_the_story(words: &str) -> Pattern {
    const NOUN: &str = "(?:stor(?:y|ies)|poems?|jokes?|riddles?|songs?|limericks?|haikus?|tales?|fables?|rhymes?)";
    Pattern::fixed(
        &format!(
            r"\b(?:{words})\s+(?:[\w'-]+\s+){{0,2}}?{NOUN}\b|\b(?:{words})\s+one\b|\b(?:keep|make)\s+(?:it|this|that)\s+(?:(?:really|very|quite|nice and)\s+)?(?:{words})\b"
        ),
        "",
    )
}
static SHORT: LazyLock<Pattern> =
    LazyLock::new(|| said_of_the_story("short|shorter|quick|little|tiny|brief|small|mini"));
static FULL: LazyLock<Pattern> =
    LazyLock::new(|| said_of_the_story("full|long|longer|complete|whole|entire|detailed|big"));

/// What was asked for and how long, or `None` when it is no story, poem or joke.
pub fn creative(input: &str, recent: &[Line], now: i64) -> Option<Creative> {
    let t = normal(input);
    let hit = CREATIVE_REQUEST.find(&t)?;
    let noun = hit.text(2);
    let what = if noun.starts_with("stor") {
        "story"
    } else {
        noun.strip_suffix('s').unwrap_or(noun)
    };
    let asked = found!(r"^\d+$", COUNT.find(&t).as_ref().map_or("", |hit| hit.text(1)))
        .and_then(|digits| digits.all().parse().ok())
        .or_else(|| COUNT.find(&t).map(|hit| number_word(hit.text(1))))
        .filter(|n| (1..=40).contains(n));
    let (kind, length, most_spoken) = if let Some(n) = asked {
        // Two more: the count of spoken sentences divides at every ". ", so "Mr. Moon" is two.
        (
            "sentences",
            format!("exactly {n} sentence{}", if n == 1 { "" } else { "s" }),
            n + 2,
        )
    } else if SHORT.hits(&t) || hits!("^(joke|riddle|limerick|haiku|rhyme)$", what) {
        ("short", "short, about 2 to 4 sentences".into(), 6)
    } else if FULL.hits(&t) {
        (
            "full",
            "a complete one with a beginning, a middle and an end, up to about 25 sentences".into(),
            30,
        )
    } else {
        ("medium", "medium, about 5 to 8 sentences".into(), 10)
    };
    let mut instruction = format!(
        "The owner asked for a {what}. Length: {length}. It will be read aloud: write plain sentences only, with no title, \
         headings, lists, separators or emphasis marks, and no offer of a sequel or a follow-up at the end."
    );
    if let Some(feeling) = feeling(input, recent, now) {
        instruction += &format!(
            " The owner's mood or situation: {} (they said \"{}\").",
            feeling.guidance,
            feeling.said.replace('"', "'")
        );
    }
    Some(Creative {
        kind,
        sentences: asked,
        what: what.to_owned(),
        instruction,
        most_spoken,
    })
}
