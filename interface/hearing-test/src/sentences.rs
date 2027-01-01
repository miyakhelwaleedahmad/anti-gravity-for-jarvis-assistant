//! What the owner is asked to say: ten calls, and ten sentences that are none.

use jarvis_voice::name::has_name;

pub const SENTENCES: [&str; 20] = [
    "Jarvis, open YouTube.",
    "There is a book on the table.",
    "Hey Jarvis, close Notepad.",
    "Travis, open the window, please.",
    "Jarvis.",
    "What is the weather today?",
    "Jarvis, what time is it?",
    "Chavez was the president.",
    "Jarvis, tell me a story about the moon.",
    "I will call you later.",
    "Java is a programming language.",
    "Hey Jarvis, take a screenshot.",
    "The service was very good.",
    "Jarvis, play some music.",
    "Jarvis.",
    "Can you open the door, please?",
    "Jarvis, what is the weather in London?",
    "The harvest was very good this year.",
    "Jarvis, stop.",
    "Charles, tell me what you want to eat.",
];

/// Whether JARVIS is called in it.
pub fn is_call(sentence: &str) -> bool {
    has_name(sentence).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_of_them_are_calls() {
        assert_eq!(SENTENCES.iter().filter(|one| is_call(one)).count(), 10);
    }
}
