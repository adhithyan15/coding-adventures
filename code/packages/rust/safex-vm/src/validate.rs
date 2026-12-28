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
use crate::trie::{construction_cost, partition, partition_cost, LiteralView};
use std::collections::{BTreeMap, BTreeSet};

/// What validation learned, for lowering.
#[derive(Debug)]
pub(crate) struct Validated {
    /// Only this prepaid view may be used by executable trie lowering.
    pub literal_view: LiteralView,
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

/// Children of a node, in order.
pub(crate) fn children(kind: &NodeKind) -> &[NodeId] {
    match kind {
        NodeKind::Seq(c) | NodeKind::Choice(c) => c,
        NodeKind::Repeat { child, .. } | NodeKind::Capture { child, .. } => {
            std::slice::from_ref(child)
        }
        NodeKind::Literal { .. }
        | NodeKind::Set { .. }
        | NodeKind::Position(_)
        | NodeKind::ScanUpTo { .. }
        | NodeKind::SameText { .. }
        | NodeKind::NotInM1(_) => &[],
        NodeKind::Context { child, .. } => std::slice::from_ref(child),
        NodeKind::Nested { content, .. } => std::slice::from_ref(content),
    }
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
fn check_tree<'a>(
    parent: &mut [Option<(usize, usize)>],
    root: usize,
    children_of: impl Fn(usize) -> &'a [NodeId],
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
    validate_with_view(pattern, limits, LiteralView::SingletonSeq)
}

/// The caller explicitly keeps Off compilation on its original direct view.
pub(crate) fn validate_with_view(
    pattern: &Pattern,
    limits: &Limits,
    requested: LiteralView,
) -> Result<Validated, CompileError> {
    validate_under(pattern, limits, requested, ViewPricing::Sound)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewPricing {
    Sound,
    #[cfg(test)]
    Omit,
    #[cfg(test)]
    ForgetOpaqueTerminal,
}

fn validate_under(
    pattern: &Pattern,
    limits: &Limits,
    requested: LiteralView,
    pricing: ViewPricing,
) -> Result<Validated, CompileError> {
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
    let mut has_singleton_arm = false;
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
        ) && children(&node.kind).iter().all(|c| windowable[c.0]);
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
            NodeKind::Seq(children) => {
                // This only observes the original node/parent shapes; no new
                // child follow or allocation happens before the view price.
                has_singleton_arm |= requested != LiteralView::Direct
                    && children.len() == 1
                    && parent[index].is_some_and(|(up, _)| {
                        matches!(pattern.nodes[up].kind, NodeKind::Choice(_))
                    });
                (sum(&size), sum(&work))
            }
            NodeKind::Choice(c) => {
                if c.is_empty() {
                    return fail(Id::MalformedIr, "a choice needs a branch");
                }
                let jumps = 2 * (c.len() as u64 - 1);
                if let Some((words, _)) = partition(pattern, c, LiteralView::Direct) {
                    let cost = construction_cost(&words);
                    let Some(total) = cost.and_then(|n| trie_steps.checked_add(n)) else {
                        return fail(Id::CompileLimit, "lowering would take too many steps");
                    };
                    trie_steps = total;
                }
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
            NodeKind::NotInM1(_) => {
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

    // Tries and automata are built once per node, on top of the lowering
    // actions.
    let steps = trie_steps
        .checked_add(scan_entries)
        .and_then(|built| work[root].checked_add(built));
    let Some(steps) = steps.filter(|&steps| steps <= limits.max_compile_steps) else {
        return Err(CompileError::global(
            DiagnosticId::CompileLimit,
            "lowering would take too many steps",
        ));
    };

    // Price the program's memory before any of it exists: the instructions
    // (body, two anchors, `Match`), the ranges, and one table header per set.
    let instruction = std::mem::size_of::<Inst>() as u64;
    let tables = (class_ranges as u64).checked_mul(8 + 16);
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

    // Original validation and byte admission are complete. The temporary work
    // and depth vectors have finished their old purposes: reuse them for copied
    // view work and exact Seq-only probe depths, without a recognition cache.
    let literal_view = if has_singleton_arm {
        price_literal_views(
            pattern, limits, &mut depth, &mut work, steps, trie_steps, requested, pricing,
        )?
    } else {
        LiteralView::Direct
    };
    Ok(Validated {
        literal_view,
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

/// Reserve all new walks before following a wrapper. A=4N covers two passes
/// over nodes/tree edges; R covers one sizing and one estimator walk; E covers
/// the emitted copies. Probe depth includes the terminal Literal or opaque
/// node, but never follows below it. Original prices/depth were admitted above.
#[allow(clippy::too_many_arguments)]
fn price_literal_views(
    pattern: &Pattern,
    limits: &Limits,
    probe_depth: &mut [usize],
    extra: &mut [u64],
    base: u64,
    old_tries: u64,
    requested: LiteralView,
    _pricing: ViewPricing,
) -> Result<LiteralView, CompileError> {
    let fail = || {
        CompileError::global(
            DiagnosticId::CompileLimit,
            "singleton literal views would take too many compile steps",
        )
    };
    #[cfg(test)]
    if _pricing == ViewPricing::Omit {
        return Ok(requested);
    }
    let admitted = |steps: Option<u64>| {
        steps
            .filter(|&n| n <= limits.max_compile_steps)
            .ok_or_else(fail)
    };
    let nodes = u64::try_from(pattern.nodes.len()).map_err(|_| fail())?;
    let admin = admitted(nodes.checked_mul(4).and_then(|n| base.checked_add(n)))?;
    let mut walks = 0_u64;
    for (index, node) in pattern.nodes.iter().enumerate() {
        let (below, local, probe) = match &node.kind {
            NodeKind::Choice(arms) => {
                // One visit per Choice edge, not separate r/E walks: A pays
                // for exactly two administrative node/edge passes overall.
                let (below, local) = arms.iter().try_fold((0_u64, 0_u64), |(below, local), arm| {
                    let below = below.checked_add(extra[arm.0]).ok_or_else(fail)?;
                    let local = if matches!(&pattern.nodes[arm.0].kind, NodeKind::Seq(c) if c.len() == 1) {
                        local.checked_add(u64::try_from(probe_depth[arm.0]).map_err(|_| fail())?)
                            .ok_or_else(fail)?
                    } else {
                        local
                    };
                    Ok::<_, CompileError>((below, local))
                })?;
                (below, local, 1)
            }
            NodeKind::Repeat {
                child, min, max, ..
            } => {
                let copies = match max {
                    Some(max) => u64::from(*max),
                    None => u64::from(*min).checked_add(1).ok_or_else(fail)?,
                };
                (extra[child.0].checked_mul(copies).ok_or_else(fail)?, 0, 1)
            }
            NodeKind::Capture { child, .. } | NodeKind::Context { child, .. } => {
                (extra[child.0], 0, 1)
            }
            NodeKind::Seq(children) => match children.as_slice() {
                // Read E and probe depth at the same child-edge visit. The
                // original depth check has finished: this exhausted buffer
                // now counts only Seq wrappers plus their terminal node.
                [child] => (
                    extra[child.0],
                    0,
                    probe_depth[child.0].checked_add(1).ok_or_else(fail)?,
                ),
                _ => (
                    children
                        .iter()
                        .try_fold(0_u64, |sum, child| sum.checked_add(extra[child.0]))
                        .ok_or_else(fail)?,
                    0,
                    1,
                ),
            },
            NodeKind::Literal { .. }
            | NodeKind::Set { .. }
            | NodeKind::Position(_)
            | NodeKind::ScanUpTo { .. }
            | NodeKind::SameText { .. }
            | NodeKind::Nested { .. }
            | NodeKind::NotInM1(_) => (0, 0, 1),
        };
        walks = walks.checked_add(local).ok_or_else(fail)?;
        extra[index] = below.checked_add(local).ok_or_else(fail)?;
        #[cfg(test)]
        let probe = if _pricing == ViewPricing::ForgetOpaqueTerminal
            && !matches!(&node.kind, NodeKind::Literal { .. })
            && !matches!(&node.kind, NodeKind::Seq(children) if children.len() == 1)
        {
            0
        } else {
            probe
        };
        probe_depth[index] = probe;
    }
    let prepaid = admitted(
        walks
            .checked_mul(2)
            .and_then(|n| admin.checked_add(n))
            .and_then(|n| n.checked_add(extra[pattern.root.0])),
    )?;
    // This pass is allocation-free, and its wrapper follows are prepaid.
    let mut new_tries = 0_u64;
    for node in &pattern.nodes {
        if let NodeKind::Choice(children) = &node.kind {
            new_tries = new_tries
                .checked_add(partition_cost(pattern, children, requested).ok_or_else(fail)?)
                .ok_or_else(fail)?;
        }
    }
    let additional = new_tries.checked_sub(old_tries).ok_or_else(fail)?;
    admitted(prepaid.checked_add(additional))?;
    Ok(requested)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{Extent, Ir};

    #[test]
    fn singleton_probe_omitting_opaque_terminal_visits_admits_an_underpriced_probe() {
        let mut ir = Ir::new();
        let a = ir.literal("a");
        let opaque = ir.repeat(a, 1, Some(1));
        let left = ir.seq(&[opaque]);
        let z = ir.literal("z");
        let right = ir.seq(&[z]);
        let root = ir.choice(&[left, right]);
        let pattern = ir.finish(root, Extent::AtStart);
        // N=6, original W=9, R=E=4, no trie construction: 9+24+12=45.
        let limits = Limits {
            max_compile_steps: 44,
            ..Limits::default()
        };
        assert_eq!(
            validate(&pattern, &limits).unwrap_err().id,
            DiagnosticId::CompileLimit
        );
        // An owned broken price omits the opaque Repeat endpoint. It pays
        // R=E=3 instead, admits at 44 and still emits the original program.
        let broken = validate_under(
            &pattern,
            &limits,
            LiteralView::SingletonSeq,
            ViewPricing::ForgetOpaqueTerminal,
        )
        .unwrap();
        let (program, _) =
            crate::lower::lower(&pattern, &broken, crate::trie::Sharing::Trie).unwrap();
        program.validate(&limits).unwrap();
    }

    #[test]
    fn omitted_singleton_view_work_admits_the_owned_underpriced_program() {
        let mut ir = Ir::new();
        let a = ir.literal("a");
        let a = ir.seq(&[a]);
        let b = ir.literal("b");
        let b = ir.seq(&[b]);
        let choice = ir.choice(&[a, b]);
        let outer = ir.seq(&[choice]);
        let root = ir.seq(&[outer]);
        let mut pattern = ir.finish(root, Extent::AtStart);
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
        let limits = Limits {
            max_compile_steps: 56,
            ..Limits::default()
        };
        assert_eq!(
            validate(&pattern, &limits).unwrap_err().id,
            DiagnosticId::CompileLimit
        );
        let underpriced = validate_under(
            &pattern,
            &limits,
            LiteralView::SingletonSeq,
            ViewPricing::Omit,
        )
        .unwrap();
        let (program, _) =
            crate::lower::lower(&pattern, &underpriced, crate::trie::Sharing::Trie).unwrap();
        assert!(program
            .insts
            .iter()
            .any(|inst| matches!(inst, Inst::Switch(_))));
        program.validate(&limits).unwrap();
    }

    #[test]
    fn singleton_copy_price_overflow_is_a_typed_refusal() {
        // Owned internal-stage data isolates checked multiplication without
        // expanding any repetition or allocating a large program.
        let mut ir = Ir::new();
        let a = ir.literal("a");
        let a = ir.seq(&[a]);
        let b = ir.literal("b");
        let b = ir.seq(&[b]);
        let choice = ir.choice(&[a, b]);
        let inner = ir.repeat(choice, 0, Some(u32::MAX));
        let root = ir.repeat(inner, 0, Some(u32::MAX));
        let pattern = ir.finish(root, Extent::Search);
        let mut depths = [1, 2, 1, 2, 3, 4, 5];
        let mut extra = [0; 7];
        let limits = Limits {
            max_compile_steps: u64::MAX,
            ..Limits::default()
        };
        assert_eq!(
            price_literal_views(
                &pattern,
                &limits,
                &mut depths,
                &mut extra,
                0,
                0,
                LiteralView::SingletonSeq,
                ViewPricing::Sound
            )
            .unwrap_err()
            .id,
            DiagnosticId::CompileLimit
        );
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
