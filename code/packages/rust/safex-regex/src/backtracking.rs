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
//! ## What it is not
//!
//! It reads structure only. Positions such as `^` are ignored, large counted
//! repetitions are shortened to a few copies, and whether a suffix actually
//! makes the engine fail is not decided. Engines also optimise some shapes
//! away. So a report means "this structure can blow up", and no report means
//! **nothing was found**, never "safe".

use crate::ast::{Assertion, Ast, Kind};
use crate::ranges::{self, Ranges};
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

/// Positions beyond this are not analysed.
const MAX_POSITIONS: usize = 256;
/// Elementary steps over the whole analysis.
const MAX_WORK: u64 = 2_000_000;
/// Copies of a counted repetition that are written out.
const COPIES: u32 = 3;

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
        /// Bytes of the pattern.
        span: Range<usize>,
    },
    /// A search that retries a failing loop from every start: n^2.
    Rescan {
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
}

struct Fragment {
    nullable: bool,
    first: Vec<usize>,
    last: Vec<usize>,
}

impl Fragment {
    fn empty() -> Self {
        Self {
            nullable: true,
            first: Vec::new(),
            last: Vec::new(),
        }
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
        Ok(Fragment {
            nullable: a.nullable && b.nullable,
            first: a.first,
            last,
        })
    }

    fn looped(&mut self, x: Fragment, at_least_once: bool) -> Result<Fragment, Out> {
        self.link(&x.last, &x.first)?;
        Ok(Fragment {
            nullable: x.nullable || !at_least_once,
            ..x
        })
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

/// Build the position automaton with an explicit stack. A counted repetition
/// is written out: `x{2,4}` as `x x (x (x)?)?`, `x{2,}` as `x x+`.
fn build(ast: &Ast, automaton: &mut Automaton) -> Result<Fragment, Out> {
    let mut done: Vec<Fragment> = Vec::new();
    let mut tasks = vec![Task::Enter(ast.root)];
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
                        let fixed = (*min).min(COPIES);
                        // Tasks are a stack, so they are pushed last first.
                        match max {
                            None => {
                                let copies = fixed.max(1);
                                tasks.push(Task::Join(copies as usize));
                                tasks.push(Task::Loop(*min > 0));
                                tasks.push(Task::Enter(*child));
                                for _ in 1..copies {
                                    tasks.push(Task::Enter(*child));
                                }
                            }
                            Some(max) => {
                                let optional = (max - min).min(COPIES);
                                tasks.push(Task::Join(fixed as usize + usize::from(optional > 0)));
                                // Innermost first: (x (x)?)?
                                if optional > 0 {
                                    tasks.push(Task::Optional);
                                    for _ in 1..optional {
                                        tasks.push(Task::Join(2));
                                        tasks.push(Task::Optional);
                                    }
                                    for _ in 0..optional {
                                        tasks.push(Task::Enter(*child));
                                    }
                                }
                                for _ in 0..fixed {
                                    tasks.push(Task::Enter(*child));
                                }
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
                    first: Vec::new(),
                    last: Vec::new(),
                };
                for part in parts {
                    automaton.charge(part.first.len() + part.last.len())?;
                    either.nullable |= part.nullable;
                    either.first.extend(part.first);
                    either.last.extend(part.last);
                }
                done.push(either);
            }
            Task::Loop(at_least_once) => {
                let x = done.pop().ok_or(Out)?;
                done.push(automaton.looped(x, at_least_once)?);
            }
            Task::Optional => {
                let mut x = done.pop().ok_or(Out)?;
                x.nullable = true;
                done.push(x);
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

/// Two different loops over the same text?
fn exponential(automaton: &mut Automaton, loops: &Loops) -> Result<Option<usize>, Out> {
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
    let mut meet = vec![false; classes * classes];
    for a in 0..classes {
        for b in 0..classes {
            automaton.charge(automaton.classes[a].len() + automaton.classes[b].len())?;
            meet[a * classes + b] = ranges::overlaps(&automaton.classes[a], &automaton.classes[b]);
        }
    }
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

/// Is there a test at the start of every match (`^`, `\A`)?
fn anchored(ast: &Ast) -> bool {
    let mut node = ast.root;
    loop {
        match &ast.nodes[node].kind {
            Kind::Assert(Assertion::TextStart) => return true,
            Kind::Concat(items) if !items.is_empty() => node = items[0],
            Kind::Capture { child, .. } => node = *child,
            _ => return false,
        }
    }
}

fn analyse_or_stop(ast: &Ast, search: bool) -> Result<Exposure, Out> {
    let mut automaton = Automaton::default();
    let whole = build(ast, &mut automaton)?;
    let loops = loops(&automaton);
    if let Some(p) = exponential(&mut automaton, &loops)? {
        return Ok(Exposure::Exponential {
            span: automaton.span[p].clone(),
        });
    }
    if let Some((degree, p)) = polynomial(&mut automaton, &loops)? {
        return Ok(Exposure::Polynomial {
            degree,
            span: automaton.span[p].clone(),
        });
    }
    if search && !anchored(ast) {
        let tested_after = ast
            .nodes
            .iter()
            .any(|n| matches!(n.kind, Kind::Assert(Assertion::TextEnd)));
        // A loop a match starts in, which must still be followed by
        // something that can fail.
        let retried = whole
            .first
            .iter()
            .find(|&&p| loops.cyclic[p] && (tested_after || !whole.last.contains(&p)));
        if let Some(&p) = retried {
            return Ok(Exposure::Rescan {
                span: automaton.span[p].clone(),
            });
        }
    }
    Ok(Exposure::NoneFound)
}

/// Analyse a parsed pattern, used as a search or anchored at the start.
pub(crate) fn analyse(ast: &Ast, search: bool) -> Exposure {
    analyse_or_stop(ast, search).unwrap_or(Exposure::NotAnalysed)
}
