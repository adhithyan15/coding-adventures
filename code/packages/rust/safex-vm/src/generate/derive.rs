//! # Examples: derivations through the tree
//!
//! An accepted text can be written by walking the tree and deciding, at each
//! node, what to do: which branch, how many rounds, which character. Coverage
//! comes from **targets**: one decision that must be made somewhere.
//!
//! ```text
//! seq [ "#", choice [ "a", repeat{1,3} [0-9] ] ]
//!
//! target                     forced on the way               text
//! choice, branch 0           -                               #a
//! choice, branch 1           -                               #0
//! repeat, 3 rounds           choice takes branch 1           #000
//! set, high edge             choice takes branch 1           #9
//! ```
//!
//! Every other decision takes its shortest default. What the tree says is not
//! enough to guarantee a match: a window, a position test or a stop can
//! forbid a derivation. So each text is **judged by the VM**, and a target
//! whose text is refused is retried with other decisions and with the text a
//! window or a stop asks for added at either end. What still fails is listed
//! as uncovered, not hidden.
//!
//! ## What `covers` claims
//!
//! A text the VM accepts may be accepted for another reason than the walk had
//! in mind: `"a" \b "b" | "ab"` accepts `ab`, but never by its first branch.
//! So a target is credited only if the walk **made** that decision and every
//! test it passed over holds in the finished text: position tests, windows,
//! stops being the first ones, and the extent. Then the walk is a real parse.
//! An accepted text that does not pass is still an example; it just covers
//! nothing.
//!
//! The walk uses an explicit stack: a tree may be far deeper than a thread's
//! stack.

use super::alphabet::{readable, Ranges};
use super::{pick, GenerateError, Generator, Meter, Rng};
use crate::checked::CheckedPattern;
use crate::ir::{
    AmbiguityPolicy, CapturePath, Extent, MatchPolicy, Node, NodeId, NodeKind, Pattern, Policies,
    PositionKind,
};
use crate::look::Scratch;
use crate::program::{Assertion, Inst};
use std::collections::{BTreeMap, BTreeSet};

/// A decision at a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Variant {
    /// A choice takes this branch.
    Branch(usize),
    /// A repetition runs this many rounds.
    Rounds(u32),
    /// A set reads this character.
    Character(char),
    /// `text up to` finds this stop.
    Stop(usize),
    /// `nested` opens this many groups inside one another.
    Depth(u32),
}

/// A decision some example should make.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Target {
    /// The node, as an index into the pattern's arena.
    pub node: usize,
    /// What it decides.
    pub variant: Variant,
}

/// One accepted text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Example {
    /// The text.
    pub text: String,
    /// The targets whose derivation gave this text.
    pub covers: Vec<Target>,
}

/// What [`Generator::examples`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Examples {
    /// Accepted texts, shortest first, each once.
    pub examples: Vec<Example>,
    /// Targets no attempted derivation could satisfy. This is **not** a proof
    /// that no text does.
    pub uncovered: Vec<Target>,
    /// Targets and random draws were left out because `max_results` was
    /// reached.
    pub truncated: bool,
}

/// How often a refused target is derived again with other decisions.
const RETRIES: usize = 6;

/// The most ranges of one set whose edges are targets.
const EDGE_RANGES: usize = 16;

/// The longest run of rounds aimed at.
const ROUNDS_AIMED: u32 = 64;

/// What the walk needs to know about the tree, computed once.
pub(super) struct Shape {
    /// For each node: its parent, and which child it is.
    parent: Vec<Option<(usize, usize)>>,
    /// For each node: about how few characters it reads.
    least: Vec<u64>,
    /// Is the node part of a window, or never run (`{0,0}`)?
    unread: Vec<bool>,
}

impl Shape {
    pub(super) fn new(pattern: &Pattern) -> Self {
        let count = pattern.nodes.len();
        let mut parent = vec![None; count];
        let mut least = vec![0_u64; count];
        let mut captures: BTreeMap<&CapturePath, u64> = BTreeMap::new();
        for (index, node) in pattern.nodes.iter().enumerate() {
            for (position, child) in crate::validate::children(&node.kind).iter().enumerate() {
                parent[child.0] = Some((index, position));
            }
            let of = |c: usize| least[c];
            least[index] = match &node.kind {
                NodeKind::Literal { text, .. } => text.chars().count() as u64,
                NodeKind::Set { .. } => 1,
                NodeKind::Seq(c) => c.iter().fold(0, |sum, c| sum.saturating_add(of(c.0))),
                NodeKind::Choice(c) => c.iter().map(|c| of(c.0)).min().unwrap_or(0),
                NodeKind::Repeat { child, min, .. } => of(child.0).saturating_mul(u64::from(*min)),
                NodeKind::Capture { child, name, .. } => {
                    captures.insert(name, of(child.0));
                    of(child.0)
                }
                NodeKind::ScanUpTo { stops, include } if *include => stops
                    .iter()
                    .map(|s| s.chars().count() as u64)
                    .min()
                    .unwrap_or(0),
                NodeKind::SameText { name } => captures.get(name).copied().unwrap_or(0),
                NodeKind::Nested { .. } => 2,
                NodeKind::Except { child, .. } => of(child.0),
                _ => 0,
            };
        }
        let mut unread = vec![false; count];
        for index in (0..count).rev() {
            let kind = &pattern.nodes[index].kind;
            let hides = unread[index]
                || matches!(
                    kind,
                    NodeKind::Context { .. } | NodeKind::Repeat { max: Some(0), .. }
                );
            if hides {
                for child in crate::validate::children(kind).iter() {
                    unread[child.0] = true;
                }
            }
            if let NodeKind::Except { excluded, .. } = kind {
                unread[excluded.0] = true;
            }
        }
        Self {
            parent,
            least,
            unread,
        }
    }

    /// The decisions that lead the walk to `target`, and the target's own.
    fn plan(
        &self,
        pattern: &Pattern,
        target: Option<Target>,
        meter: &mut Meter,
    ) -> Result<BTreeMap<usize, Variant>, GenerateError> {
        let mut plan = BTreeMap::new();
        let Some(target) = target else {
            return Ok(plan);
        };
        plan.insert(target.node, target.variant);
        let mut at = target.node;
        while let Some((up, index)) = self.parent[at] {
            meter.work(1)?;
            match pattern.nodes[up].kind {
                NodeKind::Choice(_) => {
                    plan.insert(up, Variant::Branch(index));
                }
                NodeKind::Repeat { min, .. } => {
                    plan.insert(up, Variant::Rounds(min.max(1)));
                }
                _ => {}
            }
            at = up;
        }
        Ok(plan)
    }
}

/// Every decision worth forcing, in arena order.
fn targets(
    pattern: &Pattern,
    shape: &Shape,
    meter: &mut Meter,
) -> Result<Vec<Target>, GenerateError> {
    let mut out = Vec::new();
    let most = meter.limits().max_candidates;
    for (node, item) in pattern.nodes.iter().enumerate() {
        meter.work(1)?;
        if shape.unread[node] {
            continue;
        }
        let mut variants = Vec::new();
        match &item.kind {
            NodeKind::Choice(c) => variants.extend((0..c.len()).map(Variant::Branch)),
            NodeKind::Repeat { min, max, .. } => {
                let mut rounds = vec![*min, min.saturating_add(1)];
                match max {
                    Some(max) if *max <= min.saturating_add(ROUNDS_AIMED) => rounds.push(*max),
                    Some(_) => {}
                    None => rounds.push(min.saturating_add(2)),
                }
                rounds.retain(|&r| max.is_none_or(|max| r <= max));
                rounds.sort_unstable();
                rounds.dedup();
                variants.extend(rounds.into_iter().map(Variant::Rounds));
            }
            NodeKind::Set { ranges } => {
                for &(low, high) in ranges.iter().take(EDGE_RANGES) {
                    let edges = [low, high].into_iter().filter_map(char::from_u32);
                    variants.extend(edges.map(Variant::Character));
                }
                variants.sort_unstable();
                variants.dedup();
            }
            NodeKind::ScanUpTo { stops, .. } => {
                variants.extend((0..stops.len()).map(Variant::Stop))
            }
            NodeKind::Nested { depth, .. } => {
                let mut depths = vec![1, 2.min(*depth), *depth];
                depths.dedup();
                variants.extend(depths.into_iter().map(Variant::Depth));
            }
            _ => {}
        }
        if out.len() + variants.len() > most {
            return Err(Meter::exceeded(
                super::GenerateResource::Candidates,
                most as u64,
            ));
        }
        out.extend(variants.into_iter().map(|variant| Target { node, variant }));
    }
    Ok(out)
}

/// A test the walk passed over, at a byte offset of what it wrote.
enum Owed {
    Position(usize, Assertion),
    /// The window of this node.
    Window(usize, usize),
    /// The text from the first offset to the second is not one that the
    /// `except` of this node excludes.
    Listed(usize, usize, usize),
    /// The first stop of the node at or after `from` is stop `which`, at `at`.
    Stop {
        node: usize,
        from: usize,
        at: usize,
        which: usize,
    },
}

/// What one walk of the tree wrote.
pub(super) struct Walk {
    pub text: String,
    /// The decision aimed at was made.
    hit: bool,
    owed: Vec<Owed>,
}

enum Task {
    Node(usize),
    /// Record the text written since `from` under the capture node's name.
    Close(usize, usize),
    /// The same for an `except`: its child was written from `from`.
    CloseExcept(usize, usize),
    Write(char),
    /// Write the planned character of a `nested` content node.
    Content(usize),
}

/// One walk of the tree from `from`.
///
/// Returns `None` when the text would pass `cap` bytes. Decisions in `plan`
/// are obeyed; the rest come from `rng`, or take the shortest default.
pub(super) fn write(
    pattern: &Pattern,
    shape: &Shape,
    from: usize,
    (plan, aim): (&BTreeMap<usize, Variant>, Option<Target>),
    mut rng: Option<&mut dyn Rng>,
    cap: usize,
    meter: &mut Meter,
) -> Result<Option<Walk>, GenerateError> {
    let mut out = String::new();
    let mut stack = vec![Task::Node(from)];
    let mut captured: BTreeMap<&CapturePath, (usize, usize)> = BTreeMap::new();
    let draw = |rng: &mut Option<&mut dyn Rng>, n: u64| match rng {
        Some(rng) => pick(&mut **rng, n),
        None => 0,
    };
    let random = rng.is_some();
    let (mut hit, mut owed) = (false, Vec::new());
    let mut made = |node: usize, variant: Variant| {
        hit |= aim == Some(Target { node, variant });
    };
    while let Some(task) = stack.pop() {
        meter.work(1)?;
        if out.len() > cap {
            return Ok(None);
        }
        let node = match task {
            Task::Write(c) => {
                out.push(c);
                continue;
            }
            Task::Close(node, start) => {
                if let NodeKind::Capture { name, .. } = &pattern.nodes[node].kind {
                    captured.insert(name, (start, out.len()));
                }
                continue;
            }
            Task::CloseExcept(node, start) => {
                owed.push(Owed::Listed(start, out.len(), node));
                continue;
            }
            Task::Content(node) => {
                if let Some(&Variant::Character(c)) = plan.get(&node) {
                    out.push(c);
                    made(node, Variant::Character(c));
                }
                continue;
            }
            Task::Node(node) => node,
        };
        let decided = plan.get(&node).copied();
        match &pattern.nodes[node].kind {
            NodeKind::Literal { text, .. } => {
                meter.work(text.len() as u64)?;
                out.push_str(text);
            }
            NodeKind::Set { ranges } => {
                meter.work(ranges.len() as u64)?;
                let c = match decided {
                    Some(Variant::Character(c)) => Some(c),
                    _ if random => Some(draw_from(ranges, &mut rng)),
                    _ => readable(ranges),
                };
                if let Some(c) = c {
                    made(node, Variant::Character(c));
                }
                out.extend(c);
            }
            NodeKind::Seq(children) => {
                meter.work(children.len() as u64)?;
                stack.extend(children.iter().rev().map(|c| Task::Node(c.0)));
            }
            NodeKind::Choice(children) => {
                let branch = match decided {
                    Some(Variant::Branch(i)) => i,
                    _ if random => draw(&mut rng, children.len() as u64) as usize,
                    _ => {
                        meter.work(children.len() as u64)?;
                        (0..children.len())
                            .min_by_key(|&i| shape.least[children[i].0])
                            .unwrap_or(0)
                    }
                };
                if let Some(child) = children.get(branch) {
                    made(node, Variant::Branch(branch));
                    stack.push(Task::Node(child.0));
                }
            }
            NodeKind::Repeat {
                child, min, max, ..
            } => {
                let rounds = match decided {
                    Some(Variant::Rounds(r)) => r,
                    _ => {
                        let most = max.unwrap_or(u32::MAX).min(min.saturating_add(3));
                        let extra = draw(&mut rng, u64::from(most - *min) + 1);
                        min.saturating_add(extra as u32)
                    }
                };
                let rounds = rounds.max(*min).min(max.unwrap_or(u32::MAX));
                made(node, Variant::Rounds(rounds));
                // A repetition of nothing writes nothing, however often.
                meter.work(u64::from(rounds))?;
                // (The limit side may saturate: past `usize::MAX` it is no limit.)
                let pending = stack.len().checked_add(rounds as usize);
                if pending.is_none_or(|n| n > cap.saturating_add(1 << 16)) {
                    return Ok(None);
                }
                stack.extend((0..rounds).map(|_| Task::Node(child.0)));
            }
            NodeKind::Capture { child, .. } => {
                stack.push(Task::Close(node, out.len()));
                stack.push(Task::Node(child.0));
            }
            NodeKind::ScanUpTo { stops, include } => {
                meter.work(stops.len() as u64)?;
                let which = match decided {
                    Some(Variant::Stop(i)) => i,
                    _ => draw(&mut rng, stops.len() as u64) as usize,
                };
                let start = out.len();
                // Some text before the stop, now and then.
                for _ in 0..draw(&mut rng, 3) {
                    out.push(char::from(b'a' + draw(&mut rng, 26) as u8));
                }
                if let Some(stop) = stops.get(which) {
                    let (from, at) = (start, out.len());
                    owed.push(Owed::Stop {
                        node,
                        from,
                        at,
                        which,
                    });
                    made(node, Variant::Stop(which));
                    if *include {
                        out.push_str(stop);
                    }
                }
            }
            NodeKind::SameText { name } => {
                if let Some(&(start, end)) = captured.get(name) {
                    meter.work((end - start) as u64)?;
                    let length = out.len().checked_add(end - start);
                    if length.is_none_or(|n| n > cap) {
                        return Ok(None);
                    }
                    let again = out[start..end].to_owned();
                    out.push_str(&again);
                }
            }
            NodeKind::Nested {
                open,
                close,
                depth,
                content,
            } => {
                let levels = match decided {
                    Some(Variant::Depth(d)) => d,
                    _ => 1 + draw(&mut rng, u64::from((*depth).min(3))) as u32,
                };
                let levels = levels.min(*depth) as usize;
                if levels.checked_mul(2).is_none_or(|n| n > cap) {
                    return Ok(None);
                }
                meter.work(2 * levels as u64)?;
                made(node, Variant::Depth(levels as u32));
                stack.extend(close.chars().cycle().take(levels).map(Task::Write));
                if let Some(&Variant::Character(c)) = plan.get(&content.0) {
                    // A delimiter is never content, so it is not written.
                    if !open.contains(c) && !close.contains(c) {
                        stack.push(Task::Content(content.0));
                    }
                } else if let NodeKind::Set { ranges } = &pattern.nodes[content.0].kind {
                    // Content only now and then, and never a delimiter.
                    let c = draw_from(ranges, &mut rng);
                    if draw(&mut rng, 2) == 1 && !open.contains(c) && !close.contains(c) {
                        stack.push(Task::Write(c));
                    }
                }
                stack.extend(open.chars().cycle().take(levels).map(Task::Write));
            }
            NodeKind::Position(kind) => {
                if let Some(assertion) = assertion(kind) {
                    owed.push(Owed::Position(out.len(), assertion));
                }
            }
            NodeKind::Context { .. } => owed.push(Owed::Window(out.len(), node)),
            // What the child writes may be excluded; the VM judges it, and
            // `holds` does not credit this walk for it.
            NodeKind::Except { child, .. } => {
                stack.push(Task::CloseExcept(node, out.len()));
                stack.push(Task::Node(child.0));
            }
            // No compiled pattern holds these.
            NodeKind::Intersect(_) | NodeKind::NotInM1(_) => {}
        }
    }
    Ok((out.len() <= cap).then_some(Walk {
        text: out,
        hit,
        owed,
    }))
}

fn assertion(kind: &PositionKind) -> Option<Assertion> {
    Some(match kind {
        PositionKind::StartOfText => Assertion::StartOfText,
        PositionKind::EndOfText => Assertion::EndOfText,
        PositionKind::StartOfLine(_) => Assertion::StartOfLine,
        PositionKind::EndOfLine(_) => Assertion::EndOfLine,
        PositionKind::WordBoundary => Assertion::WordBoundary,
        PositionKind::NotWordBoundary => Assertion::NotWordBoundary,
        // Refused when the pattern was compiled.
        _ => return None,
    })
}

/// The window at `node`, compiled alone, so that the VM's own simulation can
/// answer it at any offset.
pub(super) fn window(
    pattern: &Pattern,
    node: usize,
    limits: crate::Limits,
    meter: &mut Meter,
) -> Result<Option<CheckedPattern>, GenerateError> {
    let mut wanted = BTreeSet::new();
    let mut stack = vec![node];
    while let Some(at) = stack.pop() {
        meter.work(1)?;
        if wanted.insert(at) {
            stack.extend(
                crate::validate::children(&pattern.nodes[at].kind)
                    .iter()
                    .map(|c| c.0),
            );
        }
    }
    // Children come before their parents in the arena, so the order holds.
    let index: BTreeMap<usize, usize> = wanted.iter().copied().zip(0..).collect();
    let moved = |id: &NodeId| NodeId(index[&id.0]);
    let mut nodes: Vec<Node> = Vec::new();
    let mut copied = 0_u64;
    for &at in &wanted {
        let units = payload(&pattern.nodes[at].kind);
        meter.work(units)?;
        copied = copied.saturating_add(units);
        let mut copy = pattern.nodes[at].clone();
        match &mut copy.kind {
            NodeKind::Seq(c) | NodeKind::Choice(c) | NodeKind::Intersect(c) => {
                c.iter_mut().for_each(|c| *c = moved(c))
            }
            NodeKind::Except { child, excluded } => {
                *child = moved(child);
                *excluded = moved(excluded);
            }
            NodeKind::Repeat { child, .. }
            | NodeKind::Capture { child, .. }
            | NodeKind::Context { child, .. } => *child = moved(child),
            NodeKind::Nested { content, .. } => *content = moved(content),
            _ => {}
        }
        nodes.push(copy);
    }
    // Built field by field: a clone of the whole pattern, only to replace its
    // nodes, would cost each window the size of everything.
    let alone = Pattern {
        ir_version: pattern.ir_version,
        extent: pattern.extent,
        policies: Policies {
            match_policy: MatchPolicy::LeftmostFirst,
            ambiguity: AmbiguityPolicy::Report,
            ..pattern.policies
        },
        nodes,
        root: NodeId(index[&node]),
    };
    // Compiling reads what was copied several times over.
    let cost = copied
        .checked_mul(8)
        .and_then(|read| read.checked_add(COMPILE_WORK))
        .ok_or_else(|| Meter::exceeded(super::GenerateResource::Work, meter.limits().max_work))?;
    meter.work(cost)?;
    Ok(CheckedPattern::compile(&alone, limits).ok())
}

/// The work a compile costs before it reads anything.
const COMPILE_WORK: u64 = 256;

/// The units a copy of `kind` costs: one, and one for each thing it owns.
fn payload(kind: &NodeKind) -> u64 {
    let owned = match kind {
        NodeKind::Literal { text, .. } => text.len(),
        NodeKind::Set { ranges } => ranges.len(),
        NodeKind::Seq(children) | NodeKind::Choice(children) | NodeKind::Intersect(children) => {
            children.len()
        }
        NodeKind::Capture { name, .. } | NodeKind::SameText { name } => {
            name.iter().map(String::len).sum()
        }
        NodeKind::ScanUpTo { stops, .. } => stops.iter().map(String::len).sum(),
        NodeKind::Nested { open, close, .. } => open.len() + close.len(),
        _ => 0,
    };
    1 + owned as u64
}

/// The windows compiled so far in one call.
pub(super) type Windows = BTreeMap<usize, Option<CheckedPattern>>;

impl Generator {
    /// Is the walk a parse of `text`, where it wrote from byte `offset`?
    pub(super) fn holds(
        &self,
        walk: &Walk,
        text: &str,
        offset: usize,
        windows: &mut Windows,
        meter: &mut Meter,
    ) -> Result<bool, GenerateError> {
        let end = offset + walk.text.len();
        let breaks = ['\n', '\r'];
        meter.work(1 + walk.text.len() as u64)?;
        let placed = match self.pattern.extent {
            Extent::WholeText => offset == 0 && end == text.len(),
            Extent::AtStart => offset == 0,
            // The body is exactly one line.
            Extent::EachLine(_) => {
                !walk.text.contains(breaks)
                    && (offset == 0 || text[..offset].ends_with(breaks))
                    && (end == text.len() || text[end..].starts_with(breaks))
            }
            Extent::Search => true,
        };
        if !placed {
            return Ok(false);
        }
        // Read when the first stop asks.
        let mut breaks: Option<Vec<usize>> = None;
        for owed in &walk.owed {
            meter.work(1)?;
            let holds = match *owed {
                Owed::Position(at, assertion) => crate::vm::holds(assertion, text, offset + at),
                Owed::Window(at, node) => {
                    if let std::collections::btree_map::Entry::Vacant(slot) = windows.entry(node) {
                        let limits = self.checked.limits();
                        slot.insert(window(&self.pattern, node, limits, meter)?);
                    }
                    self.window_holds(windows[&node].as_ref(), text, offset + at, meter)?
                }
                Owed::Listed(from, to, node) => {
                    let span = &text[offset + from..offset + to];
                    match &self.pattern.nodes[node].kind {
                        NodeKind::Except { excluded, .. } => {
                            // The list is gathered from the tree each time.
                            meter.work((self.pattern.nodes.len() + span.len()) as u64)?;
                            !crate::product::words(&self.pattern, excluded.0).contains(span)
                        }
                        _ => false,
                    }
                }
                Owed::Stop {
                    node,
                    from,
                    at,
                    which,
                } => {
                    if breaks.is_none() {
                        breaks = Some(match self.pattern.extent {
                            Extent::EachLine(_) => line_breaks(text, meter)?,
                            _ => Vec::new(),
                        });
                    }
                    let breaks = breaks.as_deref().unwrap_or_default();
                    let first = self.first_stop(node, text, offset + from, breaks, meter)?;
                    first == Some((offset + at, which))
                }
            };
            if !holds {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn window_holds(
        &self,
        alone: Option<&CheckedPattern>,
        text: &str,
        at: usize,
        meter: &mut Meter,
    ) -> Result<bool, GenerateError> {
        // A window that could not be compiled alone is credited with nothing.
        let Some(program) = alone.map(CheckedPattern::program) else {
            return Ok(false);
        };
        let found = program
            .insts
            .iter()
            .enumerate()
            .find_map(|(pc, i)| match i {
                Inst::Look(window) => Some((pc, *window)),
                _ => None,
            });
        let Some((pc, window)) = found else {
            return Ok(false);
        };
        meter.work(program.insts.len() as u64)?;
        let mut scratch = Scratch::new(program)?;
        scratch.test(program, &[], text, pc, window, at, |units| {
            meter.work(units)
        })
    }

    /// Where the first stop of `node` begins at or after `from`, and which.
    ///
    /// `breaks` are the positions of the line breaks in `text` under `each
    /// line`, where a stop must lie on the line it was looked for on; empty
    /// otherwise.
    pub(super) fn first_stop(
        &self,
        node: usize,
        text: &str,
        from: usize,
        breaks: &[usize],
        meter: &mut Meter,
    ) -> Result<Option<(usize, usize)>, GenerateError> {
        let NodeKind::ScanUpTo { stops, .. } = &self.pattern.nodes[node].kind else {
            return Ok(None);
        };
        let rest = &text[from..line_limit(breaks, from, text.len())];
        for (at, _) in rest.char_indices() {
            let here = &rest.as_bytes()[at..];
            for (which, stop) in stops.iter().enumerate() {
                // What the comparison reads: the bytes that agree, and the
                // one that does not. It is charged after it has run, because
                // the price is what it read; so the budget can be overrun by
                // at most one comparison, and so by one stop's length.
                let same = stop.bytes().zip(here).take_while(|&(a, &b)| a == b).count();
                meter.work(1 + same as u64)?;
                if same == stop.len() {
                    return Ok(Some((from + at, which)));
                }
            }
        }
        Ok(None)
    }
}

/// Where the line that `from` is on ends: at the first of `breaks` (sorted, as
/// [`line_breaks`] makes them) at or after `from`, or at `length`.
pub(super) fn line_limit(breaks: &[usize], from: usize, length: usize) -> usize {
    let next = breaks.partition_point(|&at| at < from);
    breaks.get(next).copied().unwrap_or(length)
}

/// Where the line breaks of `text` are. One reading of it, charged, serves
/// every stop that waits on a line.
pub(super) fn line_breaks(text: &str, meter: &mut Meter) -> Result<Vec<usize>, GenerateError> {
    meter.work(1 + text.len() as u64)?;
    #[cfg(test)]
    {
        meter.scanned += text.len() as u64;
    }
    Ok(text
        .bytes()
        .enumerate()
        .filter(|&(_, b)| matches!(b, b'\n' | b'\r'))
        .map(|(at, _)| at)
        .collect())
}

/// A character of a set: an edge half of the time, anything else otherwise.
fn draw_from(ranges: &Ranges, rng: &mut Option<&mut dyn Rng>) -> char {
    let Some(rng) = rng else {
        return readable(ranges).unwrap_or('a');
    };
    let (low, high) = ranges[pick(&mut **rng, ranges.len() as u64) as usize];
    let at = match pick(&mut **rng, 4) {
        0 => low,
        1 => high,
        // Mostly near the bottom, where the readable characters are.
        _ => low + pick(&mut **rng, u64::from(high - low).min(63) + 1) as u32,
    };
    // Only a range that crossed the surrogates could miss; none does.
    char::from_u32(at).unwrap_or('a')
}

/// Texts that a window or a stop may ask for outside what the walk writes.
fn pads(
    pattern: &Pattern,
    shape: &Shape,
    cap: usize,
    meter: &mut Meter,
) -> Result<Vec<String>, GenerateError> {
    let mut out = BTreeSet::new();
    for node in &pattern.nodes {
        meter.work(1)?;
        if out.len() >= 4 {
            break;
        }
        match &node.kind {
            NodeKind::Context {
                negated: false,
                child,
                ..
            } => {
                let plan = BTreeMap::new();
                if let Some(walk) = write(pattern, shape, child.0, (&plan, None), None, cap, meter)?
                {
                    out.insert(walk.text);
                }
            }
            NodeKind::ScanUpTo {
                stops,
                include: false,
            } => out.extend(stops.first().cloned()),
            _ => {}
        }
    }
    out.remove("");
    Ok(out.into_iter().collect())
}

/// Switches that exist so that tests can show their checks notice.
#[derive(Clone, Copy, Debug)]
pub(super) struct Rules {
    /// Ask the VM before calling a text an example.
    pub judge: bool,
    /// Aim at the last branch of each choice too.
    pub last_branch: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            judge: true,
            last_branch: true,
        }
    }
}

impl Generator {
    /// Accepted texts: for each branch, loop count, set edge, stop and depth,
    /// a text whose derivation takes it; then `random_examples` further
    /// random derivations.
    ///
    /// Every returned text is accepted by [`crate::CheckedPattern::is_match`].
    ///
    /// # Errors
    ///
    /// A budget of [`super::GenerationLimits`] or of the pattern ran out.
    pub fn examples(&self, rng: &mut dyn Rng) -> Result<Examples, GenerateError> {
        self.examples_under(rng, Rules::default())
    }

    pub(super) fn examples_under(
        &self,
        rng: &mut dyn Rng,
        rules: Rules,
    ) -> Result<Examples, GenerateError> {
        let meter = &mut Meter::new(self.budget);
        let shape = Shape::new(&self.pattern);
        let cap = self.text_cap();
        let pads = pads(&self.pattern, &shape, cap, meter)?;
        let mut aims = targets(&self.pattern, &shape, meter)?;
        if !rules.last_branch {
            aims.retain(|t| match (t.variant, &self.pattern.nodes[t.node].kind) {
                (Variant::Branch(i), NodeKind::Choice(c)) => i + 1 < c.len(),
                _ => true,
            });
        }
        let mut found: BTreeMap<(usize, String), Vec<Target>> = BTreeMap::new();
        let mut uncovered = Vec::new();
        let mut truncated = false;
        let mut windows = Windows::new();
        let aimed = std::iter::once(None).chain(aims.into_iter().map(Some));
        let random = std::iter::repeat_n(None, self.budget.random_examples);
        // The first `None` is the plain derivation; the later ones are draws.
        let all = aimed
            .map(|a| (false, a))
            .chain(random.map(|a: Option<Target>| (true, a)));
        for (drawn, aim) in all {
            if found.len() >= self.budget.max_results {
                truncated = true;
                break;
            }
            let plan = shape.plan(&self.pattern, aim, meter)?;
            // `proved`: a text whose walk made the decision and is a parse.
            // `accepted`: any text of an attempt that the VM accepted.
            let (mut proved, mut accepted) = (None, None);
            for attempt in 0..=RETRIES {
                let choose: Option<&mut dyn Rng> = if drawn || attempt > 0 {
                    Some(rng)
                } else {
                    None
                };
                let root = self.pattern.root.0;
                let Some(walk) = write(
                    &self.pattern,
                    &shape,
                    root,
                    (&plan, aim),
                    choose,
                    cap,
                    meter,
                )?
                else {
                    continue;
                };
                // The walk's text, then with each pad at one end.
                // Only those that fit: a pad may be longer than any text.
                let room = cap.saturating_sub(walk.text.len());
                let ends = pads.iter().filter(|p| p.len() <= room).flat_map(|pad| {
                    [
                        (format!("{}{pad}", walk.text), 0),
                        (format!("{pad}{}", walk.text), pad.len()),
                    ]
                });
                for (text, offset) in std::iter::once((walk.text.clone(), 0)).chain(ends) {
                    meter.work(1 + text.len() as u64)?;
                    let proves =
                        walk.hit && self.holds(&walk, &text, offset, &mut windows, meter)?;
                    if !proves && accepted.is_some() {
                        continue;
                    }
                    if rules.judge && !meter.judge(&self.checked, &text)? {
                        continue;
                    }
                    if proves {
                        proved = Some(text);
                        break;
                    }
                    accepted = Some(text);
                    // With nothing to prove, one text is all that is wanted.
                    if aim.is_none() {
                        break;
                    }
                }
                // A random draw is one try: it has no target to insist on.
                if proved.is_some() || drawn || (aim.is_none() && accepted.is_some()) {
                    break;
                }
            }
            let key = |text: String| (text.chars().count(), text);
            if let Some(text) = proved {
                found.entry(key(text)).or_default().extend(aim);
            } else {
                if let Some(text) = accepted {
                    found.entry(key(text)).or_default();
                }
                uncovered.extend(aim);
            }
        }
        Ok(Examples {
            examples: found
                .into_iter()
                .map(|((_, text), covers)| Example { text, covers })
                .collect(),
            uncovered,
            truncated,
        })
    }
}
