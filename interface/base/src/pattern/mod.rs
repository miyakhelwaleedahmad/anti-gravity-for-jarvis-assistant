//! Word rules, written the way the TypeScript brain writes them.
//!
//! That brain holds about 1,450 regular expressions, and many of their details
//! came from real mistakes. They move over letter for letter: this module reads
//! JavaScript's notation and answers as JavaScript does, with look-ahead,
//! look-behind, `$` at the very end only, `\b` between plain letters, and groups
//! forgotten when a repetition starts again. `tests/recordings/patterns.jsonl`
//! holds every rule against what V8 answered.
//!
//! One difference is on purpose: a sign outside the first Unicode plane (an
//! emoji) is one sign here, and two halves for a JavaScript rule without `u`.
//!
//! No rule can hang: each place in the text is tried once for each fork of the
//! rule, whatever the text is.

mod build;
mod read;
mod run;
mod signs;
mod tables;

use std::fmt;

/// A rule that cannot be read. Rules are fixed in the program, so this is a
/// mistake in the program, found by the first test that touches the rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unreadable {
    pub rule: String,
    pub why: &'static str,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the word rule /{}/ cannot be read: {}", self.rule, self.why)
    }
}

impl std::error::Error for Unreadable {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Flags {
    every: bool,
    any_case: bool,
    lines: bool,
    dot_all: bool,
    unicode: bool,
}

pub struct Pattern {
    rule: String,
    flags: Flags,
    program: build::Program,
}

impl fmt::Debug for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "/{}/", self.rule)
    }
}

/// As JavaScript writes it: `/rule/flags`.
impl fmt::Display for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let flags = [
            (self.flags.every, 'g'),
            (self.flags.any_case, 'i'),
            (self.flags.lines, 'm'),
            (self.flags.dot_all, 's'),
            (self.flags.unicode, 'u'),
        ];
        write!(f, "/{}/", self.rule)?;
        flags
            .iter()
            .filter(|(set, _)| *set)
            .try_for_each(|(_, flag)| write!(f, "{flag}"))
    }
}

/// One hit: the whole of it and its groups, as places in the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit<'t> {
    text: &'t str,
    places: Vec<Option<(usize, usize)>>,
}

impl<'t> Hit<'t> {
    pub fn start(&self) -> usize {
        self.places[0].map_or(0, |p| p.0)
    }

    pub fn end(&self) -> usize {
        self.places[0].map_or(0, |p| p.1)
    }

    /// All that was hit.
    pub fn all(&self) -> &'t str {
        self.group(0).unwrap_or("")
    }

    /// Group `n`, counted from 1. `None` when it had no part in the hit.
    pub fn group(&self, n: usize) -> Option<&'t str> {
        let (from, to) = (*self.places.get(n)?)?;
        self.text.get(from..to)
    }

    /// Group `n`, empty when it had no part in the hit.
    pub fn text(&self, n: usize) -> &'t str {
        self.group(n).unwrap_or("")
    }

    /// How many groups the rule has.
    pub fn groups(&self) -> usize {
        self.places.len() - 1
    }
}

impl Pattern {
    /// `rule` and `flags` as between and after the slashes in JavaScript.
    pub fn new(rule: &str, flags: &str) -> Result<Self, Unreadable> {
        let refuse = |why| Unreadable {
            rule: rule.to_owned(),
            why,
        };
        let mut set = Flags::default();
        for flag in flags.chars() {
            match flag {
                'g' => set.every = true,
                'i' => set.any_case = true,
                'm' => set.lines = true,
                's' => set.dot_all = true,
                'u' => set.unicode = true,
                _ => return Err(refuse("an unknown flag")),
            }
        }
        let tree = read::read(rule, set).map_err(refuse)?;
        let program = build::build(&tree, set).map_err(refuse)?;
        Ok(Self {
            rule: rule.to_owned(),
            flags: set,
            program,
        })
    }

    /// For rules that are part of the program.
    ///
    /// # Panics
    /// When the rule cannot be read.
    pub fn fixed(rule: &str, flags: &str) -> Self {
        match Self::new(rule, flags) {
            Ok(pattern) => pattern,
            Err(e) => panic!("{e}"),
        }
    }

    pub fn rule(&self) -> &str {
        &self.rule
    }

    /// `/rule/.test(text)`
    pub fn hits(&self, text: &str) -> bool {
        run::find(&self.program, text, 0).is_some()
    }

    /// `/rule/.exec(text)`
    pub fn find<'t>(&self, text: &'t str) -> Option<Hit<'t>> {
        self.find_from(text, 0)
    }

    /// The first hit that starts at `from` or later. `from` must lie between signs.
    pub fn find_from<'t>(&self, text: &'t str, from: usize) -> Option<Hit<'t>> {
        let places = run::find(&self.program, text, from)?;
        Some(Hit { text, places })
    }

    /// `text.matchAll(/rule/g)`
    pub fn all<'p, 't>(&'p self, text: &'t str) -> impl Iterator<Item = Hit<'t>> + use<'p, 't> {
        let mut next = Some(0);
        std::iter::from_fn(move || {
            let hit = self.find_from(text, next?)?;
            next = if hit.end() > hit.start() {
                Some(hit.end())
            } else {
                after(text, hit.end())
            };
            Some(hit)
        })
    }

    /// `text.replace(/rule/, with)`: every hit when the rule has the flag `g`,
    /// else the first. `$1`, `$&` and `$$` mean in `with` what they mean there.
    pub fn replace(&self, text: &str, with: &str) -> String {
        if !with.contains('$') {
            return self.replace_with(text, |_| with.to_owned());
        }
        self.replace_with(text, |hit| filled(with, hit))
    }

    pub fn replace_with(&self, text: &str, mut with: impl FnMut(&Hit<'_>) -> String) -> String {
        let mut out = String::with_capacity(text.len());
        let mut kept = 0;
        for hit in self.all(text).take(if self.flags.every { usize::MAX } else { 1 }) {
            out.push_str(&text[kept..hit.start()]);
            out.push_str(&with(&hit));
            kept = hit.end();
        }
        out.push_str(&text[kept..]);
        out
    }

    /// `text.split(/rule/)`, with the groups of each hit in between, as there.
    pub fn split<'t>(&self, text: &'t str) -> Vec<Option<&'t str>> {
        if text.is_empty() {
            return if self.hits(text) { Vec::new() } else { vec![Some(text)] };
        }
        let mut parts = Vec::new();
        let mut kept = 0;
        let mut from = 0;
        while let Some(hit) = self.find_from(text, from) {
            // An empty hit at the end of the last part, or at the end of the text, divides nothing.
            if hit.start() >= text.len() {
                break;
            }
            if hit.end() == kept {
                match after(text, from.max(hit.start())) {
                    Some(next) => from = next,
                    None => break,
                }
                continue;
            }
            parts.push(Some(&text[kept..hit.start()]));
            parts.extend((1..=hit.groups()).map(|n| hit.group(n)));
            kept = hit.end();
            from = kept;
        }
        parts.push(Some(&text[kept..]));
        parts
    }
}

/// The place after the sign at `at`, or `None` at the end.
fn after(text: &str, at: usize) -> Option<usize> {
    text.get(at..)?.chars().next().map(|c| at + c.len_utf8())
}

fn filled(with: &str, hit: &Hit<'_>) -> String {
    let mut out = String::new();
    let mut rest = with;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 1..];
        let digits = tail.bytes().take(2).take_while(u8::is_ascii_digit).count();
        // Two digits when there are that many groups, else one.
        let named = (1..=digits).rev().find_map(|n| {
            tail[..n]
                .parse::<usize>()
                .ok()
                .filter(|g| (1..=hit.groups()).contains(g))
                .map(|g| (g, n))
        });
        rest = if let Some(rest) = tail.strip_prefix('$') {
            out.push('$');
            rest
        } else if let Some(rest) = tail.strip_prefix('&') {
            out.push_str(hit.all());
            rest
        } else if let Some((group, length)) = named {
            out.push_str(hit.text(group));
            &tail[length..]
        } else {
            out.push('$');
            tail
        };
    }
    out.push_str(rest);
    out
}

/// A rule of the program, read the first time it is used:
/// `pattern!(NAME, r"\bopen\b", "i");`
#[macro_export]
macro_rules! pattern {
    ($(#[$note:meta])* $view:vis $name:ident, $rule:expr) => {
        $crate::pattern!($(#[$note])* $view $name, $rule, "");
    };
    ($(#[$note:meta])* $view:vis $name:ident, $rule:expr, $flags:expr) => {
        $(#[$note])*
        $view static $name: ::std::sync::LazyLock<$crate::pattern::Pattern> =
            ::std::sync::LazyLock::new(|| $crate::pattern::Pattern::fixed(&$rule, $flags));
    };
}

/// Several rules under one name: `rules!(NAME, [(r"^a$", ""), (r"^b$", "i")]);`
#[macro_export]
macro_rules! rules {
    ($(#[$note:meta])* $view:vis $name:ident, [$(($rule:expr $(, $flags:expr)?)),* $(,)?]) => {
        $(#[$note])*
        $view static $name: ::std::sync::LazyLock<Vec<$crate::pattern::Pattern>> =
            ::std::sync::LazyLock::new(|| vec![$($crate::pattern::Pattern::fixed(&$rule, concat!($($flags)?))),*]);
    };
}

/// Whether one of the rules has a hit.
pub fn any(rules: &[Pattern], text: &str) -> bool {
    rules.iter().any(|rule| rule.hits(text))
}

/// `/rule/.test(text)` for a rule that is used in one place only.
#[macro_export]
macro_rules! hits {
    ($rule:literal, $flags:literal, $text:expr) => {{
        $crate::pattern!(RULE, $rule, $flags);
        RULE.hits($text)
    }};
    ($rule:literal, $text:expr) => {
        $crate::hits!($rule, "", $text)
    };
}

/// `/rule/.exec(text)` for a rule that is used in one place only.
#[macro_export]
macro_rules! found {
    ($rule:literal, $flags:literal, $text:expr) => {{
        $crate::pattern!(RULE, $rule, $flags);
        RULE.find($text)
    }};
    ($rule:literal, $text:expr) => {
        $crate::found!($rule, "", $text)
    };
}

/// `text.replace(/rule/flags, with)` for a rule that is used in one place only.
#[macro_export]
macro_rules! replaced {
    ($text:expr, $rule:literal, $flags:literal, $with:expr) => {{
        $crate::pattern!(RULE, $rule, $flags);
        RULE.replace($text, $with)
    }};
}
