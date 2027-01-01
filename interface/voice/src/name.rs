//! The name in what was heard, and the command beside it (`voice/wakeWords.py`).

/// The longest first, so that "hey" does not stay behind.
const NAMES: [&str; 6] = [
    "wake up jarvis",
    "hello jarvis",
    "hey jarvis",
    "ok jarvis",
    "hi jarvis",
    "jarvis",
];

/// Where the name begins and ends in a text, in bytes.
pub fn has_name(text: &str) -> Option<(usize, usize)> {
    // The letters of the name are the same length in capitals, so the places stay right.
    let small = text.to_ascii_lowercase();
    // With a comma, as Whisper writes it: "Hey, Jarvis".
    let names = NAMES.iter().filter_map(|name| {
        let at = small.find(name)?;
        Some((at, at + name.len()))
    });
    let with_comma = small.find("hey, jarvis").map(|at| (at, at + "hey, jarvis".len()));
    with_comma.into_iter().chain(names).next()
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
