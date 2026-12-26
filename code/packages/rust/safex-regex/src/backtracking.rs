//! # What a backtracking engine would do
//!
//! SafeX does not backtrack, so this says nothing about SafeX. It is for the
//! author of a regex that also runs elsewhere: could that engine take
//! exponential or polynomial time on some input?
//!
//! A backtracking engine that fails has tried every **path** of the pattern's
//! NFA over the text it read. So the question is how fast the number of paths
//! can grow, which is the **degree of ambiguity** of the NFA (Weber and
//! Seidl, "On the degree of ambiguity of finite automata", 1991). It is
//! decided exactly by the standard criteria, as given for this use by
//! Weideman, van der Merwe, Berglund and Watson, "Analyzing Matching Time
//! Behavior of Backtracking Regular Expression Matchers by Using Ambiguity of
//! NFA" (CIAA 2016); Allauzen, Mohri and Rastogi, "General Algorithms for
//! Testing the Ambiguity of Finite Automata" (DLT 2008), give the product
//! constructions.
//!
//! For the Rust dialect the states of that NFA read classes as widely as any
//! engine the pattern may move to (see `crate::readings`).
//!
//! ```text
//! EDA   some state q has two different paths q -> q over one word w
//!       => 2^k paths on w^k: exponential                  (a|a)*, (a+)+
//! IDA   states p != q have paths p -> p, p -> q and q -> q over one word
//!       => about k paths on w^k: one more degree          a*a*
//! ```
//!
//! - **EDA** is found in the product of the automaton with itself: a strongly
//!   connected component holding both a pair `(p, p)` and a pair `(p, q)`
//!   with `p != q`, or an edge inside a loop that can be taken two ways.
//! - **IDA** is a path `(p, p, q) -> (p, q, q)` in the product of three. The
//!   longest chain of such links `d`, each reachable from the one before,
//!   makes the paths over n characters grow like n^d, and a failing attempt,
//!   which takes them all over every prefix, like n^(d+1). That `d + 1` is the
//!   degree reported: `a*` is 1 (linear), `a*a*` is 2.
//!
//! The automaton is the position automaton of [`crate::nfa`]. **Every state
//! counts as accepting**: a path that goes on to fail costs the engine as much
//! as one that succeeds, so no path is pruned for having no way to the end.
//!
//! ## Search
//!
//! An unanchored search retries at every start. That is an extra state `s`
//! before the pattern, looping on every character (a lazy `.*?` prefix), and
//! IDA links from `s` are tested like any other. One exception is exact: an
//! attempt that reaches a state from which the end can be reached without any
//! test **will succeed**, so no later start is tried. A link from `s` may not
//! pass through such a state (this is why `a+` as a search is linear and
//! `a+b` is not).
//!
//! ## Constant factors
//!
//! Without growth an attempt can still cost a great deal: `(a|a){30}` has no
//! loop and 2^30 paths. So a pattern is called clean only if the number of
//! ways through it, times its **length**, is under a cap. The length is the number
//! of nodes of the compiled program (characters, branches, assertions, groups
//! and empty branches alike), or the longest walk between two characters if
//! that is more, plus 100 if it has a loop. A single walk over the cap is
//! enough by itself.
//!
//! ## What the model does not see
//!
//! The verdict is about **one** search: repeating it over a text (`find_all`,
//! `matchAll`) is not analysed. And paths are counted without using branch
//! order to stop at a success, so the answer can only be too high for that:
//! `(?:a|a*b)` is called a rescan, though `a` succeeds before `a*b` is tried.
//!
//! ## Failing closed
//!
//! [`Exposure::NoneFound`] is returned only if the program was built, both
//! criteria ran to the end inside their budgets and the constant factor is
//! under its cap. It is then a statement about **this NFA model** under the
//! dialect's semantics as described in [`crate::nfa`], not a safety verdict:
//! an engine may differ from the model, and may be slow by a constant factor
//! on a long text. Refused constructs are not in the model at all; the caller
//! of this module never turns their absence into `NoneFound`.
//!
//! When the exact program is too large or too costly, the pattern is read once
//! more with large counts turned into loops. That model is **not** the regex,
//! so a growth found in it alone is reported as "possible", with no degree.

use crate::ast::Ast;
use crate::nfa::{self, Budget, Closure, Out, Program};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;

/// More ways than this through the loop-free part is not called clean. Node
/// needs tens of milliseconds from about a million.
const MAX_PATHS: u64 = 10_000;
/// Ways times length for one attempt, when the pattern is tied to the start.
const MAX_ATTEMPT_WORK: u64 = 100_000;
/// The same for a search, which makes an attempt at every start.
const MAX_SEARCH_ATTEMPT_WORK: u64 = 2_000;
/// What a loop adds to the length of a way: it reads on through the text.
const LOOP_LENGTH: u64 = 100;
/// Distinct kinds of character the sets may split Unicode into.
const MAX_ATOMS: usize = 4_096;
/// Extra budget charged for each product state or edge that is **kept**, so
/// that the budget bounds memory as well as time.
const KEPT: usize = 7;

/// The worst behaviour found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exposure {
    /// Two loops over the same text; the span is one of the characters in them.
    Exponential {
        /// Bytes of the pattern.
        span: Range<usize>,
    },
    /// Loops in sequence over the same text: about n^degree steps.
    Polynomial {
        /// At least 2.
        degree: u32,
        /// The budget ran out before every pair of loops was tried: the true
        /// degree may be higher.
        at_least: bool,
        /// Bytes of the pattern.
        span: Range<usize>,
    },
    /// A search that retries a failing loop from every start: n^2.
    Rescan {
        /// Bytes of the pattern.
        span: Range<usize>,
    },
    /// The counts as written are too large to analyse, or too costly, and
    /// with loops in their place there is a blow-up: no degree and no
    /// certainty.
    Possible {
        /// Bytes of the pattern.
        span: Range<usize>,
    },
    /// Nothing found. This is **not** a safety verdict.
    NoneFound,
    /// Too large or too costly for the analysis to decide. Not the same as
    /// nothing found.
    NotAnalysed,
}

/// A set of atoms: kinds of character no set of the pattern tells apart.
type Atoms = Vec<u64>;

fn meet(a: &[u64], b: &[u64]) -> bool {
    a.iter().zip(b).any(|(x, y)| x & y != 0)
}

fn meet3(a: &[u64], b: &[u64], c: &[u64]) -> bool {
    a.iter().zip(b).zip(c).any(|((x, y), z)| x & y & z != 0)
}

/// Split the characters into atoms and write each position's set as the atoms
/// it holds. A sweep over the range boundaries.
fn atoms(program: &Program<'_>, budget: &mut Budget) -> Result<(Vec<Atoms>, usize), Out> {
    let mut classes: Vec<&[(u32, u32)]> = Vec::new();
    let mut class_of = Vec::with_capacity(program.sets.len());
    for set in &program.sets {
        budget.charge(classes.len() + 1)?;
        let set: &[(u32, u32)] = set;
        let found = classes.iter().position(|&c| c == set);
        class_of.push(found.unwrap_or_else(|| {
            classes.push(set);
            classes.len() - 1
        }));
    }
    let words = classes.len().div_ceil(64);
    // (boundary, class): the class starts or stops holding characters there.
    let mut turns: Vec<(u32, usize)> = Vec::new();
    for (class, set) in classes.iter().enumerate() {
        budget.charge(set.len())?;
        for &(low, high) in *set {
            turns.push((low, class));
            turns.push((high.saturating_add(1), class));
        }
    }
    turns.sort_unstable();
    let mut inside: Atoms = vec![0; words];
    let mut kinds: HashMap<Atoms, usize> = HashMap::new();
    let mut i = 0;
    while i < turns.len() {
        let at = turns[i].0;
        while i < turns.len() && turns[i].0 == at {
            let class = turns[i].1;
            inside[class / 64] ^= 1 << (class % 64);
            i += 1;
        }
        budget.charge(words)?;
        if inside.iter().any(|&w| w != 0) {
            let next = kinds.len();
            kinds.entry(inside.clone()).or_insert(next);
            if kinds.len() > MAX_ATOMS {
                return Err(Out);
            }
        }
    }
    let atoms = kinds.len();
    budget.charge(atoms.saturating_mul(classes.len()))?;
    let mut held: Vec<Atoms> = vec![vec![0; atoms.div_ceil(64).max(1)]; classes.len()];
    for (kind, atom) in kinds {
        for (class, set) in held.iter_mut().enumerate() {
            if kind[class / 64] >> (class % 64) & 1 == 1 {
                set[atom / 64] |= 1 << (atom % 64);
            }
        }
    }
    budget.charge(class_of.len() * atoms.div_ceil(64).max(1))?;
    Ok((class_of.iter().map(|&c| held[c].clone()).collect(), atoms))
}

/// The position automaton, only what the start reaches.
struct Automaton {
    reads: Vec<Atoms>,
    atoms: usize,
    /// `next[p]`: (q, how many ways).
    next: Vec<Vec<(usize, u64)>>,
    /// Ways into each first position, from offset 0.
    start: Vec<(usize, u64)>,
    /// The same for a later start of a search.
    retry: Closure,
    /// From here the match is certain.
    sure: Vec<bool>,
    /// A match is certain before anything is read.
    sure_start: bool,
    /// Strongly connected component of each position. A component's successors
    /// have lower numbers.
    component: Vec<usize>,
    members: Vec<Vec<usize>>,
    /// Is the component a loop?
    cyclic: Vec<bool>,
    /// The most a closure walks.
    walked: u64,
}

/// Strongly connected components, iteratively (Tarjan). Returns each node's
/// component; component numbers are in reverse topological order.
fn components(next: &[Vec<usize>]) -> Vec<usize> {
    let n = next.len();
    let (mut index, mut low) = (vec![usize::MAX; n], vec![0; n]);
    let mut component = vec![usize::MAX; n];
    let mut stack = Vec::new();
    let mut walk: Vec<(usize, usize)> = Vec::new();
    let (mut counter, mut found) = (0, 0);
    for root in 0..n {
        if index[root] != usize::MAX {
            continue;
        }
        walk.push((root, 0));
        while let Some(&mut (v, ref mut edge)) = walk.last_mut() {
            if *edge == 0 && index[v] == usize::MAX {
                index[v] = counter;
                low[v] = counter;
                counter += 1;
                stack.push(v);
            }
            if let Some(&w) = next[v].get(*edge) {
                *edge += 1;
                if index[w] == usize::MAX {
                    walk.push((w, 0));
                } else if component[w] == usize::MAX {
                    low[v] = low[v].min(index[w]);
                }
                continue;
            }
            walk.pop();
            if let Some(&(up, _)) = walk.last() {
                low[up] = low[up].min(low[v]);
            }
            if low[v] == index[v] {
                while let Some(w) = stack.pop() {
                    component[w] = found;
                    if w == v {
                        break;
                    }
                }
                found += 1;
            }
        }
    }
    component
}

fn automaton(
    program: &Program<'_>,
    ecmascript: bool,
    budget: &mut Budget,
) -> Result<Automaton, Out> {
    let n = program.sets.len();
    let (reads, atoms) = atoms(program, budget)?;
    let start = program.closure(None, true, ecmascript, budget)?;
    let retry = program.closure(None, false, ecmascript, budget)?;
    let mut walked = start.walked.max(retry.walked);
    let mut next: Vec<Vec<(usize, u64)>> = vec![Vec::new(); n];
    let mut sure = vec![false; n];
    let mut seen = vec![false; n];
    let mut open: Vec<usize> = start.reads.iter().map(|&(p, _)| p).collect();
    while let Some(p) = open.pop() {
        if std::mem::replace(&mut seen[p], true) {
            continue;
        }
        let closure = program.closure(Some(p), false, ecmascript, budget)?;
        walked = walked.max(closure.walked);
        sure[p] = closure.sure;
        open.extend(closure.reads.iter().map(|&(q, _)| q));
        next[p] = closure.reads;
    }
    let targets: Vec<Vec<usize>> = next
        .iter()
        .map(|f| f.iter().map(|&(q, _)| q).collect())
        .collect();
    let component = components(&targets);
    let mut members: Vec<Vec<usize>> =
        vec![Vec::new(); component.iter().max().map_or(0, |&c| c + 1)];
    for p in 0..n {
        members[component[p]].push(p);
    }
    let cyclic = members
        .iter()
        .map(|m| m.len() > 1 || m.iter().any(|&p| targets[p].contains(&p)))
        .collect();
    Ok(Automaton {
        reads,
        atoms,
        next,
        start: start.reads,
        retry,
        sure,
        sure_start: start.sure,
        component,
        members,
        cyclic,
        walked,
    })
}

/// Exponential degree of ambiguity: a position in the loop, if there is one.
fn exponential(a: &Automaton, budget: &mut Budget) -> Result<Option<usize>, Out> {
    let n = a.next.len();
    // Two ways to take one move, inside a loop.
    for (p, follow) in a.next.iter().enumerate() {
        for &(q, ways) in follow {
            if ways > 1 && a.component[p] == a.component[q] {
                return Ok(Some(q));
            }
        }
    }
    // Pairs of positions reading the same text in step, from each position
    // with itself. A cycle through a diagonal pair and an off-diagonal one
    // means two different loops.
    budget.charge(n)?;
    let mut ids: HashMap<(usize, usize), usize> = (0..n).map(|p| ((p, p), p)).collect();
    let mut pairs: Vec<(usize, usize)> = (0..n).map(|p| (p, p)).collect();
    let mut next: Vec<Vec<usize>> = Vec::new();
    let mut i = 0;
    while i < pairs.len() {
        let (p, q) = pairs[i];
        let mut out = Vec::new();
        budget.charge(a.next[p].len() * a.next[q].len() + 1)?;
        for &(x, _) in &a.next[p] {
            // Only inside one loop can it matter.
            if a.component[x] != a.component[p] {
                continue;
            }
            for &(y, _) in &a.next[q] {
                if a.component[y] != a.component[q] || !meet(&a.reads[x], &a.reads[y]) {
                    continue;
                }
                let id = *ids.entry((x, y)).or_insert_with(|| {
                    pairs.push((x, y));
                    pairs.len() - 1
                });
                budget.charge(KEPT)?;
                out.push(id);
            }
        }
        next.push(out);
        i += 1;
    }
    let component = components(&next);
    let mut diagonal = vec![None; pairs.len()];
    for (id, &(p, q)) in pairs.iter().enumerate() {
        if p == q {
            diagonal[component[id]] = Some(p);
        }
    }
    Ok(pairs
        .iter()
        .enumerate()
        .find(|&(id, &(p, q))| p != q && diagonal[component[id]].is_some())
        .and_then(|(id, _)| diagonal[component[id]]))
}

/// `reaches[c]`: the components reachable from component `c`, itself included.
fn reaches(a: &Automaton, budget: &mut Budget) -> Result<Vec<Vec<u64>>, Out> {
    let count = a.members.len();
    let words = count.div_ceil(64);
    let mut reaches: Vec<Vec<u64>> = Vec::with_capacity(count);
    for c in 0..count {
        let mut set = vec![0_u64; words];
        set[c / 64] |= 1 << (c % 64);
        for &p in &a.members[c] {
            budget.charge(a.next[p].len() * words + 1)?;
            for &(q, _) in &a.next[p] {
                let to = a.component[q];
                if to != c {
                    for (word, other) in set.iter_mut().zip(&reaches[to]) {
                        *word |= other;
                    }
                }
            }
        }
        reaches.push(set);
    }
    Ok(reaches)
}

fn has(set: &[u64], c: usize) -> bool {
    set[c / 64] >> (c % 64) & 1 == 1
}

/// Is there a word taking `(p, p, q)` to `(p, q, q)`, for `p` in the loop
/// `from` and `q` in the loop `to`?
fn linked(
    a: &Automaton,
    reaches: &[Vec<u64>],
    (p, q): (usize, usize),
    budget: &mut Budget,
) -> Result<bool, Out> {
    let (from, to) = (a.component[p], a.component[q]);
    let start = (p, p, q);
    let goal = (p, q, q);
    let mut seen = HashSet::from([start]);
    let mut open = vec![start];
    while let Some((x, y, z)) = open.pop() {
        budget.charge(a.next[x].len() + 1)?;
        for &(x2, _) in &a.next[x] {
            if a.component[x2] != from {
                continue;
            }
            budget.charge(a.next[z].len())?;
            for &(z2, _) in &a.next[z] {
                if a.component[z2] != to || !meet(&a.reads[x2], &a.reads[z2]) {
                    continue;
                }
                budget.charge(a.next[y].len())?;
                for &(y2, _) in &a.next[y] {
                    // The middle one must still be able to get to `to`.
                    if has(&reaches[a.component[y2]], to)
                        && meet3(&a.reads[x2], &a.reads[y2], &a.reads[z2])
                        && seen.insert((x2, y2, z2))
                    {
                        if (x2, y2, z2) == goal {
                            return Ok(true);
                        }
                        budget.charge(KEPT)?;
                        open.push((x2, y2, z2));
                    }
                }
            }
        }
    }
    Ok(false)
}

/// The same from the search's retry state `s`, which loops on everything:
/// `(s, s, q)` to `(s, q, q)`. The attempt's two paths avoid sure states.
fn linked_from_search(a: &Automaton, q: usize, budget: &mut Budget) -> Result<bool, Out> {
    let to = a.component[q];
    // `None` is the retry state in the middle.
    let start: (Option<usize>, usize) = (None, q);
    let goal = (Some(q), q);
    let mut seen = HashSet::from([start]);
    let mut open = vec![start];
    while let Some((y, z)) = open.pop() {
        budget.charge(a.next[z].len() + 1)?;
        for &(z2, _) in &a.next[z] {
            if a.component[z2] != to || a.sure[z2] {
                continue;
            }
            // From `s`: stay in `s`, or begin the attempt.
            let from: &[(usize, u64)] = match y {
                Some(y) => a.next[y].as_slice(),
                None => a.retry.reads.as_slice(),
            };
            budget.charge(from.len() + 1)?;
            let stay = y.is_none().then_some(None);
            let moves = from
                .iter()
                .filter(|&&(y2, _)| !a.sure[y2] && meet(&a.reads[y2], &a.reads[z2]))
                .map(|&(y2, _)| Some(y2));
            for state in stay.into_iter().chain(moves).map(|y2| (y2, z2)) {
                if state == goal {
                    return Ok(true);
                }
                if seen.insert(state) {
                    budget.charge(KEPT)?;
                    open.push(state);
                }
            }
        }
    }
    Ok(false)
}

/// The chains of IDA links.
#[derive(Default)]
struct Chains {
    /// (from, to).
    links: BTreeSet<(usize, usize)>,
    /// Loops the search's retry links to.
    retried: BTreeSet<usize>,
    /// A position to show for each linked loop.
    at: HashMap<usize, usize>,
}

fn chains(a: &Automaton, search: bool, budget: &mut Budget, found: &mut Chains) -> Result<(), Out> {
    let reaches = reaches(a, budget)?;
    let loops: Vec<usize> = (0..a.members.len()).filter(|&c| a.cyclic[c]).collect();
    // Retries first: they are cheap, and each alone is already a finding.
    if search {
        for &to in &loops {
            for &q in &a.members[to] {
                if !a.sure[q] && linked_from_search(a, q, budget)? {
                    found.retried.insert(to);
                    found.at.entry(to).or_insert(q);
                    break;
                }
            }
        }
    }
    let words = a.atoms.div_ceil(64).max(1);
    let alphabets: Vec<Atoms> = a
        .members
        .iter()
        .map(|members| {
            let mut all = vec![0; words];
            for &p in members {
                for (word, other) in all.iter_mut().zip(&a.reads[p]) {
                    *word |= other;
                }
            }
            all
        })
        .collect();
    for &from in &loops {
        for &to in &loops {
            budget.charge(words)?;
            if from == to || !has(&reaches[from], to) || !meet(&alphabets[from], &alphabets[to]) {
                continue;
            }
            'pair: for &p in &a.members[from] {
                for &q in &a.members[to] {
                    budget.charge(1)?;
                    if linked(a, &reaches, (p, q), budget)? {
                        found.links.insert((from, to));
                        found.at.entry(to).or_insert(q);
                        break 'pair;
                    }
                }
            }
        }
    }
    Ok(())
}

/// The longest chain of links, and whether it is only the search's retry.
/// Links need not be adjacent: a loop reached by a link need only lead to the
/// start of the next.
fn longest(a: &Automaton, found: &Chains) -> Option<(u32, bool, usize)> {
    let mut best: Vec<(u32, usize)> = Vec::with_capacity(a.members.len());
    // Successors have lower numbers, so they are done first.
    for (c, members) in a.members.iter().enumerate() {
        let mut here = (0, 0);
        for &p in members {
            for &(q, _) in &a.next[p] {
                let to = a.component[q];
                if to != c && best[to].0 > here.0 {
                    here = best[to];
                }
            }
        }
        for &(_, to) in found.links.range((c, 0)..(c + 1, 0)) {
            if best[to].0 + 1 > here.0 {
                here = (best[to].0 + 1, found.at[&to]);
            }
        }
        best.push(here);
    }
    let attempt = best.iter().copied().max_by_key(|b| b.0).unwrap_or((0, 0));
    let retry = found
        .retried
        .iter()
        .map(|&to| (best[to].0 + 1, found.at[&to]))
        .max_by_key(|b| b.0);
    match retry {
        Some((length, at)) if length > attempt.0 => Some((length, attempt.0 == 0, at)),
        _ => (attempt.0 > 0).then_some((attempt.0, false, attempt.1)),
    }
}

/// The most ways to read one character after another, loops taken once: the
/// best single step inside each loop, then every way out of it.
fn ways(a: &Automaton, budget: &mut Budget) -> Result<u64, Out> {
    let words = a.atoms.div_ceil(64).max(1);
    let mut value: Vec<u64> = Vec::with_capacity(a.members.len());
    // The best, over characters, of the ways on from these moves.
    let on = |moves: &[(usize, u64)], inside: usize, value: &[u64], budget: &mut Budget| {
        let mut sums = vec![0_u64; a.atoms];
        for &(q, ways) in moves {
            let to = a.component[q];
            if to == inside {
                continue;
            }
            budget.charge(words)?;
            let each = ways.saturating_mul(value[to]);
            for (word, &bits) in a.reads[q].iter().enumerate() {
                let mut bits = bits;
                while bits != 0 {
                    budget.charge(1)?;
                    let atom = word * 64 + bits.trailing_zeros() as usize;
                    sums[atom] = sums[atom].saturating_add(each);
                    bits &= bits - 1;
                }
            }
        }
        budget.charge(sums.len())?;
        Ok::<u64, Out>(sums.into_iter().max().unwrap_or(0).max(1))
    };
    for (c, members) in a.members.iter().enumerate() {
        let mut most = 1;
        for &p in members {
            most = most.max(on(&a.next[p], c, &value, budget)?);
        }
        value.push(most);
    }
    on(&a.start, usize::MAX, &value, budget)
}

/// One reading of the tree: its verdict, and whether a count was replaced.
fn read(ast: &Ast, root: usize, search: bool, ecmascript: bool, loops: bool) -> (Exposure, bool) {
    let mut budget = Budget::new();
    let Ok(program) = nfa::compile(ast, root, loops, &mut budget) else {
        return (Exposure::NotAnalysed, false);
    };
    let found = decide(&program, search, ecmascript, &mut budget);
    (found.unwrap_or(Exposure::NotAnalysed), program.approximated)
}

/// The growth the chains show, given whether every pair was tried.
///
/// What was found before the budget ran out still stands, as a lower bound:
/// so not even "rescan", which says quadratic, is claimed then. With nothing
/// found and pairs left untried, there is no answer at all.
fn growth(
    longest: Option<(u32, bool, usize)>,
    complete: Result<(), Out>,
    spans: &[Range<usize>],
) -> Result<Option<Exposure>, Out> {
    let Some((length, rescan, p)) = longest else {
        complete?;
        return Ok(None);
    };
    let span = spans[p].clone();
    let at_least = complete.is_err();
    Ok(Some(if rescan && length == 1 && !at_least {
        Exposure::Rescan { span }
    } else {
        Exposure::Polynomial {
            degree: length.saturating_add(1),
            at_least,
            span,
        }
    }))
}

fn decide(
    program: &Program<'_>,
    search: bool,
    ecmascript: bool,
    budget: &mut Budget,
) -> Result<Exposure, Out> {
    let a = automaton(program, ecmascript, budget)?;
    if let Some(p) = exponential(&a, budget)? {
        let span = program.spans[p].clone();
        return Ok(Exposure::Exponential { span });
    }
    // A later start is tried only if an attempt can fail to succeed at once.
    let retries = search && (!a.retry.reads.is_empty() || a.retry.accepts);
    let mut found = Chains::default();
    let complete = chains(
        &a,
        retries && !a.sure_start && !a.retry.sure,
        budget,
        &mut found,
    );
    if let Some(grows) = growth(longest(&a, &found), complete, &program.spans)? {
        return Ok(grows);
    }
    // No growth. What is left is the constant factor.
    let ways = ways(&a, budget)?;
    let retried = retries && !a.sure_start;
    let cap = if retried {
        MAX_SEARCH_ATTEMPT_WORK
    } else {
        MAX_ATTEMPT_WORK
    };
    let looping = a.cyclic.iter().any(|&c| c);
    // A way is as long as the program, or as the longest walk between two
    // characters if that is longer: then most ways die without reading.
    let length = (program.len() as u64)
        .max(a.walked)
        .saturating_add(if looping { LOOP_LENGTH } else { 0 });
    let costly = ways > MAX_PATHS
        // One walk between two characters is already too long.
        || a.walked > cap
        // A search that only fails still walks to the failure at every start.
        || (search && a.retry.walked > MAX_SEARCH_ATTEMPT_WORK)
        // With one way, an attempt is no more than its length.
        || (ways > 1 && ways.saturating_mul(length) > cap);
    if costly {
        return Ok(Exposure::NotAnalysed);
    }
    Ok(Exposure::NoneFound)
}

/// Analyse the tree under `root`, used as a search or anchored at the start,
/// under ECMAScript's empty-iteration rule or the backtracking one.
pub(crate) fn analyse(ast: &Ast, root: usize, search: bool, ecmascript: bool) -> Exposure {
    let (exact, _) = read(ast, root, search, ecmascript, false);
    if exact != Exposure::NotAnalysed {
        return exact;
    }
    match read(ast, root, search, ecmascript, true) {
        (
            Exposure::Exponential { span }
            | Exposure::Polynomial { span, .. }
            | Exposure::Rescan { span },
            true,
        ) => Exposure::Possible { span },
        _ => Exposure::NotAnalysed,
    }
}

/// Every way out of budget must be "no answer" or a lower bound, never
/// "nothing found" and never a lower degree stated as exact. Each stage is
/// given every budget too small for it.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::Options;
    use crate::parser;

    const FULL: u64 = 4_000_000;

    fn tree(pattern: &str) -> Ast {
        let parsed = parser::parse(pattern, &Options::rust());
        assert!(parsed.complete && parsed.diagnostics.is_empty());
        parsed.ast
    }

    fn compiled(ast: &Ast) -> Program<'_> {
        nfa::compile(ast, ast.root, false, &mut Budget::new()).unwrap()
    }

    fn built(program: &Program<'_>) -> Automaton {
        automaton(program, false, &mut Budget::new()).unwrap()
    }

    /// The answer of `decide`, and the steps it used.
    fn decided(pattern: &str, search: bool, steps: u64) -> (Result<Exposure, Out>, u64) {
        let ast = tree(pattern);
        let mut budget = Budget::of(steps);
        let found = decide(&compiled(&ast), search, false, &mut budget);
        (found, steps - budget.left())
    }

    /// Run `stage` with full budget, then with every smaller one.
    fn starved<T>(mut stage: impl FnMut(&mut Budget) -> Result<T, Out>) -> T {
        let mut budget = Budget::of(FULL);
        let full = stage(&mut budget).expect("enough for it all");
        let cost = FULL - budget.left();
        assert!(cost > 0 && cost < 20_000, "{cost}");
        for steps in 0..cost {
            let found = stage(&mut Budget::of(steps));
            assert!(found.is_err(), "answered with {steps} of {cost} steps");
        }
        full
    }

    #[test]
    fn a_budget_that_ran_out_stays_out() {
        let mut budget = Budget::of(10);
        assert!(budget.charge(10).is_ok());
        assert!(budget.charge(1).is_err());
        let mut budget = Budget::of(10);
        assert!(budget.charge(11).is_err());
        assert!(budget.charge(1).is_err());
    }

    /// A hard pattern stops at its budget, soon. Without this, a budget that
    /// never ran out would show only as a test that never ends.
    #[test]
    fn a_hard_pattern_stops_at_its_budget() {
        let pattern = r"a*a*a*a*;(?:(?:ab){80})*;(?:(?:ab){80})*c";
        let (found, used) = decided(pattern, true, 100_000);
        assert!(used <= 100_000);
        assert!(
            matches!(
                found,
                Err(Out) | Ok(Exposure::Polynomial { at_least: true, .. })
            ),
            "{found:?}"
        );
        let (found, _) = decided(r"a*a*b", true, 10);
        assert!(found.is_err(), "{found:?}");
    }

    #[test]
    fn too_small_a_budget_never_clears_or_understates_a_pattern() {
        let mut bounds = 0;
        for (pattern, search) in [
            (r"^(?:a|aa)*c", false),
            (r"a+b", true),
            (r"a*a*b", true),
            (r"^a*a*xb*b*$", false),
            (r"^a*a*a*$", false),
            (r"x*y*;a*b", true),
            (r"^(?:ab|cd)*e", false),
            (r"colou?r", true),
        ] {
            let (full, cost) = decided(pattern, search, FULL);
            let full = full.unwrap();
            assert!(cost < 20_000, "{pattern}: {cost}");
            for steps in 0..cost {
                let (found, _) = decided(pattern, search, steps);
                let Ok(found) = found else { continue };
                let sound = match (&found, &full) {
                    (
                        Exposure::Polynomial {
                            degree,
                            at_least: true,
                            ..
                        },
                        Exposure::Polynomial { degree: all, .. },
                    ) => degree <= all,
                    (
                        Exposure::Polynomial {
                            degree: 2,
                            at_least: true,
                            ..
                        },
                        Exposure::Rescan { .. },
                    ) => true,
                    _ => found == full,
                };
                assert!(sound, "{pattern} at {steps}: {found:?}, not {full:?}");
                bounds += usize::from(matches!(found, Exposure::Polynomial { at_least: true, .. }));
            }
        }
        // The lower bounds really were reached.
        assert!(bounds > 0);
    }

    #[test]
    fn the_exponential_search_fails_closed() {
        for (pattern, grows) in [(r"(?:a|aa)*", true), (r"(?:ab|ac)*", false)] {
            let ast = tree(pattern);
            let a = built(&compiled(&ast));
            let found = starved(|budget| exponential(&a, budget));
            assert_eq!(found.is_some(), grows, "{pattern}");
        }
    }

    #[test]
    fn the_link_searches_fail_closed() {
        // Positions are numbered from the end: 1 is the first `a*`.
        let ast = tree(r"a*a*");
        let a = built(&compiled(&ast));
        let reaches = reaches(&a, &mut Budget::new()).unwrap();
        assert!(starved(|budget| linked(&a, &reaches, (1, 0), budget)));
        let ast = tree(r"a*b");
        let a = built(&compiled(&ast));
        assert!(starved(|budget| linked_from_search(&a, 1, budget)));
        // And over both, as the chains are walked.
        let ast = tree(r"a*a*b");
        let a = built(&compiled(&ast));
        starved(|budget| chains(&a, true, budget, &mut Chains::default()));
    }

    #[test]
    fn pairs_left_untried_make_a_degree_a_lower_bound() {
        let spans = std::iter::once(0..1).collect::<Vec<_>>();
        assert!(growth(None, Err(Out), &spans).is_err());
        assert_eq!(growth(None, Ok(()), &spans).unwrap(), None);
        let rescan = Some((1, true, 0));
        assert!(matches!(
            growth(rescan, Ok(()), &spans),
            Ok(Some(Exposure::Rescan { .. }))
        ));
        for (longest, lower) in [
            (rescan, 2),
            (Some((1, false, 0)), 2),
            (Some((3, true, 0)), 4),
        ] {
            assert!(matches!(
                growth(longest, Err(Out), &spans),
                Ok(Some(Exposure::Polynomial { degree, at_least: true, .. })) if degree == lower
            ));
        }
    }

    /// One way to read, and a long walk to it: only the walk's cap says so.
    #[test]
    fn one_walk_between_two_characters_can_cost_too_much() {
        let (found, _) = decided(r"^a(?:(?:|){16}^)", false, FULL);
        assert_eq!(found.unwrap(), Exposure::NotAnalysed);
        let (found, _) = decided(r"^a(?:(?:|){6}^)", false, FULL);
        assert_eq!(found.unwrap(), Exposure::NoneFound);
    }

    /// A search that never gets past its start walks there from every one.
    #[test]
    fn a_later_start_that_only_fails_can_cost_too_much() {
        let (found, _) = decided(r"(?:^a|(?:|){12}$b)", true, FULL);
        assert_eq!(found.unwrap(), Exposure::NotAnalysed);
        let (found, _) = decided(r"(?:^a|(?:|){12}$b)", false, FULL);
        assert_eq!(found.unwrap(), Exposure::NoneFound);
        let (found, _) = decided(r"(?:^a|(?:|){4}$b)", true, FULL);
        assert_eq!(found.unwrap(), Exposure::NoneFound);
    }
}
