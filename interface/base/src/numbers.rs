//! Numbers in a text, read as JavaScript reads them: a setting must not change
//! its meaning because another language reads it.

use crate::pattern;

pattern!(DECIMAL, r"^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?$");
pattern!(WHOLE, r"^\s*([+-]?\d+)");

/// `text.trim()`. JavaScript counts U+FEFF as white space and U+0085 not.
pub fn trim(text: &str) -> &str {
    text.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}

/// `Number(text)`: 0 for an empty text, not a number for anything else that is none.
pub fn number(text: &str) -> f64 {
    let text = trim(text);
    if text.is_empty() {
        return 0.0;
    }
    if DECIMAL.hits(text) {
        return text.parse().unwrap_or(f64::NAN);
    }
    let digits = |from: &str, base: u32| {
        let rest = text
            .strip_prefix(from)
            .or_else(|| text.strip_prefix(&from.to_uppercase()))?;
        (!rest.is_empty()).then(|| {
            rest.chars()
                .try_fold(0.0, |sum, c| Some(sum * f64::from(base) + f64::from(c.to_digit(base)?)))
                .unwrap_or(f64::NAN)
        })
    };
    match text {
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        _ => digits("0x", 16)
            .or_else(|| digits("0o", 8))
            .or_else(|| digits("0b", 2))
            .unwrap_or(f64::NAN),
    }
}

/// `x.toFixed(digits)`: exactly in the middle it goes away from zero, and not to
/// the even number as Rust does.
pub fn fixed(x: f64, digits: usize) -> String {
    let exact = format!("{x:.80}");
    let rest = exact.find('.').and_then(|dot| exact.get(dot + 1 + digits..));
    let is_middle = rest.is_some_and(|rest| rest.starts_with('5') && rest[1..].bytes().all(|b| b == b'0'));
    let x = if is_middle { f64::from_bits(x.to_bits() + 1) } else { x };
    format!("{x:.digits$}")
}

/// `parseInt(text, 10)`: the whole number a text starts with.
pub fn leading_whole(text: &str) -> Option<f64> {
    WHOLE.find(text)?.text(1).parse().ok()
}
