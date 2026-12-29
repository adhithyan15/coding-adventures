//! # Lowering: IR tree to instruction list (SAFEX21 §3.2, §5)
//!
//! An explicit task stack replaces recursion. Because the validator already
//! knows the exact lowered size of every node, each jump target is computed
//! when the jump is created; nothing is patched afterwards.
//!
//! ```text
//! choice of x, y            repeat {0, unbounded} of x     repeat {0, 2} of x
//!   Split L1 L2               L0: Split L1 L3                  Split L1 end
//!   L1: x                     L1: x                        L1: x
//!       Jmp end                   Jmp L0                       Split L2 end
//!   L2: y                     L3:                          L2: x
//!   end:                                                   end:
//! ```
//!
//! The **extent** is emitted around the body, so a scope can never be lost or
//! applied after the fact:
//!
//! | Extent | Program |
//! |---|---|
//! | whole text | `Assert start-of-text`, body, `Assert end-of-text`, `Match` |
//! | at start | `Assert start-of-text`, body, `Match` |
//! | search | body, `Match` |
//! | each line | `Assert start-of-line`, body, `Assert end-of-line`, `Match` |
//!
//! The program the VM runs also shares the literal branches of a choice in a
//! [`crate::trie`].
//!
//! For `each line` the VM additionally runs once per line, and never consumes
//! past the line's end; inside one line, those two assertions hold only at
//! its two ends.

use crate::ir::{Extent, MatchPolicy, NodeKind, Pattern, PositionKind};
use crate::program::{Assertion, Inst, Look, Program, ISA_VERSION};
use crate::scan::Stops;
use crate::trie::{order_free, partition, Sharing, Trie};
use crate::validate::{content_ranges, nested_size, single, Validated};
use std::collections::BTreeMap;

/// What the program is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Form {
    /// The VM's: `text up to` is one `Scan` instruction.
    Run,
    /// The ambiguity check's: `text up to` is written out as its automaton
    /// ([`scan_fragment`]), in instructions that the check can follow one
    /// reader at a time.
    Check,
}

/// The code of one step that was built on its own (a `text up to` for the
/// check, or an `except` block), with targets counted from its first
/// instruction and classes from its first class. Falling off the end leaves the
/// step.
pub(crate) struct Fragment {
    pub(crate) insts: Vec<Inst>,
    pub(crate) classes: Vec<Box<[(u32, u32)]>>,
}

/// Write `fragment` at the end of `insts`, its classes from `first` in the
/// program's class list.
fn relocate(insts: &mut Vec<Inst>, fragment: &Fragment, first: usize) {
    let start = insts.len();
    insts.extend(fragment.insts.iter().map(|&inst| match inst {
        Inst::Split(a, b) => Inst::Split(start + a, start + b),
        Inst::Jmp(t) => Inst::Jmp(start + t),
        Inst::Class(c) => Inst::Class(first + c),
        other => other,
    }));
}

/// The product of each `except` ([`crate::product`]), by node. `None` if one
/// came out larger than the validator priced it, which it may not.
fn blocks(pattern: &Pattern, facts: &Validated) -> Option<BTreeMap<usize, Fragment>> {
    let mut out = BTreeMap::new();
    for (index, node) in pattern.nodes.iter().enumerate() {
        if matches!(node.kind, NodeKind::Except { .. }) {
            let block = crate::product::fragment(pattern, facts, index)?;
            if block.insts.len() as u64 > *facts.size.get(index)? {
                return None;
            }
            out.insert(index, block);
        }
    }
    Some(out)
}

/// Every scalar value outside `chars`, which are sorted.
fn complement(chars: &[char]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut low = 0_u32;
    let edges = chars.iter().map(|&c| (u32::from(c), u32::from(c)));
    let mut edges: Vec<(u32, u32)> = edges.chain([(0xD800, 0xDFFF)]).collect();
    edges.sort_unstable();
    for (from, to) in edges {
        if from > low {
            out.push((low, from - 1));
        }
        low = low.max(to + 1);
    }
    if low <= 0x10_FFFF {
        out.push((low, 0x10_FFFF));
    }
    out
}

/// Add a range, joining it to the last one if they touch.
fn push_range(ranges: &mut Vec<(u32, u32)>, (low, high): (u32, u32)) {
    match ranges.last_mut() {
        Some(last) if last.1 + 1 == low => last.1 = high,
        _ => ranges.push((low, high)),
    }
}

/// `text up to`, written out. For each state `q` of the automaton in which no
/// stop has just ended:
///
/// ```text
/// S_q:  Split S_q+1, S_q+3
///       Oblige q          "a stop begins here": stop scanning
///       Jmp END
///       Split a, b        or read on, to a state where still none has ended
///    a: Class (characters leading to t)
///       Jmp S_t
///    b: ...
/// ```
///
/// Reading on never enters an accepting state: a stop that has ended began at
/// or before an earlier position, where the scan should have stopped. That,
/// and the obligation, make the exit the **first** position where a stop
/// begins, which is what the `Scan` instruction does.
fn scan_fragment(table: usize, stops: &Stops) -> Option<Fragment> {
    let states: Vec<usize> = (0..stops.ends.len())
        .filter(|&q| stops.ends[q] == (0, 0))
        .collect();
    let columns = stops.columns();
    // The characters of no stop, in column 0.
    let others = complement(&stops.alphabet);
    // For each state: the next states reading on, each with its characters.
    let groups: Vec<BTreeMap<usize, Vec<(u32, u32)>>> = states
        .iter()
        .map(|&q| {
            let mut targets: BTreeMap<usize, Vec<(u32, u32)>> = BTreeMap::new();
            let mut ranges: Vec<(usize, (u32, u32))> = Vec::new();
            let other = stops.table[q * columns] as usize;
            ranges.extend(others.iter().map(|&r| (other, r)));
            for (i, &c) in stops.alphabet.iter().enumerate() {
                let to = stops.table[q * columns + i + 1] as usize;
                ranges.push((to, (c.into(), c.into())));
            }
            ranges.sort_unstable_by_key(|&(_, range)| range);
            for (to, range) in ranges {
                if stops.ends[to] == (0, 0) {
                    push_range(targets.entry(to).or_default(), range);
                }
            }
            targets
        })
        .collect();
    let mut entry = vec![0_usize; stops.ends.len()];
    let mut length = 0_usize;
    for (&q, targets) in states.iter().zip(&groups) {
        entry[q] = length;
        length = length.checked_add(3 + (3 * targets.len()).saturating_sub(1))?;
    }
    let mut out = Fragment {
        insts: Vec::new(),
        classes: Vec::new(),
    };
    out.insts.try_reserve_exact(length).ok()?;
    for (&q, targets) in states.iter().zip(groups) {
        let at = out.insts.len();
        out.insts.push(Inst::Split(at + 1, at + 3));
        out.insts.push(Inst::Oblige(table, u32::try_from(q).ok()?));
        out.insts.push(Inst::Jmp(length));
        let count = targets.len();
        for (i, (to, ranges)) in targets.into_iter().enumerate() {
            if i + 1 < count {
                let here = out.insts.len();
                out.insts.push(Inst::Split(here + 1, here + 3));
            }
            out.insts.push(Inst::Class(out.classes.len()));
            out.classes.push(ranges.into_boxed_slice());
            out.insts.push(Inst::Jmp(*entry.get(to)?));
        }
    }
    Some(out)
}

/// Which nodes can match without consuming.
///
/// It matters under `leftmost-first` only, where an unbounded repetition is
/// laid out as the `regex` crate lays it out, so that a round which matched
/// nothing leaves the loop **with the priority of the branch it took**:
///
/// ```text
/// x*  x not nullable:  L: Split(B, END)  B: x  Jmp L
/// x*  x nullable:         Split(B, END)  B: x  Split(B, END)     i.e. (x+)?
/// x{n,}, n > 0:        x ... x  L: x  Split(L, END)
/// ```
///
/// With the first layout a nullable `x` would jump back to an instruction
/// already visited at this position, die there, and hand the match to a branch
/// of **lower** priority.
fn nullable(pattern: &Pattern) -> Vec<bool> {
    let mut out: Vec<bool> = Vec::with_capacity(pattern.nodes.len());
    // Children come before parents.
    for node in &pattern.nodes {
        let empty = match &node.kind {
            NodeKind::Literal { text, .. } => text.is_empty(),
            NodeKind::Set { .. } => false,
            NodeKind::Seq(c) => c.iter().all(|c| out[c.0]),
            NodeKind::Choice(c) => c.iter().any(|c| out[c.0]),
            NodeKind::Repeat { child, min, .. } => *min == 0 || out[child.0],
            NodeKind::Capture { child, .. } => out[child.0],
            NodeKind::ScanUpTo { include, .. } => !include,
            // It holds what its capture holds; only leftmost-first asks, and
            // that refuses equality.
            NodeKind::SameText { .. } => true,
            NodeKind::Nested { .. } => false,
            // An excluded text is never empty, so the empty span stays.
            NodeKind::Except { child, .. } => out[child.0],
            // Refused by the validator, so never asked about.
            NodeKind::Intersect(_) => true,
            NodeKind::Position(_) | NodeKind::Context { .. } | NodeKind::NotInM1(_) => true,
        };
        out.push(empty);
    }
    out
}

/// Validation visited this same immutable tree. Only a Context can start
/// marking descendants in `in_windows`. Without one, the initially empty
/// set stays empty, so both passes can represent it without a vector.
fn window_map(pattern: &Pattern, facts: &Validated) -> Option<Vec<bool>> {
    facts.has_context.then(|| in_windows(pattern))
}

/// Which nodes lie inside a window.
fn in_windows(pattern: &Pattern) -> Vec<bool> {
    let mut inside = vec![false; pattern.nodes.len()];
    // Parents come after children.
    for index in (0..pattern.nodes.len()).rev() {
        let kind = &pattern.nodes[index].kind;
        let marks = inside[index] || matches!(kind, NodeKind::Context { .. });
        if marks {
            for child in crate::validate::children(kind).iter() {
                inside[child.0] = true;
            }
        }
    }
    inside
}

/// Instructions of the choice of stops that `including` adds.
fn stops_choice_size(words: &[String]) -> Option<u64> {
    let chars = words.iter().map(|w| w.chars().count() as u64).sum::<u64>();
    chars.checked_add(2 * (words.len() as u64).checked_sub(1)?)
}

/// The choice of stops after a `Scan` that includes them. At most one can
/// match where the scan stops (PRIM-004), so their order cannot matter.
fn emit_stops_choice(insts: &mut Vec<Inst>, words: &[String]) -> Option<()> {
    let size = usize::try_from(stops_choice_size(words)?).ok()?;
    let end = insts.len().checked_add(size)?;
    let (last, rest) = words.split_last()?;
    for word in rest {
        let at = insts.len();
        let after = at.checked_add(word.chars().count())?.checked_add(2)?;
        insts.push(Inst::Split(at + 1, after));
        insts.extend(word.chars().map(Inst::Char));
        insts.push(Inst::Jmp(end));
    }
    insts.extend(last.chars().map(Inst::Char));
    Some(())
}

/// The size of the copy of each node that stands for `the same text as` in
/// the check's program: the same code without its `Save`s, position tests and
/// windows. Leaving the tests out matters: equality compares text only, so
/// the copy must read everything the captured text could be.
fn copy_sizes(pattern: &Pattern, facts: &Validated) -> Vec<u64> {
    let mut out: Vec<u64> = Vec::with_capacity(pattern.nodes.len());
    // Children, and referenced captures, come before.
    for (index, node) in pattern.nodes.iter().enumerate() {
        let of = |c: usize| out.get(c).copied().unwrap_or(0);
        let size = match &node.kind {
            NodeKind::Seq(c) => c.iter().fold(0_u64, |sum, c| sum.saturating_add(of(c.0))),
            NodeKind::Choice(c) => c
                .iter()
                .fold(2 * (c.len() as u64).saturating_sub(1), |sum, c| {
                    sum.saturating_add(of(c.0))
                }),
            NodeKind::Capture { child, .. } => of(child.0),
            NodeKind::Repeat {
                child, min, max, ..
            } => {
                let (each, min) = (of(child.0), u64::from(*min));
                let extra = match max {
                    None => each.saturating_add(2),
                    Some(max) => each
                        .saturating_add(1)
                        .saturating_mul(u64::from(*max).saturating_sub(min)),
                };
                each.saturating_mul(min).saturating_add(extra)
            }
            NodeKind::SameText { .. } => of(facts.referent[index]),
            NodeKind::Position(_) | NodeKind::Context { .. } => 0,
            // Literals, sets and `nested` are what they are. A `text up to`
            // is never inside a referenced capture (it has no length bound).
            _ => facts.size[index],
        };
        out.push(size);
    }
    out
}

/// The size of each node when literal branches share a trie, and the tries.
///
/// The validator's sizes are of the unshared program. Children come before
/// parents in the arena, so one pass in order fills the table. A node under
/// `{0,0}` is never emitted and no trie is built for it, so the words that are
/// built into tries fit in the program, which the validator bounded.
///
/// In the check's form a `text up to` is larger than in the VM's, and the
/// same pass sizes it.
fn shared_sizes(
    pattern: &Pattern,
    facts: &Validated,
    sharing: Sharing,
    fragments: &[Fragment],
    blocks: &BTreeMap<usize, Fragment>,
    copies: &[u64],
    form: Form,
) -> Option<(Vec<u64>, Vec<Option<Trie>>)> {
    let count = pattern.nodes.len();
    let mut sizes = facts.size.clone();
    let mut tries: Vec<Option<Trie>> = Vec::new();
    tries.resize_with(count, || None);
    // The check's form leaves windows out altogether: it takes every one to
    // pass.
    let unwindowed = form == Form::Check && facts.has_context;
    // Leftmost-first loops have their own shape ([`Loop`]).
    let first = pattern.policies.match_policy == MatchPolicy::LeftmostFirst;
    let copying = form == Form::Check && !facts.referenced.is_empty();
    let plain = fragments.is_empty() && blocks.is_empty();
    if sharing == Sharing::Off && plain && !unwindowed && !first && !copying {
        return Some((sizes, tries));
    }
    let windowed = window_map(pattern, facts);
    // Parents come after children, so walking backwards sees a parent first.
    let mut emitted = vec![false; count];
    *emitted.get_mut(pattern.root.0)? = true;
    for (index, node) in pattern.nodes.iter().enumerate().rev() {
        // An `except` is written from its own product, not from its
        // children, so no trie is built below one.
        let dropped = matches!(
            node.kind,
            NodeKind::Repeat { max: Some(0), .. } | NodeKind::Except { .. }
        );
        if emitted[index] && !dropped {
            for child in crate::validate::children(&node.kind).iter() {
                emitted[child.0] = true;
            }
        }
    }
    for (index, node) in pattern.nodes.iter().enumerate() {
        if !emitted[index] {
            continue;
        }
        // A child that was never emitted keeps the validator's size; only a
        // `{0,0}` parent has one, and it multiplies it by nothing.
        let of = |c: usize| sizes.get(c).copied();
        let size = match &node.kind {
            NodeKind::Seq(children) => children
                .iter()
                .try_fold(0_u64, |sum, c| sum.checked_add(of(c.0)?))?,
            NodeKind::Choice(children) => {
                // A reversed window cannot read a trie. Under leftmost-first
                // the branches' order is the result, so only a choice whose
                // order cannot matter is shared (`trie::order_free`).
                let shared =
                    if sharing == Sharing::Off || windowed.as_ref().is_some_and(|map| map[index]) {
                        None
                    } else {
                        #[cfg(test)]
                        let ignore_order = sharing == Sharing::IgnoreOrder;
                        #[cfg(not(test))]
                        let ignore_order = false;
                        partition(pattern, children).filter(|(words, others)| {
                            !first || ignore_order || order_free(words, others)
                        })
                    };
                let (branches, trie_size) = match shared {
                    Some((words, others)) => {
                        let trie = Trie::new(&words, sharing);
                        let size = trie.len() as u64;
                        tries[index] = Some(trie);
                        (others, Some(size))
                    }
                    None => (children.clone(), None),
                };
                let options = branches.len() as u64 + u64::from(trie_size.is_some());
                let jumps = 2 * options.checked_sub(1)?;
                branches
                    .iter()
                    .try_fold(jumps, |sum, c| sum.checked_add(of(c.0)?))?
                    .checked_add(trie_size.unwrap_or(0))?
            }
            NodeKind::Capture { .. } => {
                let child = *crate::validate::children(&node.kind).first()?;
                of(child.0)?.checked_add(2)?
            }
            NodeKind::Repeat {
                child, min, max, ..
            } => {
                let (each, min) = (of(child.0)?, u64::from(*min));
                let extra = match max {
                    // The last required copy is the loop: one more `Split`.
                    None if first && min > 0 => 1,
                    None => each.checked_add(2)?,
                    Some(max) => each
                        .checked_add(1)?
                        .checked_mul(u64::from(*max).checked_sub(min)?)?,
                };
                each.checked_mul(min)?.checked_add(extra)?
            }
            NodeKind::Context { child, .. } => match form {
                Form::Check => 0,
                Form::Run => sizes[child.0].checked_add(2)?,
            },
            NodeKind::ScanUpTo { stops, include } => {
                let scan = match fragments.get(facts.scan_index[index]) {
                    Some(fragment) => fragment.insts.len() as u64,
                    None => 1,
                };
                if *include {
                    scan.checked_add(stops_choice_size(stops)?)?
                } else {
                    scan
                }
            }
            NodeKind::Except { .. } => blocks.get(&index)?.insts.len() as u64,
            NodeKind::SameText { .. } if form == Form::Check => {
                *copies.get(*facts.referent.get(index)?)?
            }
            _ => continue,
        };
        sizes[index] = size;
    }
    Some((sizes, tries))
}

/// `nested`, written out level by level, outside in and then back:
///
/// ```text
/// open                        level 1 of D
/// L: Split B, E
/// B: Split C, G     C: class  Jmp L        (content, if there is any)
/// G:   ... level 2 ...                     (not at the innermost level)
///      Jmp L
/// E: close
/// ```
///
/// A loop, not recursion, so no depth can overflow the stack. No two of the
/// instructions a level waits at accept the same character (the delimiters
/// differ and are cut from the class), so one thread per start survives.
fn emit_nested(
    insts: &mut Vec<Inst>,
    (open, close): (char, char),
    depth: u64,
    class: Option<usize>,
) -> Option<()> {
    let has_content = class.is_some();
    // (the loop's `Split`, the level's `close`), outermost first.
    let mut open_levels: Vec<(usize, usize)> = Vec::new();
    open_levels
        .try_reserve_exact(usize::try_from(depth).ok()?)
        .ok()?;
    for level in (1..=depth).rev() {
        let start = insts.len();
        let end = start.checked_add(usize::try_from(nested_size(level, has_content)).ok()?)?;
        let last = end.checked_sub(1)?;
        let again = start.checked_add(1)?;
        open_levels.push((again, last));
        insts.push(Inst::Char(open));
        if level == 1 && !has_content {
            break;
        }
        insts.push(Inst::Split(start + 2, last));
        if let Some(class) = class {
            if level > 1 {
                insts.push(Inst::Split(start + 3, start + 5));
            }
            insts.push(Inst::Class(class));
            insts.push(Inst::Jmp(again));
        }
    }
    // Close the levels from the innermost out: each inner group is followed by
    // the jump back into the level around it.
    while let Some((_, last)) = open_levels.pop() {
        if insts.len() != last {
            return None;
        }
        insts.push(Inst::Char(close));
        if let Some(&(again, _)) = open_levels.last() {
            insts.push(Inst::Jmp(again));
        }
    }
    Some(())
}

/// What remains to be emitted.
enum Task {
    /// A node, whether it reads backward, and whether it is part of a copy
    /// standing for `the same text as` ([`copy_sizes`]).
    Node(usize, bool, bool),
    /// The trie of a choice, whose code ends at `usize`.
    Trie(usize, usize),
    /// An instruction that belongs to a node whose code ends at `usize`.
    Emit(Inst, usize, usize),
}

/// One emitted choice of two or more branches.
#[derive(Debug)]
pub(crate) struct Site {
    /// The `Choice` node.
    pub node: usize,
    /// Its first instruction (a `Split`).
    pub start: usize,
    /// The first instruction after it: where every branch leads.
    pub end: usize,
    /// The first instruction of each branch, in child order.
    pub entries: Vec<usize>,
}

/// Where instructions came from. The VM never reads this; the ambiguity check
/// uses it to talk about the program in terms of the tree.
#[derive(Debug, Default)]
pub(crate) struct Layout {
    /// For each instruction: the node that emitted it, and the first
    /// instruction after that node's code (for this copy of the node).
    pub origin: Vec<(usize, usize)>,
    /// Every copy of every choice with at least two branches.
    pub sites: Vec<Site>,
}

/// Lower a validated pattern. Returns `None` only if the validator and this
/// function disagree, which the caller reports as `SFX-INT-001`.
///
/// With [`Sharing::Trie`] the literal branches of each choice share a trie.
/// The [`Layout`] is only meaningful with [`Sharing::Off`]: the ambiguity
/// check reads that program.
pub(crate) fn lower(
    pattern: &Pattern,
    facts: &Validated,
    sharing: Sharing,
) -> Option<(Program, Layout)> {
    lower_form(pattern, facts, sharing, Form::Run, u64::MAX)
}

/// The program the ambiguity check reads, or `None` if writing out its
/// automata would pass `max_instructions` (the check then reports "not
/// analysed").
pub(crate) fn lower_for_check(
    pattern: &Pattern,
    facts: &Validated,
    max_instructions: u64,
) -> Option<(Program, Layout)> {
    lower_form(pattern, facts, Sharing::Off, Form::Check, max_instructions)
}

fn lower_form(
    pattern: &Pattern,
    facts: &Validated,
    sharing: Sharing,
    form: Form,
    max_instructions: u64,
) -> Option<(Program, Layout)> {
    let fragments = match form {
        Form::Run => Vec::new(),
        Form::Check => facts
            .scans
            .iter()
            .enumerate()
            .map(|(i, stops)| scan_fragment(i, stops))
            .collect::<Option<Vec<_>>>()?,
    };
    let copies = match form {
        Form::Check if !facts.referenced.is_empty() => copy_sizes(pattern, facts),
        _ => Vec::new(),
    };
    let blocks = blocks(pattern, facts)?;
    let (sizes, tries) = shared_sizes(pattern, facts, sharing, &fragments, &blocks, &copies, form)?;
    let windowed = window_map(pattern, facts);
    let mut looks: Vec<Look> = Vec::new();
    let first = pattern.policies.match_policy == MatchPolicy::LeftmostFirst;
    let can_be_empty = nullable(pattern);
    // Refused before any copy is written.
    if form == Form::Check && sizes.get(pattern.root.0)?.checked_add(3)? > max_instructions {
        return None;
    }
    // Fragment index -> the index of its first class.
    let mut fragment_classes: Vec<Option<usize>> = vec![None; fragments.len()];
    // The same for each block: its copies under a repetition share them.
    let mut block_classes: BTreeMap<usize, usize> = BTreeMap::new();
    let mut tables: Vec<Box<[(char, u32)]>> = Vec::new();
    let mut insts = Vec::new();
    let mut layout = Layout::default();
    let mut classes: Vec<Box<[(u32, u32)]>> = Vec::new();
    // Node index -> its class table, so repeated copies share one table.
    let mut class_of: Vec<Option<usize>> = vec![None; pattern.nodes.len()];

    let (open, close) = match pattern.extent {
        Extent::WholeText => (Some(Assertion::StartOfText), Some(Assertion::EndOfText)),
        Extent::AtStart => (Some(Assertion::StartOfText), None),
        Extent::Search => (None, None),
        Extent::EachLine(_) => (Some(Assertion::StartOfLine), Some(Assertion::EndOfLine)),
    };
    insts.extend(open.map(Inst::Assert));
    let root = pattern.root.0;
    // The two anchors and `Match` are attributed to the root.
    layout.origin.resize(insts.len(), (root, insts.len()));

    let mut stack = vec![Task::Node(pattern.root.0, false, false)];
    while let Some(task) = stack.pop() {
        // `reversed`: inside an `after` window, where code reads backward.
        let (index, reversed, copy) = match task {
            Task::Trie(node, end) => {
                let trie = tries.get(node)?.as_ref()?;
                let after = insts.len().checked_add(trie.len())?;
                trie.emit(&mut insts, &mut tables, after)?;
                layout.origin.resize(insts.len(), (node, end));
                continue;
            }
            Task::Emit(inst, node, end) => {
                insts.push(inst);
                layout.origin.push((node, end));
                continue;
            }
            Task::Node(index, reversed, copy) => (index, reversed, copy),
        };
        let start = insts.len();
        let size = |node: usize| {
            let table = if copy { &copies } else { &sizes };
            usize::try_from(*table.get(node)?).ok()
        };
        // Tasks in emission order; pushed reversed.
        let mut next = Vec::new();
        match &pattern.nodes.get(index)?.kind {
            NodeKind::Literal { text, .. } if reversed => {
                insts.extend(text.chars().rev().map(Inst::Char));
            }
            NodeKind::Literal { text, .. } => insts.extend(text.chars().map(Inst::Char)),
            NodeKind::Set { ranges } => {
                let class = *class_of[index].get_or_insert_with(|| {
                    classes.push(ranges.clone().into_boxed_slice());
                    classes.len() - 1
                });
                insts.push(Inst::Class(class));
            }
            NodeKind::Seq(children) => {
                next.extend(children.iter().map(|c| Task::Node(c.0, reversed, copy)));
                if reversed {
                    next.reverse();
                }
            }
            NodeKind::Choice(children) => {
                let end = start.checked_add(size(index)?)?;
                // A branch is a child, or (`None`) the trie of the literals.
                let branches: Vec<Option<usize>> =
                    match (&tries[index], partition(pattern, children)) {
                        (Some(_), Some((_, others))) => std::iter::once(None)
                            .chain(others.into_iter().map(|c| Some(c.0)))
                            .collect(),
                        _ => children.iter().map(|c| Some(c.0)).collect(),
                    };
                let mut at = start;
                let mut entries = Vec::with_capacity(branches.len());
                let (last, rest) = branches.split_last()?;
                // The trie's end is where its code falls through to: the next
                // instruction, `Jmp end` or `end` itself.
                let code = |branch: &Option<usize>| match branch {
                    Some(child) => Task::Node(*child, reversed, copy),
                    None => Task::Trie(index, end),
                };
                for branch in rest {
                    let entry = at.checked_add(1)?;
                    let length = match branch {
                        Some(child) => size(*child)?,
                        None => tries[index].as_ref()?.len(),
                    };
                    // Split, the branch, then the jump over the others.
                    let after = at.checked_add(length)?.checked_add(2)?;
                    next.push(Task::Emit(Inst::Split(entry, after), index, end));
                    next.push(code(branch));
                    next.push(Task::Emit(Inst::Jmp(end), index, end));
                    entries.push(entry);
                    at = after;
                }
                next.push(code(last));
                entries.push(at);
                // The check never enters a window, so its choices are not
                // sites; both forms then number the sites alike.
                // Nor is a choice inside a copy: which branch a comparison
                // "took" is no part of any result.
                if entries.len() > 1 && !windowed.as_ref().is_some_and(|map| map[index]) && !copy {
                    layout.sites.push(Site {
                        node: index,
                        start,
                        end,
                        entries,
                    });
                }
            }
            NodeKind::Repeat {
                child, min, max, ..
            } => {
                let each = size(child.0)?;
                let end = start.checked_add(size(index)?)?;
                let mandatory = each.checked_mul(usize::try_from(*min).ok()?)?;
                let mut at = start.checked_add(mandatory)?;
                // The rounds are the caller's number, so they are listed only
                // if they write something. A child that lowers to nothing has
                // no copies: listing them would take memory no budget sees.
                // Otherwise every copy is at least an instruction of this
                // node, whose size the validator held to `max_instructions`
                // before any of this.
                if at > end {
                    return None;
                }
                let writes = each > 0;
                let rounds = if writes { *min } else { 0 };
                next.extend((0..rounds).map(|_| Task::Node(child.0, reversed, copy)));
                match max {
                    None if first && *min > 0 => {
                        let last = at.checked_sub(each)?;
                        next.push(Task::Emit(Inst::Split(last, end), index, end));
                    }
                    None => {
                        let body = at.checked_add(1)?;
                        let again = if first && can_be_empty[child.0] {
                            Inst::Split(body, end)
                        } else {
                            Inst::Jmp(at)
                        };
                        next.push(Task::Emit(Inst::Split(body, end), index, end));
                        next.push(Task::Node(child.0, reversed, copy));
                        next.push(Task::Emit(again, index, end));
                    }
                    Some(max) => {
                        for _ in *min..*max {
                            let body = at.checked_add(1)?;
                            next.push(Task::Emit(Inst::Split(body, end), index, end));
                            // As above: the `Split` is this round's code.
                            if writes {
                                next.push(Task::Node(child.0, reversed, copy));
                            }
                            at = body.checked_add(each)?;
                        }
                    }
                }
            }
            // A copy reads the text and records nothing.
            NodeKind::Capture { child, .. } if copy => {
                next.push(Task::Node(child.0, reversed, copy));
            }
            NodeKind::Capture { child, .. } => {
                let slot = facts.capture_index[index].checked_mul(2)?;
                let end = start.checked_add(size(index)?)?;
                next.push(Task::Emit(Inst::Save(slot), index, end));
                next.push(Task::Node(child.0, reversed, copy));
                next.push(Task::Emit(Inst::Save(slot.checked_add(1)?), index, end));
            }
            NodeKind::Position(_) if copy => {}
            NodeKind::Context { .. } if copy => {}
            NodeKind::SameText { .. } => {
                let capture = *facts.referent.get(index)?;
                match form {
                    Form::Check => next.push(Task::Node(capture, false, true)),
                    Form::Run => {
                        let slot = facts.capture_index.get(capture)?.checked_mul(2)?;
                        let bound = u32::try_from((*facts.max_chars.get(index)?)?).ok()?;
                        insts.push(Inst::EqualText(slot, bound));
                    }
                }
            }
            NodeKind::Nested {
                open,
                close,
                depth,
                content,
            } => {
                let kind = &pattern.nodes.get(content.0)?.kind;
                let ranges = content_ranges(kind, single(open)?, single(close)?)?;
                let has_content = !ranges.is_empty();
                let class = match (has_content, class_of[index]) {
                    (false, _) => None,
                    (true, Some(known)) => Some(known),
                    (true, None) => {
                        classes.push(ranges.into_boxed_slice());
                        class_of[index] = Some(classes.len() - 1);
                        class_of[index]
                    }
                };
                emit_nested(
                    &mut insts,
                    (single(open)?, single(close)?),
                    u64::from(*depth),
                    class,
                )?;
            }
            NodeKind::Position(kind) => insts.push(Inst::Assert(match kind {
                PositionKind::StartOfText => Assertion::StartOfText,
                PositionKind::EndOfText => Assertion::EndOfText,
                PositionKind::StartOfLine(_) => Assertion::StartOfLine,
                PositionKind::EndOfLine(_) => Assertion::EndOfLine,
                PositionKind::WordBoundary => Assertion::WordBoundary,
                PositionKind::NotWordBoundary => Assertion::NotWordBoundary,
                _ => return None,
            })),
            NodeKind::Context {
                behind,
                negated,
                child,
            } => {
                if form == Form::Run {
                    let end = start.checked_add(size(index)?)?;
                    insts.push(Inst::Look(looks.len()));
                    looks.push(Look {
                        behind: *behind,
                        negated: *negated,
                        exit: end,
                        chars: u32::try_from((*facts.max_chars.get(child.0)?)?).ok()?,
                        // Priced once its code exists.
                        cost: 0,
                    });
                    next.push(Task::Node(child.0, *behind, false));
                    next.push(Task::Emit(Inst::Match, index, end));
                }
            }
            NodeKind::ScanUpTo { stops, include } => {
                let table = facts.scan_index[index];
                match fragments.get(table) {
                    None => insts.push(Inst::Scan(table)),
                    Some(fragment) => {
                        let first = *fragment_classes[table].get_or_insert_with(|| {
                            let first = classes.len();
                            classes.extend(fragment.classes.iter().cloned());
                            first
                        });
                        relocate(&mut insts, fragment, first);
                    }
                }
                if *include {
                    emit_stops_choice(&mut insts, stops)?;
                }
            }
            NodeKind::Except { .. } => {
                let block = blocks.get(&index)?;
                let first = *block_classes.entry(index).or_insert_with(|| {
                    let first = classes.len();
                    classes.extend(block.classes.iter().cloned());
                    first
                });
                relocate(&mut insts, block, first);
            }
            // The validator refuses these.
            NodeKind::Intersect(_) | NodeKind::NotInM1(_) => return None,
        }
        // Instructions pushed directly by this node (literal, set, position).
        let end = start.checked_add(size(index)?)?;
        layout.origin.resize(insts.len(), (index, end));
        stack.extend(next.into_iter().rev());
    }

    insts.extend(close.map(Inst::Assert));
    insts.push(Inst::Match);
    layout.origin.resize(insts.len(), (root, insts.len()));
    // By what was written out: a comparison under `{0,0}` is not.
    let history = insts.iter().any(|i| matches!(i, Inst::EqualText(..)));
    let mut program = Program {
        version: ISA_VERSION,
        extent: pattern.extent,
        policies: pattern.policies,
        insts,
        classes,
        tables,
        scans: facts.scans.clone(),
        looks,
        obliging: form == Form::Check,
        slot_count: facts.capture_names.len().checked_mul(2)?,
        history,
    };
    for pc in 0..program.insts.len() {
        if let Inst::Look(i) = program.insts[pc] {
            let look = *program.looks.get(i)?;
            let cost = program.look_cost(pc, look.exit, look.chars);
            // A cost past `u64` is refused (`SFX-LIM-004`) by the program
            // validator, which runs next and computes it again.
            program.looks[i].cost = cost.unwrap_or(u64::MAX);
        }
    }
    Some((program, layout))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::Ir;
    use crate::limits::Limits;
    use crate::validate::validate;

    #[test]
    fn emitted_size_matches_the_validators_prediction() {
        let mut ir = Ir::new();
        let a = ir.literal("ab");
        let b = ir.set(&[('0', '9')]);
        let c = ir.choice(&[a, b]);
        let r = ir.repeat(c, 2, Some(4));
        let s = ir.repeat(r, 1, None);
        let k = ir.capture("x", s);
        let pattern = ir.finish(k, Extent::WholeText);
        let facts = validate(&pattern, &Limits::default()).unwrap();
        let (program, layout) = lower(&pattern, &facts, Sharing::Off).unwrap();
        assert_eq!(layout.origin.len(), program.insts.len());
        assert_eq!(program.insts.len() as u64, facts.size[k.0] + 3);
        assert_eq!(program.classes.len(), 1, "copies share one class table");
        program.validate(&Limits::default()).unwrap();
    }

    /// The validator makes these sizes impossible. If it were ever wrong,
    /// lowering must give up (reported as `SFX-INT-001`), not wrap or panic.
    #[test]
    fn impossible_sizes_stop_lowering_instead_of_overflowing() {
        let mut ir = Ir::new();
        let a = ir.literal("a");
        let b = ir.literal("b");
        let choice = ir.choice(&[a, b]);
        let choice = ir.finish(choice, Extent::Search);
        let mut ir = Ir::new();
        let a = ir.literal("a");
        let repeat = ir.repeat(a, 2, Some(3));
        let repeat = ir.finish(repeat, Extent::Search);
        for pattern in [choice, repeat] {
            let mut facts = validate(&pattern, &Limits::default()).unwrap();
            facts.size[0] = usize::MAX as u64;
            assert!(
                lower(&pattern, &facts, Sharing::Off).is_none(),
                "{pattern:?}"
            );
        }
    }
}

#[cfg(test)]
mod window_map_tests;
