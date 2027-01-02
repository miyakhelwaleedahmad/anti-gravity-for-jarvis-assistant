//! The name in what was heard, and the command beside it (`voice/wakeWords.py`).

const NAMES: [&str; 6] = [
    "wake up jarvis",
    "hello jarvis",
    "hey jarvis",
    "ok jarvis",
    "hi jarvis",
    "jarvis",
];

/// Where the name begins and ends in a text, in bytes. Of two the first one counts, with the
/// "hey" before it.
pub fn has_name(text: &str) -> Option<(usize, usize)> {
    // The letters of the name are the same length in capitals, so the places stay right.
    let small = text.to_ascii_lowercase();
    // With a comma, as Whisper writes it: "Hey, Jarvis".
    let names = NAMES.iter().filter_map(|name| {
        let at = small.find(name)?;
        Some((at, at + name.len()))
    });
    let with_comma = small.find("hey, jarvis").map(|at| (at, at + "hey, jarvis".len()));
    with_comma.into_iter().chain(names).min_by_key(|(at, _)| *at)
}

/// How much of two texts is the same, from 0 to 1, as Python's `difflib` counts it: the longest
/// piece that is in both, and then the same with what is before and after it.
fn same(a: &[char], b: &[char]) -> f64 {
    fn pieces(a: &[char], b: &[char]) -> usize {
        let (mut long, mut at_a, mut at_b) = (0, 0, 0);
        for from_a in 0..a.len() {
            for from_b in 0..b.len() {
                let both = a[from_a..].iter().zip(&b[from_b..]);
                let here = both.take_while(|(one, other)| one == other).count();
                // The first of the longest ones counts.
                if here > long {
                    (long, at_a, at_b) = (here, from_a, from_b);
                }
            }
        }
        if long == 0 {
            return 0;
        }
        long + pieces(&a[..at_a], &b[..at_b]) + pieces(&a[at_a + long..], &b[at_b + long..])
    }
    2.0 * pieces(a, b) as f64 / (a.len() + b.len()).max(1) as f64
}

/// The whole text is nearly the name, and nothing else: "Jarves", "hey Jarvi". Today's program
/// takes that for a call, too (`FUZZY_THRESHOLD`).
pub fn is_like_a_call(text: &str) -> bool {
    let text: Vec<char> = text.trim().to_lowercase().chars().collect();
    // Longer ones cannot be: the longest name has 14 letters.
    text.len() <= 21
        && NAMES.iter().any(|name| {
            let name: Vec<char> = name.chars().collect();
            same(&text, &name) >= 0.8
        })
}

/// With nothing after the name, one of these words just before it is the answer
/// ("approved Jarvis"). Approved by the owner on 2026-12-07.
const ANSWERS: [&str; 10] = [
    "approve",
    "approved",
    "confirm",
    "confirmed",
    "yes",
    "no",
    "deny",
    "denied",
    "cancel",
    "stop",
];

/// A command before the name begins with one of these ("close the notepad Jarvis").
/// Approved by the owner on 2026-12-31. "play" is none of them.
#[rustfmt::skip]
const COMMANDS: [&str; 18] = [
    "open", "close", "minimize", "minimise", "maximize", "maximise", "pause",
    "search", "show", "tell", "what", "create", "delete", "set", "turn", "take", "read", "write",
];

const EDGE: [char; 5] = [' ', ',', '.', '!', '?'];

/// The command in a text with the name, or nothing when only the name was said.
pub fn command(text: &str, (begin, end): (usize, usize)) -> String {
    let after = text[end..].trim().trim_start_matches(EDGE);
    if !after.is_empty() {
        return after.to_owned();
    }
    let before = text[..begin].trim_matches(EDGE);
    let mut words = before.split_whitespace();
    let first = words.next().unwrap_or_default().to_lowercase();
    let is_command = match words.next() {
        None => ANSWERS.contains(&first.as_str()),
        Some(_) => COMMANDS.contains(&first.as_str()),
    };
    if is_command {
        before.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        String::new()
    }
}

/// A sentence never ends on one of these: the owner paused in the middle.
#[rustfmt::skip]
const GOES_ON: [&str; 43] = [
    "about", "of", "to", "for", "with", "the", "a", "an", "and", "or", "but",
    "in", "on", "at", "from", "into", "by", "my", "your", "his", "her", "its",
    "our", "their", "this", "that", "these", "those", "some", "is", "are",
    "because", "if", "when", "while", "unless", "than", "whether",
    "i'm", "im", "i've", "i'll", "i'd",
];

/// These only after certain words: "I am", but not "7 am"; "I am not", but not "why not".
fn goes_on_after(last: &str, before: &str) -> bool {
    const WHO: [&str; 7] = ["i", "he", "she", "it", "we", "they", "you"];
    #[rustfmt::skip]
    const NOT: [&str; 18] = [
        "am", "is", "are", "was", "were", "do", "does", "did", "will", "would",
        "can", "could", "should", "have", "has", "had", "i'm", "im",
    ];
    match last {
        "am" => before == "i",
        "not" => NOT.contains(&before),
        "was" | "were" => WHO.contains(&before),
        _ => false,
    }
}

pub fn is_unfinished(command: &str) -> bool {
    let small = command.to_lowercase().replace('\u{2019}', "'");
    let mut words = small.trim_end_matches(EDGE).split_whitespace().rev();
    let Some(last) = words.next() else {
        return false;
    };
    GOES_ON.contains(&last) || words.next().is_some_and(|before| goes_on_after(last, before))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(text: &str) -> Option<String> {
        has_name(text).map(|name| command(text, name))
    }

    #[test]
    fn the_command_beside_the_name() {
        for (text, right) in [
            ("Jarvis, open YouTube.", "open YouTube."),
            ("Hey, Jarvis, what time is it?", "what time is it?"),
            ("hey JARVIS close notepad", "close notepad"),
            ("Jarvis.", ""),
            ("Wake up, Jarvis!", ""),
            ("Approved Jarvis.", "Approved"),
            ("No, Jarvis.", "No"),
            ("Close the notepad, Jarvis.", "Close the notepad"),
            ("Well, yes, Jarvis.", ""),
            ("Play music, Jarvis.", ""),
            ("Open, Jarvis.", ""),
            ("I told Jarvis about it.", "about it."),
            // Said twice: the first one counts.
            ("Jarvis, close Notepad, hey Jarvis!", "close Notepad, hey Jarvis!"),
            (
                "Hey, Jarvis, tell me how to wake up Jarvis",
                "tell me how to wake up Jarvis",
            ),
        ] {
            assert_eq!(heard(text).as_deref(), Some(right), "{text}");
        }
        assert_eq!(heard("Travis, open YouTube."), None);
        // Letters that are longer than one byte before the name.
        assert_eq!(heard("É, Jarvis, geh").as_deref(), Some("geh"));
    }

    #[test]
    fn a_sentence_that_goes_on() {
        for text in [
            "what do you think about",
            "remind me to.",
            "I am",
            "I'm",
            "I\u{2019}m",
            "I am not",
            "open the",
            "he was",
        ] {
            assert!(is_unfinished(text), "{text}");
        }
        for text in [
            "",
            "open YouTube",
            "wake me at 7 am",
            "why not",
            "turn it off",
            "what time is it?",
        ] {
            assert!(!is_unfinished(text), "{text}");
        }
    }
}
