//! # Does a separated list split one way only? (SAFEX20 §7.5)
//!
//! `X, repeated, separated by S` reads a text as items with separators
//! between them. A consumer of that text often finds the items again by
//! cutting at `S`. The two agree only if the list splits **one way**:
//!
//! ```text
//!   list of dates, separated by "-"
//!   text             2024-01-02
//!   the list reads   "2024-01-02"
//!   a cut at "-"     "2024" | "01" | "02"      an item the list never held
//! ```
//!
//! ## The property
//!
//! A list is **split-ambiguous** when some list text `T` has a reading `R`
//! (items and separators) such that either
//!
//! - **(cut)** a non-empty piece of `T` that matches `S` holds at least one
//!   character of an item of `R`; or
//! - **(readings)** `T` has a second reading whose items are elsewhere.
//!
//! A match of `S` that lies wholly inside a separator does not count.
//!
//! When neither `X` nor `S` can match the empty text, *readings* implies
//! *cut*: at the first place two readings differ, a separator of one of them
//! reaches into an item of the other. So the second, more expensive search
//! runs only when one of the two can match nothing.
//!
//! ## The search
//!
//! `X` and `S` are lowered to the VM's IR, and the list is written out as one
//! nondeterministic automaton, with its bounds, and with a **mark** where an
//! item begins and ends. Then two readers run over the same characters,
//! breadth first, so the first accepting state gives a short witness. (It is
//! not always the shortest list text: the search counts the characters around
//! the list too, and the cut search runs before the readings search.)
//!
//! | Search | Reader 1 | Reader 2 |
//! |---|---|---|
//! | cut | the list | `S` alone, started at any place; it must take an item character |
//! | readings | the list | the list; their marks must differ somewhere |
//!
//! This is the squared automaton of `safex-vm`'s ambiguity check. That check
//! cannot be used as it is: it tells readings apart by captures, and the VM
//! refuses a capture inside a repetition.
//!
//! ## Look-arounds
//!
//! `after`, `before`, `as a whole word` and `text up to` are facts about the
//! text, so both readers share them. A look-behind is carried as the set of
//! automaton states reached by every start so far. A look-ahead becomes an
//! **obligation**: a set carried forward until the text settles it.
//!
//! The list is judged **by itself**, inside any surrounding text: characters
//! may come before it (for `after`) and after it (for `before`). The pattern
//! around the list may rule such text out, so this can refuse a list that is
//! harmless where it stands. It cannot accept one that is not.
//!
//! ## A cheaper question first
//!
//! A look-around or a position test can only *narrow* what matches. Ignore
//! them all and the item and the separator match at least as much, so every
//! split the real list has, this looser one has too. If the looser list
//! splits one way, the real one does, and the search is over. Only when it
//! does not is the list searched as written.
//!
//! This matters: `host_name` begins with "not before 254 name characters",
//! which makes the exact search count every position of every item, several
//! million steps. Without it the list at `,` takes a few thousand.
//!
//! ## Cost
//!
//! With `n` states in the written-out list and `m` in `S`, the *cut* search
//! visits `O(n × m)` states and the *readings* search `O(n²)`, each times the
//! distinct look-around sets met, which can be exponential in a window's
//! size. Every state, step and byte kept is charged, and running out is
//! [`Outcome::NotAnalysed`], which the compiler reports as an error.

use safex_vm::ir::{NodeId, NodeKind, Pattern, PositionKind};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::rc::Rc;

/// The most states of one written-out list.
const MAX_STATES: usize = 1 << 17;

/// The work and memory left, shared by every list of one pattern.
pub(crate) struct Budget {
    pub steps: u64,
    pub bytes: u64,
}

/// A budget ran out, or the list holds something the search cannot read.
#[derive(Debug)]
pub(crate) struct Exhausted;

pub(crate) type Done<T> = Result<T, Exhausted>;

impl Budget {
    pub(crate) fn step(&mut self, n: usize) -> Done<()> {
        crate::work::tick(n);
        self.steps = self.steps.checked_sub(n as u64).ok_or(Exhausted)?;
        Ok(())
    }

    pub(crate) fn keep(&mut self, n: usize) -> Done<()> {
        self.bytes = self.bytes.checked_sub(n as u64).ok_or(Exhausted)?;
        Ok(())
    }
}

/// Two splits of one text.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Witness {
    /// The list text.
    pub text: String,
    /// The items as the list reads it.
    pub listed: Vec<String>,
    /// The other split.
    pub other: Vec<String>,
    /// The other split is a cut at the separator, not a second reading.
    pub cut: bool,
    /// The characters the text needs before it and after it, for a
    /// look-around; usually none.
    pub around: (String, String),
}

/// What the check concluded.
#[derive(Debug)]
pub(crate) enum Outcome {
    OneWay,
    TwoWays(Box<Witness>),
    NotAnalysed,
}

/// The list to judge.
pub(crate) struct List<'a> {
    pub item: &'a Pattern,
    pub separator: &'a Pattern,
    pub bounds: (u32, Option<u32>),
    /// The text is one line, so it holds no CR and no LF.
    pub one_line: bool,
}

// ---------------------------------------------------------------------------
// The automaton
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Edge {
    Free,
    Test(PositionKind),
    /// Look-around number `n`.
    Window(usize),
    /// An item begins or ends.
    Mark,
    /// One character of set number `n`.
    Read(usize),
}

#[derive(Clone, Copy)]
struct Window {
    behind: bool,
    negated: bool,
    start: u32,
    accept: u32,
}

#[derive(Default)]
struct Nfa {
    states: Vec<Vec<(Edge, u32)>>,
    /// Is the state inside a copy of the item?
    in_item: Vec<bool>,
    sets: Vec<Vec<(u32, u32)>>,
    set_ids: HashMap<Vec<(u32, u32)>, usize>,
    windows: Vec<Window>,
    building_item: bool,
}

impl Nfa {
    fn state(&mut self, budget: &mut Budget) -> Done<u32> {
        if self.states.len() >= MAX_STATES {
            return Err(Exhausted);
        }
        budget.step(1)?;
        budget.keep(96)?;
        self.states.push(Vec::new());
        self.in_item.push(self.building_item);
        u32::try_from(self.states.len() - 1).map_err(|_| Exhausted)
    }

    fn edge(&mut self, from: u32, edge: Edge, to: u32) {
        self.states[from as usize].push((edge, to));
    }

    /// A new state reached from `from` over `edge`.
    fn then(&mut self, budget: &mut Budget, from: u32, edge: Edge) -> Done<u32> {
        let to = self.state(budget)?;
        self.edge(from, edge, to);
        Ok(to)
    }

    fn set(&mut self, budget: &mut Budget, ranges: &[(u32, u32)]) -> Done<usize> {
        budget.step(1 + ranges.len())?;
        if let Some(&id) = self.set_ids.get(ranges) {
            return Ok(id);
        }
        budget.keep(32 * ranges.len() + 64)?;
        self.sets.push(ranges.to_vec());
        self.set_ids.insert(ranges.to_vec(), self.sets.len() - 1);
        Ok(self.sets.len() - 1)
    }

    fn literal(&mut self, budget: &mut Budget, from: u32, text: &str) -> Done<u32> {
        let mut at = from;
        for c in text.chars() {
            let set = self.set(budget, &[(c.into(), c.into())])?;
            at = self.then(budget, at, Edge::Read(set))?;
        }
        Ok(at)
    }

    fn window(&mut self, behind: bool, negated: bool, (start, accept): (u32, u32)) -> usize {
        self.windows.push(Window {
            behind,
            negated,
            start,
            accept,
        });
        self.windows.len() - 1
    }

    /// Write node `id` out from `from`; the returned state is where it ends.
    ///
    /// Recursion follows the IR, whose depth the VM has already bounded.
    fn node(
        &mut self,
        budget: &mut Budget,
        pattern: &Pattern,
        id: NodeId,
        from: u32,
        depth: usize,
    ) -> Done<u32> {
        let node = pattern.nodes.get(id.0).ok_or(Exhausted)?;
        let depth = depth.checked_sub(1).ok_or(Exhausted)?;
        budget.step(1)?;
        Ok(match &node.kind {
            NodeKind::Literal { text, .. } => self.literal(budget, from, text)?,
            NodeKind::Set { ranges } => {
                let set = self.set(budget, ranges)?;
                self.then(budget, from, Edge::Read(set))?
            }
            NodeKind::Seq(children) => {
                let mut at = from;
                for &child in children {
                    at = self.node(budget, pattern, child, at, depth)?;
                }
                at
            }
            NodeKind::Choice(children) => {
                let exit = self.state(budget)?;
                for &child in children {
                    let entry = self.then(budget, from, Edge::Free)?;
                    let end = self.node(budget, pattern, child, entry, depth)?;
                    self.edge(end, Edge::Free, exit);
                }
                exit
            }
            NodeKind::Repeat {
                child, min, max, ..
            } => {
                let mut at = from;
                for _ in 0..*min {
                    budget.step(1)?;
                    at = self.node(budget, pattern, *child, at, depth)?;
                }
                match max {
                    None => {
                        let top = self.then(budget, at, Edge::Free)?;
                        let end = self.node(budget, pattern, *child, top, depth)?;
                        self.edge(end, Edge::Free, top);
                        self.then(budget, top, Edge::Free)?
                    }
                    Some(max) => {
                        let exit = self.state(budget)?;
                        for _ in *min..*max {
                            self.edge(at, Edge::Free, exit);
                            at = self.node(budget, pattern, *child, at, depth)?;
                        }
                        self.edge(at, Edge::Free, exit);
                        exit
                    }
                }
            }
            NodeKind::Capture { child, .. } => self.node(budget, pattern, *child, from, depth)?,
            NodeKind::Position(kind) => self.then(budget, from, Edge::Test(*kind))?,
            NodeKind::Context {
                behind,
                negated,
                child,
            } => {
                let start = self.state(budget)?;
                let accept = self.node(budget, pattern, *child, start, depth)?;
                let window = self.window(*behind, *negated, (start, accept));
                self.then(budget, from, Edge::Window(window))?
            }
            // Read on while no stop begins here; leave where one does.
            NodeKind::ScanUpTo { stops, include } => {
                let start = self.state(budget)?;
                let accept = self.state(budget)?;
                for stop in stops {
                    let entry = self.then(budget, start, Edge::Free)?;
                    let end = self.literal(budget, entry, stop)?;
                    self.edge(end, Edge::Free, accept);
                }
                let here = self.window(false, false, (start, accept));
                let not_here = self.window(false, true, (start, accept));
                let top = self.then(budget, from, Edge::Free)?;
                let going = self.then(budget, top, Edge::Window(not_here))?;
                let any = self.set(budget, &[(0, 0xD7FF), (0xE000, 0x10_FFFF)])?;
                self.edge(going, Edge::Read(any), top);
                let found = self.then(budget, top, Edge::Window(here))?;
                if *include {
                    let exit = self.state(budget)?;
                    for stop in stops {
                        let entry = self.then(budget, found, Edge::Free)?;
                        let end = self.literal(budget, entry, stop)?;
                        self.edge(end, Edge::Free, exit);
                    }
                    exit
                } else {
                    found
                }
            }
            // This front end lowers to none of these. Failing the list check
            // is an error (`SFX-LIM-007`), so a list holding one is refused
            // rather than passed unjudged.
            NodeKind::SameText { .. }
            | NodeKind::Nested { .. }
            | NodeKind::Intersect(_)
            | NodeKind::Except { .. }
            | NodeKind::NotInM1(_) => return Err(Exhausted),
        })
    }

    /// One marked copy of the item.
    fn item(&mut self, budget: &mut Budget, list: &List<'_>, from: u32) -> Done<u32> {
        self.building_item = true;
        let start = self.then(budget, from, Edge::Mark)?;
        let pattern = list.item;
        let end = self.node(budget, pattern, pattern.root, start, DEPTH)?;
        self.building_item = false;
        self.then(budget, end, Edge::Mark)
    }

    fn separator(&mut self, budget: &mut Budget, list: &List<'_>, from: u32) -> Done<u32> {
        let pattern = list.separator;
        self.node(budget, pattern, pattern.root, from, DEPTH)
    }

    /// Can `accept` be reached from `from` without reading, conditions aside?
    fn may_be_empty(&self, budget: &mut Budget, from: u32, accept: u32) -> Done<bool> {
        let mut seen = HashSet::new();
        let mut stack = vec![from];
        while let Some(at) = stack.pop() {
            if at == accept {
                return Ok(true);
            }
            budget.step(1)?;
            for &(edge, to) in &self.states[at as usize] {
                if !matches!(edge, Edge::Read(_)) && seen.insert(to) {
                    stack.push(to);
                }
            }
        }
        Ok(false)
    }
}

/// Deeper than any IR the VM accepts.
const DEPTH: usize = 1024;

// ---------------------------------------------------------------------------
// The alphabet
// ---------------------------------------------------------------------------

/// What a position test can tell about the character after a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Next {
    Cr,
    Lf,
    Other,
    End,
}

/// The same about the character before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Before {
    Start,
    Cr,
    Lf,
    Other,
}

/// The VM's `holds`, for the position tests SafeX lowers to.
fn holds(kind: PositionKind, before: Before, next: Next) -> Done<bool> {
    Ok(match kind {
        PositionKind::StartOfText => before == Before::Start,
        PositionKind::EndOfText => next == Next::End,
        PositionKind::StartOfLine(_) => {
            matches!(before, Before::Start | Before::Lf)
                || (before == Before::Cr && next != Next::Lf)
        }
        PositionKind::EndOfLine(_) => {
            matches!(next, Next::End | Next::Cr) || (next == Next::Lf && before != Before::Cr)
        }
        _ => return Err(Exhausted),
    })
}

/// Characters no set tells apart.
struct Class {
    example: char,
    next: Next,
}

struct Alphabet {
    /// The most readable first.
    classes: Vec<Class>,
    /// For each set, the classes in it, as bits.
    sets: Vec<Vec<u64>>,
    /// Where each run of characters of one class begins, and the class.
    of: Vec<(u32, Option<usize>)>,
}

/// Which ranges make the most readable witness, best first.
const READABLE: [(u32, u32); 6] = [
    (97, 122),
    (48, 57),
    (65, 90),
    (33, 126),
    (32, 32),
    (0, 0x10_FFFF),
];

impl Alphabet {
    fn new(budget: &mut Budget, sets: &[Vec<(u32, u32)>], one_line: bool) -> Done<Self> {
        // The points at which membership of some set can change.
        let mut cuts = vec![0, 10, 11, 13, 14, 0xD800, 0xE000, 0x11_0000];
        for &(low, high) in sets.iter().flatten() {
            budget.step(1)?;
            cuts.push(low);
            cuts.push(high + 1);
        }
        cuts.sort_unstable();
        cuts.dedup();
        let pieces = cuts.len() - 1;
        let words = sets.len().div_ceil(64).max(1);
        budget.keep(pieces.saturating_mul(8 * words + 32))?;
        let mut member = vec![vec![0_u64; words]; pieces];
        for (s, set) in sets.iter().enumerate() {
            for &(low, high) in set {
                let from = cuts.partition_point(|&c| c < low);
                let to = cuts.partition_point(|&c| c <= high);
                budget.step(to - from)?;
                for piece in &mut member[from..to] {
                    piece[s / 64] |= 1 << (s % 64);
                }
            }
        }
        // Pieces in the same sets, with the same effect on positions, are one.
        let mut found: BTreeMap<(Vec<u64>, Next), (usize, u32)> = BTreeMap::new();
        budget.keep(pieces.saturating_mul(8 * words + 32))?;
        let mut kinds = Vec::with_capacity(pieces);
        for (i, bits) in member.into_iter().enumerate() {
            let (low, high) = (cuts[i], cuts[i + 1] - 1);
            let next = match low {
                10 => Next::Lf,
                13 => Next::Cr,
                _ => Next::Other,
            };
            if low == 0xD800 || (one_line && next != Next::Other) {
                kinds.push((low, None));
                continue;
            }
            let best = READABLE
                .iter()
                .enumerate()
                .find_map(|(rank, &(from, to))| {
                    let c = low.max(from);
                    (c <= high.min(to)).then_some((rank, c))
                })
                .ok_or(Exhausted)?;
            budget.step(words)?;
            kinds.push((low, Some((bits.clone(), next))));
            found
                .entry((bits, next))
                .and_modify(|old| *old = (*old).min(best))
                .or_insert(best);
        }
        let mut ordered: Vec<_> = found.into_iter().collect();
        ordered.sort_by_key(|&(_, best)| best);
        let width = ordered.len().div_ceil(64).max(1);
        budget.keep(sets.len().saturating_mul(8 * width))?;
        let mut of_set = vec![vec![0_u64; width]; sets.len()];
        let mut classes = Vec::with_capacity(ordered.len());
        let keys: Vec<(Vec<u64>, Next)> = ordered.iter().map(|(key, _)| key.clone()).collect();
        for (c, ((bits, next), (_, example))) in ordered.into_iter().enumerate() {
            for (s, set) in of_set.iter_mut().enumerate() {
                if bits[s / 64] & (1 << (s % 64)) != 0 {
                    set[c / 64] |= 1 << (c % 64);
                }
            }
            budget.step(sets.len())?;
            classes.push(Class {
                example: char::from_u32(example).ok_or(Exhausted)?,
                next,
            });
        }
        let number: BTreeMap<&(Vec<u64>, Next), usize> =
            keys.iter().enumerate().map(|(c, key)| (key, c)).collect();
        let of = kinds
            .into_iter()
            .map(|(low, key)| (low, key.and_then(|k| number.get(&k).copied())))
            .collect();
        Ok(Alphabet {
            classes,
            sets: of_set,
            of,
        })
    }
}

// ---------------------------------------------------------------------------
// The search
// ---------------------------------------------------------------------------

/// A number for each distinct list of numbers. 0 is the empty list.
struct Interned {
    lists: Vec<Rc<[u32]>>,
    ids: HashMap<Rc<[u32]>, u32>,
}

impl Interned {
    fn new() -> Self {
        let empty: Rc<[u32]> = Vec::new().into();
        Interned {
            lists: vec![empty.clone()],
            ids: HashMap::from([(empty, 0)]),
        }
    }

    fn id(&mut self, budget: &mut Budget, list: Vec<u32>) -> Done<u32> {
        budget.step(1 + list.len())?;
        if let Some(&id) = self.ids.get(list.as_slice()) {
            return Ok(id);
        }
        budget.keep(8 * list.len() + 96)?;
        let id = u32::try_from(self.lists.len()).map_err(|_| Exhausted)?;
        let list: Rc<[u32]> = list.into();
        self.lists.push(list.clone());
        self.ids.insert(list, id);
        Ok(id)
    }

    fn get(&self, id: u32) -> Rc<[u32]> {
        self.lists[id as usize].clone()
    }
}

/// Where a reader stops between two characters.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stop {
    /// It may read a character of `set` here, from inside an item or not.
    Read { set: usize, to: u32, in_item: bool },
    /// The end of what it reads.
    Accept,
}

/// One way for a reader to get to a [`Stop`].
#[derive(Clone)]
struct Leaf {
    stop: Stop,
    /// Item boundaries passed on the way.
    marks: u32,
    /// Look-aheads taken on, as (window, set of states) pairs.
    owes: Vec<u32>,
}

/// Reader 1 and reader 2 are not in a list yet.
const BEFORE_LIST: u32 = u32::MAX;
/// The list has ended; the text goes on.
const FINISHED: u32 = u32::MAX - 1;
/// The separator of a cut has not started.
const IDLE: u32 = u32::MAX - 2;
/// The separator of a cut has matched, holding an item character.
const CUT: u32 = u32::MAX - 3;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct State {
    one: u32,
    /// The second reader. In the cut search, a running separator is
    /// `state << 1 | it holds an item character`.
    two: u32,
    differ: bool,
    before: Before,
    /// The look-behinds' sets.
    behind: u32,
    /// The look-aheads owed.
    owes: u32,
}

/// How a state was reached: what happened at the position before `read`.
#[derive(Clone, Copy)]
struct Back {
    parent: usize,
    read: Option<char>,
    marks: [u32; 2],
    /// The list, the cut's separator: began, ended, at this position.
    began: bool,
    cut_from: bool,
    cut_to: bool,
}

/// What the second reader does at one position.
#[derive(Clone)]
struct Second {
    leaf: Option<Leaf>,
    /// For a cut: the separator starts here; it ends here.
    from: bool,
    to: bool,
}

struct Search<'a> {
    nfa: &'a Nfa,
    alphabet: &'a Alphabet,
    budget: &'a mut Budget,
    /// The list's first and last states.
    list: (u32, u32),
    /// The same for the separator alone.
    cut: (u32, u32),
    /// Is it the cut search?
    cutting: bool,
    /// Pass every look-around and position test (see the module docs).
    loose: bool,
    behinds: Vec<usize>,
    /// May characters follow the list?
    after: bool,
    interned: Interned,
    closures: HashMap<(u32, Before, Next, u32), Rc<Vec<Leaf>>>,
}

/// Which look-behinds hold at a position, as a list of window numbers.
type Held = u32;

impl Search<'_> {
    /// The states of window `raw`, closed under what needs no character:
    /// whether it accepts here, and what it can read.
    fn window_closure(
        &mut self,
        window: usize,
        raw: &[u32],
        fresh: bool,
        before: Before,
        next: Next,
    ) -> Done<(bool, Vec<(usize, u32)>)> {
        let Window { start, accept, .. } = self.nfa.windows[window];
        let mut stack: Vec<u32> = raw.to_vec();
        if fresh {
            stack.push(start);
        }
        let mut seen: HashSet<u32> = stack.iter().copied().collect();
        let (mut accepts, mut reads) = (false, Vec::new());
        while let Some(at) = stack.pop() {
            self.budget.step(1)?;
            accepts |= at == accept;
            for &(edge, to) in &self.nfa.states[at as usize] {
                let free = match edge {
                    Edge::Free => true,
                    Edge::Test(kind) => holds(kind, before, next)?,
                    Edge::Read(set) => {
                        reads.push((set, to));
                        false
                    }
                    // A window holds neither.
                    Edge::Window(_) | Edge::Mark => return Err(Exhausted),
                };
                if free && seen.insert(to) {
                    stack.push(to);
                }
            }
        }
        Ok((accepts, reads))
    }

    /// The class of `c`.
    fn class_of(&self, c: char) -> Option<usize> {
        self.alphabet
            .of
            .get(
                self.alphabet
                    .of
                    .partition_point(|&(low, _)| low <= c.into())
                    - 1,
            )
            .and_then(|&(_, class)| class)
    }

    /// The longest non-empty match of the separator that starts at character
    /// `from` of `text`, as the number of characters before its end.
    fn longest_cut(&mut self, text: &[char], from: usize) -> Done<Option<usize>> {
        let next_of = |at: usize| match text.get(at) {
            None => Next::End,
            Some('\r') => Next::Cr,
            Some('\n') => Next::Lf,
            Some(_) => Next::Other,
        };
        let (mut before, mut behind) = (Before::Start, 0);
        for (at, &c) in text.iter().enumerate().take(from) {
            let class = self.class_of(c).ok_or(Exhausted)?;
            (_, behind) = self.look_behind(behind, before, next_of(at), Some(class))?;
            before = before_of(next_of(at));
        }
        // Where each running separator is, and what it owes.
        let mut live: Vec<(u32, Vec<u32>)> = vec![(self.cut.0, Vec::new())];
        // Matches that have ended but still owe a look-ahead.
        let mut owing: Vec<(usize, Vec<u32>)> = Vec::new();
        let mut best = None;
        for at in from..=text.len() {
            let next = next_of(at);
            let class = match text.get(at) {
                Some(&c) => Some(self.class_of(c).ok_or(Exhausted)?),
                None => None,
            };
            let (held, after) = self.look_behind(behind, before, next, class)?;
            let mut going: BTreeSet<(u32, Vec<u32>)> = BTreeSet::new();
            let mut ended = Vec::new();
            for (state, owes) in std::mem::take(&mut live) {
                for leaf in self.closure(state, self.cut.1, before, next, held)?.iter() {
                    self.budget.step(1)?;
                    let mut all = owes.clone();
                    all.extend_from_slice(&leaf.owes);
                    match leaf.stop {
                        Stop::Accept if at > from => ended.push((at, all)),
                        Stop::Accept => {}
                        Stop::Read { set, to, .. } => {
                            let Some(c) = class else { continue };
                            if self.alphabet.sets[set][c / 64] & (1 << (c % 64)) == 0 {
                                continue;
                            }
                            if let Some(left) = self.pay(&all, before, next, class)? {
                                going.insert((to, self.interned.get(left).to_vec()));
                            }
                        }
                    }
                }
            }
            for (end, owes) in owing.drain(..).chain(ended).collect::<Vec<_>>() {
                if let Some(left) = self.pay(&owes, before, next, class)? {
                    if left == 0 {
                        best = best.max(Some(end));
                    } else {
                        owing.push((end, self.interned.get(left).to_vec()));
                    }
                }
            }
            live = going.into_iter().collect();
            behind = after;
            before = before_of(next);
        }
        Ok(best)
    }

    /// The pieces a consumer gets by cutting `text` at every match of the
    /// separator, the leftmost first and the longest there.
    fn consumer(&mut self, text: &str) -> Done<Vec<String>> {
        let chars: Vec<char> = text.chars().collect();
        let mut pieces = Vec::new();
        let (mut from, mut at) = (0, 0);
        while at < chars.len() {
            match self.longest_cut(&chars, at)? {
                Some(end) => {
                    pieces.push(chars[from..at].iter().collect());
                    from = end;
                    at = end;
                }
                None => at += 1,
            }
        }
        pieces.push(chars[from..].iter().collect());
        Ok(pieces)
    }

    /// The states reached by reading class `c`.
    fn advance(&mut self, reads: &[(usize, u32)], c: usize) -> Done<Vec<u32>> {
        self.budget.step(reads.len())?;
        let mut out: Vec<u32> = reads
            .iter()
            .filter(|&&(set, _)| self.alphabet.sets[set][c / 64] & (1 << (c % 64)) != 0)
            .map(|&(_, to)| to)
            .collect();
        out.sort_unstable();
        out.dedup();
        Ok(out)
    }

    /// Move the look-behinds past a position and a character of class `c`:
    /// which hold at the position, and their sets after it.
    fn look_behind(
        &mut self,
        behind: u32,
        before: Before,
        next: Next,
        c: Option<usize>,
    ) -> Done<(Held, u32)> {
        if self.behinds.is_empty() {
            return Ok((0, 0));
        }
        let held = self.interned.get(behind);
        let (mut true_here, mut after) = (Vec::new(), Vec::new());
        for i in 0..self.behinds.len() {
            let window = self.behinds[i];
            let raw = match held.get(i) {
                Some(&id) => self.interned.get(id),
                None => self.interned.get(0),
            };
            let (accepts, reads) = self.window_closure(window, &raw, true, before, next)?;
            if accepts {
                true_here.push(window as u32);
            }
            if let Some(c) = c {
                let set = self.advance(&reads, c)?;
                after.push(self.interned.id(self.budget, set)?);
            }
        }
        let true_here = self.interned.id(self.budget, true_here)?;
        let after = self.interned.id(self.budget, after)?;
        Ok((true_here, after))
    }

    /// Carry the look-aheads over a position and a character of class `c`, or
    /// the end of the text. `None` if one of them fails.
    fn pay(
        &mut self,
        owed: &[u32],
        before: Before,
        next: Next,
        c: Option<usize>,
    ) -> Done<Option<u32>> {
        let mut pairs: Vec<(u32, u32)> = Vec::new();
        for pair in owed.as_chunks::<2>().0 {
            let (window, raw) = (pair[0] as usize, self.interned.get(pair[1]));
            let negated = self.nfa.windows[window].negated;
            let (accepts, reads) = self.window_closure(window, &raw, false, before, next)?;
            if accepts {
                if negated {
                    return Ok(None);
                }
                continue;
            }
            let after = match c {
                Some(c) => self.advance(&reads, c)?,
                None => Vec::new(),
            };
            if after.is_empty() {
                if !negated {
                    return Ok(None);
                }
                continue;
            }
            pairs.push((window as u32, self.interned.id(self.budget, after)?));
        }
        pairs.sort_unstable();
        pairs.dedup();
        let flat = pairs.into_iter().flat_map(|(w, s)| [w, s]).collect();
        Ok(Some(self.interned.id(self.budget, flat)?))
    }

    /// Every way on from `from` without reading.
    fn closure(
        &mut self,
        from: u32,
        accept: u32,
        before: Before,
        next: Next,
        held: Held,
    ) -> Done<Rc<Vec<Leaf>>> {
        let key = (from, before, next, held);
        if let Some(known) = self.closures.get(&key) {
            return Ok(known.clone());
        }
        let true_here = self.interned.get(held);
        let mut leaves = Vec::new();
        let mut stack: Vec<(u32, u32, Vec<u32>)> = vec![(from, 0, Vec::new())];
        // Two different counts of marks are enough at one state with one
        // debt: whatever the other reader has, one of them differs from it.
        let mut seen: HashMap<(u32, Vec<u32>), (u32, bool)> = HashMap::new();
        while let Some((at, marks, owes)) = stack.pop() {
            self.budget.step(1 + owes.len())?;
            match seen.get_mut(&(at, owes.clone())) {
                Some((first, twice)) => {
                    if *first == marks || *twice {
                        continue;
                    }
                    *twice = true;
                }
                None => {
                    self.budget.keep(64 + 8 * owes.len())?;
                    seen.insert((at, owes.clone()), (marks, false));
                }
            }
            if at == accept {
                self.budget.keep(64 + 4 * owes.len())?;
                leaves.push(Leaf {
                    stop: Stop::Accept,
                    marks,
                    owes: owes.clone(),
                });
            }
            for &(edge, to) in &self.nfa.states[at as usize] {
                match edge {
                    Edge::Free => stack.push((to, marks, owes.clone())),
                    Edge::Mark => stack.push((to, marks + 1, owes.clone())),
                    Edge::Test(kind) => {
                        if self.loose || holds(kind, before, next)? {
                            stack.push((to, marks, owes.clone()));
                        }
                    }
                    Edge::Window(_) if self.loose => stack.push((to, marks, owes.clone())),
                    Edge::Window(n) => {
                        let window = self.nfa.windows[n];
                        let number = n as u32;
                        if window.behind {
                            if true_here.contains(&number) != window.negated {
                                stack.push((to, marks, owes.clone()));
                            }
                        } else {
                            let start = self.interned.id(self.budget, vec![window.start])?;
                            let mut more = owes.clone();
                            if !more.as_chunks::<2>().0.contains(&[number, start]) {
                                more.extend([number, start]);
                            }
                            stack.push((to, marks, more));
                        }
                    }
                    Edge::Read(set) => {
                        self.budget.keep(64 + 4 * owes.len())?;
                        leaves.push(Leaf {
                            stop: Stop::Read {
                                set,
                                to,
                                in_item: self.nfa.in_item[at as usize],
                            },
                            marks,
                            owes: owes.clone(),
                        });
                    }
                }
            }
        }
        let leaves = Rc::new(leaves);
        self.closures.insert(key, leaves.clone());
        Ok(leaves)
    }

    /// What a list reader can do at a position.
    fn reader(&mut self, at: u32, before: Before, next: Next, held: Held) -> Done<Rc<Vec<Leaf>>> {
        if at == FINISHED {
            return Ok(Rc::new(vec![Leaf {
                stop: Stop::Accept,
                marks: 0,
                owes: Vec::new(),
            }]));
        }
        self.closure(at, self.list.1, before, next, held)
    }

    fn seconds(&mut self, at: u32, before: Before, next: Next, held: Held) -> Done<Vec<Second>> {
        let plain = |leaf: Option<Leaf>| Second {
            leaf,
            from: false,
            to: false,
        };
        if !self.cutting {
            let leaves = self.reader(at, before, next, held)?;
            return Ok(leaves.iter().cloned().map(|l| plain(Some(l))).collect());
        }
        if at == CUT {
            return Ok(vec![plain(None)]);
        }
        let (from, start, touched) = if at == IDLE {
            (true, self.cut.0, false)
        } else {
            (false, at >> 1, at & 1 == 1)
        };
        let mut out = Vec::new();
        if from {
            out.push(plain(None));
        }
        for leaf in self.closure(start, self.cut.1, before, next, held)?.iter() {
            let to = leaf.stop == Stop::Accept;
            if to && !touched {
                continue;
            }
            out.push(Second {
                leaf: Some(leaf.clone()),
                from,
                to,
            });
        }
        Ok(out)
    }

    fn run(&mut self) -> Done<Option<(Vec<Back>, usize)>> {
        let prefix = !self.behinds.is_empty();
        let start = State {
            one: BEFORE_LIST,
            two: BEFORE_LIST,
            differ: false,
            before: Before::Start,
            behind: 0,
            owes: 0,
        };
        let root = Back {
            parent: 0,
            read: None,
            marks: [0, 0],
            began: false,
            cut_from: false,
            cut_to: false,
        };
        let mut backs = vec![root];
        let mut seen = HashSet::from([start]);
        let mut queue = VecDeque::from([(start, 0_usize)]);
        let classes = self.alphabet.classes.len();
        // Without look-arounds, only the kind of a character matters.
        let by_kind = self.loose || self.nfa.windows.is_empty();
        // A plain character first, so that a witness reads well.
        let kinds = [Next::Other, Next::Lf, Next::Cr].map(|next| {
            let of_kind = (0..classes)
                .filter(|&c| self.alphabet.classes[c].next == next)
                .collect::<Vec<usize>>();
            (next, of_kind)
        });
        while let Some((state, id)) = queue.pop_front() {
            let push = |search: &mut Self,
                        state: State,
                        back: Back,
                        backs: &mut Vec<Back>,
                        seen: &mut HashSet<State>,
                        queue: &mut VecDeque<(State, usize)>|
             -> Done<()> {
                search.budget.step(1)?;
                if seen.contains(&state) {
                    return Ok(());
                }
                search.budget.keep(4 * size_of::<(State, Back)>())?;
                seen.insert(state);
                queue.push_back((state, backs.len()));
                backs.push(back);
                Ok(())
            };
            // Before the list: read a character, or start the list here.
            let mut starts = vec![(state, false)];
            if state.one == BEFORE_LIST {
                let two = if self.cutting { IDLE } else { self.list.0 };
                starts = vec![(
                    State {
                        one: self.list.0,
                        two,
                        ..state
                    },
                    true,
                )];
                if prefix {
                    for c in 0..classes {
                        self.budget.step(1)?;
                        let (next, example) = {
                            let class = &self.alphabet.classes[c];
                            (class.next, class.example)
                        };
                        let (_, behind) =
                            self.look_behind(state.behind, state.before, next, Some(c))?;
                        let new = State {
                            before: before_of(next),
                            behind,
                            ..state
                        };
                        let back = Back {
                            parent: id,
                            read: Some(example),
                            ..root
                        };
                        push(self, new, back, &mut backs, &mut seen, &mut queue)?;
                    }
                }
            }
            for (state, began) in starts {
                let owed = self.interned.get(state.owes);
                // The end of the text.
                let (held, _) = self.look_behind(state.behind, state.before, Next::End, None)?;
                let ones = self.reader(state.one, state.before, Next::End, held)?;
                let twos = self.seconds(state.two, state.before, Next::End, held)?;
                for x in ones.iter().filter(|l| l.stop == Stop::Accept) {
                    for y in &twos {
                        self.budget.step(1)?;
                        let done = if self.cutting {
                            state.two == CUT || y.to
                        } else {
                            matches!(&y.leaf, Some(l) if l.stop == Stop::Accept
                                && (state.differ || l.marks != x.marks))
                        };
                        if !done {
                            continue;
                        }
                        let mut all = owed.to_vec();
                        all.extend_from_slice(&x.owes);
                        if let Some(l) = &y.leaf {
                            all.extend_from_slice(&l.owes);
                        }
                        if self.pay(&all, state.before, Next::End, None)?.is_some() {
                            backs.push(Back {
                                parent: id,
                                read: None,
                                marks: [x.marks, y.leaf.as_ref().map_or(0, |l| l.marks)],
                                began,
                                cut_from: y.from,
                                cut_to: y.to,
                            });
                            let last = backs.len() - 1;
                            return Ok(Some((backs, last)));
                        }
                    }
                }
                // One more character.
                for (next, of_kind) in &kinds {
                    let next = *next;
                    if of_kind.is_empty() {
                        continue;
                    }
                    let (held, _) = self.look_behind(state.behind, state.before, next, None)?;
                    let ones = self.reader(state.one, state.before, next, held)?;
                    let twos = self.seconds(state.two, state.before, next, held)?;
                    for x in ones.iter() {
                        for y in &twos {
                            self.budget.step(1)?;
                            let Some((one, two)) = self.pair(&state, x, y) else {
                                continue;
                            };
                            for c in self.shared(of_kind, one.0, two.0, by_kind)? {
                                let mut all = owed.to_vec();
                                all.extend_from_slice(&x.owes);
                                if let Some(l) = &y.leaf {
                                    all.extend_from_slice(&l.owes);
                                }
                                let Some(owes) = self.pay(&all, state.before, next, Some(c))?
                                else {
                                    continue;
                                };
                                let (_, behind) =
                                    self.look_behind(state.behind, state.before, next, Some(c))?;
                                let marks = [x.marks, y.leaf.as_ref().map_or(0, |l| l.marks)];
                                let new = State {
                                    one: one.1,
                                    two: two.1,
                                    differ: state.differ || (!self.cutting && marks[0] != marks[1]),
                                    before: before_of(next),
                                    behind,
                                    owes,
                                };
                                let back = Back {
                                    parent: id,
                                    read: Some(self.alphabet.classes[c].example),
                                    marks,
                                    began,
                                    cut_from: y.from && two.1 != IDLE,
                                    cut_to: y.to,
                                };
                                push(self, new, back, &mut backs, &mut seen, &mut queue)?;
                            }
                        }
                    }
                }
            }
        }
        Ok(None)
    }

    /// For two readers that are to read one character: for each, the set it
    /// reads (if it has to) and where it goes. `None` if they cannot.
    #[allow(clippy::type_complexity)]
    fn pair(
        &mut self,
        state: &State,
        x: &Leaf,
        y: &Second,
    ) -> Option<((Option<usize>, u32), (Option<usize>, u32))> {
        let (one, in_item) = match x.stop {
            Stop::Read { set, to, in_item } => ((Some(set), to), in_item),
            Stop::Accept if self.after => ((None, FINISHED), false),
            Stop::Accept => return None,
        };
        if !self.cutting {
            let two = match y.leaf.as_ref()?.stop {
                Stop::Read { set, to, .. } => (Some(set), to),
                Stop::Accept if self.after => (None, FINISHED),
                Stop::Accept => return None,
            };
            // Both lists are one text, so they end together.
            return ((one.1 == FINISHED) == (two.1 == FINISHED)).then_some((one, two));
        }
        let listed = one.1 != FINISHED;
        let two = match &y.leaf {
            // Still idle, or already cut.
            None => (None, state.two),
            Some(leaf) => match leaf.stop {
                // The cut lies within the list.
                Stop::Read { set, to, .. } if listed => {
                    let touched = (state.two < CUT && state.two & 1 == 1) || in_item;
                    (Some(set), to << 1 | u32::from(touched))
                }
                Stop::Read { .. } => return None,
                Stop::Accept => (None, CUT),
            },
        };
        // A list that has ended must have been cut.
        (listed || two.1 == CUT).then_some((one, two))
    }

    /// The classes of one kind that both readers can read.
    fn shared(
        &mut self,
        of_kind: &[usize],
        one: Option<usize>,
        two: Option<usize>,
        first_only: bool,
    ) -> Done<Vec<usize>> {
        let sets = &self.alphabet.sets;
        let has = |set: Option<usize>, c: usize| {
            set.is_none_or(|s| sets[s][c / 64] & (1 << (c % 64)) != 0)
        };
        let mut out = Vec::new();
        for &c in of_kind {
            self.budget.step(1)?;
            if has(one, c) && has(two, c) {
                out.push(c);
                if first_only {
                    break;
                }
            }
        }
        Ok(out)
    }
}

fn before_of(next: Next) -> Before {
    match next {
        Next::Cr => Before::Cr,
        Next::Lf => Before::Lf,
        Next::Other | Next::End => Before::Other,
    }
}

// ---------------------------------------------------------------------------
// The witness
// ---------------------------------------------------------------------------

/// The text and both splits, from the way back.
fn witness(backs: &[Back], last: usize, cutting: bool) -> Witness {
    let mut path = Vec::new();
    let mut at = last;
    while at != 0 {
        path.push(backs[at]);
        at = backs[at].parent;
    }
    path.reverse();
    let mut whole = String::new();
    let mut began = 0;
    let mut end = None;
    // Byte offsets of the marks of each reader, and of the cut.
    let mut marks: [Vec<usize>; 2] = [Vec::new(), Vec::new()];
    let mut cut = (0, 0);
    for back in &path {
        let here = whole.len();
        if back.began {
            began = here;
        }
        for (mine, &n) in marks.iter_mut().zip(&back.marks) {
            mine.extend(std::iter::repeat_n(here, n as usize));
        }
        if back.cut_from {
            cut.0 = here;
        }
        if back.cut_to {
            cut.1 = here;
        }
        match back.read {
            Some(c) => whole.push(c),
            None => end = end.or(Some(here)),
        }
    }
    // The list ends at its last mark.
    let end = marks[0]
        .last()
        .copied()
        .unwrap_or_else(|| end.unwrap_or(whole.len()));
    let spans = |marks: &[usize]| -> Vec<(usize, usize)> {
        marks
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[a, b]| (a, b))
            .collect()
    };
    let items = |spans: &[(usize, usize)]| -> Vec<String> {
        spans.iter().map(|&(a, b)| whole[a..b].to_owned()).collect()
    };
    let listed = spans(&marks[0]);
    let other = if cutting {
        // The cut, and the list's own separators that do not overlap it.
        let mut cuts = vec![cut];
        for pair in listed.windows(2) {
            let (a, b) = (pair[0].1, pair[1].0);
            if b <= cut.0 || a >= cut.1 {
                cuts.push((a, b));
            }
        }
        cuts.sort_unstable();
        let mut pieces = Vec::new();
        let mut from = began;
        for (a, b) in cuts {
            pieces.push((from, a));
            from = b;
        }
        pieces.push((from, end));
        items(&pieces)
    } else {
        items(&spans(&marks[1]))
    };
    Witness {
        text: whole[began..end].to_owned(),
        listed: items(&listed),
        other,
        cut: cutting,
        around: (whole[..began].to_owned(), whole[end..].to_owned()),
    }
}

/// The longest witness re-cut the way a consumer would cut it. The re-cut is
/// quadratic in the text.
const CONSUMED: usize = 256;

fn search(list: &List<'_>, budget: &mut Budget) -> Done<Option<Witness>> {
    let mut nfa = Nfa::default();
    // The separator alone, for a cut.
    let cut_start = nfa.state(budget)?;
    let cut_end = nfa.separator(budget, list, cut_start)?;
    // The list, written out under its bounds.
    let start = nfa.state(budget)?;
    let accept = nfa.state(budget)?;
    let (min, max) = list.bounds;
    if min == 0 {
        nfa.edge(start, Edge::Free, accept);
    }
    let mut at = nfa.item(budget, list, start)?;
    let needed = min.max(1);
    for _ in 1..needed {
        budget.step(1)?;
        let next = nfa.separator(budget, list, at)?;
        at = nfa.item(budget, list, next)?;
    }
    match max {
        None => {
            let top = nfa.then(budget, at, Edge::Free)?;
            let next = nfa.separator(budget, list, top)?;
            let end = nfa.item(budget, list, next)?;
            nfa.edge(end, Edge::Free, top);
            nfa.edge(top, Edge::Free, accept);
        }
        Some(max) => {
            for _ in needed..max {
                budget.step(1)?;
                nfa.edge(at, Edge::Free, accept);
                let next = nfa.separator(budget, list, at)?;
                at = nfa.item(budget, list, next)?;
            }
            nfa.edge(at, Edge::Free, accept);
        }
    }
    // Can an item, or the separator, match nothing?
    let item_start = nfa.state(budget)?;
    let item_end = nfa.node(budget, list.item, list.item.root, item_start, DEPTH)?;
    let empty = nfa.may_be_empty(budget, cut_start, cut_end)?
        || nfa.may_be_empty(budget, item_start, item_end)?;

    let alphabet = Alphabet::new(budget, &nfa.sets, list.one_line)?;
    // Is there anything to ignore?
    let conditions = nfa
        .states
        .iter()
        .flatten()
        .any(|(edge, _)| matches!(edge, Edge::Window(_) | Edge::Test(_)));
    let ends = Ends {
        list: (start, accept),
        cut: (cut_start, cut_end),
        empty,
    };
    if conditions {
        // Half of what is left, so that the exact search keeps the rest.
        let mut half = Budget {
            steps: budget.steps / 2,
            bytes: budget.bytes / 2,
        };
        let (steps, bytes) = (half.steps, half.bytes);
        let settled = matches!(pass(&nfa, &alphabet, &ends, &mut half, true), Ok(None));
        budget.steps -= steps - half.steps;
        budget.bytes -= bytes - half.bytes;
        if settled {
            return Ok(None);
        }
    }
    pass(&nfa, &alphabet, &ends, budget, false)
}

/// Where the written-out list and the separator alone begin and end, and
/// whether either can match nothing.
struct Ends {
    list: (u32, u32),
    cut: (u32, u32),
    empty: bool,
}

/// The cut search, then the readings search: the first split found. `loose`
/// ignores every look-around and position test.
fn pass(
    nfa: &Nfa,
    alphabet: &Alphabet,
    ends: &Ends,
    budget: &mut Budget,
    loose: bool,
) -> Done<Option<Witness>> {
    let behinds: Vec<usize> = (0..nfa.windows.len())
        .filter(|&w| !loose && nfa.windows[w].behind)
        .collect();
    let after = !loose && nfa.windows.iter().any(|w| !w.behind);
    for cutting in [true, false] {
        if !cutting && !ends.empty {
            break;
        }
        let mut search = Search {
            nfa,
            alphabet,
            budget,
            list: ends.list,
            cut: ends.cut,
            cutting,
            loose,
            behinds: behinds.clone(),
            after,
            interned: Interned::new(),
            closures: HashMap::new(),
        };
        if let Some((backs, last)) = search.run()? {
            search.budget.keep(8 * backs.len())?;
            let mut found = witness(&backs, last, cutting);
            // With text around it, a cut of the list text alone would lose
            // what the look-arounds see; the one cut found is kept.
            let alone = found.around.0.is_empty() && found.around.1.is_empty();
            if cutting && alone && found.text.chars().count() <= CONSUMED {
                // What a consumer would really get, where that differs.
                // Otherwise, or if the budget is gone, the one cut already
                // shows a second split: the list is refused either way.
                if let Ok(pieces) = search.consumer(&found.text) {
                    if pieces != found.listed {
                        found.other = pieces;
                    }
                }
            }
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// Judge one list.
pub(crate) fn check(list: &List<'_>, budget: &mut Budget) -> Outcome {
    match search(list, budget) {
        Ok(None) => Outcome::OneWay,
        Ok(Some(found)) => Outcome::TwoWays(Box::new(found)),
        Err(Exhausted) => Outcome::NotAnalysed,
    }
}
