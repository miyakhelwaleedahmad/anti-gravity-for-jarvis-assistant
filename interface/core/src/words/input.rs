//! What was heard or typed, made ready for the rules: small letters, no signs,
//! names in one word, the wake word and politeness taken off. And small
//! questions about such a text (`core/voiceInput.ts`, `cliInput.ts`,
//! `followUpFilter.ts`, `fullControlPhrase.ts`, `voiceContinuation.ts`,
//! `clarification.ts`).

use jarvis_base::numbers::trim;
use jarvis_base::{found, hits, pattern, replaced};

const CREATIVE_NOUN: &str = r"stor(?:y|ies)|jokes?|poems?|riddles?|tales?|limericks?|rhymes?|songs?";
pattern!(
    TELL_ME_MISHEARD,
    format!(r"\b(?:10|ten)\s+(?:mi|me|ma)\s+(?:(a|an|the|some)\s+)?((?:[a-z]+\s+){{0,2}}?)({CREATIVE_NOUN})\b"),
    "g"
);
pattern!(
    OBSCURA_MISHEARD,
    r"\b(?:obscure (?:of|a)|of secure|obscurer)(?= browser\b)",
    "g"
);
/// "you-tube" → "youtube", "Jarvis, can you open …" → "open …".
pub fn normal(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut t = replaced!(&text.to_lowercase(), r"[^a-z0-9\s.-]", "g", "");
    t = replaced!(trim(&t), r"\s+", "g", " ");
    t = replaced!(&t, r"\byou[ -]tube\b", "g", "youtube");
    t = replaced!(&t, r"\bgit[ -]hub\b", "g", "github");
    // A dot stays only between letters or digits ("github.com", "2.5").
    t = replaced!(&t, r"[^a-z0-9\s.]", "g", "");
    t = replaced!(&t, r"(?<![a-z0-9])\.|\.(?![a-z0-9])", "g", "");
    t = trim(&replaced!(&t, r"\s+", "g", " ")).to_owned();
    // "10 mi story" is "tell me a story" misheard; "10 mi away" is a distance.
    t = TELL_ME_MISHEARD.replace_with(&t, |hit| {
        let noun = hit.text(3);
        let article = match hit.group(1) {
            Some(article) => format!("{article} "),
            None if noun.ends_with('s') => String::new(),
            None => "a ".to_owned(),
        };
        format!("tell me {article}{}{noun}", hit.text(2))
    });
    // "Obscura browser" is heard as "obscure of browser".
    t = OBSCURA_MISHEARD.replace(&t, "obscura");
    for name in ["hey jarvis", "jarvis"] {
        if t == name {
            t.clear();
            break;
        }
        if let Some(rest) = t.strip_prefix(name).filter(|rest| rest.starts_with(' ')) {
            t = trim(rest).to_owned();
            break;
        }
    }
    // Politeness only at the edges: inside, "language task can you set" lost its meaning.
    loop {
        let before = t.clone();
        t = replaced!(&t, r"^(?:(?:can|could|would|will) you|please)\b\s*", "", "");
        t = trim(&replaced!(&t, r"\s*\b(?:for me|please)$", "", "")).to_owned();
        if t == before {
            break;
        }
    }
    t = replaced!(&t, r"\bfor\b$", "g", "");
    trim(&replaced!(&t, r"\s+", "g", " ")).to_owned()
}

/// No letter and no digit of any language: a stray "\" is no request.
pub fn has_no_words(text: &str) -> bool {
    !hits!(r"[\p{L}\p{N}]", "u", text)
}

#[rustfmt::skip]
const OTHER_LANGUAGE_WORDS: &[&str] = &[
    "mein", "hai", "hain", "nahi", "nahin", "kya", "kyun", "kyon", "aur", "bhi", "toh", "tha", "thi", "raha",
    "rahi", "rahe", "karo", "karna", "karta", "karte", "aap", "mujhe", "tumhe", "mera", "meri", "teri", "hamara",
    "kaise", "kahan", "abhi", "acha", "accha", "achha", "theek", "thik", "haan", "yaar", "bhai", "wala", "wali",
    "kuch", "bahut", "lekin", "magar", "phir", "kyunki", "sirf", "chalo", "dekho", "suno", "bolo", "batao", "apna",
    "apni", "kaun", "kitna", "kitne", "chahiye", "sanga", "zama", "tasu", "kho",
];
/// Why something heard without "Jarvis" is not taken as a command: the local
/// hearing knows English only, and writes other languages in the room down as
/// English letters.
pub fn not_for_me(text: &str) -> Option<String> {
    let words = replaced!(&text.to_lowercase(), r"[^a-z'\s]", "g", " ");
    let mut heard: Vec<&str> = Vec::new();
    for word in words.split_whitespace() {
        if OTHER_LANGUAGE_WORDS.contains(&word) && !heard.contains(&word) {
            heard.push(word);
        }
    }
    heard.truncate(3);
    (!heard.is_empty()).then(|| {
        format!(
            "it looks like other speech in the room, not a command (romanized Urdu/Hindi: \"{}\"); say \"Jarvis\" first \
             if it was you",
            heard.join("\", \"")
        )
    })
}

pattern!(
    VERB,
    r"^(?:enable|enabled|unable|inable|anable|turn on|switch on|activate)$"
);
pattern!(FULL, r"^f[uoa]{1,2}l{1,3}$");
pattern!(MODE, r"^(?:mode|modes|mod|mood)$");
/// How many letters must change to make one word of the other.
fn distance(a: &str, b: &str) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.bytes().enumerate() {
        let mut before = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.bytes().enumerate() {
            let keep = row[j + 1];
            row[j + 1] = (keep + 1).min(row[j] + 1).min(before + usize::from(x != y));
            before = keep;
        }
    }
    row[b.len()]
}

/// "Enable full control mode", with one typing or hearing mistake for each
/// word. Finding it switches nothing on: that takes the owner's typed yes.
/// `clean`: small letters, digits and spaces.
pub fn is_full_control(clean: &str) -> bool {
    let Some(hit) = found!(
        r"^((?:turn|switch) on|\S+) (\S+) (\S+)(?: (\S+))?(?: (?:on|now))?$",
        trim(clean)
    ) else {
        return false;
    };
    let control = hit.text(3);
    VERB.hits(hit.text(1))
        && FULL.hits(hit.text(2))
        && (5..=9).contains(&control.len())
        && control.starts_with(['c', 'k'])
        && distance(control, "control") <= 2
        && hit.group(4).is_none_or(|mode| MODE.hits(mode))
}

#[rustfmt::skip]
const CONTINUATION_PREFIXES: &[&str] = &[
    "open", "launch", "start", "close", "run", "play", "search", "find", "show", "get", "check", "set", "turn",
    "go", "take", "make", "tell", "send", "read", "write", "delete", "move", "copy", "stop", "pause", "resume",
    "switch",
];
/// Words that are themselves full action verbs — don't prepend prefix if present
#[rustfmt::skip]
const ACTION_PREFIXES: &[&str] = &[
    "open", "launch", "start", "close", "run", "play", "search", "stop", "cancel", "find", "show", "get", "check",
    "set", "turn", "go", "take", "make", "tell", "send", "read", "write", "delete", "move", "copy", "pause",
    "resume", "switch",
];
/// Words that hearing writes apart.
const SPLIT_WORDS: [(&str, &str); 14] = [
    ("you tube.com", "youtube"),
    ("you tubecom", "youtube"),
    ("you tube", "youtube"),
    ("you-tube", "youtube"),
    ("git hub", "github"),
    ("git hub.com", "github"),
    ("git lab", "gitlab"),
    ("vs code", "vscode"),
    ("visual studio code", "vscode"),
    ("stack overflow", "stackoverflow"),
    ("stack over flow", "stackoverflow"),
    ("note pad", "notepad"),
    ("task manager", "taskmanager"),
    ("control panel", "controlpanel"),
];
/// The most words that are kept of pieces that were heard one after the other.
const MOST_WORDS: usize = 12;

/// A piece of a sentence, tidied.
pub fn piece(text: &str) -> String {
    use jarvis_base::pattern::Pattern;
    use std::sync::LazyLock;
    static SPLIT: LazyLock<Vec<(Pattern, &str)>> = LazyLock::new(|| {
        // As the old brain builds them: a dot in the word is any sign here.
        SPLIT_WORDS
            .map(|(apart, whole)| (Pattern::fixed(&format!(r"\b{apart}\b"), "g"), whole))
            .into()
    });
    let mut t = replaced!(&text.to_lowercase(), r"[^a-z0-9\s-]", "g", " ");
    t = trim(&replaced!(&t, r"\s+", "g", " ")).to_owned();
    for (apart, whole) in SPLIT.iter() {
        t = apart.replace(&t, whole);
    }
    t = replaced!(
        &t,
        r"\b(for me|please|can you|could you|would you|if you can|thank you|thanks)\b",
        "g",
        ""
    );
    t = replaced!(&t, r"\bfor\b$", "g", "");
    trim(&replaced!(&t, r"\s+", "g", " ")).to_owned()
}

/// Only the beginning of a command was heard ("open"): the rest is awaited.
pub fn is_unfinished(text: &str) -> bool {
    let t = piece(text);
    let mut words = t.split(' ').filter(|w| !w.is_empty());
    words.next().is_some_and(|first| CONTINUATION_PREFIXES.contains(&first)) && words.next().is_none()
}

/// "open" and then "YouTube for me" are "open youtube". A piece that begins
/// with a verb of its own stands alone.
pub fn joined(before: &str, then: &str) -> String {
    let (before, then) = (piece(before), piece(then));
    let own_verb = then
        .split(' ')
        .next()
        .is_some_and(|first| ACTION_PREFIXES.contains(&first));
    if before.is_empty() || then.is_empty() || own_verb {
        then
    } else {
        format!("{before} {then}")
    }
}

/// The pieces so far, with one more.
pub fn gathered(before: &str, more: &str) -> String {
    let all = format!("{} {}", piece(before), piece(more));
    all.split(' ')
        .filter(|w| !w.is_empty())
        .take(MOST_WORDS)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The answer ends with a question to the owner: the turn is over, and neither
/// done nor failed.
pub fn asks_back(reply: &str) -> bool {
    let t = replaced!(reply, r"<think>[\s\S]*?<\/think>", "g", "");
    let t = replaced!(&t, r"[\s\p{Extended_Pictographic}\uFE0F]+$", "u", "");
    let t = trim(&t);
    !t.is_empty() && jarvis_base::text::length(t) <= 600 && hits!(r#"\?["')\]]*$"#, t)
}
