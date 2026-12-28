//! Patterns the VM can run, with two independent translations: [`G::source`]
//! writes SafeX, [`G::ir`] builds the IR by hand from the VM's own builder.

use super::Rng;
use safex_vm::ir::{Extent, LineFamily, NodeId, PositionKind};
use safex_vm::{Ir, Pattern};

/// A pattern tree.
#[derive(Clone, Debug)]
pub enum G {
    Text(&'static str),
    FoldedText(&'static str),
    Digit,
    Letter,
    /// `(ascii letter or digit) except one of "a"`
    Mixed,
    Range,
    OneOf,
    Optional(Box<G>),
    Exactly(u32, Box<G>),
    Between(u32, u32, Box<G>),
    Any(Box<G>),
    Digits,
    Separated(Box<G>),
    Inline(Box<G>, Box<G>),
    Block(Vec<Vec<G>>),
    Group(Vec<G>),
    Capture(Box<G>),
    After(bool, Box<G>),
    Before(bool, Box<G>),
    LineBreak,
    RestOfLine,
    RestOfText,
    StartOfLine,
    EndOfText,
    UpTo(&'static str),
    WholeWord(Box<G>),
}

const TEXTS: &[&str] = &["a", "b", "ab", "1", "-", " ", ";", "é"];

/// Escape the few characters these texts may need.
fn quoted(t: &str) -> String {
    format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A generator state: how many captures so far, and which features are off
/// (swarm testing: each case switches some off, so rare mixes happen).
pub struct Smith {
    pub rng: Rng,
    off: u64,
    captures: usize,
}

impl Smith {
    pub fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let off = rng.next() & rng.next();
        Smith {
            rng,
            off,
            captures: 0,
        }
    }

    /// Something a single step can hold, with no captures when `plain`.
    fn step(&mut self, depth: usize, plain: bool, windowable: bool) -> G {
        loop {
            let choice = self.rng.below(24);
            if self.off & (1 << choice) != 0 && choice > 2 {
                continue;
            }
            let deeper = depth < 2;
            let sub = |s: &mut Smith, p: bool| Box::new(s.step(depth + 1, p, windowable));
            return match choice {
                0 => G::Text(self.rng.pick(TEXTS)),
                1 => G::Digit,
                2 => G::Letter,
                3 => G::FoldedText(self.rng.pick(&["a", "aB1", "-"])),
                4 => G::Mixed,
                5 => G::Range,
                6 => G::OneOf,
                7 if deeper => G::Optional(sub(self, plain)),
                8 if deeper => G::Exactly(self.rng.below(3) as u32, sub(self, true)),
                9 if deeper => {
                    let m = self.rng.below(2) as u32;
                    G::Between(m, m + self.rng.below(3) as u32, sub(self, true))
                }
                10 if deeper && !windowable => G::Any(sub(self, true)),
                11 if !windowable => G::Digits,
                12 if deeper && !windowable => G::Separated(sub(self, true)),
                13 if deeper => G::Inline(Box::new(self.leaf()), Box::new(self.leaf())),
                14 if deeper => G::Group(
                    (0..1 + self.rng.below(3))
                        .map(|_| self.step(depth + 1, plain, windowable))
                        .collect(),
                ),
                15 if !plain && !windowable => G::Capture(sub(self, true)),
                16 if deeper && !windowable => G::After(self.rng.chance(50), Box::new(self.leaf())),
                17 if deeper && !windowable => {
                    G::Before(self.rng.chance(50), Box::new(self.leaf()))
                }
                18 if !windowable => G::LineBreak,
                19 if !windowable => G::RestOfLine,
                20 if !windowable => G::RestOfText,
                21 => G::StartOfLine,
                22 => G::EndOfText,
                23 if !windowable && depth == 0 => G::UpTo(self.rng.pick(&[";", "ab"])),
                _ => G::WholeWord(Box::new(G::Text(self.rng.pick(TEXTS)))),
            };
        }
    }

    /// A branch or window content: no captures, no repetition.
    fn leaf(&mut self) -> G {
        match self.rng.below(4) {
            0 => G::Digit,
            1 => G::Letter,
            _ => G::Text(self.rng.pick(TEXTS)),
        }
    }

    pub fn steps(&mut self) -> Vec<G> {
        self.captures = 0;
        (0..1 + self.rng.below(3))
            .map(|_| {
                if self.rng.chance(10) {
                    G::Block(
                        (0..2)
                            .map(|_| {
                                (0..1 + self.rng.below(2))
                                    .map(|_| self.step(1, false, false))
                                    .collect()
                            })
                            .collect(),
                    )
                } else if self.rng.chance(25) {
                    G::Capture(Box::new(self.step(1, true, false)))
                } else {
                    self.step(0, false, false)
                }
            })
            .collect()
    }
}

/// Text up to X must be followed by X.
fn followed(steps: &[G]) -> Vec<G> {
    let mut out = Vec::new();
    for s in steps {
        out.push(s.clone());
        if let G::UpTo(stop) = s {
            out.push(G::Text(stop));
        }
    }
    out
}

/// The scope of a case.
#[derive(Clone, Copy, Debug)]
pub enum ScopeG {
    Whole,
    Start,
    Anywhere,
    Line,
}

/// Captures are numbered in the order they are written, in both translations.
struct Numbers(usize);

impl Numbers {
    fn next(&mut self) -> String {
        self.0 += 1;
        format!("c{}", self.0)
    }
}

impl G {
    fn write(&self, n: &mut Numbers) -> String {
        match self {
            G::Text(t) => quoted(t),
            G::FoldedText(t) => format!("{} ignoring case", quoted(t)),
            G::Digit => "digit".into(),
            G::Letter => "ascii letter".into(),
            G::Mixed => "ascii letter or digit except one of \"a\", \"1\"".into(),
            G::Range => "from \"a\" to \"c\"".into(),
            G::OneOf => "one of \"-\", \" \"".into(),
            // Under `optional` or a count, `or` would still be the set's.
            G::Optional(x) => format!("optional {}", x.write(n)),
            G::Exactly(k, x) => format!("exactly {k} of {}", x.write(n)),
            G::Between(a, b, x) => format!("between {a} and {b} of {}", x.write(n)),
            G::Any(x) => format!("any number of {}", x.write(n)),
            G::Digits => "digits".into(),
            G::Separated(x) => format!("(({}), repeated, separated by \",\")", x.write(n)),
            G::Inline(a, b) => format!("(either {} or {})", a.write(n), b.write(n)),
            G::Block(_) => unreachable!("blocks are written by `lines`"),
            // A `one of` inside parentheses would take a following literal.
            G::Group(steps) => {
                let steps = followed(steps);
                let mut written: Vec<String> = Vec::new();
                for s in &steps {
                    let text = s.write(n);
                    if text.starts_with('"') {
                        if let Some(last) = written.last_mut() {
                            if last.contains("one of") && !last.ends_with(')') {
                                *last = format!("({last})");
                            }
                        }
                    }
                    written.push(text);
                }
                format!("({})", written.join(", "))
            }
            G::Capture(x) => {
                let name = n.next();
                format!("capture {name}: {}", x.write(n))
            }
            G::After(neg, x) => format!("{}after {}", not(*neg), x.write(n)),
            G::Before(neg, x) => format!("{}before {}", not(*neg), x.write(n)),
            G::LineBreak => "line break".into(),
            G::RestOfLine => "rest of line".into(),
            G::RestOfText => "rest of text".into(),
            G::StartOfLine => "start of line".into(),
            G::EndOfText => "end of text".into(),
            G::UpTo(stop) => format!("text up to {}", quoted(stop)),
            // Bare, the suffix would bind to an enclosing count.
            G::WholeWord(x) => format!("({} as a whole word)", x.write(n)),
        }
    }

    fn build(&self, ir: &mut Ir, n: &mut Numbers) -> NodeId {
        let line = LineFamily::Safex;
        match self {
            G::Text(t) => ir.literal(t),
            G::FoldedText(t) => {
                let parts: Vec<NodeId> = match *t {
                    "a" => vec![ir.set(&[('A', 'A'), ('a', 'a')])],
                    "-" => vec![ir.literal("-")],
                    _ => {
                        let a = ir.set(&[('A', 'A'), ('a', 'a')]);
                        let b = ir.set(&[('B', 'B'), ('b', 'b')]);
                        let one = ir.literal("1");
                        vec![a, b, one]
                    }
                };
                if parts.len() == 1 {
                    parts[0]
                } else {
                    ir.seq(&parts)
                }
            }
            G::Digit => ir.set(&[('0', '9')]),
            G::Letter => ir.set(&[('A', 'Z'), ('a', 'z')]),
            G::Mixed => ir.set(&[('0', '0'), ('2', '9'), ('A', 'Z'), ('b', 'z')]),
            G::Range => ir.set(&[('a', 'c')]),
            G::OneOf => ir.set(&[(' ', ' '), ('-', '-')]),
            G::Optional(x) => {
                let x = x.build(ir, n);
                ir.repeat(x, 0, Some(1))
            }
            G::Exactly(k, x) => {
                let x = x.build(ir, n);
                ir.repeat(x, *k, Some(*k))
            }
            G::Between(a, b, x) => {
                let x = x.build(ir, n);
                ir.repeat(x, *a, Some(*b))
            }
            G::Any(x) => {
                let x = x.build(ir, n);
                ir.repeat(x, 0, None)
            }
            G::Digits => {
                let d = ir.set(&[('0', '9')]);
                ir.repeat(d, 1, None)
            }
            G::Separated(x) => {
                // item (separator item)*
                let group = |ir: &mut Ir, n: &mut Numbers| {
                    let inner = x.build(ir, n);
                    ir.seq(&[inner])
                };
                let head = group(ir, n);
                let comma = ir.literal(",");
                let again = group(ir, n);
                let pair = ir.seq(&[comma, again]);
                let tail = ir.repeat(pair, 0, None);
                ir.seq(&[head, tail])
            }
            G::Inline(a, b) => {
                let a = a.build(ir, n);
                let b = b.build(ir, n);
                let either = ir.choice(&[a, b]);
                ir.seq(&[either])
            }
            G::Block(branches) => {
                let branches: Vec<NodeId> = branches.iter().map(|b| sequence(b, ir, n)).collect();
                ir.choice(&branches)
            }
            G::Group(steps) => sequence(steps, ir, n),
            G::Capture(x) => {
                let name = n.next();
                let x = x.build(ir, n);
                ir.capture(&name, x)
            }
            G::After(neg, x) => {
                let x = x.build(ir, n);
                ir.context(true, *neg, x)
            }
            G::Before(neg, x) => {
                let x = x.build(ir, n);
                ir.context(false, *neg, x)
            }
            G::LineBreak => {
                let before = ir.position(PositionKind::EndOfLine(line));
                let crlf = ir.literal("\r\n");
                let lf = ir.literal("\n");
                let cr = ir.literal("\r");
                let either = ir.choice(&[crlf, lf, cr]);
                let after = ir.position(PositionKind::StartOfLine(line));
                ir.seq(&[before, either, after])
            }
            G::RestOfLine => {
                let any = ir.set(&[
                    ('\0', '\u{9}'),
                    ('\u{b}', '\u{c}'),
                    ('\u{e}', '\u{d7ff}'),
                    ('\u{e000}', '\u{10ffff}'),
                ]);
                let all = ir.repeat(any, 0, None);
                let end = ir.position(PositionKind::EndOfLine(line));
                ir.seq(&[all, end])
            }
            G::RestOfText => {
                let any = ir.set(&[('\0', '\u{d7ff}'), ('\u{e000}', '\u{10ffff}')]);
                let all = ir.repeat(any, 0, None);
                let end = ir.position(PositionKind::EndOfText);
                ir.seq(&[all, end])
            }
            G::StartOfLine => ir.position(PositionKind::StartOfLine(line)),
            G::EndOfText => ir.position(PositionKind::EndOfText),
            G::UpTo(stop) => ir.scan_up_to(&[stop], false),
            G::WholeWord(x) => {
                let word = [('0', '9'), ('A', 'Z'), ('_', '_'), ('a', 'z')];
                let left = ir.set(&word);
                let before = ir.context(true, true, left);
                let item = x.build(ir, n);
                let right = ir.set(&word);
                let after = ir.context(false, true, right);
                ir.seq(&[before, item, after])
            }
        }
    }
}

fn not(negated: bool) -> &'static str {
    if negated {
        "not "
    } else {
        ""
    }
}

fn sequence(steps: &[G], ir: &mut Ir, n: &mut Numbers) -> NodeId {
    let children: Vec<NodeId> = followed(steps).iter().map(|s| s.build(ir, n)).collect();
    ir.seq(&children)
}

fn lines(steps: &[G], depth: usize, n: &mut Numbers, out: &mut String) {
    let pad = "    ".repeat(depth);
    for s in followed(steps) {
        if let G::Block(branches) = &s {
            for (i, b) in branches.iter().enumerate() {
                out.push_str(&format!("{pad}{}:\n", if i == 0 { "either" } else { "or" }));
                lines(b, depth + 1, n, out);
            }
        } else {
            out.push_str(&format!("{pad}{}\n", s.write(n)));
        }
    }
}

/// The SafeX source of a case.
pub fn source(scope: ScopeG, steps: &[G]) -> String {
    let scope = match scope {
        ScopeG::Whole => "whole text",
        ScopeG::Start => "at the start of the text",
        ScopeG::Anywhere => "anywhere in the text",
        ScopeG::Line => "each line",
    };
    let mut out = format!("pattern p:\n    {scope}\n");
    lines(steps, 1, &mut Numbers(0), &mut out);
    out
}

/// The hand-built IR of the same case.
pub fn ir(scope: ScopeG, steps: &[G]) -> Pattern {
    let mut ir = Ir::new();
    let root = sequence(steps, &mut ir, &mut Numbers(0));
    let extent = match scope {
        ScopeG::Whole => Extent::WholeText,
        ScopeG::Start => Extent::AtStart,
        ScopeG::Anywhere => Extent::Search,
        ScopeG::Line => Extent::EachLine(LineFamily::Safex),
    };
    ir.finish(root, extent)
}
