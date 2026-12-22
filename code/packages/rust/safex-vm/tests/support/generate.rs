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
}

impl Gen {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: SplitMix64::new(seed),
            captures: 0,
        }
    }

    fn below(&mut self, n: u64) -> u64 {
        self.rng.bounded(n)
    }

    /// `a`, `b`, `c` mostly; sometimes a line break.
    fn letter(&mut self) -> char {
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
                let ranges: &[(char, char)] = match self.below(5) {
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

    pub fn pattern(&mut self) -> Pattern {
        self.captures = 0;
        let mut ir = Ir::new();
        let root = self.node(&mut ir, DEPTH, false);
        let extent = match self.below(6) {
            0 => Extent::WholeText,
            1 => Extent::AtStart,
            2 => Extent::EachLine(LineFamily::Safex),
            _ => Extent::Search,
        };
        ir.finish(root, extent)
    }
}
