//! Random M1 patterns and inputs from a seed, using the repository's
//! SplitMix64 generator. Depth is at most 4; the alphabet is `a b c` plus the
//! two line-break characters, so matches are common.

use coding_adventures_test_bootstrap::prng::SplitMix64;
use safex_vm::ir::{LineFamily, NodeId, PositionKind};
use safex_vm::{Extent, Ir, Pattern};

/// Maximum tree depth.
const DEPTH: u32 = 4;

pub struct Gen {
    rng: SplitMix64,
    captures: usize,
    /// Restrict to `a` and `b` (and, with `breaks`, the two line breaks), so
    /// that every input up to a length can be enumerated.
    small: bool,
    breaks: bool,
}

impl Gen {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: SplitMix64::new(seed),
            captures: 0,
            small: false,
            breaks: true,
        }
    }

    /// A generator for brute-force tests: its patterns are only about the
    /// characters of [`Gen::alphabet`].
    pub fn small(seed: u64) -> Self {
        let mut g = Self::new(seed);
        g.small = true;
        g.breaks = g.below(5) == 0;
        g
    }

    /// Every character a [`Gen::small`] pattern can tell apart.
    pub fn alphabet(&self) -> &'static [char] {
        if self.breaks {
            &['a', 'b', '\n', '\r']
        } else {
            &['a', 'b']
        }
    }

    fn below(&mut self, n: u64) -> u64 {
        self.rng.bounded(n)
    }

    /// `a`, `b`, `c` mostly; sometimes a line break.
    fn letter(&mut self) -> char {
        if self.small {
            return match self.below(if self.breaks { 8 } else { 6 }) {
                0..=3 => 'a',
                4..=5 => 'b',
                6 => '\n',
                _ => '\r',
            };
        }
        match self.below(12) {
            0..=3 => 'a',
            4..=6 => 'b',
            7..=8 => 'c',
            9..=10 => '\n',
            _ => '\r',
        }
    }

    pub fn text(&mut self) -> String {
        let length = self.below(9);
        (0..length).map(|_| self.letter()).collect()
    }

    fn leaf(&mut self, ir: &mut Ir) -> NodeId {
        match self.below(12) {
            0..=4 => {
                let length = 1 + self.below(4) / 3;
                let text: String = (0..length).map(|_| self.letter()).collect();
                ir.literal(&text)
            }
            5..=8 => {
                let small = self.small;
                let ranges: &[(char, char)] = match self.below(5) {
                    1 if small => &[('b', 'b')],
                    2 if small => &[('a', 'a')],
                    3 if small && !self.breaks => &[('a', 'b')],
                    0 => &[('a', 'b')],
                    1 => &[('b', 'c')],
                    2 => &[('a', 'a'), ('c', 'c')],
                    3 => &[('\n', '\n'), ('a', 'a')],
                    _ => &[('\0', '\u{D7FF}'), ('\u{E000}', '\u{10FFFF}')],
                };
                ir.set(ranges)
            }
            9 => ir.seq(&[]),
            _ => {
                let kind = match self.below(4) {
                    0 => PositionKind::StartOfText,
                    1 => PositionKind::EndOfText,
                    2 if !self.breaks => PositionKind::StartOfText,
                    3 if !self.breaks => PositionKind::EndOfText,
                    2 => PositionKind::StartOfLine(LineFamily::Safex),
                    _ => PositionKind::EndOfLine(LineFamily::Safex),
                };
                ir.position(kind)
            }
        }
    }

    fn node(&mut self, ir: &mut Ir, depth: u32, repeated: bool) -> NodeId {
        if depth <= 1 {
            return self.leaf(ir);
        }
        match self.below(10) {
            0..=2 => self.leaf(ir),
            3..=4 => {
                let n = 2 + self.below(2);
                let c: Vec<NodeId> = (0..n).map(|_| self.node(ir, depth - 1, repeated)).collect();
                ir.seq(&c)
            }
            5..=6 => {
                let n = 2 + self.below(2);
                let c: Vec<NodeId> = (0..n).map(|_| self.node(ir, depth - 1, repeated)).collect();
                ir.choice(&c)
            }
            7..=8 => {
                let min = self.below(3) as u32;
                let max = match self.below(5) {
                    0 | 1 => None,
                    k => Some(min + (k as u32 - 2)),
                };
                let many = max.is_none_or(|m| m > 1);
                let child = self.node(ir, depth - 1, repeated || many);
                ir.repeat(child, min, max)
            }
            _ => {
                let child = self.node(ir, depth - 1, repeated);
                if repeated {
                    return child;
                }
                self.captures += 1;
                let name = format!("c{}", self.captures);
                ir.capture(&name, child)
            }
        }
    }

    /// Two or three neighbouring steps, most of them captured: the shape in
    /// which captures make a split visible. Random trees rarely build it.
    fn seams(&mut self, ir: &mut Ir) -> NodeId {
        let count = 2 + self.below(2);
        let pieces: Vec<NodeId> = (0..count)
            .map(|_| {
                let atom = self.leaf(ir);
                let min = self.below(2) as u32;
                let piece = match self.below(5) {
                    0 => atom,
                    1 => ir.repeat(atom, 0, Some(1)),
                    2 => ir.repeat(atom, min, Some(min + 2)),
                    _ => ir.repeat(atom, min, None),
                };
                if self.below(4) == 0 {
                    return piece;
                }
                self.captures += 1;
                let name = format!("c{}", self.captures);
                ir.capture(&name, piece)
            })
            .collect();
        ir.seq(&pieces)
    }

    /// A word of a list: part or all of the list's `stem`, then up to two
    /// more letters. Sharing the stem makes deep common prefixes, duplicates
    /// and words that are prefixes of other words.
    fn word(&mut self, stem: &str) -> String {
        if self.below(12) == 0 {
            return String::new();
        }
        let kept = match self.below(4) {
            0 => self.below(stem.len() as u64 + 1) as usize,
            _ => stem.len(),
        };
        let more = self.below(3);
        let mut word = stem[..kept].to_owned();
        word.extend((0..more).map(|_| self.letter()));
        word
    }

    /// The word as a node. The IR has no empty literal: an empty word is an
    /// empty sequence.
    fn spelled(ir: &mut Ir, word: &str) -> NodeId {
        if word.is_empty() {
            ir.seq(&[])
        } else {
            ir.literal(word)
        }
    }

    /// A `one of` list of two to nine branches: mostly literals, sometimes a
    /// set or another step among them. The flag says that it is **plain**:
    /// distinct non-empty words only.
    fn keywords(&mut self, ir: &mut Ir) -> (NodeId, bool) {
        let count = 2 + self.below(8);
        // At most three letters, so that brute force, which tries strings of
        // six or seven, still sees whole words and what follows them.
        // (`stem[..kept]` above is safe: every letter is ASCII.)
        let stem: String = (0..self.below(4)).map(|_| self.letter()).collect();
        // Long lists repeat words by chance; half of the lists refuse to, so
        // that unambiguous ones stay common.
        let distinct = self.below(2) == 0;
        let mut words = Vec::new();
        let mut plain = true;
        let mut branches = Vec::new();
        for _ in 0..count {
            let branch = match self.below(12) {
                0 => {
                    plain = false;
                    self.leaf(ir)
                }
                1 => {
                    plain = false;
                    let word = self.word(&stem);
                    let head = Self::spelled(ir, &word);
                    let tail = self.leaf(ir);
                    ir.seq(&[head, tail])
                }
                _ => {
                    let word = self.word(&stem);
                    let again = word.is_empty() || words.contains(&word);
                    if again && distinct && !branches.is_empty() {
                        continue;
                    }
                    plain &= !again;
                    words.push(word.clone());
                    Self::spelled(ir, &word)
                }
            };
            branches.push(branch);
        }
        (ir.choice(&branches), plain)
    }

    /// Patterns about keyword lists, for the ambiguity check: one to three
    /// lists or steps in a row, lists sometimes captured or repeated.
    ///
    /// Only a plain list is repeated without bound: the brute-force matcher
    /// keeps every history of branch choices, and a list with two ways to
    /// match the same text has exponentially many under `*`.
    pub fn keyword_pattern(&mut self) -> Pattern {
        self.captures = 0;
        let mut ir = Ir::new();
        let count = 1 + self.below(3);
        let steps: Vec<NodeId> = (0..count)
            .map(|i| {
                if i > 0 && self.below(3) == 0 {
                    return self.leaf(&mut ir);
                }
                let (list, plain) = self.keywords(&mut ir);
                match self.below(8) {
                    0 | 1 => {
                        self.captures += 1;
                        let name = format!("c{}", self.captures);
                        ir.capture(&name, list)
                    }
                    2 => ir.repeat(list, 0, Some(1)),
                    3 if plain => ir.repeat(list, 0, None),
                    4 => ir.repeat(list, 1, Some(2)),
                    _ => list,
                }
            })
            .collect();
        let root = ir.seq(&steps);
        let extent = match self.below(6) {
            0 => Extent::WholeText,
            1 => Extent::AtStart,
            2 => Extent::EachLine(LineFamily::Safex),
            _ => Extent::Search,
        };
        ir.finish(root, extent)
    }

    pub fn pattern(&mut self) -> Pattern {
        self.captures = 0;
        let mut ir = Ir::new();
        // Half of the brute-force cases are seams; the VM's cases are not
        // affected.
        let root = if self.small && self.below(2) == 0 {
            self.seams(&mut ir)
        } else {
            self.node(&mut ir, DEPTH, false)
        };
        let extent = match self.below(6) {
            0 => Extent::WholeText,
            1 => Extent::AtStart,
            2 => Extent::EachLine(LineFamily::Safex),
            _ => Extent::Search,
        };
        ir.finish(root, extent)
    }
}
