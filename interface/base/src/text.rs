//! Lengths of texts as JavaScript counts them: most signs are 1, an emoji 2.
//! The limits of the old brain are in this measure.

pub fn length(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// `text.slice(0, most)`. A sign that does not fit whole is left out.
pub fn first(text: &str, most: usize) -> &str {
    let mut left = most;
    for (at, c) in text.char_indices() {
        let Some(rest) = left.checked_sub(c.len_utf16()) else {
            return &text[..at];
        };
        left = rest;
    }
    text
}

/// `text.slice(-most)`, for a `most` that is not 0.
pub fn last(text: &str, most: usize) -> &str {
    let mut left = most;
    for (at, c) in text.char_indices().rev() {
        let Some(rest) = left.checked_sub(c.len_utf16()) else {
            return &text[at + c.len_utf8()..];
        };
        left = rest;
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_emoji_counts_two_and_is_never_cut_in_half() {
        assert_eq!(length("aé👍"), 4);
        assert_eq!((first("a👍b", 2), first("a👍b", 3), first("ab", 9)), ("a", "a👍", "ab"));
        assert_eq!(
            (last("a👍b", 2), last("a👍b", 3), last("ab", 9), last("ab", 0)),
            ("b", "👍b", "ab", "")
        );
    }
}
