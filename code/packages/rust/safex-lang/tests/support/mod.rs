//! # SafeX-smith for source: seeded generators of SafeX trees
//!
//! Two generators share one random stream type:
//!
//! - [`Writer`] makes **any tree the syntax can write**, including constructs
//!   the VM cannot run yet. It drives the round-trip law
//!   `parse(print(tree)) == tree`.
//! - [`meaning`] makes patterns the VM can run, as a small tree of its own
//!   ([`meaning::G`]) from which the SafeX source and the IR are built by
//!   **separate code**, so `lower.rs` is compared with a second reading of the
//!   specification and not with itself.

#![allow(dead_code)]

pub mod meaning;

use safex_lang::ast::*;

/// xorshift64*: seeded, so every failure can be replayed.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn below(&mut self, n: usize) -> usize {
        ((self.next() >> 33) as usize) % n
    }

    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    pub fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}

const NAMES: &[&str] = &["x", "y", "z_1", "item", "v2"];
const TEXTS: &[&str] = &[
    "a",
    "b",
    "ab",
    "-->",
    "\"q\"",
    "back\\slash",
    "line\nbreak",
    "\t",
    "é",
    "\u{202e}bidi",
    "\u{200b}",
    "\u{0}",
    "\u{1F600}",
    "# not a comment",
    "(",
    ", ",
    ": ",
];

/// What a generated step may not be, so that printing it can be read back.
#[derive(Clone, Copy, Default)]
struct Rules {
    /// Inside parentheses: no `one of` lists, which would take a following
    /// literal.
    grouped: bool,
}

/// Generates any writable tree.
pub struct Writer {
    pub rng: Rng,
    depth: usize,
}

impl Writer {
    pub fn new(seed: u64) -> Self {
        Writer {
            rng: Rng::new(seed),
            depth: 0,
        }
    }

    fn name(&mut self) -> Name {
        Name::new(self.rng.pick(NAMES))
    }

    fn string(&mut self) -> String {
        (*self.rng.pick(TEXTS)).to_owned()
    }

    fn number(&mut self) -> u32 {
        *self.rng.pick(&[0, 1, 2, 7, 100, u32::MAX])
    }

    fn case(&mut self) -> Case {
        *self.rng.pick(&[
            Case::Exact,
            Case::Exact,
            Case::IgnoreAscii,
            Case::IgnoreUnicode,
        ])
    }

    fn atom(&mut self, rules: Rules, lone: bool) -> SetAtom {
        loop {
            let kind = match self.rng.below(4) {
                0 => AtomKind::Named(*self.rng.pick(&NamedSet::ALL)),
                1 if !lone => AtomKind::Char(self.string(), self.case()),
                2 if !rules.grouped => {
                    AtomKind::OneOf((0..1 + self.rng.below(3)).map(|_| self.string()).collect())
                }
                3 => AtomKind::Range(self.string(), self.string()),
                _ => continue,
            };
            return kind.into();
        }
    }

    fn set(&mut self, rules: Rules) -> SetExpr {
        let rest_len = if self.rng.chance(40) {
            1 + self.rng.below(3)
        } else {
            0
        };
        SetExpr {
            first: self.atom(rules, rest_len == 0),
            rest: (0..rest_len)
                .map(|_| {
                    let op = *self.rng.pick(&[SetOp::Or, SetOp::Except]);
                    (op, self.atom(rules, false))
                })
                .collect(),
        }
    }

    fn count(&mut self) -> Count {
        match self.rng.below(5) {
            0 => Count::Exactly(self.number()),
            1 => Count::Between(self.number(), self.number()),
            2 => Count::AtLeast(self.number()),
            3 => Count::AtMost(self.number()),
            _ => Count::Any,
        }
    }

    fn stops(&mut self, rules: Rules) -> Stops {
        match self.rng.below(3) {
            0 if !rules.grouped => {
                Stops::OneOf((0..1 + self.rng.below(3)).map(|_| self.string()).collect())
            }
            1 => Stops::LineStartingWith(self.string()),
            _ => Stops::One(self.string()),
        }
    }

    /// A step with no parts.
    fn leaf(&mut self, rules: Rules) -> StepKind {
        match self.rng.below(12) {
            0 => StepKind::Text(self.string(), self.case()),
            1 => StepKind::Param(self.name()),
            2 => {
                let set = self.set(rules);
                StepKind::Set(set)
            }
            3 => StepKind::Plural(*self.rng.pick(&Plural::ALL)),
            4 => StepKind::RestOfLine,
            5 => StepKind::RestOfText,
            6 => StepKind::LineBreak {
                unicode: self.rng.chance(50),
            },
            7 => StepKind::Position(*self.rng.pick(&[
                Anchor::StartOfLine,
                Anchor::EndOfLine,
                Anchor::StartOfText,
                Anchor::EndOfText,
            ])),
            8 => StepKind::UpTo {
                include: self.rng.chance(50),
                stops: self.stops(rules),
            },
            9 => StepKind::SameName(self.name()),
            10 => StepKind::SameText(self.name()),
            _ => StepKind::RunSame(self.number()),
        }
    }

    /// Something the grammar calls `core`.
    fn core(&mut self, rules: Rules) -> Step {
        self.depth += 1;
        let kind = if self.depth > 4 || self.rng.chance(50) {
            self.leaf(rules)
        } else {
            match self.rng.below(9) {
                0 => StepKind::Optional(Box::new(self.core(rules))),
                1 => {
                    let count = self.count();
                    let item = self.core(rules);
                    let separator = (self.rng.chance(25) && !ends_in_open_repeat(&item))
                        .then(|| Box::new(self.core(rules)));
                    StepKind::Repeat {
                        count,
                        item: Box::new(item),
                        separator,
                    }
                }
                2 => StepKind::Context {
                    behind: self.rng.chance(50),
                    negated: self.rng.chance(50),
                    child: Box::new(self.core(rules)),
                },
                3 => {
                    let inner = Rules { grouped: true };
                    StepKind::Group(
                        (0..1 + self.rng.below(3))
                            .map(|_| self.step(inner))
                            .collect(),
                    )
                }
                4 => {
                    let count = self.rng.chance(20);
                    let body = if count {
                        self.core(rules)
                    } else if self.depth < 3 && self.rng.chance(15) {
                        StepKind::InlineEither(
                            (0..2 + self.rng.below(2))
                                .map(|_| self.branch(rules))
                                .collect(),
                        )
                        .into()
                    } else {
                        self.suffixed(rules)
                    };
                    let trimmed = self.rng.chance(20) && !ends_in_capture(&body);
                    StepKind::Capture {
                        name: self.name(),
                        count,
                        body: Box::new(body),
                        trimmed,
                    }
                }
                5 => StepKind::SameCount {
                    counted: Box::new(self.core(rules)),
                    name: self.name(),
                    at_least: self.rng.chance(50),
                },
                6 => StepKind::Nested {
                    open: self.string(),
                    close: self.string(),
                    depth: self.number(),
                    inner: Box::new(self.core(rules)),
                },
                7 => StepKind::Wrapped {
                    open: self.string(),
                    close: self.string(),
                    item: Box::new(self.core(rules)),
                },
                _ => self.leaf(rules),
            }
        };
        self.depth -= 1;
        kind.into()
    }

    /// `core` with any of the three suffixes.
    fn suffixed(&mut self, rules: Rules) -> Step {
        let mut step = self.core(rules);
        // A suffix after a capture belongs to the capture's body.
        if ends_in_capture(&step) {
            return step;
        }
        if self.rng.chance(12) {
            let word = self.rng.chance(50).then(|| self.set(rules));
            step = StepKind::WholeWord {
                item: Box::new(step),
                word,
            }
            .into();
        }
        if self.rng.chance(10) {
            let except = self.core(rules);
            let ends = ends_in_capture(&except);
            step = StepKind::Except {
                item: Box::new(step),
                except: Box::new(except),
            }
            .into();
            if ends {
                return step;
            }
        }
        if self.rng.chance(8) {
            step = StepKind::Separated {
                item: Box::new(step),
                separator: Box::new(self.core(rules)),
            }
            .into();
        }
        step
    }

    /// A branch of an inline `either`.
    fn branch(&mut self, rules: Rules) -> Step {
        let mut step: Step = match self.rng.below(5) {
            0 => StepKind::Text(self.string(), self.case()),
            1 => StepKind::Set(SetExpr {
                first: self.atom(rules, true),
                rest: Vec::new(),
            }),
            2 => StepKind::Group(vec![self.step(Rules { grouped: true })]),
            3 => StepKind::Plural(*self.rng.pick(&Plural::ALL)),
            _ => StepKind::Position(Anchor::EndOfLine),
        }
        .into();
        while self.rng.chance(20) {
            step = if self.rng.chance(50) {
                StepKind::Optional(Box::new(step))
            } else {
                StepKind::Repeat {
                    count: self.count(),
                    item: Box::new(step),
                    separator: None,
                }
            }
            .into();
        }
        step
    }

    fn step(&mut self, rules: Rules) -> Step {
        self.depth += 1;
        let step = if self.depth < 4 && self.rng.chance(10) {
            StepKind::InlineEither(
                (0..2 + self.rng.below(2))
                    .map(|_| self.branch(rules))
                    .collect(),
            )
            .into()
        } else {
            self.suffixed(rules)
        };
        self.depth -= 1;
        step
    }

    fn block(&mut self, level: usize) -> Vec<Step> {
        (0..1 + self.rng.below(3))
            .map(|_| match self.rng.below(12) {
                0 if level < 3 => StepKind::BlockEither(
                    (0..2 + self.rng.below(2))
                        .map(|_| self.block(level + 1))
                        .collect(),
                )
                .into(),
                1 if level < 3 => StepKind::AllOf(self.block(level + 1)).into(),
                _ => self.step(Rules::default()),
            })
            .collect()
    }

    pub fn file(&mut self) -> File {
        let parameters = (0..self.rng.below(3))
            .map(|i| Name::new(NAMES[i]))
            .collect();
        let patterns = (0..1 + self.rng.below(2))
            .map(|i| PatternDecl {
                name: Name::new(NAMES[i]),
                scope: *self.rng.pick(&[
                    None,
                    Some(Scope::WholeText),
                    Some(Scope::Anywhere),
                    Some(Scope::AtStart),
                    Some(Scope::EachLine),
                    Some(Scope::EachLineUnicode),
                ]),
                steps: self.block(0),
            })
            .collect();
        File {
            version: None,
            imports: Vec::new(),
            snippets: Vec::new(),
            parameters,
            patterns,
        }
    }
}

/// Whether the printed step ends inside a capture, which would take any
/// suffix written after it.
fn ends_in_capture(step: &Step) -> bool {
    match &step.kind {
        StepKind::Capture { .. } => true,
        StepKind::Optional(x) => ends_in_capture(x),
        StepKind::Repeat {
            item, separator, ..
        } => ends_in_capture(separator.as_ref().unwrap_or(item)),
        StepKind::Context { child, .. } => ends_in_capture(child),
        StepKind::Nested { inner, .. } => ends_in_capture(inner),
        StepKind::Wrapped { item, .. } => ends_in_capture(item),
        StepKind::Except { except, .. } => ends_in_capture(except),
        StepKind::Separated { separator, .. } => ends_in_capture(separator),
        _ => false,
    }
}

/// Whether the printed step ends in a repetition with no separator, which
/// would take a following `, separated by`.
fn ends_in_open_repeat(step: &Step) -> bool {
    match &step.kind {
        StepKind::Repeat {
            item, separator, ..
        } => match separator {
            None => true,
            Some(s) => ends_in_open_repeat(s) || ends_in_open_repeat(item),
        },
        StepKind::Optional(x) => ends_in_open_repeat(x),
        StepKind::Context { child, .. } => ends_in_open_repeat(child),
        StepKind::Nested { inner, .. } => ends_in_open_repeat(inner),
        StepKind::Wrapped { item, .. } => ends_in_open_repeat(item),
        StepKind::Capture { body, .. } => ends_in_open_repeat(body),
        StepKind::Except { except, .. } => ends_in_open_repeat(except),
        StepKind::Separated { separator, .. } => ends_in_open_repeat(separator),
        StepKind::SameCount { counted, .. } => ends_in_open_repeat(counted),
        _ => false,
    }
}
