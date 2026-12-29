//! What a heard sentence is: JARVIS's own voice coming back, a stray word, or
//! something for JARVIS (`core/voiceEchoFilter.ts` and `jarvis.ts`).

use std::time::Duration;

use jarvis_base::replaced;

/// So long after JARVIS spoke its voice may still come back.
const ECHO: Duration = Duration::from_secs(4);
/// Heard so soon after JARVIS began, it is JARVIS.
const JUST_BEGAN: Duration = Duration::from_millis(500);

const VERBS: [&str; 8] = ["open", "launch", "start", "run", "play", "search", "close", "stop"];
const NAMES: [&str; 6] = ["youtube", "google", "chrome", "notepad", "calculator", "spotify"];

/// Said so often that they are known without the last words.
const OFTEN: [&str; 7] = [
    "one moment sir",
    "i will get to that right after",
    "would you like me to",
    "let me know",
    "here are",
    "one moment sir i will get to that right after this",
    "jarvis version 2 is online sir autonomous systems are fully operational",
];

fn clean(text: &str) -> String {
    replaced!(&text.to_lowercase(), r"[^a-z0-9\s]", "g", "")
        .trim()
        .to_owned()
}

fn words(clean: &str) -> Vec<&str> {
    clean.split_whitespace().collect()
}

/// `small` stands in `large`, whole and in its order.
fn contains(large: &[&str], small: &[&str]) -> bool {
    !small.is_empty() && large.windows(small.len()).any(|part| part == small)
}

/// `heard` is `said` coming back: all of it, most of it, or at least four words
/// in a row. `states`: JARVIS did not ask, so two words are enough. After a
/// question they are the owner's answer.
fn comes_back(heard: &[&str], said: &[&str], states: bool) -> bool {
    if contains(heard, said) {
        return true;
    }
    contains(said, heard)
        && (heard.len() >= 4 || heard.len() as f64 / said.len() as f64 >= 0.6 || (states && heard.len() >= 2))
}

fn share<T: PartialEq>(heard: &[T], said: &[T]) -> f64 {
    if heard.is_empty() || said.is_empty() {
        return 0.0;
    }
    let both = heard.iter().filter(|word| said.contains(word)).count();
    both as f64 / heard.len().max(said.len()) as f64
}

/// How alike two sentences are: the words, and the words in pairs.
fn likeness(heard: &[&str], said: &[&str]) -> f64 {
    let pairs = |words: &[&str]| -> Vec<(String, String)> {
        words.windows(2).map(|two| (two[0].into(), two[1].into())).collect()
    };
    0.6 * share(heard, said) + 0.4 * share(&pairs(heard), &pairs(said))
}

/// What JARVIS said last, and how long ago.
#[derive(Clone, Debug, Default)]
pub struct Last {
    pub text: String,
    /// Since it was sent to be said, or since it was over, if that is later.
    pub ago: Duration,
    /// Since it began to be heard.
    pub began: Option<Duration>,
}

/// Why `heard` is JARVIS's own voice, or `None`. `is_fixed`: it is one of the
/// fixed commands.
pub fn echo(heard: &str, last: &Last, is_fixed: impl FnOnce() -> bool) -> Option<&'static str> {
    if last.ago > ECHO {
        return None;
    }
    let (heard, said) = (clean(heard), clean(&last.text));
    if !said.is_empty() && heard == said {
        return Some("the last words, word for word");
    }
    let is_question = last.text.contains('?');
    let (heard, said) = (words(&heard), words(&said));
    let has_verb = heard.iter().any(|word| VERBS.contains(word));
    if heard.len() >= 2 && has_verb {
        return None; // a command is never thrown away
    }
    // The microphone closes when JARVIS begins, so a question that arrives just then
    // was asked before. Only what could be its own first words is not.
    let same = || heard.iter().filter(|word| said.contains(word)).count();
    let is_alike = || heard.len() < 2 || same() * 2 >= heard.len();
    if last.began.is_some_and(|began| began < JUST_BEGAN) && is_alike() {
        return Some("heard just as JARVIS began to speak");
    }
    if is_fixed() {
        return None;
    }
    if OFTEN.iter().any(|often| comes_back(&heard, &words(often), false)) {
        return Some("words JARVIS says often");
    }
    if said.is_empty() {
        return None;
    }
    if comes_back(&heard, &said, !is_question) {
        return Some("a part of the last words");
    }
    let has_name = has_verb || heard.iter().any(|word| NAMES.contains(word));
    let most = if has_name { 0.80 } else { 0.65 };
    (likeness(&heard, &said) > most).then_some("nearly the last words")
}

/// Enough to be meant for JARVIS: more than one word, or one that says something.
pub fn says_something(text: &str) -> bool {
    const ACTS: [&str; 31] = [
        "open", "launch", "start", "close", "kill", "stop", "exit", "press", "type", "click", "run", "show", "get",
        "is", "help", "status", "cancel", "pause", "resume", "shutdown", "focus", "switch", "list", "what", "move",
        "copy", "delete", "rename", "gmail", "github", "youtube",
    ];
    const MORE: [&str; 8] = [
        "google",
        "notepad",
        "cmd",
        "calculator",
        "spotify",
        "chrome",
        "firefox",
        "edge",
    ];
    const POLITE: [&str; 8] = ["hello", "hi", "hey", "thanks", "okay", "ok", "yes", "no"];
    let clean = clean(text);
    match words(&clean)[..] {
        [] => false,
        [word] => [&ACTS[..], &MORE, &POLITE].iter().any(|known| known.contains(&word)),
        _ => true,
    }
}

/// How long a text takes to be said: 0.4 s for an ordinary word, and 0.15 s for
/// each letter of an address or a long number, which is read piece by piece.
pub fn time_to_say(text: &str) -> Duration {
    let mut ms = 1_000;
    for word in text.split_whitespace() {
        let word = word
            .trim_start_matches(['(', '"', '\'', '['])
            .trim_end_matches([')', '"', '\'', ']', '.', ',', '!', '?', ';', ':']);
        let letters = word.chars().map(char::len_utf16).sum::<usize>() as u64;
        let is_word = word.chars().all(|c| c.is_alphabetic() || matches!(c, '\'' | '-'));
        let is_number = letters <= 3 && word.chars().all(|c| c.is_ascii_digit());
        let is_ordinary = letters <= 12 && (is_word || is_number);
        ms += if is_ordinary { 400 } else { (letters * 150).max(400) };
    }
    Duration::from_millis(ms)
}
