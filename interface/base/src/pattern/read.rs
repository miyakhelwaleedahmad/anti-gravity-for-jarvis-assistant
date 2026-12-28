//! Reads a rule in JavaScript's notation.

use super::Flags;
use super::signs::Signs;

/// The highest count in a rule of JARVIS is 4,096.
const MOST: u32 = 5_000;

#[derive(Clone, Debug)]
pub enum Node {
    Nothing,
    Sign(char),
    Set(Signs),
    /// `^` and `$`
    Start,
    End,
    /// `\b`, or `\B` when false
    Edge(bool),
    Row(Vec<Node>),
    OneOf(Vec<Node>),
    Group(usize, Box<Node>),
    Repeat {
        what: Box<Node>,
        least: u32,
        most: Option<u32>,
        short: bool,
        /// The groups inside: from and up to, without the last.
        groups: (usize, usize),
    },
    Look {
        what: Box<Node>,
        back: bool,
        not: bool,
    },
}

#[derive(Debug)]
pub struct Tree {
    pub root: Node,
    /// Groups, with the whole hit as number 0.
    pub groups: usize,
}

struct Reader {
    signs: Vec<char>,
    at: usize,
    groups: usize,
    flags: Flags,
}

type Read<T> = Result<T, &'static str>;

pub fn read(rule: &str, flags: Flags) -> Read<Tree> {
    let mut reader = Reader {
        signs: rule.chars().collect(),
        at: 0,
        groups: 1,
        flags,
    };
    let root = reader.one_of()?;
    if reader.at < reader.signs.len() {
        return Err("a bracket is closed that was not opened");
    }
    Ok(Tree {
        root,
        groups: reader.groups,
    })
}

impl Reader {
    fn peek(&self) -> Option<char> {
        self.signs.get(self.at).copied()
    }

    fn take(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += 1;
        Some(c)
    }

    /// Goes past `text` when it comes next.
    fn past(&mut self, text: &str) -> bool {
        let length = text.chars().count();
        let there = self.signs[self.at..].iter().take(length).copied().eq(text.chars());
        if there {
            self.at += length;
        }
        there
    }

    fn one_of(&mut self) -> Read<Node> {
        let mut ways = vec![self.row()?];
        while self.past("|") {
            ways.push(self.row()?);
        }
        Ok(if ways.len() == 1 {
            ways.swap_remove(0)
        } else {
            Node::OneOf(ways)
        })
    }

    fn row(&mut self) -> Read<Node> {
        let mut row = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            let first_group = self.groups;
            let what = self.part()?;
            row.push(self.repeated(what, first_group)?);
        }
        Ok(match row.len() {
            0 => Node::Nothing,
            1 => row.swap_remove(0),
            _ => Node::Row(row),
        })
    }

    fn part(&mut self) -> Read<Node> {
        let Some(c) = self.take() else {
            return Err("it ends too early");
        };
        Ok(match c {
            '^' => Node::Start,
            '$' => Node::End,
            '.' => Node::Set(Signs::dot(self.flags.dot_all)),
            '(' => self.bracket()?,
            '[' => self.set()?,
            '\\' => self.escaped()?,
            '*' | '+' | '?' => return Err("nothing to repeat"),
            _ => self.sign(c),
        })
    }

    fn sign(&self, c: char) -> Node {
        if self.flags.any_case && super::signs::other_cases(c).next().is_some() {
            let mut set = Signs::of(&[(c, c)]);
            set.any_case();
            Node::Set(set)
        } else {
            Node::Sign(c)
        }
    }

    fn bracket(&mut self) -> Read<Node> {
        let look = [
            ("?=", false, false),
            ("?!", false, true),
            ("?<=", true, false),
            ("?<!", true, true),
        ]
        .into_iter()
        .find(|(sign, ..)| self.past(sign));
        if let Some((_, back, not)) = look {
            let what = Box::new(self.one_of()?);
            self.closed()?;
            return Ok(Node::Look { what, back, not });
        }
        if self.past("?:") {
            let what = self.one_of()?;
            self.closed()?;
            // As a part of its own: a repetition after it means all of it.
            return Ok(what);
        }
        if self.peek() == Some('?') {
            return Err("a kind of bracket that no rule of JARVIS uses");
        }
        let number = self.groups;
        self.groups += 1;
        let what = Box::new(self.one_of()?);
        self.closed()?;
        Ok(Node::Group(number, what))
    }

    fn closed(&mut self) -> Read<()> {
        if self.past(")") {
            Ok(())
        } else {
            Err("a bracket is not closed")
        }
    }

    fn repeated(&mut self, what: Node, first_group: usize) -> Read<Node> {
        let (least, most) = match self.peek() {
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('?') => (0, Some(1)),
            Some('{') => match self.counts() {
                Some(counts) => counts,
                None => return Ok(what),
            },
            _ => return Ok(what),
        };
        // Past the sign, or past the closing bracket of the counts.
        self.at += 1;
        let short = self.past("?");
        if least > MOST || most.is_some_and(|m| m > MOST || m < least) {
            return Err("it counts too far");
        }
        if matches!(what, Node::Start | Node::End | Node::Edge(_)) {
            return Err("nothing to repeat");
        }
        Ok(Node::Repeat {
            what: Box::new(what),
            least,
            most,
            short,
            groups: (first_group, self.groups),
        })
    }

    /// `{2}`, `{2,}` or `{2,5}`, up to its closing bracket. Anything else is a plain `{`.
    fn counts(&mut self) -> Option<(u32, Option<u32>)> {
        let length = self.signs[self.at..].iter().position(|c| *c == '}')?;
        let inside: String = self.signs[self.at + 1..self.at + length].iter().collect();
        let number = |s: &str| -> Option<u32> {
            (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse().unwrap_or(u32::MAX))
        };
        let counts = match inside.split_once(',') {
            None => {
                let n = number(&inside)?;
                (n, Some(n))
            }
            Some((least, "")) => (number(least)?, None),
            Some((least, most)) => (number(least)?, Some(number(most)?)),
        };
        self.at += length;
        Some(counts)
    }

    fn escaped(&mut self) -> Read<Node> {
        match self.peek() {
            Some('b') => {
                self.at += 1;
                Ok(Node::Edge(true))
            }
            Some('B') => {
                self.at += 1;
                Ok(Node::Edge(false))
            }
            Some('1'..='9') => Err("it points back to a group"),
            _ => Ok(match self.escape()? {
                Escape::Sign(c) => self.sign(c),
                Escape::Set(set) => Node::Set(set),
            }),
        }
    }

    /// What comes after a `\`, in and outside of `[…]`.
    fn escape(&mut self) -> Read<Escape> {
        let Some(c) = self.take() else {
            return Err("it ends with a \\");
        };
        if let Some(set) = Signs::named(c) {
            return Ok(Escape::Set(set));
        }
        Ok(match c {
            'S' | 'D' | 'W' => {
                let set = Signs::named(c.to_ascii_lowercase()).ok_or("an unknown set")?;
                Escape::Set(set.others_than())
            }
            'p' | 'P' if self.flags.unicode => {
                if !self.past("{") {
                    return Err("\\p without a name");
                }
                let length = self.signs[self.at..]
                    .iter()
                    .position(|c| *c == '}')
                    .ok_or("\\p without an end")?;
                let name: String = self.signs[self.at..self.at + length].iter().collect();
                self.at += length + 1;
                let set = Signs::property(&name).ok_or("a name after \\p that is not in tables.rs")?;
                Escape::Set(if c == 'P' { set.others_than() } else { set })
            }
            'n' => Escape::Sign('\n'),
            'r' => Escape::Sign('\r'),
            't' => Escape::Sign('\t'),
            'f' => Escape::Sign('\u{c}'),
            'v' => Escape::Sign('\u{b}'),
            '0' => Escape::Sign('\0'),
            'x' => Escape::Sign(self.code(2)?),
            'u' if self.flags.unicode && self.past("{") => {
                let length = self.signs[self.at..]
                    .iter()
                    .position(|c| *c == '}')
                    .ok_or("\\u without an end")?;
                let c = self.code(length)?;
                self.at += 1;
                Escape::Sign(c)
            }
            'u' => Escape::Sign(self.code(4)?),
            c if c.is_ascii_alphanumeric() => return Err("an unknown letter after \\"),
            c => Escape::Sign(c),
        })
    }

    fn code(&mut self, digits: usize) -> Read<char> {
        const WRONG: &str = "a code that is no sign";
        let end = self.at + digits;
        let text: String = self.signs.get(self.at..end).ok_or(WRONG)?.iter().collect();
        let c = u32::from_str_radix(&text, 16)
            .ok()
            .and_then(char::from_u32)
            .ok_or(WRONG)?;
        self.at = end;
        Ok(c)
    }

    fn set(&mut self) -> Read<Node> {
        let not = self.past("^");
        let mut set = Signs::default();
        loop {
            let from = match self.take().ok_or("a [ is not closed")? {
                ']' => break,
                '\\' => self.in_set()?,
                c => Escape::Sign(c),
            };
            let range = self.peek() == Some('-') && self.signs.get(self.at + 1).is_some_and(|c| *c != ']');
            let Escape::Sign(from) = from else {
                if let Escape::Set(more) = from {
                    set.join(&more);
                }
                continue;
            };
            if !range {
                set.add(from, from);
                continue;
            }
            self.at += 1;
            let to = match self.take().ok_or("a [ is not closed")? {
                '\\' => self.in_set()?,
                c => Escape::Sign(c),
            };
            match to {
                Escape::Sign(to) if to < from => return Err("a range that runs backwards"),
                Escape::Sign(to) => set.add(from, to),
                // `[a-\s]`: the two and the line between them.
                Escape::Set(more) => {
                    set.add(from, from);
                    set.add('-', '-');
                    set.join(&more);
                }
            }
        }
        set.tidy();
        if self.flags.any_case {
            set.any_case();
        }
        Ok(Node::Set(if not { set.others_than() } else { set }))
    }

    fn in_set(&mut self) -> Read<Escape> {
        if self.past("b") {
            return Ok(Escape::Sign('\u{8}'));
        }
        self.escape()
    }
}

enum Escape {
    Sign(char),
    Set(Signs),
}
