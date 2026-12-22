//! # An exhaustive matcher, written separately from the VM
//!
//! It shares no code with the crate's lowering or VM. Where the VM lowers the
//! tree to instructions and runs threads, the oracle reads the tree directly
//! and lists **every** way each node can match from each position. That is far
//! too slow for real use and easy to check by eye, which is the point.
//!
//! `parses(node, i)` is a list of `(end, captures)` results, in the order a
//! backtracking engine would find them (first branch first, longer repetition
//! first), with duplicates removed. From that one list:
//!
//! - leftmost-longest takes the greatest `end`;
//! - leftmost-first (deliberately wrong for SafeX, used as a negative control)
//!   takes the first entry.
//!
//! Positions here are **character** indices; results are converted to byte
//! offsets at the end.

use safex_vm::ir::{NodeId, PositionKind};
use safex_vm::{Extent, NodeKind, Pattern};
use std::collections::HashMap;
use std::rc::Rc;

/// Captures by index, in byte offsets when returned.
pub type Caps = Vec<Option<(usize, usize)>>;
type Parses = Rc<Vec<(usize, Caps)>>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Policy {
    LeftmostLongest,
    LeftmostFirst,
}

/// A winning span, and every distinct capture assignment that produces it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Winner {
    pub start: usize,
    pub end: usize,
    pub captures: Vec<Caps>,
}

fn push_new(list: &mut Vec<(usize, Caps)>, item: (usize, Caps)) {
    if !list.contains(&item) {
        list.push(item);
    }
}

/// Later captures win; within M1 a capture is set at most once per parse.
fn merge(a: &Caps, b: &Caps) -> Caps {
    a.iter().zip(b).map(|(x, y)| y.or(*x)).collect()
}

struct Oracle<'a> {
    pattern: &'a Pattern,
    chars: Vec<char>,
    /// Positions where a line starts / ends, from tokenising the breaks.
    line_starts: Vec<usize>,
    line_ends: Vec<usize>,
    capture_of: HashMap<usize, usize>,
    captures: usize,
    memo: HashMap<(usize, usize), Parses>,
}

impl<'a> Oracle<'a> {
    fn new(pattern: &'a Pattern, text: &str) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let (mut line_starts, mut line_ends) = (vec![0], Vec::new());
        let mut i = 0;
        while i < chars.len() {
            let width = match (chars[i], chars.get(i + 1)) {
                ('\r', Some('\n')) => 2,
                ('\r' | '\n', _) => 1,
                _ => {
                    i += 1;
                    continue;
                }
            };
            line_ends.push(i);
            i += width;
            line_starts.push(i);
        }
        line_ends.push(chars.len());
        let capture_of: HashMap<usize, usize> = pattern
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| matches!(n.kind, NodeKind::Capture { .. }))
            .enumerate()
            .map(|(number, (node, _))| (node, number))
            .collect();
        let captures = capture_of.len();
        Self {
            pattern,
            chars,
            line_starts,
            line_ends,
            capture_of,
            captures,
            memo: HashMap::new(),
        }
    }

    fn none(&self) -> Caps {
        vec![None; self.captures]
    }

    fn parses(&mut self, node: NodeId, at: usize) -> Parses {
        if let Some(known) = self.memo.get(&(node.0, at)) {
            return known.clone();
        }
        let pattern = self.pattern;
        let mut out = Vec::new();
        match &pattern.nodes[node.0].kind {
            NodeKind::Literal { text, .. } => {
                let want: Vec<char> = text.chars().collect();
                if self.chars[at..].starts_with(&want) {
                    out.push((at + want.len(), self.none()));
                }
            }
            NodeKind::Set { ranges } => {
                if let Some(&c) = self.chars.get(at) {
                    let c = c as u32;
                    if ranges.iter().any(|&(a, b)| a <= c && c <= b) {
                        out.push((at + 1, self.none()));
                    }
                }
            }
            NodeKind::Seq(children) => {
                out.push((at, self.none()));
                for child in children {
                    let mut grown = Vec::new();
                    for (middle, caps) in &out {
                        for (end, more) in self.parses(*child, *middle).iter() {
                            push_new(&mut grown, (*end, merge(caps, more)));
                        }
                    }
                    out = grown;
                }
            }
            NodeKind::Choice(children) => {
                for child in children {
                    for item in self.parses(*child, at).iter() {
                        push_new(&mut out, item.clone());
                    }
                }
            }
            NodeKind::Repeat {
                child, min, max, ..
            } => {
                let mut seen = HashMap::new();
                out = self
                    .repeat(*child, *min, *max, at, 0, &mut seen)
                    .as_ref()
                    .clone();
            }
            NodeKind::Capture { child, .. } => {
                let number = self.capture_of[&node.0];
                for (end, caps) in self.parses(*child, at).iter() {
                    let mut caps = caps.clone();
                    caps[number] = Some((at, *end));
                    push_new(&mut out, (*end, caps));
                }
            }
            NodeKind::Position(kind) => {
                let holds = match kind {
                    PositionKind::StartOfText => at == 0,
                    PositionKind::EndOfText => at == self.chars.len(),
                    PositionKind::StartOfLine(_) => self.line_starts.contains(&at),
                    PositionKind::EndOfLine(_) => self.line_ends.contains(&at),
                    other => panic!("oracle: unsupported position {other:?}"),
                };
                if holds {
                    out.push((at, self.none()));
                }
            }
            NodeKind::NotInM1(kind) => panic!("oracle: unsupported node {kind:?}"),
        }
        let out = Rc::new(out);
        self.memo.insert((node.0, at), out.clone());
        out
    }

    /// Ways to finish a repetition from `at`, `done` iterations having run.
    /// Past `min`, an iteration that consumes nothing never leads to another.
    fn repeat(
        &mut self,
        child: NodeId,
        min: u32,
        max: Option<u32>,
        at: usize,
        done: u32,
        seen: &mut HashMap<(usize, u32), Parses>,
    ) -> Parses {
        // Without a maximum, all counts from `min` up behave alike.
        let done = if max.is_none() { done.min(min) } else { done };
        if let Some(known) = seen.get(&(at, done)) {
            return known.clone();
        }
        let mut out = Vec::new();
        if max.is_none_or(|max| done < max) {
            for (middle, caps) in self.parses(child, at).iter() {
                if *middle == at && done >= min {
                    // One more empty iteration moves nothing, but it can set
                    // a capture (`optional (capture x: nothing)`). That is a
                    // derivation in its own right; further ones add nothing.
                    push_new(&mut out, (at, caps.clone()));
                    continue;
                }
                for (end, more) in self.repeat(child, min, max, *middle, done + 1, seen).iter() {
                    push_new(&mut out, (*end, merge(caps, more)));
                }
            }
        }
        if done >= min {
            push_new(&mut out, (at, self.none()));
        }
        let out = Rc::new(out);
        seen.insert((at, done), out.clone());
        out
    }

    /// The winner starting exactly at `start`, among parses `keep` accepts.
    fn at_start(
        &mut self,
        start: usize,
        policy: Policy,
        keep: impl Fn(usize) -> bool,
    ) -> Option<Winner> {
        let all = self.parses(self.pattern.root, start);
        let kept: Vec<&(usize, Caps)> = all.iter().filter(|(end, _)| keep(*end)).collect();
        let end = match policy {
            Policy::LeftmostLongest => kept.iter().map(|(end, _)| *end).max()?,
            Policy::LeftmostFirst => kept.first()?.0,
        };
        let captures = kept
            .iter()
            .filter(|(e, _)| *e == end)
            .map(|(_, c)| c.clone())
            .collect();
        Some(Winner {
            start,
            end,
            captures,
        })
    }

    fn search(&mut self, from: usize, policy: Policy) -> Option<Winner> {
        (from..=self.chars.len()).find_map(|s| self.at_start(s, policy, |_| true))
    }

    /// All matches in character offsets.
    fn all(&mut self, policy: Policy) -> Vec<Winner> {
        let n = self.chars.len();
        match self.pattern.extent {
            Extent::WholeText => self
                .at_start(0, policy, |end| end == n)
                .into_iter()
                .collect(),
            Extent::AtStart => self.at_start(0, policy, |_| true).into_iter().collect(),
            Extent::EachLine(_) => {
                let lines: Vec<(usize, usize)> = self
                    .line_starts
                    .iter()
                    .copied()
                    .zip(self.line_ends.iter().copied())
                    .collect();
                lines
                    .into_iter()
                    .filter_map(|(s, e)| self.at_start(s, policy, |end| end == e))
                    .collect()
            }
            Extent::Search => {
                let mut found: Vec<Winner> = Vec::new();
                let mut from = 0;
                while from <= n {
                    let Some(w) = self.search(from, policy) else {
                        break;
                    };
                    let empty = w.start == w.end;
                    from = if empty { w.end + 1 } else { w.end };
                    let adjacent = empty && found.last().is_some_and(|p| p.end == w.start);
                    if !adjacent {
                        found.push(w);
                    }
                }
                found
            }
        }
    }
}

/// Every match of `pattern` in `text`, left to right, in **byte** offsets.
/// The first one is what `find` should return.
pub fn all_matches(pattern: &Pattern, text: &str, policy: Policy) -> Vec<Winner> {
    let mut oracle = Oracle::new(pattern, text);
    let bytes: Vec<usize> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    let convert = |pair: (usize, usize)| (bytes[pair.0], bytes[pair.1]);
    oracle
        .all(policy)
        .into_iter()
        .map(|w| Winner {
            start: bytes[w.start],
            end: bytes[w.end],
            captures: w
                .captures
                .into_iter()
                .map(|caps| caps.into_iter().map(|c| c.map(convert)).collect())
                .collect(),
        })
        .collect()
}
