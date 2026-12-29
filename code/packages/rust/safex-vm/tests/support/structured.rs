//! # Structured inputs, derived from the tree by the tests' own code
//!
//! Random strings rarely reach deep into a pattern: to get past `"ab"` a
//! random text must first spell it. A **derivation** walks the tree and writes
//! what each node asks for, so most inputs reach every part.
//!
//! ## The circularity rule (SAFEX24)
//!
//! The engine's tests must not rely only on inputs the engine made. This file
//! shares **no code** with the crate's lowering, VM or `generate` module: it
//! reads the public IR with a recursive walk of its own (test trees are a few
//! levels deep). So a bug in lowering, or in the product generator, cannot
//! also hide the input that would show it.
//!
//! | Inputs from | Can find | Cannot find |
//! |---|---|---|
//! | random strings | crashes, shallow bugs, unexpected acceptance | bugs behind a long literal or a nested structure |
//! | this file | engine bugs (lowering, VM, checks) on deep paths, when compared with the oracle | a mistake this file and the oracle share in reading the tree |
//! | `safex_vm::generate` | bugs in a **pattern** (it does not say what was meant) | lowering bugs: it would share them |
//!
//! A derivation need not match: position tests, windows and stops can forbid
//! it, and that is useful too.

use coding_adventures_test_bootstrap::prng::SplitMix64;
use safex_vm::ir::PositionKind;
use safex_vm::{Extent, NodeKind, Pattern};
use std::collections::HashMap;

/// Longest text written, in characters. The oracle is exhaustive.
const LONGEST: usize = 12;

pub struct Structured {
    rng: SplitMix64,
}

struct Walk {
    text: String,
    captured: HashMap<Vec<String>, String>,
}

impl Structured {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: SplitMix64::new(seed ^ 0x57_AC_07),
        }
    }

    fn below(&mut self, n: u64) -> u64 {
        self.rng.bounded(n)
    }

    fn of_set(&mut self, ranges: &[(u32, u32)]) -> char {
        let (low, high) = ranges[self.below(ranges.len() as u64) as usize];
        // Prefer the letters the generators write, when the range holds them.
        for c in ['a', 'b', 'c'] {
            if (low..=high).contains(&u32::from(c)) && self.below(2) == 0 {
                return c;
            }
        }
        let span = u64::from(high - low).min(5) + 1;
        let at = if self.below(4) == 0 {
            high
        } else {
            low + self.below(span) as u32
        };
        char::from_u32(at.min(high)).unwrap_or('a')
    }

    fn walk(&mut self, pattern: &Pattern, node: usize, out: &mut Walk) {
        if out.text.chars().count() >= LONGEST {
            return;
        }
        match &pattern.nodes[node].kind {
            NodeKind::Literal { text, .. } => out.text.push_str(text),
            NodeKind::Set { ranges } => {
                let c = self.of_set(ranges);
                out.text.push(c);
            }
            NodeKind::Seq(children) => {
                for child in children {
                    self.walk(pattern, child.0, out);
                }
            }
            NodeKind::Choice(children) => {
                let pick = self.below(children.len() as u64) as usize;
                self.walk(pattern, children[pick].0, out);
            }
            NodeKind::Repeat {
                child, min, max, ..
            } => {
                let most = max.map_or(min + 3, |m| m.min(min + 3));
                let rounds = min + self.below(u64::from(most - min) + 1) as u32;
                for _ in 0..rounds.min(LONGEST as u32) {
                    self.walk(pattern, child.0, out);
                }
            }
            NodeKind::Capture { child, name, .. } => {
                let from = out.text.len();
                self.walk(pattern, child.0, out);
                let held = out.text[from..].to_owned();
                out.captured.insert(name.clone(), held);
            }
            NodeKind::Position(kind) => {
                // A line test in the middle asks for a break beside it.
                let lines = matches!(
                    kind,
                    PositionKind::StartOfLine(_) | PositionKind::EndOfLine(_)
                );
                if lines && self.below(3) == 0 {
                    out.text.push(if self.below(3) == 0 { '\r' } else { '\n' });
                }
            }
            NodeKind::ScanUpTo { stops, include } => {
                for _ in 0..self.below(3) {
                    out.text.push(['a', 'b', 'c', 'z'][self.below(4) as usize]);
                }
                let stop = &stops[self.below(stops.len() as u64) as usize];
                if *include || self.below(3) == 0 {
                    out.text.push_str(stop);
                }
            }
            NodeKind::Context { negated, child, .. } => {
                if !negated && self.below(3) == 0 {
                    self.walk(pattern, child.0, out);
                }
            }
            NodeKind::SameText { name } => {
                if let Some(held) = out.captured.get(name) {
                    let held = held.clone();
                    out.text.push_str(&held);
                }
            }
            NodeKind::Nested {
                open,
                close,
                depth,
                content,
            } => {
                let levels = 1 + self.below(u64::from((*depth).min(3)));
                for _ in 0..levels {
                    out.text.push_str(open);
                    if self.below(2) == 0 {
                        self.walk(pattern, content.0, out);
                    }
                }
                for _ in 0..levels {
                    out.text.push_str(close);
                }
            }
            // No compiled pattern holds these.
            NodeKind::Intersect(_) | NodeKind::Except { .. } | NodeKind::NotInM1(_) => {}
        }
    }

    /// One derivation of the whole pattern.
    pub fn derive(&mut self, pattern: &Pattern) -> String {
        let mut out = Walk {
            text: String::new(),
            captured: HashMap::new(),
        };
        self.walk(pattern, pattern.root.0, &mut out);
        out.text
    }

    fn noise(&mut self) -> char {
        ['a', 'b', 'c', '\n', '\r', ' '][self.below(6) as usize]
    }

    /// An input for a test of the engine: a derivation, as it is, with one
    /// edit, or with text around it (for the extents that search).
    pub fn input(&mut self, pattern: &Pattern) -> String {
        let mut text = self.derive(pattern);
        match self.below(6) {
            0 => {
                let mut chars: Vec<char> = text.chars().collect();
                let at = self.below(chars.len() as u64 + 1) as usize;
                match self.below(3) {
                    0 if at < chars.len() => {
                        chars.remove(at);
                    }
                    1 if at < chars.len() => chars[at] = self.noise(),
                    _ => chars.insert(at, self.noise()),
                }
                chars.into_iter().collect()
            }
            1 if matches!(pattern.extent, Extent::Search | Extent::EachLine(_)) => {
                for _ in 0..self.below(3) {
                    text.insert(0, self.noise());
                }
                text.push(self.noise());
                // A second one, so that iteration has work.
                text.push_str(&self.derive(pattern));
                text
            }
            _ => text,
        }
    }
}
