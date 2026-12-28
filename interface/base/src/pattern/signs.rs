//! Sets of signs: `[a-z]`, `\s`, `\p{L}`.

use super::tables;

/// White space as JavaScript counts it.
const SPACE: &[(char, char)] = &[
    ('\t', '\r'),
    (' ', ' '),
    ('\u{a0}', '\u{a0}'),
    ('\u{1680}', '\u{1680}'),
    ('\u{2000}', '\u{200a}'),
    ('\u{2028}', '\u{2029}'),
    ('\u{202f}', '\u{202f}'),
    ('\u{205f}', '\u{205f}'),
    ('\u{3000}', '\u{3000}'),
    ('\u{feff}', '\u{feff}'),
];
const DIGIT: &[(char, char)] = &[('0', '9')];
const WORD: &[(char, char)] = &[('0', '9'), ('A', 'Z'), ('_', '_'), ('a', 'z')];
/// What ends a line. `.` does not take these.
const LINE_END: &[(char, char)] = &[('\n', '\n'), ('\r', '\r'), ('\u{2028}', '\u{2029}')];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Signs {
    /// One bit for each of the first 128 signs.
    plain: u128,
    /// The others, in order and apart from each other.
    others: Vec<(char, char)>,
}

impl Signs {
    pub fn of(ranges: &[(char, char)]) -> Self {
        let mut signs = Self::default();
        for &(from, to) in ranges {
            signs.add(from, to);
        }
        signs.tidy();
        signs
    }

    /// `\s`, `\d` or `\w`.
    pub fn named(letter: char) -> Option<Self> {
        match letter {
            's' => Some(Self::of(SPACE)),
            'd' => Some(Self::of(DIGIT)),
            'w' => Some(Self::of(WORD)),
            _ => None,
        }
    }

    pub fn dot(line_ends_too: bool) -> Self {
        let none = Self::default();
        if line_ends_too {
            none.others_than()
        } else {
            Self::of(LINE_END).others_than()
        }
    }

    /// `\p{name}`
    pub fn property(name: &str) -> Option<Self> {
        let (_, ranges) = tables::PROPERTIES.iter().find(|(known, _)| *known == name)?;
        Some(Self::of(ranges))
    }

    pub fn add(&mut self, from: char, to: char) {
        for c in from as u32..=(to as u32).min(127) {
            self.plain |= 1 << c;
        }
        if to as u32 > 127 {
            self.others.push((from.max('\u{80}'), to));
        }
    }

    pub fn join(&mut self, more: &Self) {
        self.plain |= more.plain;
        self.others.extend_from_slice(&more.others);
    }

    /// Puts the ranges in order and joins those that touch.
    pub fn tidy(&mut self) {
        self.others.sort_unstable();
        let mut tidy: Vec<(char, char)> = Vec::with_capacity(self.others.len());
        for &(from, to) in &self.others {
            match tidy.last_mut() {
                Some(last) if from as u32 <= next(last.1) => last.1 = last.1.max(to),
                _ => tidy.push((from, to)),
            }
        }
        tidy.shrink_to_fit();
        self.others = tidy;
    }

    /// Every sign that is not in this set. The set must be tidy.
    pub fn others_than(&self) -> Self {
        let mut others = Vec::new();
        let mut from = 0x80;
        for &(low, high) in &self.others {
            if let (Some(a), Some(b)) = (first_from(from), last_before(low as u32))
                && a <= b
            {
                others.push((a, b));
            }
            from = next(high);
        }
        if let Some(a) = first_from(from) {
            others.push((a, char::MAX));
        }
        Self {
            plain: !self.plain,
            others,
        }
    }

    /// Adds the other case of every letter.
    pub fn any_case(&mut self) {
        let small = ((1u128 << 26) - 1) << b'a';
        let large = ((1u128 << 26) - 1) << b'A';
        self.plain |= (self.plain & small) >> 32 | (self.plain & large) << 32;
        let mut more = Vec::new();
        for &(from, to) in &self.others {
            // A range this long has both cases in it already.
            if to as u32 - from as u32 > 2_000 {
                continue;
            }
            for c in from..=to {
                more.extend(other_cases(c).map(|c| (c, c)));
            }
        }
        self.others.extend(more);
        self.tidy();
    }

    pub fn has(&self, c: char) -> bool {
        let code = c as u32;
        if code < 128 {
            return self.plain >> code & 1 == 1;
        }
        let after = self.others.partition_point(|r| r.0 <= c);
        after > 0 && self.others[after - 1].1 >= c
    }

    pub fn plain(&self) -> u128 {
        self.plain
    }

    pub fn has_others(&self) -> bool {
        !self.others.is_empty()
    }
}

/// The other cases of `c`. A plain letter and a letter outside the first 128
/// are never the same, as in JavaScript.
pub fn other_cases(c: char) -> impl Iterator<Item = char> {
    let other = |mut letters: Box<dyn Iterator<Item = char>>| {
        let first = letters.next()?;
        (letters.next().is_none() && first != c && first.is_ascii() == c.is_ascii()).then_some(first)
    };
    let up = other(Box::new(c.to_uppercase()));
    let low = other(Box::new(c.to_lowercase()));
    up.into_iter().chain(low)
}

fn next(c: char) -> u32 {
    c as u32 + 1
}

/// Around the gap that no sign lives in (U+D800 to U+DFFF).
fn first_from(code: u32) -> Option<char> {
    char::from_u32(if (0xd800..0xe000).contains(&code) { 0xe000 } else { code })
}

fn last_before(code: u32) -> Option<char> {
    let code = code.checked_sub(1)?;
    char::from_u32(if (0xd800..0xe000).contains(&code) { 0xd7ff } else { code })
}

pub fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

pub fn ends_line(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_and_its_opposite_share_nothing_and_leave_nothing_out() {
        let set = Signs::of(&[('a', 'f'), ('é', 'é'), ('一', '龥'), ('\u{e000}', '\u{e001}')]);
        let rest = set.others_than();
        for c in [
            'a',
            'f',
            'g',
            'é',
            'è',
            '一',
            '龥',
            '\u{d7ff}',
            '\u{e000}',
            '\u{e002}',
            '😀',
            char::MAX,
        ] {
            assert_ne!(set.has(c), rest.has(c), "{c:?}");
        }
        assert_eq!(rest.others_than(), set);
    }

    #[test]
    fn letters_of_both_cases_but_never_a_plain_one_for_a_foreign_one() {
        let mut set = Signs::of(&[('k', 'k'), ('é', 'é')]);
        set.any_case();
        assert!(set.has('K') && set.has('É'));
        // The sign for Kelvin becomes "k" in small letters, and is not one.
        assert!(!set.has('\u{212a}'));
    }

    #[test]
    fn white_space_is_javascripts() {
        let space = Signs::named('s').unwrap();
        assert!(space.has('\u{feff}') && space.has('\u{a0}') && space.has('\u{b}'));
        assert!(!space.has('\u{85}') && !space.has('\u{200b}'));
    }
}
