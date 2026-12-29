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
//!
//! For the ambiguity check, [`conflict`] also records which branch of each
//! choice matched which stretch, and asks the question by brute force: does
//! any span of this text have two results?

use safex_vm::ir::{NodeId, PositionKind};
use safex_vm::{Extent, NodeKind, Pattern};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

/// Captures by index, in byte offsets when returned.
pub type Caps = Vec<Option<(usize, usize)>>;
/// Which branch matched where: (choice node, from, to, branch). Empty unless
/// the oracle was asked to record them.
type Branches = BTreeSet<(usize, usize, usize, usize)>;
type Parse = (usize, Caps, Branches);
type Parses = Rc<Vec<Parse>>;

/// A decision a derivation can be asked to have made at one node.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Aim {
    Branch(usize),
    Rounds(u32),
    Character(char),
    Stop(usize),
    Depth(u32),
}

/// The entry of [`Branches`] that says a parse made the decision aimed at.
const MADE: (usize, usize, usize, usize) = (usize::MAX, 0, 0, 0);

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

fn push_new(list: &mut Vec<Parse>, item: Parse) {
    if !list.contains(&item) {
        list.push(item);
    }
}

/// Later captures win; within M1 a capture is set at most once per parse.
fn merge(a: &Caps, b: &Caps) -> Caps {
    a.iter().zip(b).map(|(x, y)| y.or(*x)).collect()
}

/// Where a repetition stands: the position, the rounds run, and whether the
/// spare empty round of an unbounded repeat has been taken here.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Round {
    at: usize,
    done: u32,
    spare_used: bool,
}

struct Oracle<'a> {
    pattern: &'a Pattern,
    chars: Vec<char>,
    /// Positions where a line starts / ends, from tokenising the breaks.
    line_starts: Vec<usize>,
    line_ends: Vec<usize>,
    capture_of: HashMap<usize, usize>,
    captures: usize,
    record_branches: bool,
    /// Mark the parses that make this decision at this node.
    aim: Option<(usize, Aim)>,
    /// Keyed by node, position and, only when the pattern compares captured
    /// text, what was captured on the way here.
    memo: HashMap<(usize, usize, Caps), Parses>,
    /// Capture name -> index, for `the same text as`.
    names: HashMap<Vec<String>, usize>,
    /// Does the pattern hold `the same text as`?
    compares: bool,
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
        let names = capture_of
            .iter()
            .filter_map(|(&node, &number)| match &pattern.nodes[node].kind {
                NodeKind::Capture { name, .. } => Some((name.clone(), number)),
                _ => None,
            })
            .collect();
        let compares = pattern
            .nodes
            .iter()
            .any(|n| matches!(n.kind, NodeKind::SameText { .. }));
        Self {
            names,
            compares,
            pattern,
            chars,
            line_starts,
            line_ends,
            capture_of,
            captures,
            record_branches: false,
            aim: None,
            memo: HashMap::new(),
        }
    }

    /// How far a step at `at` may look: the end of its line under `each
    /// line`, the end of the text otherwise.
    fn window_end(&self, at: usize) -> usize {
        match self.pattern.extent {
            Extent::EachLine(_) => self
                .line_ends
                .iter()
                .copied()
                .find(|&end| end >= at)
                .unwrap_or(self.chars.len()),
            _ => self.chars.len(),
        }
    }

    /// Where the line holding `at` starts, under `each line`; 0 otherwise.
    fn window_start(&self, at: usize) -> usize {
        match self.pattern.extent {
            Extent::EachLine(_) => self
                .line_starts
                .iter()
                .copied()
                .rev()
                .find(|&start| start <= at)
                .unwrap_or(0),
            _ => 0,
        }
    }

    /// SafeX's word characters, written out again.
    fn word_at(&self, i: usize) -> bool {
        self.chars
            .get(i)
            .is_some_and(|&c| matches!(c, '0'..='9' | 'A'..='Z' | '_' | 'a'..='z'))
    }

    /// The marks of a step that did (or did not) decide `made` at `node`.
    fn mark(&self, node: NodeId, made: impl Fn(Aim) -> bool) -> Branches {
        match self.aim {
            Some((at, aim)) if at == node.0 && made(aim) => Branches::from([MADE]),
            _ => Branches::new(),
        }
    }

    fn none(&self) -> Caps {
        vec![None; self.captures]
    }

    /// `nested`, read off the text with a counter: a delimiter is always a
    /// delimiter, so there is at most one way. Returns where the group that
    /// opens at `at` closes.
    fn group(
        &self,
        at: usize,
        open: char,
        close: char,
        depth: u32,
        content: NodeId,
    ) -> Option<usize> {
        if self.chars.get(at) != Some(&open) {
            return None;
        }
        let allowed = |c: char| match &self.pattern.nodes[content.0].kind {
            NodeKind::Set { ranges } => ranges.iter().any(|&(a, b)| a <= c as u32 && c as u32 <= b),
            NodeKind::Literal { text, .. } => text.chars().eq([c]),
            other => panic!("oracle: unsupported content {other:?}"),
        };
        let mut level = 1;
        for (i, &c) in self.chars.iter().enumerate().skip(at + 1) {
            if c == open {
                level += 1;
                if level > depth {
                    return None;
                }
            } else if c == close {
                level -= 1;
                if level == 0 {
                    return Some(i + 1);
                }
            } else if !allowed(c) {
                return None;
            }
        }
        None
    }

    fn parses(&mut self, node: NodeId, at: usize) -> Parses {
        let none = self.none();
        self.parses_after(node, at, &none)
    }

    /// [`Self::parses`] having already captured `before`.
    fn parses_after(&mut self, node: NodeId, at: usize, before: &Caps) -> Parses {
        let key = if self.compares {
            before.clone()
        } else {
            Caps::new()
        };
        let key = (node.0, at, key);
        if let Some(known) = self.memo.get(&key) {
            return known.clone();
        }
        let pattern = self.pattern;
        let mut out = Vec::new();
        match &pattern.nodes[node.0].kind {
            NodeKind::Literal { text, .. } => {
                let want: Vec<char> = text.chars().collect();
                if self.chars[at..].starts_with(&want) {
                    out.push((at + want.len(), self.none(), Branches::new()));
                }
            }
            NodeKind::Set { ranges } => {
                if let Some(&c) = self.chars.get(at) {
                    let c = c as u32;
                    if ranges.iter().any(|&(a, b)| a <= c && c <= b) {
                        let found = u32::from(self.chars[at]);
                        let marks = self.mark(
                            node,
                            |aim| matches!(aim, Aim::Character(c) if u32::from(c) == found),
                        );
                        out.push((at + 1, self.none(), marks));
                    }
                }
            }
            NodeKind::Seq(children) => {
                out.push((at, self.none(), Branches::new()));
                for child in children {
                    let mut grown = Vec::new();
                    for (middle, caps, taken) in &out {
                        let so_far = merge(before, caps);
                        for (end, more, also) in self.parses_after(*child, *middle, &so_far).iter()
                        {
                            push_new(&mut grown, (*end, merge(caps, more), taken | also));
                        }
                    }
                    out = grown;
                }
            }
            NodeKind::Choice(children) => {
                for (branch, child) in children.iter().enumerate() {
                    for item in self.parses_after(*child, at, before).iter() {
                        let mut item = item.clone();
                        if self.record_branches {
                            item.2.insert((node.0, at, item.0, branch));
                        }
                        item.2
                            .extend(self.mark(node, |aim| aim == Aim::Branch(branch)));
                        push_new(&mut out, item);
                    }
                }
            }
            NodeKind::Repeat {
                child, min, max, ..
            } => {
                let mut seen = HashMap::new();
                let start = Round {
                    at,
                    done: 0,
                    spare_used: false,
                };
                out = self
                    .repeat((*child, *min, *max), start, before, &mut seen)
                    .as_ref()
                    .clone();
                // The same rounds counted out, for a derivation aimed at them.
                if let Some((target, Aim::Rounds(rounds))) = self.aim {
                    if target == node.0 && rounds >= *min && max.is_none_or(|max| rounds <= max) {
                        let mut counted = vec![(at, self.none(), Branches::from([MADE]))];
                        for _ in 0..rounds {
                            let mut grown = Vec::new();
                            for (middle, caps, taken) in &counted {
                                for (end, more, also) in
                                    self.parses_after(*child, *middle, before).iter()
                                {
                                    push_new(&mut grown, (*end, merge(caps, more), taken | also));
                                }
                            }
                            counted = grown;
                        }
                        for item in counted {
                            push_new(&mut out, item);
                        }
                    }
                }
            }
            NodeKind::Capture { child, .. } => {
                let number = self.capture_of[&node.0];
                for (end, caps, taken) in self.parses_after(*child, at, before).iter() {
                    let mut caps = caps.clone();
                    caps[number] = Some((at, *end));
                    push_new(&mut out, (*end, caps, taken.clone()));
                }
            }
            NodeKind::Position(kind) => {
                let holds = match kind {
                    PositionKind::StartOfText => at == 0,
                    PositionKind::EndOfText => at == self.chars.len(),
                    PositionKind::StartOfLine(_) => self.line_starts.contains(&at),
                    PositionKind::EndOfLine(_) => self.line_ends.contains(&at),
                    PositionKind::WordBoundary | PositionKind::NotWordBoundary => {
                        let differ = (at > 0 && self.word_at(at - 1)) != self.word_at(at);
                        differ == (*kind == PositionKind::WordBoundary)
                    }
                    other => panic!("oracle: unsupported position {other:?}"),
                };
                if holds {
                    out.push((at, self.none(), Branches::new()));
                }
            }
            // The definition read literally: the first position, from here,
            // at which a stop begins. Under `each line`, within the line.
            NodeKind::ScanUpTo { stops, include } => {
                let limit = self.window_end(at);
                let first = (at..=limit).find_map(|j| {
                    stops.iter().enumerate().find_map(|(which, stop)| {
                        let want: Vec<char> = stop.chars().collect();
                        self.chars[j..limit]
                            .starts_with(&want)
                            .then_some((j, want.len(), which))
                    })
                });
                if let Some((j, length, which)) = first {
                    let end = if *include { j + length } else { j };
                    let marks = self.mark(node, |aim| aim == Aim::Stop(which));
                    out.push((end, self.none(), marks));
                }
            }
            // Does some text ending here, or starting here, match the child?
            NodeKind::Context {
                behind,
                negated,
                child,
            } => {
                let found = if *behind {
                    (self.window_start(at)..=at)
                        .any(|from| self.parses(*child, from).iter().any(|p| p.0 == at))
                } else {
                    let limit = self.window_end(at);
                    self.parses(*child, at).iter().any(|p| p.0 <= limit)
                };
                if found != *negated {
                    out.push((at, self.none(), Branches::new()));
                }
            }
            // Exactly the captured characters, again.
            NodeKind::SameText { name } => {
                let number = self.names[name];
                if let Some((from, to)) = before[number] {
                    if self.chars[at..].starts_with(&self.chars[from..to]) {
                        out.push((at + (to - from), self.none(), Branches::new()));
                    }
                }
            }
            NodeKind::Nested {
                open,
                close,
                depth,
                content,
            } => {
                let one = |s: &str| s.chars().next().expect("a delimiter");
                if let Some(end) = self.group(at, one(open), one(close), *depth, *content) {
                    let inside = &self.chars[at + 1..end - 1];
                    let (open, close) = (one(open), one(close));
                    let mut level = 1_u32;
                    let deepest = inside.iter().fold(1, |deepest, &c| {
                        if c == open {
                            level += 1;
                        } else if c == close {
                            level -= 1;
                        }
                        deepest.max(level)
                    });
                    let mut marks = self.mark(node, |aim| aim == Aim::Depth(deepest));
                    marks.extend(self.mark(*content, |aim| {
                        matches!(aim, Aim::Character(c)
                            if c != open && c != close && inside.contains(&c))
                    }));
                    out.push((end, self.none(), marks));
                }
            }
            NodeKind::Intersect(_) | NodeKind::Except { .. } => {
                panic!("oracle: unsupported node")
            }
            NodeKind::NotInM1(kind) => panic!("oracle: unsupported node {kind:?}"),
        }
        let out = Rc::new(out);
        self.memo.insert(key, out.clone());
        out
    }

    /// Ways to finish a repetition from a given round.
    ///
    /// Every round is a step of the derivation and may match empty
    /// (SAFEX20 §6.1), so empty rounds are listed like any other: two
    /// readings that take different branches inside an empty round are two
    /// readings.
    ///
    /// - With a maximum, rounds are listed up to that maximum.
    /// - Without one there is no last round. Past `min`, at most **one extra
    ///   empty round at each position** is listed: that is enough to expose a
    ///   difference between branches, and further ones add no new result.
    fn repeat(
        &mut self,
        (child, min, max): (NodeId, u32, Option<u32>),
        round: Round,
        // What was captured before the repetition. Nothing captured inside a
        // round is ever compared outside it.
        before: &Caps,
        seen: &mut HashMap<Round, Parses>,
    ) -> Parses {
        // Without a maximum, all counts from `min` up behave alike.
        let mut round = round;
        if max.is_none() {
            round.done = round.done.min(min);
        }
        if let Some(known) = seen.get(&round) {
            return known.clone();
        }
        let Round {
            at,
            done,
            spare_used,
        } = round;
        let mut out = Vec::new();
        if max.is_none_or(|max| done < max) {
            for (middle, caps, taken) in self.parses_after(child, at, before).iter() {
                let spare = max.is_none() && *middle == at && done >= min;
                if spare && spare_used {
                    continue;
                }
                let next = Round {
                    at: *middle,
                    done: done + 1,
                    spare_used: spare || (*middle == at && spare_used),
                };
                let rest = self.repeat((child, min, max), next, before, seen);
                for (end, more, also) in rest.iter() {
                    push_new(&mut out, (*end, merge(caps, more), taken | also));
                }
            }
        }
        if done >= min {
            push_new(&mut out, (at, self.none(), Branches::new()));
        }
        let out = Rc::new(out);
        seen.insert(round, out.clone());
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
        let kept: Vec<&Parse> = all.iter().filter(|(end, ..)| keep(*end)).collect();
        let end = match policy {
            Policy::LeftmostLongest => kept.iter().map(|(end, ..)| *end).max()?,
            Policy::LeftmostFirst => kept.first()?.0,
        };
        let captures = kept
            .iter()
            .filter(|(e, ..)| *e == end)
            .map(|(_, c, _)| c.clone())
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

/// Is there a parse of some part of `text`, where the extent lets a match lie,
/// that makes the decision `aim` at `node`?
pub fn uses(pattern: &Pattern, text: &str, node: usize, aim: Aim) -> bool {
    let mut oracle = Oracle::new(pattern, text);
    oracle.aim = Some((node, aim));
    let n = oracle.chars.len();
    let starts = match pattern.extent {
        Extent::WholeText | Extent::AtStart => vec![0],
        // A match under `each line` is a whole line.
        Extent::EachLine(_) => oracle.line_starts.clone(),
        Extent::Search => (0..=n).collect(),
    };
    starts.into_iter().any(|start| {
        let limit = oracle.window_end(start);
        oracle
            .parses(pattern.root, start)
            .iter()
            .any(|(end, _, marks)| {
                marks.contains(&MADE)
                    && match pattern.extent {
                        Extent::WholeText => *end == n,
                        Extent::EachLine(_) => *end == limit,
                        _ => true,
                    }
            })
    })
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

/// Does any span of `text` that the pattern's extent allows have two results:
/// two capture assignments, or two branches of one choice over one stretch?
///
/// This is SAFEX20 §6.2 read literally, over every start and every end, with
/// the position tests judged against the whole text.
pub fn conflict(pattern: &Pattern, text: &str) -> bool {
    let mut oracle = Oracle::new(pattern, text);
    oracle.record_branches = true;
    let n = oracle.chars.len();
    let spans: Vec<(usize, Option<usize>)> = match pattern.extent {
        Extent::WholeText => vec![(0, Some(n))],
        Extent::AtStart => vec![(0, None)],
        Extent::Search => (0..=n).map(|start| (start, None)).collect(),
        Extent::EachLine(_) => oracle
            .line_starts
            .iter()
            .copied()
            .zip(oracle.line_ends.iter().map(|&end| Some(end)))
            .collect(),
    };
    for (start, only) in spans {
        let all = oracle.parses(pattern.root, start);
        for end in start..=n {
            if only.is_some_and(|only| only != end) {
                continue;
            }
            let mut captures: Option<&Caps> = None;
            let mut taken: HashMap<(usize, usize, usize), usize> = HashMap::new();
            for (_, caps, branches) in all.iter().filter(|p| p.0 == end) {
                if captures.is_some_and(|known| known != caps) {
                    return true;
                }
                captures = Some(caps);
                for &(node, from, to, branch) in branches {
                    if *taken.entry((node, from, to)).or_insert(branch) != branch {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// The capture assignments, in byte offsets, of the parses covering all of
/// `text`.
pub fn whole_parses(pattern: &Pattern, text: &str) -> Vec<Caps> {
    parses_between(pattern, text, 0, |end, n| end == n)
}

/// The capture assignments of every parse, from every start to every end.
pub fn every_parse(pattern: &Pattern, text: &str) -> Vec<Caps> {
    (0..=text.chars().count())
        .flat_map(|start| parses_between(pattern, text, start, |_, _| true))
        .collect()
}

fn parses_between(
    pattern: &Pattern,
    text: &str,
    start: usize,
    keep: impl Fn(usize, usize) -> bool,
) -> Vec<Caps> {
    let mut oracle = Oracle::new(pattern, text);
    let bytes: Vec<usize> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    let n = oracle.chars.len();
    oracle
        .parses(pattern.root, start)
        .iter()
        .filter(|p| keep(p.0, n))
        .map(|p| {
            p.1.iter()
                .map(|c| c.map(|(a, b)| (bytes[a], bytes[b])))
                .collect()
        })
        .collect()
}
