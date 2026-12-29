//! # The IR validator (SAFEX21 §3.4, §4)
//!
//! The IR may come from any front end, so nothing about it is assumed. The
//! checks run in an order where each may rely on the ones before:
//!
//! 1. version and policies;
//! 2. node count, so later tables have a bounded size;
//! 3. **tree shape**: every child index is smaller than its parent's, every
//!    node but the root has exactly one parent, the root has none. Together
//!    these mean the arena is one tree, with no cycles and no shared
//!    subtrees (sharing would let a small IR expand exponentially);
//! 4. each node, left to right. Because children come first, facts about a
//!    subtree (its depth, its lowered size, whether it holds a capture) are
//!    already known when its parent is reached. No recursion, no stack.
//!
//! ## Sizing before building
//!
//! `x{1000}{1000}` is tiny to write and enormous to lower. For each node we
//! compute, with saturating arithmetic, exactly how many instructions it
//! lowers to (`size`) and how many lowering actions that takes (`work`):
//!
//! | Node | size |
//! |---|---|
//! | Literal of k scalars | k |
//! | Set, Position | 1 |
//! | Seq | sum of children |
//! | Choice of n | sum of children + 2(n-1) |
//! | Capture | child + 2 |
//! | Repeat {m, unbounded} | m·child + child + 2 |
//! | Repeat {m, n} | m·child + (n-m)(child + 1) |
//!
//! An `except` is the one node whose size is a **bound**, not a count: it is
//! priced as the product of [`crate::product`], before any of that is built.
//!
//! `work` is needed as well as `size`: repeating an empty sequence 10^5 times
//! emits nothing but still loops 10^5 times. Building the keyword tries of
//! [`crate::trie`] is priced on top of it, against the same budget.

use crate::error::{CompileError, DiagnosticId};
use crate::ir::{
    AmbiguityPolicy, CapturePath, CapturesInRepetition, CaseMode, Extent, LazyRepetition,
    LineFamily, MatchPolicy, NodeId, NodeKind, Pattern, PositionKind, ValueModifier, IR_VERSION,
};
use crate::limits::Limits;
use crate::program::Inst;
use crate::scan::{table_cost, StopError, Stops};
use crate::trie::construction_cost;
use std::collections::{BTreeMap, BTreeSet};

/// What validation learned, for lowering.
#[derive(Debug)]
pub(crate) struct Validated {
    /// Instructions each node lowers to.
    pub size: Vec<u64>,
    /// For a capture node, its index in `capture_names`.
    pub capture_index: Vec<usize>,
    /// Capture names, in arena order.
    pub capture_names: Vec<CapturePath>,
    /// For a `text up to` node, its index in `scans`.
    pub scan_index: Vec<usize>,
    /// The automata, in arena order.
    pub scans: Vec<Stops>,
    /// For each node, the most characters it can match; `None` for no bound.
    pub max_chars: Vec<Option<u64>>,
    /// Does the pattern have `after` or `before` windows?
    pub has_context: bool,
    /// For a `the same text as` node, the capture node it refers to.
    pub referent: Vec<usize>,
    /// The capture nodes that are referred to, each once, in arena order.
    /// Empty when the pattern has no `the same text as`.
    pub referenced: Vec<usize>,
}

/// The children of one node, read as a slice.
///
/// Every kind but one keeps its children side by side, so the slice can borrow
/// them. [`NodeKind::Except`] names its two operands, which need not be
/// adjacent in memory, so they are copied here. Either way nothing is
/// allocated: validation walks these before any budget for allocation applies.
pub(crate) enum Children<'a> {
    Borrowed(&'a [NodeId]),
    Pair([NodeId; 2]),
}

impl std::ops::Deref for Children<'_> {
    type Target = [NodeId];

    fn deref(&self) -> &[NodeId] {
        match self {
            Self::Borrowed(slice) => slice,
            Self::Pair(pair) => pair,
        }
    }
}

/// Children of a node, in order.
pub(crate) fn children(kind: &NodeKind) -> Children<'_> {
    Children::Borrowed(match kind {
        NodeKind::Seq(c) | NodeKind::Choice(c) | NodeKind::Intersect(c) => c,
        NodeKind::Repeat { child, .. } | NodeKind::Capture { child, .. } => {
            std::slice::from_ref(child)
        }
        NodeKind::Except { child, excluded } => return Children::Pair([*child, *excluded]),
        NodeKind::Literal { .. }
        | NodeKind::Set { .. }
        | NodeKind::Position(_)
        | NodeKind::ScanUpTo { .. }
        | NodeKind::SameText { .. }
        | NodeKind::NotInM1(_) => &[],
        NodeKind::Context { child, .. } => std::slice::from_ref(child),
        NodeKind::Nested { content, .. } => std::slice::from_ref(content),
    })
}

/// Child indices from the root down to `node`, by walking parent links up.
pub(crate) fn path_to(parent: &[Option<(usize, usize)>], mut node: usize) -> Vec<usize> {
    let mut path = Vec::new();
    while let Some(&Some((up, index))) = parent.get(node) {
        path.push(index);
        node = up;
    }
    path.reverse();
    path
}

/// Instructions of `nested` to `depth` ([`crate::lower`] writes them out).
/// With content, one group is `open, Split, Class, Jmp, close` (5) and each
/// further level adds `open, Split, Split, Class, Jmp, .., Jmp, close` (7);
/// without content, 2 and 4.
pub(crate) fn nested_size(depth: u64, has_content: bool) -> u64 {
    let (first, each) = if has_content { (5, 7) } else { (2, 4) };
    depth.saturating_sub(1).saturating_mul(each) + first
}

/// The one scalar of `text`, if it has exactly one.
pub(crate) fn single(text: &str) -> Option<char> {
    let mut chars = text.chars();
    chars.next().filter(|_| chars.next().is_none())
}

/// A part of a range, if anything is left of it.
type Part = Option<(u32, u32)>;

/// The parts of a range below and above `delimiter`, which is in it.
fn without((low, high): (u32, u32), delimiter: u32) -> (Part, Part) {
    let below = (low < delimiter).then(|| (low, delimiter - 1));
    let above = (delimiter < high).then(|| (delimiter + 1, high));
    (below, above)
}

/// The content of a `nested` as ranges, **without** its two delimiters: a
/// delimiter is never content. `None` if the node is not a set or a
/// one-character literal. The result may be empty.
pub(crate) fn content_ranges(
    content: &NodeKind,
    open: char,
    close: char,
) -> Option<Vec<(u32, u32)>> {
    let mut ranges = match content {
        NodeKind::Set { ranges } => ranges.clone(),
        NodeKind::Literal { text, .. } => {
            let c = u32::from(single(text)?);
            vec![(c, c)]
        }
        _ => return None,
    };
    for delimiter in [u32::from(open), u32::from(close)] {
        if let Some(at) = ranges
            .iter()
            .position(|&(low, high)| (low..=high).contains(&delimiter))
        {
            let (below, above) = without(ranges.remove(at), delimiter);
            ranges.splice(at..at, below.into_iter().chain(above));
        }
    }
    Some(ranges)
}

/// Is the capture node `capture` certainly passed, once, before the node
/// `reference` is reached? Walks up from the reference marking its ancestors,
/// then up from the capture to the first marked one.
///
/// ```text
/// Seq [ x: .., Choice [ same x, "z" ] ]     yes: x is before the choice
/// Seq [ Choice [ x: .., "z" ], same x ]     no:  not on every path
/// Choice [ x: .., same x ]                  no:  another branch
/// ```
#[allow(clippy::too_many_arguments)]
fn check_reference(
    pattern: &Pattern,
    parent: &[Option<(usize, usize)>],
    mark: &mut [(usize, usize)],
    reference: usize,
    capture: usize,
    steps: &mut u64,
    limit: u64,
) -> Result<(), DiagnosticId> {
    let mut charge = || {
        *steps = steps
            .checked_add(1)
            .filter(|&next| next <= limit)
            .ok_or(DiagnosticId::CompileLimit)?;
        Ok(())
    };
    // `mark[a] = (reference, i)`: child `i` of `a` leads to `reference`.
    let mut at = reference;
    while let Some(&Some((up, index))) = parent.get(at) {
        charge()?;
        mark[up] = (reference, index);
        at = up;
    }
    let mut at = capture;
    loop {
        charge()?;
        // The reference is a leaf, so the root is reached at worst.
        let Some((up, index)) = parent[at] else {
            return Err(DiagnosticId::BadReference);
        };
        let (marked, towards) = mark[up];
        if marked == reference {
            return match pattern.nodes[up].kind {
                NodeKind::Seq(_) if index < towards => Ok(()),
                _ => Err(DiagnosticId::BadReference),
            };
        }
        match &pattern.nodes[up].kind {
            NodeKind::Seq(_) | NodeKind::Capture { .. } => {}
            NodeKind::Choice(c) if c.len() == 1 => {}
            NodeKind::Choice(_) | NodeKind::Repeat { min: 0, .. } => {
                return Err(DiagnosticId::CaptureNotPresent)
            }
            NodeKind::Repeat { max: Some(1), .. } => {}
            NodeKind::Repeat { .. } => return Err(DiagnosticId::CaptureInRepetition),
            _ => return Err(DiagnosticId::BadReference),
        }
        at = up;
    }
}

fn valid_segment(s: &str) -> bool {
    let mut bytes = s.bytes();
    matches!(bytes.next(), Some(b'a'..=b'z'))
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Ranges must be scalar values, ordered, disjoint and not touching.
pub(crate) fn canonical_ranges(ranges: &[(u32, u32)]) -> bool {
    let mut previous: Option<u32> = None;
    !ranges.is_empty()
        && ranges.iter().all(|&(low, high)| {
            let scalar = low <= high && high <= 0x10_FFFF && !(low <= 0xDFFF && high >= 0xD800);
            // `previous <= 0x10FFFF`, so `+ 1` cannot overflow.
            let apart = previous.is_none_or(|p| low > p + 1);
            previous = Some(high);
            scalar && apart
        })
}

fn check_header(pattern: &Pattern) -> Result<(), CompileError> {
    use DiagnosticId::{InconsistentPolicies, NotSupportedInM1, UnknownVersion};
    let fail = |id, explanation| Err(CompileError::global(id, explanation));
    if pattern.ir_version != IR_VERSION {
        return fail(UnknownVersion, "unknown IR version");
    }
    let p = pattern.policies;
    // Under leftmost-first the order of the branches answers every question
    // the ambiguity check asks, so there is nothing for it to reject.
    if p.match_policy == MatchPolicy::LeftmostFirst && p.ambiguity != AmbiguityPolicy::Report {
        return fail(
            InconsistentPolicies,
            "leftmost-first needs ambiguity: report",
        );
    }
    if p.lazy_repetition != LazyRepetition::Forbid {
        return fail(NotSupportedInM1, "lazy repetition is not supported");
    }
    if p.captures_in_repetition != CapturesInRepetition::Forbid {
        return fail(NotSupportedInM1, "captures in repetition must be forbidden");
    }
    if matches!(pattern.extent, Extent::EachLine(f) if f != LineFamily::Safex) {
        return fail(NotSupportedInM1, "only the safex line family is supported");
    }
    Ok(())
}

/// The rules of [`tree_shape`], over one slot of `parent` for each node (all
/// `None` to start) and the children of each. It allocates nothing, so that
/// Kani can take it for every small arena.
fn check_tree<C: std::ops::Deref<Target = [NodeId]>>(
    parent: &mut [Option<(usize, usize)>],
    root: usize,
    children_of: impl Fn(usize) -> C,
) -> Result<(), &'static str> {
    let count = parent.len();
    for index in 0..count {
        for (position, child) in children_of(index).iter().enumerate() {
            if child.0 >= index {
                return Err("a child must come before its parent");
            }
            if parent[child.0].replace((index, position)).is_some() {
                return Err("a node is used twice");
            }
        }
    }
    if root >= count || parent[root].is_some() {
        return Err("the root is missing or has a parent");
    }
    if parent
        .iter()
        .enumerate()
        .any(|(i, p)| i != root && p.is_none())
    {
        return Err("a node is not reachable from the root");
    }
    Ok(())
}

/// Is the arena one tree? Every child comes before its parent, every node but
/// the root has exactly one parent, and the root has none, so there are no
/// cycles and no shared subtrees. Returns, for each node, its parent and its
/// position among the parent's children.
fn tree_shape(pattern: &Pattern) -> Result<Vec<Option<(usize, usize)>>, CompileError> {
    let count = pattern.nodes.len();
    let malformed = |why| CompileError::global(DiagnosticId::MalformedIr, why);

    let mut parent: Vec<Option<(usize, usize)>> = vec![None; count];
    check_tree(&mut parent, pattern.root.0, |index| {
        children(&pattern.nodes[index].kind)
    })
    .map_err(malformed)?;

    Ok(parent)
}

/// Check the whole pattern. On success the facts lowering needs are returned.
pub(crate) fn validate(pattern: &Pattern, limits: &Limits) -> Result<Validated, CompileError> {
    check_header(pattern)?;
    let count = pattern.nodes.len();
    if count > limits.max_ast_nodes {
        return Err(CompileError::global(
            DiagnosticId::ParseLimit,
            "too many IR nodes",
        ));
    }

    let parent = tree_shape(pattern)?;
    let root = pattern.root.0;

    let mut size = vec![0_u64; count];
    let mut work = vec![0_u64; count];
    let mut depth = vec![0_usize; count];
    let mut has_capture = vec![false; count];
    let mut capture_index = vec![0_usize; count];
    let mut capture_names: Vec<CapturePath> = Vec::new();
    // A BTreeSet, not a HashSet: no ambient randomness in the core.
    let mut seen_names: BTreeSet<&[String]> = BTreeSet::new();
    let mut name_bytes = 0_usize;
    let mut class_ranges = 0_usize;
    // What lowering will spend building keyword tries (`crate::trie`).
    let mut trie_steps = 0_u64;
    let mut scan_index = vec![0_usize; count];
    let mut scans: Vec<Stops> = Vec::new();
    let mut max_chars: Vec<Option<u64>> = vec![Some(0); count];
    // May this node stand inside a window?
    let mut windowable = vec![false; count];
    let mut has_context = false;
    // What has been and will be spent on the automata of `text up to`.
    let mut scan_entries = 0_u64;

    // Captures by name, among the nodes already seen.
    let mut captures_by_name: BTreeMap<&[String], usize> = BTreeMap::new();
    let mut referent = vec![0_usize; count];
    let mut referenced: BTreeSet<usize> = BTreeSet::new();
    let mut mark = vec![(usize::MAX, 0_usize); count];
    let mut reference_steps = 0_u64;

    // Is the node a list of literals, and of how many characters?
    let mut listed: Vec<Option<u64>> = vec![None; count];
    // What the blocks of the pattern cost beyond their instructions.
    let mut states = 0_u64;
    let mut block_ranges = 0_u64;
    // Every block is built, even one that `{0,0}` then writes nowhere, so
    // their prices are also summed for the whole pattern, whatever the parents
    // multiply them by.
    let mut block_instructions = 0_u64;
    let mut block_work = 0_u64;
    let mut first_block = None;

    for (index, node) in pattern.nodes.iter().enumerate() {
        let fail = |id, explanation| {
            Err(CompileError {
                id,
                path: path_to(&parent, index),
                span: Some(node.span),
                explanation,
                ambiguity: None,
            })
        };
        use DiagnosticId as Id;
        let kids = children(&node.kind);
        depth[index] = 1 + kids.iter().map(|c| depth[c.0]).max().unwrap_or(0);
        if depth[index] > limits.max_nesting_depth {
            return fail(Id::ParseLimit, "nesting is too deep");
        }
        has_capture[index] = kids.iter().any(|c| has_capture[c.0]);
        // **A size or a count past its type is over its limit**, whatever the
        // limit: saturating would leave it *equal* to a maximal one, and let
        // it through. `None` below means "does not fit".
        let sum = |table: &[u64]| {
            kids.iter()
                .try_fold(0_u64, |total, c| total.checked_add(table[c.0]))
        };
        // Children come before parents, so theirs are known. These alone
        // saturate: they are compared with `u32` limits only, which a
        // saturated count passes.
        max_chars[index] = match &node.kind {
            NodeKind::Literal { text, .. } => Some(text.chars().count() as u64),
            NodeKind::Set { .. } => Some(1),
            NodeKind::Seq(c) => c
                .iter()
                .try_fold(0_u64, |sum, c| Some(sum.saturating_add(max_chars[c.0]?))),
            NodeKind::Choice(c) => c
                .iter()
                .try_fold(0_u64, |most, c| Some(most.max(max_chars[c.0]?))),
            NodeKind::Repeat { child, max, .. } => match (max_chars[child.0], max) {
                (Some(0), _) => Some(0),
                (Some(chars), Some(max)) => Some(chars.saturating_mul((*max).into())),
                _ => None,
            },
            NodeKind::Capture { child, .. } => max_chars[child.0],
            NodeKind::ScanUpTo { .. } | NodeKind::Nested { .. } => None,
            // Set below, from the capture.
            NodeKind::SameText { .. } => None,
            NodeKind::Except { child, .. } => max_chars[child.0],
            // Refused below.
            NodeKind::Intersect(_) => Some(0),
            NodeKind::Position(_) | NodeKind::Context { .. } | NodeKind::NotInM1(_) => Some(0),
        };
        windowable[index] = matches!(
            node.kind,
            NodeKind::Literal { .. }
                | NodeKind::Set { .. }
                | NodeKind::Seq(_)
                | NodeKind::Choice(_)
                | NodeKind::Repeat { .. }
                | NodeKind::Position(_)
        ) && kids.iter().all(|c| windowable[c.0]);
        listed[index] = match &node.kind {
            NodeKind::Literal { text, .. } => Some(text.chars().count() as u64),
            NodeKind::Choice(c) => c
                .iter()
                .try_fold(0_u64, |sum, c| sum.checked_add(listed[c.0]?)),
            _ => None,
        };
        let (node_size, node_work) = match &node.kind {
            NodeKind::Literal { text, case } => {
                if *case != CaseMode::Exact {
                    return fail(Id::NotSupportedInM1, "only exact case is supported");
                }
                if text.is_empty() {
                    return fail(Id::MalformedIr, "a literal must not be empty");
                }
                let scalars = text.chars().count() as u64;
                (Some(scalars), Some(scalars))
            }
            NodeKind::Set { ranges } => {
                class_ranges = match class_ranges.checked_add(ranges.len()) {
                    Some(total) if total <= limits.max_class_ranges => total,
                    _ => return fail(Id::ParseLimit, "too many set ranges"),
                };
                if !canonical_ranges(ranges) {
                    return fail(
                        Id::MalformedIr,
                        "set ranges must be sorted, apart, non-empty scalar ranges",
                    );
                }
                (Some(1), Some(0))
            }
            NodeKind::Context { child, .. } => {
                if !windowable[child.0] {
                    return fail(
                        Id::Placement,
                        "a window holds only literals, sets, sequences, choices, repetition \
                         and positions",
                    );
                }
                if max_chars[child.0]
                    .is_none_or(|chars| chars > u64::from(limits.max_context_chars))
                {
                    return fail(Id::RepeatLimit, "a window may match too long a text");
                }
                has_context = true;
                // The instruction, the code, and its `Match`.
                (size[child.0].checked_add(2), Some(work[child.0]))
            }
            NodeKind::ScanUpTo { stops, include } => {
                let cost = table_cost(stops, limits.max_compile_steps);
                scan_entries = match cost.and_then(|n| scan_entries.checked_add(n)) {
                    Some(total) if total <= limits.max_compile_steps => total,
                    _ => return fail(Id::CompileLimit, "the stops are too large to compile"),
                };
                let stops_built = match Stops::build(stops) {
                    Ok(built) => built,
                    Err(StopError::Empty) => {
                        return fail(Id::MalformedIr, "text up to needs non-empty stops")
                    }
                    Err(StopError::Overlapping) => {
                        return fail(
                            Id::OverlappingStops,
                            "one stop is a prefix of, or occurs inside, another",
                        )
                    }
                };
                // `Scan`, then (when included) a choice of the stops.
                let after = if *include {
                    let chars = stops.iter().map(|s| s.chars().count() as u64).sum::<u64>();
                    chars + 2 * (stops.len() as u64 - 1)
                } else {
                    0
                };
                scan_index[index] = scans.len();
                scans.push(stops_built);
                (Some(1 + after), Some(after))
            }
            NodeKind::Seq(_) => (sum(&size), sum(&work)),
            NodeKind::Choice(c) => {
                if c.is_empty() {
                    return fail(Id::MalformedIr, "a choice needs a branch");
                }
                let jumps = 2 * (c.len() as u64 - 1);
                // tree_shape already checked every index. Count only the
                // immediate literal arms, without allocating words/others
                // vectors or looking through an opaque sequence/capture.
                let words = c
                    .iter()
                    .filter_map(|child| match &pattern.nodes[child.0].kind {
                        NodeKind::Literal { text, .. } => Some(text.as_str()),
                        _ => None,
                    });
                let Some(total) = construction_cost(words).and_then(|n| trie_steps.checked_add(n))
                else {
                    return fail(Id::CompileLimit, "lowering would take too many steps");
                };
                trie_steps = total;
                (sum(&size).and_then(|n| n.checked_add(jumps)), sum(&work))
            }
            NodeKind::Repeat {
                child,
                min,
                max,
                lazy,
            } => {
                // Lazy is contradictory under leftmost-longest, and not yet
                // built under leftmost-first.
                if *lazy {
                    return match pattern.policies.match_policy {
                        MatchPolicy::LeftmostLongest => {
                            fail(Id::InconsistentPolicies, "lazy needs leftmost-first")
                        }
                        MatchPolicy::LeftmostFirst => {
                            fail(Id::NotSupportedInM1, "lazy repetition is not supported")
                        }
                    };
                }
                if max.is_some_and(|max| max < *min) {
                    return fail(Id::MalformedIr, "repetition minimum exceeds maximum");
                }
                if (*min).max(max.unwrap_or(0)) > limits.max_repeat {
                    return fail(Id::RepeatLimit, "repetition bound is too large");
                }
                if has_capture[index] && max.is_none_or(|max| max > 1) {
                    return fail(
                        Id::CaptureInRepetition,
                        "a capture cannot sit inside a repetition that matches more than once",
                    );
                }
                let (min, child) = (u64::from(*min), child.0);
                let mandatory = size[child].checked_mul(min);
                let (extra, copies) = match max {
                    None => (size[child].checked_add(2), min + 1),
                    Some(max) => {
                        let optional = u64::from(*max) - min;
                        let each = size[child].checked_add(1);
                        (each.and_then(|n| n.checked_mul(optional)), u64::from(*max))
                    }
                };
                (
                    mandatory.zip(extra).and_then(|(a, b)| a.checked_add(b)),
                    work[child]
                        .checked_add(1)
                        .and_then(|n| n.checked_mul(copies)),
                )
            }
            NodeKind::Capture {
                name,
                child,
                modifier,
            } => {
                if *modifier != ValueModifier::Raw {
                    return fail(Id::NotSupportedInM1, "capture modifiers are not supported");
                }
                let bytes = name.iter().map(String::len).sum::<usize>();
                name_bytes = match name_bytes.checked_add(bytes) {
                    Some(total) if total <= limits.max_name_bytes => total,
                    _ => return fail(Id::ParseLimit, "capture names are too long"),
                };
                if name.is_empty() || !name.iter().all(|s| valid_segment(s)) {
                    return fail(
                        Id::MalformedIr,
                        "capture names are [a-z][a-z0-9_]* segments",
                    );
                }
                if !seen_names.insert(name.as_slice()) {
                    return fail(Id::MalformedIr, "duplicate capture name");
                }
                captures_by_name.insert(name.as_slice(), index);
                if pattern.policies.match_policy == MatchPolicy::LeftmostLongest
                    && pattern.policies.ambiguity != AmbiguityPolicy::Reject
                {
                    return fail(
                        Id::InconsistentPolicies,
                        "leftmost-longest with captures needs ambiguity: reject",
                    );
                }
                let slots = (capture_names.len() + 1).checked_mul(2);
                if slots.is_none_or(|slots| slots > limits.max_capture_slots) {
                    return fail(Id::CompileLimit, "too many captures");
                }
                has_capture[index] = true;
                capture_index[index] = capture_names.len();
                capture_names.push(name.clone());
                (size[child.0].checked_add(2), Some(work[child.0]))
            }
            NodeKind::Position(kind) => match kind {
                PositionKind::StartOfText
                | PositionKind::EndOfText
                | PositionKind::WordBoundary
                | PositionKind::NotWordBoundary
                | PositionKind::StartOfLine(LineFamily::Safex)
                | PositionKind::EndOfLine(LineFamily::Safex) => (Some(1), Some(0)),
                _ => return fail(Id::NotSupportedInM1, "this position is not supported"),
            },
            NodeKind::SameText { name } => {
                if pattern.extent == Extent::Search {
                    return fail(
                        Id::SameTextInSearch,
                        "the same text as needs one candidate start, not a search",
                    );
                }
                if pattern.policies.match_policy == MatchPolicy::LeftmostFirst {
                    return fail(
                        Id::InconsistentPolicies,
                        "the same text as needs the ambiguity check, so not leftmost-first",
                    );
                }
                // A capture later in the arena is not in the map yet.
                let Some(&capture) = captures_by_name.get(name.as_slice()) else {
                    return fail(
                        Id::BadReference,
                        "the same text as needs a capture defined before it",
                    );
                };
                if let Err(id) = check_reference(
                    pattern,
                    &parent,
                    &mut mark,
                    index,
                    capture,
                    &mut reference_steps,
                    limits.max_compile_steps,
                ) {
                    return fail(id, "the referenced capture is not surely before this");
                }
                let Some(chars) = max_chars[capture]
                    .filter(|&chars| chars <= u64::from(limits.max_same_text_length))
                else {
                    return fail(
                        Id::SameTextTooLong,
                        "the referenced capture may hold too long a text",
                    );
                };
                max_chars[index] = Some(chars);
                referent[index] = capture;
                referenced.insert(capture);
                // One instruction. The work is that of the copy of the
                // capture which the ambiguity check writes out.
                (Some(1), Some(work[capture]))
            }
            NodeKind::Nested {
                open,
                close,
                depth: levels,
                content,
            } => {
                if *levels == 0 || open.is_empty() || close.is_empty() {
                    return fail(
                        Id::MalformedIr,
                        "nested needs two delimiters and a depth of at least 1",
                    );
                }
                if *levels > limits.max_nesting_depth_match {
                    return fail(Id::RepeatLimit, "the nesting depth bound is too large");
                }
                let (Some(open), Some(close)) = (single(open), single(close)) else {
                    return fail(Id::NotSupportedInM1, "delimiters of one character only");
                };
                if open == close {
                    return fail(Id::OverlappingStops, "the two delimiters must differ");
                }
                let Some(ranges) = content_ranges(&pattern.nodes[content.0].kind, open, close)
                else {
                    return fail(
                        Id::NotSupportedInM1,
                        "nested content must be a set or one character",
                    );
                };
                // The content without the delimiters is a table of its own.
                class_ranges = match class_ranges.checked_add(ranges.len()) {
                    Some(total) if total <= limits.max_class_ranges => total,
                    _ => return fail(Id::ParseLimit, "too many set ranges"),
                };
                // At most 7 per level of a `u32` depth: it always fits.
                let size = nested_size(u64::from(*levels), !ranges.is_empty());
                (Some(size), Some(size))
            }
            NodeKind::Except { child, excluded } => {
                let (child, excluded) = (child.0, excluded.0);
                // SAFEX21 §3.4 allows inside a block exactly what a window
                // holds: no captures, scans, comparisons, windows or blocks.
                if !windowable[child] || !windowable[excluded] {
                    return fail(
                        Id::Placement,
                        "except holds only literals, sets, sequences, choices, repetition \
                         and positions",
                    );
                }
                let Some(chars) = listed[excluded] else {
                    return fail(
                        Id::NotSupportedInM1,
                        "what except excludes must be a list of literals",
                    );
                };
                // The states first: they are what the other bounds grow with.
                let needed = chars.checked_add(2).and_then(|n| states.checked_add(n));
                states = match needed {
                    Some(total) if total <= limits.max_determinization_states => total,
                    _ => return fail(Id::CompileLimit, "except needs too many states"),
                };
                let price = crate::product::price(pattern, child, size[child], chars);
                let Some(price) = price else {
                    return fail(Id::CompileLimit, "the except block would be too large");
                };
                block_ranges = match block_ranges.checked_add(price.ranges) {
                    Some(total) if total <= limits.max_compile_steps => total,
                    _ => return fail(Id::CompileLimit, "the except block has too many ranges"),
                };
                block_instructions = match block_instructions.checked_add(price.instructions) {
                    Some(total) if total <= limits.max_instructions => total,
                    _ => return fail(Id::CompileLimit, "the except blocks would be too large"),
                };
                first_block.get_or_insert((index, node.span));
                let built = work[child]
                    .checked_add(work[excluded])
                    .and_then(|n| n.checked_add(price.instructions));
                block_work = match built.and_then(|built| block_work.checked_add(built)) {
                    Some(total) if total <= limits.max_compile_steps => total,
                    _ => {
                        return fail(
                            Id::CompileLimit,
                            "building the except blocks takes too long",
                        )
                    }
                };
                (Some(price.instructions), built)
            }
            NodeKind::Intersect(_) | NodeKind::NotInM1(_) => {
                return fail(Id::NotSupportedInM1, "this node kind is not supported")
            }
        };
        let Some(steps) = node_work
            .and_then(|n| n.checked_add(1))
            .filter(|&n| n <= limits.max_compile_steps)
        else {
            return fail(Id::CompileLimit, "lowering would take too many steps");
        };
        // Three instructions are left for the extent anchors and `Match`.
        let Some(instructions) = node_size.filter(|n| {
            n.checked_add(3)
                .is_some_and(|n| n <= limits.max_instructions)
        }) else {
            return fail(Id::CompileLimit, "the program would be too large");
        };
        size[index] = instructions;
        work[index] = steps;
    }

    // The path of `the same text as` has a check of its own, which does not
    // look inside the blocks ([`crate::ambiguity`]).
    if let (Some((index, span)), false) = (first_block, referenced.is_empty()) {
        return Err(CompileError {
            id: DiagnosticId::NotSupportedInM1,
            path: path_to(&parent, index),
            span: Some(span),
            explanation: "except cannot be used in a pattern with the same text as",
            ambiguity: None,
        });
    }

    // Tries and automata are built once per node, on top of the lowering
    // actions.
    let steps = trie_steps
        .checked_add(scan_entries)
        .and_then(|built| built.checked_add(block_ranges))
        .and_then(|built| work[root].checked_add(built));
    if steps.is_none_or(|steps| steps > limits.max_compile_steps) {
        return Err(CompileError::global(
            DiagnosticId::CompileLimit,
            "lowering would take too many steps",
        ));
    }

    // Price the program's memory before any of it exists: the instructions
    // (body, two anchors, `Match`), the ranges, and one table header per set.
    let instruction = std::mem::size_of::<Inst>() as u64;
    let tables = (class_ranges as u64)
        .checked_add(block_ranges)
        .and_then(|ranges| ranges.checked_mul(8 + 16));
    let bytes = size[root]
        .checked_add(3)
        .and_then(|n| n.checked_mul(instruction))
        .zip(tables)
        .and_then(|(code, tables)| code.checked_add(tables))
        .and_then(|n| {
            scans
                .iter()
                .try_fold(n, |sum, stops| sum.checked_add(stops.bytes()))
        });
    if bytes.is_none_or(|bytes| bytes > limits.max_program_bytes) {
        return Err(CompileError::global(
            DiagnosticId::CompileLimit,
            "the program would be too large in bytes",
        ));
    }

    Ok(Validated {
        size,
        capture_index,
        capture_names,
        scan_index,
        scans,
        max_chars,
        has_context,
        referent,
        referenced: referenced.into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{Extent, Ir};

    /// Independent small prices: literal work is scalar count plus one, a
    /// set pays one, each sequence/choice adds one, and only two or more direct
    /// literal arms
    /// add the legacy byte/count trie fee. Opaque arms still cost ordinary
    /// lowering work but cannot turn their children into keyword words.
    #[test]
    fn direct_choice_prices_keep_the_exact_validation_step_edge() {
        let cases: &[(&[&str], u8, u64)] = &[
            (&["a", "b"], 0, 13),
            (&["é", "😀"], 0, 17),
            (&["a", "a"], 0, 13),
            (&["a"], 0, 3),
            (&["a", "b"], 1, 14),
            (&["b"], 2, 6),
            (&[], 2, 4),
        ];
        for &(words, opaque, need) in cases {
            let mut ir = Ir::new();
            let mut arms: Vec<_> = words.iter().map(|text| ir.literal(text)).collect();
            match opaque {
                0 => {}
                1 => arms.push(ir.set(&[('x', 'x')])),
                2 => {
                    let child = ir.literal("z");
                    arms.push(ir.seq(&[child]));
                }
                _ => unreachable!("owned finite case"),
            }
            let root = ir.choice(&arms);
            let pattern = ir.finish(root, Extent::WholeText);
            let limits = Limits {
                max_compile_steps: need,
                ..Limits::default()
            };
            assert!(validate(&pattern, &limits).is_ok());
            let short = Limits {
                max_compile_steps: need - 1,
                ..limits
            };
            let error = validate(&pattern, &short).unwrap_err();
            assert_eq!(error.id, DiagnosticId::CompileLimit);
            // A charged trie fails at the final aggregate check; a single
            // word/opaque arm fails at its original node work check.
            assert_eq!(error.span.is_none(), words.len() >= 2);
            assert_eq!(
                crate::CheckedPattern::compile(&pattern, short).unwrap_err(),
                error
            );
        }
    }

    #[test]
    fn malformed_choices_fail_before_the_pricing_stream() {
        let mut ir = Ir::new();
        let empty = ir.literal("");
        let other = ir.literal("a");
        let root = ir.choice(&[empty, other]);
        let pattern = ir.finish(root, Extent::Search);
        let error = validate(&pattern, &Limits::default()).unwrap_err();
        assert_eq!(error.id, DiagnosticId::MalformedIr);
        assert_eq!(error.explanation, "a literal must not be empty");

        let mut ir = Ir::new();
        let root = ir.choice(&[NodeId(99)]);
        let pattern = ir.finish(root, Extent::Search);
        let limits = Limits {
            max_compile_steps: 0,
            ..Limits::default()
        };
        let error = validate(&pattern, &limits).unwrap_err();
        assert_eq!(error.id, DiagnosticId::MalformedIr);
        assert!(error.span.is_none());
        assert_eq!(error.explanation, "a child must come before its parent");
    }

    /// The price of a program's memory is checked before any of it exists. A
    /// whole-text `a` is four instructions: the two anchors, the character and
    /// `Match`, with no table.
    #[test]
    fn the_program_byte_budget_is_exact() {
        let mut ir = Ir::new();
        let a = ir.literal("a");
        let pattern = ir.finish(a, Extent::WholeText);
        let need = 4 * std::mem::size_of::<Inst>() as u64;
        let held = |max_program_bytes| {
            let limits = Limits {
                max_program_bytes,
                ..Limits::default()
            };
            validate(&pattern, &limits).map(|_| ())
        };
        assert!(held(need).is_ok());
        let e = held(need - 1).expect_err("one byte short");
        assert_eq!(e.id, DiagnosticId::CompileLimit);
    }
}

#[cfg(kani)]
#[path = "validate_proofs.rs"]
mod proofs;
