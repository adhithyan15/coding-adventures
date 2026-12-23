//! # What a backtracking engine would do
//!
//! SafeX does not backtrack, so this says nothing about SafeX. It is for the
//! author of a regex that also runs elsewhere: could that engine take
//! exponential or polynomial time on some input?
//!
//! The question is about **ambiguity of paths** in the regex's automaton
//! (Weber and Seidl, 1991):
//!
//! - **exponential**: some state has two different loops reading the same
//!   text, as in `(a|a)*` or `(a+)+`. After k rounds there are 2^k paths, and
//!   a failing match tries them all.
//! - **polynomial**: two loops follow one another and can read the same text,
//!   as in `a*a*`. There are about n ways to split n characters between them.
//! - **rescanning**: an unanchored search retries at every start, so even one
//!   loop that fails at the end costs n^2, as in `\s+$`.
//!
//! The automaton is the position (Glushkov) automaton: one state per
//! character or class in the pattern, no empty moves. Where two different
//! operators add the same move (`(a*)*`: the inner and the outer star both
//! add `a -> a`), that is two paths, so moves are counted.
//!
//! ## Failing closed
//!
//! [`Exposure::NoneFound`] is returned only when the structure was analysed
//! **exactly**, or through a model that can only have more paths than the
//! regex. Everything else is a flag or [`Exposure::NotAnalysed`]:
//!
//! ```text
//! x{3}, a{0,200}       written out copy by copy
//! (a|a){30}            large count of a part with choices: modelled as a loop,
//!                      and cut to 3 copies; only what the copies show too is
//!                      stated, the rest is "possible"
//! (?:b?|c?)*           two ways to match nothing, in a loop: exponential
//! (?:|||){13}          the ways to match nothing multiply: not analysed
//! a?a?a?...a?          no loop, but too many ways to walk: not analysed
//! ```
//!
//! ## Constant factors
//!
//! "Nothing found" means no growth was found **and** the fixed number of ways
//! times the length of each is small, more so for a search, which pays it at
//! every start. It does not mean fast: a host engine can still be slow by a
//! constant factor on a long text.
//!
//! ## What it is not
//!
//! It reads structure only. Whether a suffix actually makes the engine fail
//! is not decided, and engines optimise some shapes away. So a report means
//! "this structure can blow up", and no report means **nothing was found**,
//! never "safe".

use crate::ast::{children, Assertion, Ast, Kind};
use crate::ranges::{self, Ranges};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;

/// Positions beyond this are not analysed.
const MAX_POSITIONS: usize = 256;
/// Elementary steps over the whole analysis.
const MAX_WORK: u64 = 2_000_000;
/// Counts up to this are small: always written out.
const COPIES: u32 = 3;
/// More ways than this to walk the loop-free part of a pattern is not called
/// clean. Node needs tens of milliseconds from about a million.
const MAX_PATHS: u64 = 10_000;
/// Ways times length for one attempt, when the pattern is tied to the start.
const MAX_ATTEMPT_WORK: u64 = 100_000;
/// The same for a search, which makes an attempt at every start.
const MAX_SEARCH_ATTEMPT_WORK: u64 = 2_000;
/// What a loop adds to the length of a way: it reads on through the text.
const LOOP_LENGTH: u64 = 100;

/// The worst behaviour found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exposure {
    /// Two loops over the same text; the span is one of the characters in them.
    Exponential {
        /// Bytes of the pattern.
        span: Range<usize>,
    },
    /// Loops in sequence over the same text: about n^degree paths.
    Polynomial {
        /// At least 2.
        degree: u32,
        /// A count was cut short to read it: the true degree may be higher.
        at_least: bool,
        /// Bytes of the pattern.
        span: Range<usize>,
    },
    /// A search that retries a failing loop from every start: n^2.
    Rescan {
        /// Bytes of the pattern.
        span: Range<usize>,
    },
    /// A blow-up shows only in the model of a count too large to write out:
    /// no degree and no certainty.
    Possible {
        /// Bytes of the pattern.
        span: Range<usize>,
    },
    /// Nothing found. This is **not** a safety verdict.
    NoneFound,
    /// Too large for the analysis budget. Not the same as nothing found.
    NotAnalysed,
}

struct Out;

#[derive(Default)]
struct Automaton {
    /// The class of each position.
    class: Vec<usize>,
    span: Vec<Range<usize>>,
    classes: Vec<Ranges>,
    /// `follow[p]`: (q, how many ways), ways capped at 2.
    follow: Vec<Vec<(usize, u8)>>,
    work: u64,
    /// A position in a loop that has two ways to read nothing.
    ambiguous_empty: Option<usize>,
    /// The product, over alternations, of their branches that can match
    /// nothing; saturating.
    empty_ways: u64,
    /// Some count was modelled by a loop or cut short.
    approximated: bool,
}

struct Fragment {
    nullable: bool,
    /// Ways to match the empty string, capped at 2.
    empties: u8,
    /// Something inside has two of them.
    multi: bool,
    first: Vec<usize>,
    last: Vec<usize>,
}

impl Fragment {
    /// The empty string, matched one way.
    fn empty() -> Self {
        Self {
            nullable: true,
            empties: 1,
            multi: false,
            first: Vec::new(),
            last: Vec::new(),
        }
    }

    /// `x?` or `x*`: skipping is a way of matching nothing. An engine rejects
    /// a round that reads nothing, so only the body's own ambiguity adds.
    fn skippable(mut self) -> Self {
        self.nullable = true;
        self.empties = self.empties.max(1);
        self
    }
}

impl Automaton {
    fn charge(&mut self, n: usize) -> Result<(), Out> {
        self.work = self.work.saturating_add(n as u64);
        if self.work > MAX_WORK {
            Err(Out)
        } else {
            Ok(())
        }
    }

    fn position(&mut self, set: &[(u32, u32)], span: &Range<usize>) -> Result<Fragment, Out> {
        let p = self.class.len();
        if p >= MAX_POSITIONS {
            return Err(Out);
        }
        self.charge(self.classes.len() + 1)?;
        let class = match self.classes.iter().position(|c| c == set) {
            Some(found) => found,
            None => {
                self.classes.push(set.to_vec());
                self.classes.len() - 1
            }
        };
        self.class.push(class);
        self.span.push(span.clone());
        self.follow.push(Vec::new());
        Ok(Fragment {
            nullable: false,
            empties: 0,
            multi: false,
            first: vec![p],
            last: vec![p],
        })
    }

    fn link(&mut self, from: &[usize], to: &[usize]) -> Result<(), Out> {
        self.charge(from.len().saturating_mul(to.len()).saturating_add(1))?;
        for &p in from {
            for &q in to {
                match self.follow[p].iter_mut().find(|(t, _)| *t == q) {
                    Some((_, ways)) => *ways = 2,
                    None => self.follow[p].push((q, 1)),
                }
            }
        }
        Ok(())
    }

    fn then(&mut self, mut a: Fragment, b: Fragment) -> Result<Fragment, Out> {
        self.link(&a.last, &b.first)?;
        if a.nullable {
            a.first.extend(&b.first);
        }
        let mut last = b.last;
        if b.nullable {
            last.extend(a.last);
        }
        let empties = (a.empties * b.empties).min(2);
        Ok(Fragment {
            nullable: a.nullable && b.nullable,
            empties,
            multi: a.multi || b.multi || empties > 1,
            first: a.first,
            last,
        })
    }

    fn looped(&mut self, x: Fragment, at_least_once: bool) -> Result<Fragment, Out> {
        self.link(&x.last, &x.first)?;
        if x.multi {
            self.ambiguous_empty = self.ambiguous_empty.or(x.first.first().copied());
        }
        Ok(if at_least_once { x } else { x.skippable() })
    }
}

enum Task {
    Enter(usize),
    /// Join the last `n` fragments in sequence.
    Join(usize),
    Either(usize),
    /// Loop the last fragment.
    Loop(bool),
    Optional,
}

/// What is known about each node, children before parents.
struct Facts {
    /// One path only: no branches and no variable counts.
    simple: Vec<bool>,
}

fn facts(ast: &Ast) -> Facts {
    let mut simple: Vec<bool> = Vec::with_capacity(ast.nodes.len());
    for node in &ast.nodes {
        let own = match &node.kind {
            Kind::Alt(_) => false,
            Kind::Repeat { min, max, .. } => *max == Some(*min),
            _ => true,
        };
        simple.push(own && children(&node.kind).iter().all(|&c| simple[c]));
    }
    Facts { simple }
}

/// How large counts of a part with choices are modelled.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Model {
    /// As a loop, which has every path the count has.
    Over,
    /// Cut to a few copies, which has only paths the count has.
    Under,
}

/// Build the position automaton with an explicit stack. A counted repetition
/// is written out: `x{2,4}` as `x x (x (x)?)?`, `x{2,}` as `x x+`.
fn build(
    ast: &Ast,
    root: usize,
    model: Model,
    facts: &Facts,
    automaton: &mut Automaton,
) -> Result<Fragment, Out> {
    let mut done: Vec<Fragment> = Vec::new();
    let mut tasks = vec![Task::Enter(root)];
    while let Some(task) = tasks.pop() {
        automaton.charge(1)?;
        match task {
            Task::Enter(index) => {
                let node = &ast.nodes[index];
                match &node.kind {
                    Kind::Char(c) => {
                        let c = u32::from(*c);
                        done.push(automaton.position(&[(c, c)], &node.span)?);
                    }
                    Kind::Class(set) => done.push(automaton.position(set, &node.span)?),
                    Kind::Assert(_) => done.push(Fragment::empty()),
                    Kind::Capture { child, .. } => tasks.push(Task::Enter(*child)),
                    Kind::Concat(items) => {
                        automaton.charge(items.len())?;
                        tasks.push(Task::Join(items.len()));
                        tasks.extend(items.iter().rev().map(|&c| Task::Enter(c)));
                    }
                    Kind::Alt(branches) => {
                        automaton.charge(branches.len())?;
                        tasks.push(Task::Either(branches.len()));
                        tasks.extend(branches.iter().rev().map(|&c| Task::Enter(c)));
                    }
                    Kind::Repeat { child, min, max } => {
                        let (child, min, mut max) = (*child, *min, *max);
                        let large = max.map_or(min, |m| (m - min).max(min)) > COPIES;
                        // A nullable part in a loop would lose the choice of
                        // which round reads, so it is always written out.
                        let exact = !large || facts.simple[child] || ast.nodes[child].nullable;
                        let mut fixed = min;
                        if !exact {
                            automaton.approximated = true;
                            fixed = min.min(COPIES);
                            max = match max {
                                Some(m) if model == Model::Under => {
                                    Some(fixed + (m - min).min(COPIES))
                                }
                                _ => None,
                            };
                        }
                        let optional = max.map_or(0, |m| m - fixed);
                        automaton.charge(fixed as usize + optional as usize)?;
                        // Tasks are a stack, so they are pushed last first.
                        if max.is_none() {
                            let copies = fixed.max(1);
                            tasks.push(Task::Join(copies as usize));
                            tasks.push(Task::Loop(min > 0));
                            for _ in 0..copies {
                                tasks.push(Task::Enter(child));
                            }
                        } else {
                            tasks.push(Task::Join(fixed as usize + usize::from(optional > 0)));
                            // Innermost first: (x (x)?)?
                            if optional > 0 {
                                tasks.push(Task::Optional);
                                for _ in 1..optional {
                                    tasks.push(Task::Join(2));
                                    tasks.push(Task::Optional);
                                }
                                for _ in 0..optional {
                                    tasks.push(Task::Enter(child));
                                }
                            }
                            for _ in 0..fixed {
                                tasks.push(Task::Enter(child));
                            }
                        }
                    }
                }
            }
            Task::Join(n) => {
                let parts = done.split_off(done.len().saturating_sub(n));
                let mut joined = Fragment::empty();
                for part in parts {
                    joined = automaton.then(joined, part)?;
                }
                done.push(joined);
            }
            Task::Either(n) => {
                let parts = done.split_off(done.len().saturating_sub(n));
                let mut either = Fragment {
                    nullable: false,
                    empties: 0,
                    multi: false,
                    first: Vec::new(),
                    last: Vec::new(),
                };
                let mut nullable_branches = 0_u64;
                for part in parts {
                    automaton.charge(part.first.len() + part.last.len())?;
                    either.nullable |= part.nullable;
                    nullable_branches += u64::from(part.nullable);
                    either.empties = (either.empties + part.empties).min(2);
                    either.multi |= part.multi;
                    either.first.extend(part.first);
                    either.last.extend(part.last);
                }
                either.multi |= either.empties > 1;
                if nullable_branches > 1 {
                    automaton.empty_ways = automaton.empty_ways.saturating_mul(nullable_branches);
                }
                done.push(either);
            }
            Task::Loop(at_least_once) => {
                let x = done.pop().ok_or(Out)?;
                done.push(automaton.looped(x, at_least_once)?);
            }
            Task::Optional => {
                let x = done.pop().ok_or(Out)?;
                done.push(x.skippable());
            }
        }
    }
    done.pop().ok_or(Out)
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

struct Loops {
    /// Targets only, without multiplicity.
    next: Vec<Vec<usize>>,
    component: Vec<usize>,
    /// Is the position on a cycle?
    cyclic: Vec<bool>,
}

fn loops(automaton: &Automaton) -> Loops {
    let next: Vec<Vec<usize>> = automaton
        .follow
        .iter()
        .map(|f| f.iter().map(|&(q, _)| q).collect())
        .collect();
    let component = components(&next);
    let mut size = vec![0_usize; next.len()];
    for &c in &component {
        size[c] += 1;
    }
    let cyclic = (0..next.len())
        .map(|p| size[component[p]] > 1 || next[p].contains(&p))
        .collect();
    Loops {
        next,
        component,
        cyclic,
    }
}

/// `meets[a * n + b]`: can classes `a` and `b` read the same character?
fn meets(automaton: &mut Automaton) -> Result<Vec<bool>, Out> {
    let classes = automaton.classes.len();
    let mut meet = vec![false; classes * classes];
    for a in 0..classes {
        for b in 0..classes {
            automaton.charge(automaton.classes[a].len() + automaton.classes[b].len())?;
            meet[a * classes + b] = ranges::overlaps(&automaton.classes[a], &automaton.classes[b]);
        }
    }
    Ok(meet)
}

/// Two different loops over the same text?
fn exponential(
    automaton: &mut Automaton,
    loops: &Loops,
    meet: &[bool],
) -> Result<Option<usize>, Out> {
    let n = loops.next.len();
    // A move added twice, inside a loop.
    for (p, follow) in automaton.follow.iter().enumerate() {
        for &(q, ways) in follow {
            if ways > 1 && loops.component[p] == loops.component[q] {
                return Ok(Some(q));
            }
        }
    }
    // Pairs of positions reading the same text in step, from each position
    // with itself. A cycle through a diagonal pair and an off-diagonal one
    // means two different loops.
    let classes = automaton.classes.len();
    let mut ids: HashMap<(usize, usize), usize> = HashMap::new();
    let mut pairs: Vec<(usize, usize)> = (0..n).map(|p| (p, p)).collect();
    for (i, &pair) in pairs.iter().enumerate() {
        ids.insert(pair, i);
    }
    let mut next: Vec<Vec<usize>> = Vec::new();
    let mut i = 0;
    while i < pairs.len() {
        let (p, q) = pairs[i];
        let mut out = Vec::new();
        automaton.charge(loops.next[p].len() * loops.next[q].len() + 1)?;
        for &a in &loops.next[p] {
            // Only inside one loop can it matter.
            if loops.component[a] != loops.component[p] {
                continue;
            }
            for &b in &loops.next[q] {
                if loops.component[b] != loops.component[q]
                    || !meet[automaton.class[a] * classes + automaton.class[b]]
                {
                    continue;
                }
                let id = *ids.entry((a, b)).or_insert_with(|| {
                    pairs.push((a, b));
                    pairs.len() - 1
                });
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

/// The longest chain of loops that can share text: `a*a*a*` is 3.
fn polynomial(automaton: &mut Automaton, loops: &Loops) -> Result<Option<(u32, usize)>, Out> {
    let n = loops.next.len();
    // One representative position per loop component is not enough (the loops
    // may differ), so pairs of positions are tried, component by component.
    let mut links: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut at: HashMap<usize, usize> = HashMap::new();
    let cyclic: Vec<usize> = (0..n).filter(|&p| loops.cyclic[p]).collect();
    for &p in &cyclic {
        for &q in &cyclic {
            let (from, to) = (loops.component[p], loops.component[q]);
            if from == to || links.contains(&(from, to)) {
                continue;
            }
            // Three readers of one text: the first stays in p's loop, the
            // third in q's, the middle one goes from p to q.
            let start = (p, p, q);
            let goal = (p, q, q);
            let mut seen = BTreeSet::from([start]);
            let mut queue = vec![start];
            let mut head = 0;
            while head < queue.len() && !seen.contains(&goal) {
                let (a, b, c) = queue[head];
                head += 1;
                for &x in &loops.next[a] {
                    if loops.component[x] != from {
                        continue;
                    }
                    for &z in &loops.next[c] {
                        if loops.component[z] != to {
                            continue;
                        }
                        let (xs, zs) = (
                            &automaton.classes[automaton.class[x]],
                            &automaton.classes[automaton.class[z]],
                        );
                        let cost = xs.len() + zs.len() + loops.next[b].len() + 1;
                        let both = ranges::intersect(xs, zs);
                        automaton.charge(cost)?;
                        if both.is_empty() {
                            continue;
                        }
                        let automaton = &*automaton;
                        for &y in &loops.next[b] {
                            if ranges::overlaps(&both, &automaton.classes[automaton.class[y]])
                                && seen.insert((x, y, z))
                            {
                                queue.push((x, y, z));
                            }
                        }
                    }
                }
            }
            if seen.contains(&goal) {
                links.insert((from, to));
                at.entry(from).or_insert(p);
            }
        }
    }
    // Longest path over the links. Component numbers are reverse topological,
    // so a link goes from a higher number to a lower one.
    let mut depth: HashMap<usize, u32> = HashMap::new();
    let mut best = None;
    for &(from, to) in &links {
        let longer = depth.get(&to).copied().unwrap_or(1) + 1;
        let entry = depth.entry(from).or_insert(1);
        *entry = (*entry).max(longer);
        if best.is_none_or(|(d, _)| *entry > d) {
            best = Some((*entry, at[&from]));
        }
    }
    Ok(best)
}

/// The ways to walk the automaton with its loops taken once: an upper bound
/// on what a backtracking engine tries at one start, loops aside.
fn paths(
    automaton: &mut Automaton,
    loops: &Loops,
    meet: &[bool],
    first: &[usize],
) -> Result<u64, Out> {
    let n = loops.next.len();
    let classes = automaton.classes.len();
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); n];
    for p in 0..n {
        members[loops.component[p]].push(p);
    }
    // Component numbers are reverse topological: exits are already known.
    let mut value = vec![1_u64; n];
    let at = |automaton: &mut Automaton, value: &[u64], exits: &[usize]| {
        automaton.charge(exits.len() * exits.len() + 1)?;
        let class = &automaton.class;
        let most = exits.iter().map(|&q| {
            exits
                .iter()
                .filter(|&&r| meet[class[q] * classes + class[r]])
                .fold(0_u64, |sum, &r| {
                    sum.saturating_add(value[loops.component[r]])
                })
        });
        Ok::<u64, Out>(most.max().unwrap_or(1).max(1))
    };
    for component in 0..n {
        let mut exits = BTreeSet::new();
        for &p in &members[component] {
            automaton.charge(loops.next[p].len())?;
            exits.extend(
                loops.next[p]
                    .iter()
                    .filter(|&&q| loops.component[q] != component),
            );
        }
        let exits: Vec<usize> = exits.into_iter().collect();
        value[component] = at(automaton, &value, &exits)?;
    }
    let first: Vec<usize> = first
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    at(automaton, &value, &first)
}

/// A loop that a search can enter from many starts and then fail in.
///
/// A start reaches the loop through a prefix. If some character of every
/// prefix cannot be read by the loop, the run one start reads ends before the
/// next start's begins, and the whole search is linear.
fn rescan(
    automaton: &mut Automaton,
    loops: &Loops,
    meet: &[bool],
    whole: &Fragment,
    can_fail: bool,
) -> Result<Option<usize>, Out> {
    let n = loops.next.len();
    let classes = automaton.classes.len();
    let accepts: BTreeSet<usize> = whole.last.iter().copied().collect();
    let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for p in (0..n).filter(|&p| loops.cyclic[p]) {
        members.entry(loops.component[p]).or_default().push(p);
    }
    for (component, inside) in members {
        // Once a match is certain, a search does not go on to another start.
        if !can_fail && inside.iter().all(|p| accepts.contains(p)) {
            continue;
        }
        let mut alphabet = vec![false; classes];
        automaton.charge(inside.len() * classes + n)?;
        for &p in &inside {
            for (c, read) in alphabet.iter_mut().enumerate() {
                *read |= meet[automaton.class[p] * classes + c];
            }
        }
        let mut seen = vec![false; n];
        let mut queue: Vec<usize> = whole.first.clone();
        while let Some(p) = queue.pop() {
            automaton.charge(loops.next[p].len() + 1)?;
            if !alphabet[automaton.class[p]] || std::mem::replace(&mut seen[p], true) {
                continue;
            }
            if loops.component[p] == component {
                return Ok(Some(p));
            }
            queue.extend(&loops.next[p]);
        }
    }
    Ok(None)
}

/// Is every match tied to the start of the text?
fn anchored(ast: &Ast, root: usize) -> bool {
    let mut open = vec![root];
    while let Some(node) = open.pop() {
        match &ast.nodes[node].kind {
            Kind::Assert(Assertion::TextStart) => {}
            Kind::Concat(items) if !items.is_empty() => open.push(items[0]),
            Kind::Capture { child, .. } => open.push(*child),
            Kind::Alt(branches) => open.extend(branches),
            _ => return false,
        }
    }
    true
}

/// Is there a test, other than a line start at the very front, that can stop
/// a match?
fn has_test(ast: &Ast, root: usize) -> bool {
    let mut front = root;
    loop {
        match &ast.nodes[front].kind {
            Kind::Concat(items) if !items.is_empty() => front = items[0],
            Kind::Capture { child, .. } => front = *child,
            _ => break,
        }
    }
    let mut open = vec![root];
    while let Some(node) = open.pop() {
        let kind = &ast.nodes[node].kind;
        let leading = node == front
            && matches!(
                kind,
                Kind::Assert(Assertion::LineStart { .. } | Assertion::LineStartCrlf)
            );
        if matches!(kind, Kind::Assert(_)) && !leading {
            return true;
        }
        open.extend(children(kind));
    }
    false
}

/// One model's answer, and whether any count was modelled.
fn analyse_model(
    ast: &Ast,
    root: usize,
    search: bool,
    model: Model,
    facts: &Facts,
) -> Result<(Exposure, bool), Out> {
    let mut automaton = Automaton {
        empty_ways: 1,
        ..Automaton::default()
    };
    let whole = build(ast, root, model, facts, &mut automaton)?;
    let approximated = automaton.approximated;
    let loops = loops(&automaton);
    let meet = meets(&mut automaton)?;
    let exposed = match exponential(&mut automaton, &loops, &meet)? {
        Some(p) => Some(p),
        None => automaton.ambiguous_empty,
    };
    if let Some(p) = exposed {
        let span = automaton.span[p].clone();
        return Ok((Exposure::Exponential { span }, approximated));
    }
    if let Some((degree, p)) = polynomial(&mut automaton, &loops)? {
        let span = automaton.span[p].clone();
        let found = Exposure::Polynomial {
            degree,
            at_least: false,
            span,
        };
        return Ok((found, approximated));
    }
    let retried = search && !anchored(ast, root);
    if retried {
        let can_fail = approximated || has_test(ast, root);
        if let Some(p) = rescan(&mut automaton, &loops, &meet, &whole, can_fail)? {
            let span = automaton.span[p].clone();
            return Ok((Exposure::Rescan { span }, approximated));
        }
    }
    // No growth found. What is left is the constant factor.
    let ways =
        paths(&mut automaton, &loops, &meet, &whole.first)?.saturating_mul(automaton.empty_ways);
    let looping = loops.cyclic.iter().any(|&c| c);
    let length = automaton.class.len() as u64 + if looping { LOOP_LENGTH } else { 0 };
    let cap = if retried {
        MAX_SEARCH_ATTEMPT_WORK
    } else {
        MAX_ATTEMPT_WORK
    };
    // With one way, an attempt is no more than its length.
    let costly = ways > 1 && ways.saturating_mul(length) > cap;
    if ways > MAX_PATHS || costly {
        return Ok((Exposure::NotAnalysed, approximated));
    }
    Ok((Exposure::NoneFound, approximated))
}

/// Analyse the tree under `root`, used as a search or anchored at the start.
pub(crate) fn analyse(ast: &Ast, root: usize, search: bool) -> Exposure {
    let facts = facts(ast);
    let run = |model| analyse_model(ast, root, search, model, &facts);
    let Ok((over, approximated)) = run(Model::Over) else {
        return Exposure::NotAnalysed;
    };
    if !approximated {
        return over;
    }
    let span = match &over {
        Exposure::Exponential { span }
        | Exposure::Polynomial { span, .. }
        | Exposure::Rescan { span } => span.clone(),
        _ => return over,
    };
    // The model has more paths than the regex. State only what the copies,
    // which have fewer, show as well.
    match (run(Model::Under), over) {
        (Ok((found @ Exposure::Exponential { .. }, _)), _) => found,
        (Ok((Exposure::Polynomial { degree, span, .. }, _)), _) => Exposure::Polynomial {
            degree,
            at_least: true,
            span,
        },
        (Ok((found @ Exposure::Rescan { .. }, _)), Exposure::Rescan { .. }) => found,
        _ => Exposure::Possible { span },
    }
}
