//! Runs the steps of a rule over a text.
//!
//! Ways are tried in the order JavaScript tries them. A fork that was tried at
//! a place in the text is not tried there again: it failed, or it stands in the
//! way that is being tried and an empty round brings nothing new.

use super::build::{First, Program, Step};
use super::signs::{ends_line, is_word};

const NOWHERE: usize = usize::MAX;

enum Later {
    Try { step: u32, at: usize },
    PutBack { slot: usize, place: usize },
}

struct Seen {
    bits: Vec<u64>,
    places: usize,
}

impl Seen {
    fn new(forks: usize, places: usize) -> Self {
        Self {
            bits: vec![0; (forks * places).div_ceil(64)],
            places,
        }
    }

    /// Whether this is the first time.
    fn first_time(&mut self, fork: u32, place: usize) -> bool {
        let bit = fork as usize * self.places + place;
        let (word, bit) = (&mut self.bits[bit / 64], 1u64 << (bit % 64));
        let new = *word & bit == 0;
        *word |= bit;
        new
    }
}

struct Run<'a> {
    program: &'a Program,
    text: &'a str,
    /// Start and end of each group.
    kept: Vec<usize>,
}

pub fn find(program: &Program, text: &str, from: usize) -> Option<Vec<Option<(usize, usize)>>> {
    let mut run = Run {
        program,
        text,
        kept: vec![NOWHERE; program.groups * 2],
    };
    let mut seen = None;
    let bytes = text.as_bytes();
    let mut start = from;
    loop {
        if start > text.len() || !text.is_char_boundary(start) {
            return None;
        }
        let possible = match program.first {
            First::Anywhere => true,
            First::TextStart if start > 0 => return None,
            First::TextStart => true,
            First::Signs { plain, others } => match bytes.get(start) {
                None => return None,
                Some(b) if *b < 128 => plain >> b & 1 == 1,
                Some(_) => others,
            },
        };
        if possible {
            let seen = seen.get_or_insert_with(|| Seen::new(program.forks, text.len() + 1));
            if let Some(end) = run.from(0, start, seen) {
                run.kept[0] = start;
                run.kept[1] = end;
                return Some(
                    run.kept
                        .chunks_exact(2)
                        .map(|p| (p[0] != NOWHERE && p[1] != NOWHERE).then_some((p[0], p[1])))
                        .collect(),
                );
            }
        }
        start += text[start..].chars().next().map_or(1, char::len_utf8);
    }
}

impl Run<'_> {
    fn before(&self, at: usize) -> Option<char> {
        self.text[..at].chars().next_back()
    }

    fn behind(&self, at: usize) -> Option<char> {
        self.text[at..].chars().next()
    }

    /// Where the hit ends that starts with `step` at `at`.
    fn from(&mut self, step: u32, at: usize, seen: &mut Seen) -> Option<usize> {
        let mut later = Vec::new();
        let (mut step, mut at) = (step as usize, at);
        loop {
            let next = match self.program.steps[step] {
                Step::Hit => return Some(at),
                Step::Sign(c) => self
                    .behind(at)
                    .filter(|t| *t == c)
                    .map(|t| (step + 1, at + t.len_utf8())),
                Step::Set(set) => {
                    let set = &self.program.sets[set as usize];
                    self.behind(at)
                        .filter(|t| set.has(*t))
                        .map(|t| (step + 1, at + t.len_utf8()))
                }
                Step::SignBack(c) => self
                    .before(at)
                    .filter(|t| *t == c)
                    .map(|t| (step + 1, at - t.len_utf8())),
                Step::SetBack(set) => {
                    let set = &self.program.sets[set as usize];
                    self.before(at)
                        .filter(|t| set.has(*t))
                        .map(|t| (step + 1, at - t.len_utf8()))
                }
                Step::Fork { first, second, mark } => seen.first_time(mark, at).then(|| {
                    later.push(Later::Try { step: second, at });
                    (first as usize, at)
                }),
                Step::Go(to) => Some((to as usize, at)),
                Step::Keep(slot) => {
                    self.keep(slot as usize, at, &mut later);
                    Some((step + 1, at))
                }
                Step::Forget { from, to } => {
                    for slot in from as usize * 2..to as usize * 2 {
                        self.keep(slot, NOWHERE, &mut later);
                    }
                    Some((step + 1, at))
                }
                Step::TextStart => (at == 0).then_some((step + 1, at)),
                Step::TextEnd => (at == self.text.len()).then_some((step + 1, at)),
                Step::LineStart => self.before(at).is_none_or(ends_line).then_some((step + 1, at)),
                Step::LineEnd => self.behind(at).is_none_or(ends_line).then_some((step + 1, at)),
                Step::Edge(edge) => {
                    let here = self.before(at).is_some_and(is_word) != self.behind(at).is_some_and(is_word);
                    (here == edge).then_some((step + 1, at))
                }
                Step::Look { not, then } => {
                    let kept = self.kept.clone();
                    let mut seen = Seen::new(self.program.forks, self.text.len() + 1);
                    let hit = self.from(step as u32 + 1, at, &mut seen).is_some();
                    if hit && !not {
                        // The groups found inside stay, and are put back when this way fails.
                        for (slot, place) in kept.into_iter().enumerate() {
                            if self.kept[slot] != place {
                                later.push(Later::PutBack { slot, place });
                            }
                        }
                    } else {
                        self.kept = kept;
                    }
                    (hit != not).then_some((then as usize, at))
                }
            };
            if let Some(next) = next {
                (step, at) = next;
                continue;
            }
            // This way failed: the last one put aside is next.
            loop {
                match later.pop()? {
                    Later::PutBack { slot, place } => self.kept[slot] = place,
                    Later::Try { step: s, at: a } => {
                        (step, at) = (s as usize, a);
                        break;
                    }
                }
            }
        }
    }

    fn keep(&mut self, slot: usize, place: usize, later: &mut Vec<Later>) {
        if self.kept[slot] != place {
            later.push(Later::PutBack {
                slot,
                place: self.kept[slot],
            });
            self.kept[slot] = place;
        }
    }
}
