//! Whether two sentences are about the same thing and say the opposite: "User
//! LIKES tea", "User DISLIKES tea" (`memory/factPolarity.ts`).

use std::collections::BTreeSet;

use jarvis_base::pattern;

const STOP: &str = " the a an and or but if then than that this these those with without for from into onto over under \
    about after before when while where what which who whom whose why how is are was were be been being have has had do \
    does did can could should would will shall may might must not no yes you your yours i me my mine we our ours they \
    them their it its he she his her him on in at by of to as so very just also more most less least some any each every \
    all both either neither such only own same other another much many few lot lots really thing things there here again \
    once note notes remember please jarvis sir okay today yesterday tomorrow time make made get got use used using want \
    need like ";
/// How the owner feels about it, or that this changed; not what it is about.
const STANCE: [&str; 22] = [
    "anymore", "longer", "nowadays", "actually", "still", "stopped", "started", "likes", "liked", "dislike",
    "dislikes", "disliked", "hate", "hates", "hated", "love", "loves", "loved", "enjoy", "enjoys", "prefer", "prefers",
];

pattern!(WORDS, r"[a-z][a-z0-9-]{3,}", "g");
pattern!(
    NO,
    r"\b(?:not|no|never|nor|cannot|without|dislikes?|disliked|hates?|hated)\b|n['’]t\b",
    "gi"
);

/// The words with a meaning, of four letters and more.
pub fn terms(text: &str) -> Vec<String> {
    let text = text.to_lowercase();
    WORDS
        .all(&text)
        .map(|hit| hit.all().to_owned())
        .filter(|word| !STOP.contains(&format!(" {word} ")))
        .collect()
}

pattern!(SHORT, r"(?<![a-z0-9-])[a-z][a-z0-9]{2}(?![a-z0-9-])", "g");
/// Words of three letters that say nothing, besides those of `STOP`.
const FILLERS: &str = " say see let put too yet way out off new one two per via day ";

/// The words a note is found by. A short one counts too: "tea", "car", "mum".
pub fn findable(text: &str) -> Vec<String> {
    let small = text.to_lowercase();
    let short = SHORT.all(&small).map(|hit| hit.all().to_owned()).filter(|word| {
        let word = format!(" {word} ");
        !STOP.contains(&word) && !FILLERS.contains(&word)
    });
    let mut words = terms(text);
    words.extend(short);
    words
}

/// "not", "never", "dislikes"; two of them are a yes.
pub fn says_no(text: &str) -> bool {
    NO.all(&text.replace('_', " ")).count() % 2 == 1
}

/// What it is about, without the no and without the feeling.
pub fn topic(text: &str) -> BTreeSet<String> {
    let bare = NO.replace(&text.replace('_', " "), " ");
    let mut topic: BTreeSet<String> = terms(&bare).into_iter().collect();
    topic.retain(|word| !STANCE.contains(&word.as_str()));
    topic
}

/// 0: nothing in common, 1: the same words.
pub fn alike(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let both = a.intersection(b).count();
    both as f64 / (a.len() + b.len() - both) as f64
}

pub fn are_opposite(a: &str, b: &str) -> bool {
    if says_no(a) == says_no(b) {
        return false;
    }
    alike(&topic(a), &topic(b)) >= 0.8
}
