//! # `except`, built at compile time (SAFEX20 §4.9, SAFEX21 §3.3)
//!
//! `ascii letters, except "foo"` matches a span that the **child** (the
//! letters) matches and that is not one of the **excluded** texts. Regular
//! languages are closed under difference, so the answer is an ordinary program:
//! no new instruction, no look-ahead at run time, one thread per instruction as
//! everywhere else.
//!
//! ## The product
//!
//! The excluded side is, for now, a finite list of literals. Its deterministic
//! automaton is the list's keyword trie plus one **dead** state ("no listed
//! text starts like this"). The child stays as the instructions it lowers to
//! (the **carrier**). The product has one copy of the carrier for each state of
//! the trie: a thread in copy `q` has read the text that leads to `q`.
//!
//! ```text
//! letters, except "if"        trie: 0 -i-> 1 -f-> 2 (accepts)      dead: D
//!
//! copy 0:  [i] -> copy 1      any other letter -> copy D
//! copy 1:  [f] -> copy 2      any other letter -> copy D
//! copy 2:  any letter -> D    (the span "if" ends here: no way out)
//! copy D:  the plain child
//! ```
//!
//! A consuming instruction in copy `q` therefore becomes a short chain: one
//! branch for each trie child of `q` that the instruction accepts, and one for
//! the rest of its class, which goes to the dead copy. The branches read
//! different characters, so the chain adds **no** second reading of any text.
//! Where the carrier ends, a thread leaves the block if its copy's state does
//! not accept (the span is not excluded), and otherwise has nowhere to go.
//!
//! Instructions from which the block cannot be left are dropped altogether, so
//! "nowhere to go" costs nothing. Only when **nothing** can leave (`"a",
//! except "a"`) is a pair of position tests written, which contradict each
//! other and so stop every thread.
//!
//! ## Priced before it is built
//!
//! [`crate::validate`] charges the block from three numbers it can read off the
//! tree, before any of this allocates: the child's instruction count `n`, how
//! many of those are classes `c`, and the excluded characters `C`. With
//! `T = C + 1` trie states (at most) and one dead state:
//!
//! - states: `C + 2`, against `max_determinization_states`;
//! - instructions: at most `2·n·(T + 1) + 6·c·T + 2`. Every instruction is at
//!   most two in each copy (itself and a jump). A class has one branch of three
//!   instructions for the rest and one for each trie child, and all copies
//!   together have only `T − 1` trie children;
//! - class ranges: at most `(T + 1)·(R + 1)` for each set of `R` ranges.
//!
//! These are bounds, not the exact size. A block is refused if its **bound**
//! does not fit, even where the dropped instructions would have made it fit.
//! Every block is built, so the bounds of all blocks are also summed over the
//! pattern: a `{0,0}` around a block writes it nowhere but does not make it
//! free.

use crate::checked::CheckedPattern;
use crate::error::{CompileError, DiagnosticId};
use crate::ir::{Extent, Node, NodeId, NodeKind, Pattern, Span};
use crate::limits::Limits;
use crate::lower::{lower, Fragment};
use crate::program::{Assertion, Inst};
use crate::trie::Sharing;
use crate::validate::{children, path_to, Validated};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// The texts of an excluded side that validation has already found to be a
/// list of literals: a literal, or a choice of such lists.
pub(crate) fn words(pattern: &Pattern, excluded: usize) -> BTreeSet<&str> {
    let mut out = BTreeSet::new();
    let mut stack = vec![excluded];
    while let Some(at) = stack.pop() {
        match &pattern.nodes[at].kind {
            NodeKind::Literal { text, .. } => {
                out.insert(text.as_str());
            }
            other => stack.extend(children(other).iter().map(|c| c.0)),
        }
    }
    out
}

/// What one `except` will cost at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Price {
    /// Trie states and the dead state.
    pub states: u64,
    /// Instructions.
    pub instructions: u64,
    /// Ranges of the class tables.
    pub ranges: u64,
}

/// The bound of the module comment. `chars` is the excluded side's total
/// scalar count and `n` the child's instruction count. `None` if a number does
/// not fit, which is over every limit. Allocates only the walk of the child.
pub(crate) fn price(pattern: &Pattern, child: usize, n: u64, chars: u64) -> Option<Price> {
    let states = chars.checked_add(2)?;
    let live = chars.checked_add(1)?;
    // How many instructions of the child's code are classes, and which sets
    // they come from. `copies` is how often a node is written out, as lowering
    // writes it (an unbounded loop counts its body once more).
    let mut classes = 0_u64;
    let mut ranges = 0_u64;
    let mut stack = vec![(child, 1_u64)];
    while let Some((at, copies)) = stack.pop() {
        match &pattern.nodes[at].kind {
            NodeKind::Set { ranges: set } => {
                classes = classes.checked_add(copies)?;
                // One table per copy of the block would share these; charging
                // each node once per state is already the worst case.
                let each = (set.len() as u64).checked_add(1)?;
                ranges = ranges.checked_add(states.checked_mul(each)?)?;
            }
            NodeKind::Repeat {
                child, min, max, ..
            } => {
                let rounds = match max {
                    Some(max) => u64::from(*max),
                    None => u64::from(*min).checked_add(1)?,
                };
                stack.push((child.0, copies.checked_mul(rounds)?));
            }
            other => stack.extend(children(other).iter().map(|c| (c.0, copies))),
        }
    }
    let plain = 2_u64.checked_mul(n)?.checked_mul(states)?;
    let branching = 6_u64.checked_mul(classes)?.checked_mul(live)?;
    let instructions = plain.checked_add(branching)?.checked_add(2)?;
    Some(Price {
        states,
        instructions,
        ranges,
    })
}

/// The subtree at `root` as a pattern of its own, and for each of its nodes the
/// node it was copied from. Spans are kept. With more than one root, they are
/// the steps of a new sequence, which is the last node and has no origin.
pub(crate) fn subtree(pattern: &Pattern, roots: &[usize], extent: Extent) -> (Pattern, Vec<usize>) {
    let mut wanted = BTreeSet::new();
    let mut stack = roots.to_vec();
    while let Some(at) = stack.pop() {
        if wanted.insert(at) {
            stack.extend(children(&pattern.nodes[at].kind).iter().map(|c| c.0));
        }
    }
    // Children come before their parents in the arena, so the order holds.
    let old: Vec<usize> = wanted.into_iter().collect();
    let new: BTreeMap<usize, usize> = old.iter().copied().zip(0..).collect();
    let moved = |id: &mut NodeId| *id = NodeId(new[&id.0]);
    let mut nodes: Vec<Node> = old
        .iter()
        .map(|&at| {
            let mut node: Node = pattern.nodes[at].clone();
            match &mut node.kind {
                NodeKind::Seq(c) | NodeKind::Choice(c) => c.iter_mut().for_each(moved),
                NodeKind::Repeat { child, .. } | NodeKind::Capture { child, .. } => moved(child),
                // A window beside a block, in a trial.
                NodeKind::Context { child, .. } => moved(child),
                // The block itself, when it is a root of the copy.
                NodeKind::Except { child, excluded } => {
                    moved(child);
                    moved(excluded);
                }
                // Nothing else is allowed inside an `except` (`SFX-IR-003`).
                _ => {}
            }
            node
        })
        .collect();
    let root = match roots {
        &[root] => NodeId(new[&root]),
        _ => {
            nodes.push(Node {
                kind: NodeKind::Seq(roots.iter().map(|at| NodeId(new[at])).collect()),
                span: pattern.nodes[pattern.root.0].span,
            });
            NodeId(nodes.len() - 1)
        }
    };
    let alone = Pattern {
        ir_version: pattern.ir_version,
        extent,
        policies: pattern.policies,
        nodes,
        root,
    };
    (alone, old)
}

/// The child's code on its own, with jump targets counted from its first
/// instruction: what [`lower`] writes for it, without the final `Match`.
fn carrier(pattern: &Pattern, facts: &Validated, child: usize) -> Option<Fragment> {
    let (alone, old) = subtree(pattern, &[child], Extent::Search);
    let count = old.len();
    // What lowering asks about a tree without captures, scans, windows or
    // comparisons.
    let facts = Validated {
        size: old.iter().map(|&i| facts.size[i]).collect(),
        capture_index: vec![0; count],
        capture_names: Vec::new(),
        scan_index: vec![0; count],
        scans: Vec::new(),
        max_chars: old.iter().map(|&i| facts.max_chars[i]).collect(),
        has_context: false,
        referent: vec![0; count],
        referenced: Vec::new(),
    };
    let (program, _) = lower(&alone, &facts, Sharing::Off)?;
    let mut insts = program.insts;
    (insts.pop() == Some(Inst::Match)).then_some(Fragment {
        insts,
        classes: program.classes,
    })
}

/// The scalars of `ranges` except `taken`, which are sorted and all inside.
fn without(ranges: &[(u32, u32)], taken: &[char]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut taken = taken.iter().map(|&c| u32::from(c)).peekable();
    for &(mut low, high) in ranges {
        while let Some(c) = taken.next_if(|&c| c <= high) {
            if c > low {
                out.push((low, c - 1));
            }
            low = c + 1;
        }
        if low <= high {
            out.push((low, high));
        }
    }
    out
}

fn contains(ranges: &[(u32, u32)], c: char) -> bool {
    let c = u32::from(c);
    let at = ranges.partition_point(|&(_, high)| high < c);
    ranges.get(at).is_some_and(|&(low, _)| low <= c)
}

/// One state of the excluded side's trie.
#[derive(Default)]
struct State {
    next: BTreeMap<char, usize>,
    /// A listed text ends here.
    accepts: bool,
}

fn trie(words: &BTreeSet<&str>) -> Vec<State> {
    let mut states = vec![State::default()];
    for word in words {
        let mut at = 0;
        for c in word.chars() {
            at = match states[at].next.get(&c) {
                Some(&to) => to,
                None => {
                    let to = states.len();
                    states.push(State::default());
                    states[at].next.insert(c, to);
                    to
                }
            };
        }
        states[at].accepts = true;
    }
    states
}

/// One way on from an instruction of the product: the character it reads, if
/// any, and the product instruction it goes to.
type Arm = (Option<Inst>, usize);

/// The product's instructions before they are written: instruction `pc` of copy
/// `q` is number `q·n + pc`, and `pc = n` is "the child ends here".
struct Product<'a> {
    carrier: &'a Fragment,
    states: Vec<State>,
    n: usize,
    /// The class tables of the block, shared between copies that need the same.
    classes: Vec<Box<[(u32, u32)]>>,
    tables: BTreeMap<(usize, Vec<char>), Option<usize>>,
}

impl Product<'_> {
    /// The dead state is numbered after the trie's.
    fn dead(&self) -> usize {
        self.states.len()
    }

    fn number(&self, pc: usize, q: usize) -> usize {
        q * (self.n + 1) + pc
    }

    fn class_table(&mut self, class: usize, taken: Vec<char>) -> Option<Option<usize>> {
        if let Some(&known) = self.tables.get(&(class, taken.clone())) {
            return Some(known);
        }
        let rest = without(self.carrier.classes.get(class)?, &taken);
        let index = (!rest.is_empty()).then(|| {
            self.classes.push(rest.into_boxed_slice());
            self.classes.len() - 1
        });
        self.tables.insert((class, taken), index);
        Some(index)
    }

    /// The ways on from instruction `pc < n` of copy `q`.
    fn arms(&mut self, pc: usize, q: usize) -> Option<Vec<Arm>> {
        let dead = self.dead();
        let step = |states: &[State], c: char| {
            states
                .get(q)
                .and_then(|s| s.next.get(&c))
                .copied()
                .unwrap_or(dead)
        };
        Some(match *self.carrier.insts.get(pc)? {
            Inst::Split(a, b) => vec![(None, self.number(a, q)), (None, self.number(b, q))],
            Inst::Jmp(t) => vec![(None, self.number(t, q))],
            // The test itself is written before the arm.
            Inst::Assert(_) => vec![(None, self.number(pc + 1, q))],
            Inst::Char(c) => {
                let to = step(&self.states, c);
                vec![(Some(Inst::Char(c)), self.number(pc + 1, to))]
            }
            Inst::Class(class) => {
                let ranges = self.carrier.classes.get(class)?;
                let listed: Vec<(char, usize)> = self.states.get(q).map_or_else(Vec::new, |s| {
                    s.next
                        .iter()
                        .filter(|&(&c, _)| contains(ranges, c))
                        .map(|(&c, &to)| (c, to))
                        .collect()
                });
                let taken = listed.iter().map(|&(c, _)| c).collect();
                let mut arms: Vec<Arm> = listed
                    .iter()
                    .map(|&(c, to)| (Some(Inst::Char(c)), self.number(pc + 1, to)))
                    .collect();
                if let Some(rest) = self.class_table(class, taken)? {
                    arms.push((Some(Inst::Class(rest)), self.number(pc + 1, dead)));
                }
                arms
            }
            // Nothing else comes from an allowed child.
            _ => return None,
        })
    }

    /// Does the block leave from "the child ends" in copy `q`?
    fn leaves(&self, q: usize) -> bool {
        !self.states.get(q).is_some_and(|s| s.accepts)
    }
}

/// How many instructions a live product instruction writes, given the number
/// of the one written after it.
fn length(assert: bool, arms: &[Arm], next: usize) -> usize {
    match arms {
        // `Split`, the character, `Jmp`; the last needs neither the `Split`
        // nor, when it falls through to its target, the `Jmp`.
        [.., (Some(_), target)] => 3 * (arms.len() - 1) + 1 + usize::from(*target != next),
        [(None, target)] => usize::from(assert) + usize::from(*target != next),
        _ => usize::from(!arms.is_empty()),
    }
}

/// The block of one `except`: its instructions, with targets counted from the
/// first, and its class tables. Falling off the end leaves the step. `None`
/// only if this and the validator disagree.
pub(crate) fn fragment(pattern: &Pattern, facts: &Validated, node: usize) -> Option<Fragment> {
    let NodeKind::Except { child, excluded } = pattern.nodes.get(node)?.kind else {
        return None;
    };
    let carrier = carrier(pattern, facts, child.0)?;
    let states = trie(&words(pattern, excluded.0));
    let n = carrier.insts.len();
    let mut product = Product {
        carrier: &carrier,
        n,
        states,
        classes: Vec::new(),
        tables: BTreeMap::new(),
    };
    let total = (n + 1).checked_mul(product.dead().checked_add(1)?)?;

    // Forward: what can be reached from the start.
    let mut arms: BTreeMap<usize, Vec<Arm>> = BTreeMap::new();
    let mut ends = Vec::new();
    let mut seen = vec![false; total];
    let mut stack = vec![0_usize];
    seen[0] = true;
    while let Some(at) = stack.pop() {
        let (q, pc) = (at / (n + 1), at % (n + 1));
        if pc == n {
            if product.leaves(q) {
                ends.push(at);
            }
            continue;
        }
        let out = product.arms(pc, q)?;
        for &(_, to) in &out {
            if !std::mem::replace(seen.get_mut(to)?, true) {
                stack.push(to);
            }
        }
        arms.insert(at, out);
    }

    // Backward: from which of those can the block still be left.
    let mut into: Vec<Vec<usize>> = vec![Vec::new(); total];
    for (&from, out) in &arms {
        for &(_, to) in out {
            into[to].push(from);
        }
    }
    let mut live = vec![false; total];
    let mut stack = ends;
    for &end in &stack {
        live[end] = true;
    }
    while let Some(at) = stack.pop() {
        for &from in &into[at] {
            if !std::mem::replace(&mut live[from], true) {
                stack.push(from);
            }
        }
    }

    if !live[0] {
        return Some(Fragment {
            insts: vec![
                Inst::Assert(Assertion::WordBoundary),
                Inst::Assert(Assertion::NotWordBoundary),
            ],
            classes: Vec::new(),
        });
    }
    // What is written, in order, with arms into dropped code gone.
    let order: Vec<(usize, bool, Vec<Arm>)> = arms
        .into_iter()
        .filter(|&(at, _)| live[at])
        .map(|(at, mut out)| {
            out.retain(|&(_, to)| live[to]);
            let assert = matches!(carrier.insts[at % (n + 1)], Inst::Assert(_));
            (at, assert, out)
        })
        .collect();

    // Where each begins. A target that is not written is "the child ends
    // here", which is the end of the block.
    let mut offsets = BTreeMap::new();
    let mut end = 0_usize;
    for (i, (at, assert, out)) in order.iter().enumerate() {
        let next = order.get(i + 1).map_or(usize::MAX, |&(at, ..)| at);
        // The last one falls through to the block's end.
        let next = if next == usize::MAX {
            out.last()
                .map(|&(_, to)| to)
                .filter(|to| to % (n + 1) == n)
                .unwrap_or(next)
        } else {
            next
        };
        offsets.insert(*at, (end, next));
        end = end.checked_add(length(*assert, out, next))?;
    }
    let offset = |to: usize| offsets.get(&to).map_or(end, |&(start, _)| start);

    let mut insts = Vec::new();
    insts.try_reserve_exact(end).ok()?;
    for (at, assert, out) in &order {
        let &(start, next) = offsets.get(at)?;
        if insts.len() != start {
            return None;
        }
        if *assert {
            insts.push(carrier.insts[at % (n + 1)]);
        }
        if let [(None, a), (None, b)] = out[..] {
            insts.push(Inst::Split(offset(a), offset(b)));
            continue;
        }
        for (i, &(read, to)) in out.iter().enumerate() {
            let last = i + 1 == out.len();
            if !last {
                let here = insts.len();
                insts.push(Inst::Split(here + 1, here + 3));
            }
            insts.extend(read);
            if !last || to != next {
                insts.push(Inst::Jmp(offset(to)));
            }
        }
    }
    Some(Fragment {
        insts,
        classes: product.classes,
    })
}

/// `SFX-PRIM-010-W`: an `except` that searching can walk around.
///
/// `except` removes **spans**, not places. `ascii letters, except "foo"`,
/// searched for in `"foo"`, finds `"fo"`: the whole of `foo` is excluded, a
/// part of it is not. Matching it as a whole word, or between other steps,
/// closes the gap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefixTrap {
    /// Child indices from the root to the `except`.
    pub path: Vec<usize>,
    /// The front end's span for it.
    pub span: Span,
    /// An excluded text.
    pub excluded: String,
    /// What the block **with only the position tests and windows next to it**
    /// returns for that text: a part of it, as byte offsets. The whole pattern
    /// may return something else, or nothing, because its other steps are not
    /// tried. `Err` says why there is no span to give.
    pub returned: Result<Range<usize>, Untried>,
}

/// Why a warning has no span.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Untried {
    /// A budget ran out.
    OutOfBudget,
    /// The tests beside the block look at text the trial does not have (what
    /// precedes the excluded text, or what follows it), and without them a
    /// part of it is found.
    ContextDependent,
    /// The block and its tests do not compile under these limits.
    Refused(DiagnosticId),
}

impl PrefixTrap {
    /// The stable identifier.
    pub const ID: &'static str = "SFX-PRIM-010-W";
}

/// The fewest characters each node can match.
fn least(pattern: &Pattern) -> Vec<u64> {
    let mut out: Vec<u64> = Vec::with_capacity(pattern.nodes.len());
    for node in &pattern.nodes {
        let of = |c: &NodeId| out[c.0];
        let fewest = match &node.kind {
            NodeKind::Literal { text, .. } => text.chars().count() as u64,
            NodeKind::Set { .. } => 1,
            NodeKind::Seq(c) => c.iter().map(of).fold(0, u64::saturating_add),
            NodeKind::Choice(c) => c.iter().map(of).min().unwrap_or(0),
            NodeKind::Repeat { child, min, .. } => of(child).saturating_mul(u64::from(*min)),
            NodeKind::Capture { child, .. } | NodeKind::Except { child, .. } => of(child),
            NodeKind::Nested { .. } => 2,
            _ => 0,
        };
        out.push(fewest);
    }
    out
}

/// Whether a window after a block can be judged on the excluded text alone:
/// only a negated one with no position test in it. Without the text outside,
/// such a window passes at least as often as it really would.
fn judged_inside(pattern: &Pattern, test: usize) -> bool {
    let NodeKind::Context { negated, child, .. } = pattern.nodes[test].kind else {
        return true;
    };
    let mut stack = vec![child];
    while let Some(at) = stack.pop() {
        let kind = &pattern.nodes[at.0].kind;
        if matches!(kind, NodeKind::Position(_)) {
            return false;
        }
        stack.extend_from_slice(&children(kind));
    }
    negated
}

/// What one trial finds in one excluded text.
fn attempt(
    trial: &Result<CheckedPattern, CompileError>,
    word: &str,
    limits: &Limits,
    spent: &mut u64,
) -> Result<Option<Range<usize>>, Untried> {
    let checked = trial.as_ref().map_err(|e| Untried::Refused(e.id))?;
    if *spent > limits.max_iteration_steps {
        return Err(Untried::OutOfBudget);
    }
    let (found, usage) = checked
        .find_with_usage(word)
        .map_err(|_| Untried::OutOfBudget)?;
    *spent = spent.saturating_add(usage.steps);
    Ok(found.map(|found| found.span))
}

/// For each node, whether a step that consumes comes before it, and after it,
/// in some sequence around it. One pass over each sequence, parents first, so
/// the cost is linear in the pattern.
fn held(pattern: &Pattern, least: &[u64]) -> Vec<(bool, bool)> {
    let mut out = vec![(false, false); pattern.nodes.len()];
    // Children come before their parents in the arena.
    for (index, node) in pattern.nodes.iter().enumerate().rev() {
        let around = out[index];
        let inside = children(&node.kind);
        for child in inside.iter() {
            out[child.0] = around;
        }
        if matches!(node.kind, NodeKind::Seq(_)) {
            let consumes = |c: &NodeId| least[c.0] > 0;
            let mut seen = false;
            for child in inside.iter() {
                out[child.0].0 |= seen;
                seen |= consumes(child);
            }
            seen = false;
            for child in inside.iter().rev() {
                out[child.0].1 |= seen;
                seen |= consumes(child);
            }
        }
    }
    out
}

/// The [`PrefixTrap`]s of a pattern, at most one for each `except`.
///
/// An `except` is left alone if other steps hold it in place: in a search, a
/// step on each side of it that cannot match the empty text, and at the start
/// of the text such a step after it (the start is fixed). `whole text` and
/// `each line` fix both ends.
///
/// Each remaining `except` is **tried** on each text it excludes, together with
/// the position tests and windows written next to it, which the VM judges: a
/// pair of negated windows that make it a whole word finds nothing, and "not a
/// word boundary" after it still finds a part. If a step before it consumes,
/// the trial starts at the start of the text. A span the VM finds that way is
/// an example for that trial, not necessarily for the whole pattern.
///
/// The trial has no text around the excluded one, so a test that rejects in it
/// may pass in a longer text. When the trial finds nothing, it is run again
/// without the tests before the block and without those windows after it that
/// cannot be judged on the text alone (positive ones, and any holding a
/// position test). If that finds a part, the block is reported as
/// [`Untried::ContextDependent`]. This is a heuristic warning: its silence is
/// not a proof. An `except` inside a repetition is not followed: two rounds can
/// make up an excluded text without a warning.
///
/// The nodes copied into trials are counted against one `max_compile_steps`
/// for the call. Once it is spent, every further `except` that is not held in
/// place is reported as [`Untried::OutOfBudget`].
///
/// # Errors
///
/// Whatever [`CheckedPattern::compile`] refuses.
pub fn except_prefix_traps(
    pattern: &Pattern,
    limits: Limits,
) -> Result<Vec<PrefixTrap>, CompileError> {
    CheckedPattern::compile(pattern, limits)?;
    let at_start = match pattern.extent {
        Extent::Search => false,
        Extent::AtStart => true,
        Extent::WholeText | Extent::EachLine(_) => return Ok(Vec::new()),
    };
    let mut parent = vec![None; pattern.nodes.len()];
    for (index, node) in pattern.nodes.iter().enumerate() {
        for (position, child) in children(&node.kind).iter().enumerate() {
            parent[child.0] = Some((index, position));
        }
    }
    let held = held(pattern, &least(pattern));
    let is_test = |c: &NodeId| {
        matches!(
            pattern.nodes[c.0].kind,
            NodeKind::Position(_) | NodeKind::Context { .. }
        )
    };
    let mut out = Vec::new();
    // Two budgets for all the trials of one call: what is copied to build
    // them, and the steps of running them.
    let mut built = 0_u64;
    let mut spent = 0_u64;
    for (index, node) in pattern.nodes.iter().enumerate() {
        let NodeKind::Except { excluded, .. } = node.kind else {
            continue;
        };
        let mut report = |returned, word: &str| {
            out.push(PrefixTrap {
                path: path_to(&parent, index),
                span: node.span,
                excluded: word.to_owned(),
                returned,
            });
        };
        let (before, after) = (at_start || held[index].0, held[index].1);
        if before && after {
            continue;
        }
        let listed = words(pattern, excluded.0);
        let first = listed.first().copied().unwrap_or_default();
        if built > limits.max_compile_steps {
            report(Err(Untried::OutOfBudget), first);
            continue;
        }
        // The tests next to the block, nearest first, while nothing else has
        // come between.
        let (mut ahead, mut behind) = (Vec::new(), Vec::new());
        let (mut open_ahead, mut open_behind) = (true, true);
        let mut at = index;
        while let Some((up, position)) = parent[at] {
            if !open_ahead && !open_behind {
                break;
            }
            if let NodeKind::Seq(steps) = &pattern.nodes[up].kind {
                // Only the tests taken are looked at, and they are charged as
                // part of the trial that copies them.
                let (earlier, later) = (&steps[..position], &steps[position + 1..]);
                if open_ahead {
                    let count = earlier.iter().rev().take_while(|c| is_test(c)).count();
                    ahead.extend(earlier.iter().rev().take(count).map(|c| c.0));
                    open_ahead = count == earlier.len();
                }
                if open_behind {
                    let count = later.iter().take_while(|c| is_test(c)).count();
                    behind.extend(later[..count].iter().map(|c| c.0));
                    open_behind = count == later.len();
                }
            }
            at = up;
        }
        // Nearest last, as written.
        ahead.reverse();
        let mut roots = ahead.clone();
        roots.push(index);
        roots.extend_from_slice(&behind);
        // A step before that consumes fixes where the block can start.
        let extent = if before {
            Extent::AtStart
        } else {
            pattern.extent
        };
        let (alone, _) = subtree(pattern, &roots, extent);
        built = built.saturating_add(alone.nodes.len() as u64);

        // The second trial, if it would differ from the first.
        let mut kept = vec![index];
        kept.extend(behind.iter().filter(|&&t| judged_inside(pattern, t)));
        let relaxed = (kept.len() < roots.len()).then(|| {
            // A part may start later in the word: in a search with nothing
            // before the block, and past a window there that must see some
            // text.
            let looks_back = ahead.iter().any(|&t| {
                matches!(
                    pattern.nodes[t].kind,
                    NodeKind::Context { negated: false, .. }
                )
            });
            let extent = if (looks_back || ahead.is_empty()) && !before {
                pattern.extent
            } else {
                Extent::AtStart
            };
            subtree(pattern, &kept, extent).0
        });
        if let Some(relaxed) = &relaxed {
            built = built.saturating_add(relaxed.nodes.len() as u64);
        }
        if built > limits.max_compile_steps {
            report(Err(Untried::OutOfBudget), first);
            continue;
        }
        let alone = CheckedPattern::compile(&alone, limits);
        let relaxed = relaxed.map(|p| CheckedPattern::compile(&p, limits));
        for word in listed {
            let returned = match attempt(&alone, word, &limits, &mut spent) {
                Ok(Some(span)) => Ok(span),
                Err(why) => Err(why),
                Ok(None) => {
                    let Some(relaxed) = &relaxed else { continue };
                    match attempt(relaxed, word, &limits, &mut spent) {
                        Ok(Some(_)) => Err(Untried::ContextDependent),
                        Err(why) => Err(why),
                        Ok(None) => continue,
                    }
                }
            };
            report(returned, word);
            break;
        }
    }
    Ok(out)
}
