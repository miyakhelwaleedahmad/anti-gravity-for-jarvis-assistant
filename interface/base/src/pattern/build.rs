//! Makes a list of small steps out of a rule that was read.

use super::Flags;
use super::read::{Node, Tree};
use super::signs::Signs;

/// Steps of one rule. The longest rule of JARVIS has about 2,600.
const MOST_STEPS: usize = 60_000;

#[derive(Clone, Copy, Debug)]
pub enum Step {
    Sign(char),
    /// Number of a set in `Program::sets`.
    Set(u32),
    /// The same two, reading towards the start (inside a look-behind).
    SignBack(char),
    SetBack(u32),
    /// The first way is tried first. `mark` numbers the forks.
    Fork {
        first: u32,
        second: u32,
        mark: u32,
    },
    Go(u32),
    /// Keeps the place as the start (even) or the end (odd) of a group.
    Keep(u32),
    /// Forgets the groups `from` up to `to`.
    Forget {
        from: u32,
        to: u32,
    },
    TextStart,
    TextEnd,
    LineStart,
    LineEnd,
    Edge(bool),
    /// The steps of the look follow, up to `Hit`; `then` is behind them.
    Look {
        not: bool,
        then: u32,
    },
    Hit,
}

#[derive(Debug)]
pub struct Program {
    pub steps: Vec<Step>,
    pub sets: Vec<Signs>,
    pub forks: usize,
    pub groups: usize,
    pub first: First,
}

/// What a hit can start with, to pass over the other places quickly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum First {
    Anywhere,
    /// Only at the start of the text.
    TextStart,
    /// One of these plain signs, or any other sign when `others`.
    Signs {
        plain: u128,
        others: bool,
    },
}

struct Builder {
    steps: Vec<Step>,
    sets: Vec<Signs>,
    forks: usize,
    flags: Flags,
    back: bool,
}

type Built = Result<(), &'static str>;

pub fn build(tree: &Tree, flags: Flags) -> Result<Program, &'static str> {
    let mut b = Builder {
        steps: Vec::new(),
        sets: Vec::new(),
        forks: 0,
        flags,
        back: false,
    };
    b.node(&tree.root)?;
    b.steps.push(Step::Hit);
    b.steps.shrink_to_fit();
    b.sets.shrink_to_fit();
    let first = first(&b.steps, &b.sets);
    Ok(Program {
        steps: b.steps,
        sets: b.sets,
        forks: b.forks,
        groups: tree.groups,
        first,
    })
}

fn number(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl Builder {
    fn next(&self) -> u32 {
        number(self.steps.len())
    }

    fn fork(&mut self) -> usize {
        self.steps.push(Step::Fork {
            first: 0,
            second: 0,
            mark: number(self.forks),
        });
        self.forks += 1;
        self.steps.len() - 1
    }

    /// The way in is the step after the fork, the way out is `out`.
    fn aim(&mut self, fork: usize, out: u32, short: bool) {
        let inside = number(fork + 1);
        if let Step::Fork { first, second, .. } = &mut self.steps[fork] {
            (*first, *second) = if short { (out, inside) } else { (inside, out) };
        }
    }

    fn node(&mut self, node: &Node) -> Built {
        if self.steps.len() > MOST_STEPS {
            return Err("it is too long");
        }
        match node {
            Node::Nothing => {}
            Node::Sign(c) => self
                .steps
                .push(if self.back { Step::SignBack(*c) } else { Step::Sign(*c) }),
            Node::Set(set) => {
                let known = self.sets.iter().position(|s| s == set).unwrap_or_else(|| {
                    self.sets.push(set.clone());
                    self.sets.len() - 1
                });
                let known = number(known);
                self.steps.push(if self.back {
                    Step::SetBack(known)
                } else {
                    Step::Set(known)
                });
            }
            Node::Start => self.steps.push(if self.flags.lines {
                Step::LineStart
            } else {
                Step::TextStart
            }),
            Node::End => self
                .steps
                .push(if self.flags.lines { Step::LineEnd } else { Step::TextEnd }),
            Node::Edge(edge) => self.steps.push(Step::Edge(*edge)),
            Node::Row(row) => {
                if self.back {
                    row.iter().rev().try_for_each(|n| self.node(n))?;
                } else {
                    row.iter().try_for_each(|n| self.node(n))?;
                }
            }
            Node::OneOf(ways) => self.one_of(ways)?,
            Node::Group(n, what) => {
                let (start, end) = (number(n * 2), number(n * 2 + 1));
                let (first, last) = if self.back { (end, start) } else { (start, end) };
                self.steps.push(Step::Keep(first));
                self.node(what)?;
                self.steps.push(Step::Keep(last));
            }
            Node::Repeat {
                what,
                least,
                most,
                short,
                groups,
            } => self.repeat(what, (*least, *most), *short, *groups)?,
            Node::Look { what, back, not } => {
                let at = self.steps.len();
                self.steps.push(Step::Look { not: *not, then: 0 });
                let before = std::mem::replace(&mut self.back, *back);
                self.node(what)?;
                self.back = before;
                self.steps.push(Step::Hit);
                let then = self.next();
                self.steps[at] = Step::Look { not: *not, then };
            }
        }
        Ok(())
    }

    fn one_of(&mut self, ways: &[Node]) -> Built {
        let mut ends = Vec::new();
        for (n, way) in ways.iter().enumerate() {
            if n + 1 == ways.len() {
                self.node(way)?;
                break;
            }
            let fork = self.fork();
            self.node(way)?;
            ends.push(self.steps.len());
            self.steps.push(Step::Go(0));
            let out = self.next();
            self.aim(fork, out, false);
        }
        let end = self.next();
        for at in ends {
            self.steps[at] = Step::Go(end);
        }
        Ok(())
    }

    fn once(&mut self, what: &Node, groups: (usize, usize)) -> Built {
        if groups.0 < groups.1 {
            self.steps.push(Step::Forget {
                from: number(groups.0),
                to: number(groups.1),
            });
        }
        self.node(what)
    }

    fn repeat(&mut self, what: &Node, (least, most): (u32, Option<u32>), short: bool, groups: (usize, usize)) -> Built {
        for _ in 0..least {
            self.once(what, groups)?;
        }
        match most {
            None => {
                let fork = self.fork();
                self.once(what, groups)?;
                self.steps.push(Step::Go(number(fork)));
                let out = self.next();
                self.aim(fork, out, short);
            }
            Some(most) => {
                let mut forks = Vec::new();
                for _ in least..most {
                    forks.push(self.fork());
                    self.once(what, groups)?;
                }
                let out = self.next();
                for fork in forks {
                    self.aim(fork, out, short);
                }
            }
        }
        Ok(())
    }
}

fn first(steps: &[Step], sets: &[Signs]) -> First {
    let mut seen = vec![false; steps.len()];
    let mut open = vec![0];
    let (mut plain, mut others, mut at_start) = (0u128, false, false);
    while let Some(at) = open.pop() {
        if std::mem::replace(&mut seen[at], true) {
            continue;
        }
        match steps[at] {
            Step::Sign(c) if c.is_ascii() => plain |= 1 << (c as u32),
            Step::Sign(_) => others = true,
            Step::Set(set) => {
                plain |= sets[set as usize].plain();
                others |= sets[set as usize].has_others();
            }
            Step::Fork { first, second, .. } => open.extend([first as usize, second as usize]),
            Step::Go(to) => open.push(to as usize),
            Step::Look { then, .. } => open.push(then as usize),
            Step::TextStart => at_start = true,
            // An empty hit is possible, and so anywhere.
            Step::Hit => return First::Anywhere,
            Step::Keep(_) | Step::Forget { .. } | Step::TextEnd | Step::LineStart | Step::LineEnd | Step::Edge(_) => {
                open.push(at + 1);
            }
            Step::SignBack(_) | Step::SetBack(_) => return First::Anywhere,
        }
    }
    match (at_start, plain == 0 && !others) {
        (true, true) => First::TextStart,
        (true, false) => First::Anywhere,
        (false, _) => First::Signs { plain, others },
    }
}
