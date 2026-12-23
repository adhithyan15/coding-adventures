//! # The squared automaton: two readings, side by side
//!
//! One reading of a text is a path through the program. To find **two**, run a
//! pair of readers over the same characters and remember whether they have
//! yet given different results:
//!
//! ```text
//! pattern: (x: a*) (y: a*)          input: "a"
//!
//! reader 1:  open x | 'a' | close x, open y, close y
//! reader 2:  open x, close x, open y | 'a' | close y
//!                  ^ different captures saved before the same character
//! ```
//!
//! A state of the pair is `(pc1, pc2, what was read last, mode)`. The search
//! is breadth first, one level per character, so the first accepting conflict
//! is at the smallest length.
//!
//! ## Why comparing saves position by position is enough
//!
//! A capture cannot sit inside a repetition that runs twice, so one reading
//! saves each slot **at most once**. Two readings therefore have equal
//! captures exactly when, at every position, they save the same set of slots.
//! The pair only needs one bit of memory ("they have differed"), not the
//! offsets.
//!
//! For the same reason two saved-slot sets per instruction are enough: if a
//! reader can arrive at one instruction with two different sets, then
//! whatever the other reader does, at least one of the two differs from it,
//! and they stay different whatever follows.
//!
//! ## Modes
//!
//! | Mode | Meaning |
//! |---|---|
//! | `Same` | equal results so far |
//! | `Armed` | the readers took **different branches** of one choice at the same position, and have not left it |
//! | `Conflict` | the results differ; only finishing together is left |
//!
//! An `Armed` pair that leaves its choice at the same position has shown that
//! two branches match the same text. Such a pair only needs to be started
//! from a single reading (`pc1 == pc2`), because the two can share everything
//! before and after the choice.
//!
//! ## The size bound (modelled, not proved)
//!
//! With `P` instructions there are at most `P²` instruction pairs, times 4
//! values of "read last", times the modes `Same` and `Conflict`, plus the
//! `Armed` states, at most `4 × |X| × |Y|` for each pair of branches `X`,
//! `Y`. The number of states is `O(P² × depth)`.
//!
//! **Work is larger than the state count.** A state pairs everything one
//! reader can reach without consuming with everything the other can, so a
//! state costs up to `L²` for `L` such targets, `O(P⁴)` in all. A long run of
//! `a?` steps is the bad case (`L` grows with its length); `a{0,n}` is not,
//! because it skips straight to its end. The enforced bound is the budget:
//! every state, closure step and pairing is charged before use.

use crate::ir::Extent;
use crate::lower::{Layout, Site};
use crate::program::{Assertion, Inst, Program};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::BuildHasherDefault;
use std::mem::size_of;
use std::rc::Rc;

/// A hash builder with fixed keys: no ambient randomness in the core, and
/// (unlike a B-tree) a table that can be grown fallibly. Nothing iterates over
/// these tables, so their order is never observable.
type Fixed = BuildHasherDefault<DefaultHasher>;

/// The work and the memory left.
pub(super) struct Budget {
    left: u64,
    bytes_left: u64,
}

/// The work budget or the memory budget ran out, or the allocator refused.
/// All three mean "not analysed".
pub(super) struct Exhausted;

impl Budget {
    pub(super) fn new(steps: u64, bytes: u64) -> Self {
        Self {
            left: steps,
            bytes_left: bytes,
        }
    }

    /// Work still allowed.
    pub(super) fn left(&self) -> u64 {
        self.left
    }

    /// Memory still allowed.
    pub(super) fn bytes_left(&self) -> u64 {
        self.bytes_left
    }

    /// Charge memory the check is about to hold on to. It is never refunded,
    /// so the total bounds the peak.
    pub(super) fn keep(&mut self, bytes: usize) -> Result<(), Exhausted> {
        match self.bytes_left.checked_sub(bytes as u64) {
            Some(left) => {
                self.bytes_left = left;
                Ok(())
            }
            None => {
                self.bytes_left = 0;
                Err(Exhausted)
            }
        }
    }

    pub(super) fn charge(&mut self, steps: u64) -> Result<(), Exhausted> {
        match self.left.checked_sub(steps) {
            Some(left) => {
                self.left = left;
                Ok(())
            }
            None => {
                self.left = 0;
                Err(Exhausted)
            }
        }
    }
}

/// What the search is allowed to see. The product always uses the default,
/// which is all of it. Each field exists so that a test can switch one part
/// off and show that the property tests notice.
#[derive(Clone, Copy, Debug)]
pub(super) struct Rules {
    /// Compare the capture slots the two readers save.
    pub capture_tags: bool,
    /// Follow both targets of a `Split`, not only the first.
    pub every_split: bool,
    /// Look for two branches matching the same text.
    pub branch_overlap: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            capture_tags: true,
            every_split: true,
            branch_overlap: true,
        }
    }
}

/// Two branches that matched the same text: which, and between which
/// character positions of the witness.
#[derive(Clone, Copy, Debug)]
pub(super) struct Overlap {
    pub site: usize,
    pub branches: (usize, usize),
    pub from: usize,
    pub to: usize,
}

/// What the search hands to the replay.
#[derive(Debug)]
pub(super) struct Found {
    pub witness: String,
    /// `None` when the captures differ.
    pub overlap: Option<Overlap>,
}

#[derive(Debug)]
pub(super) enum Verdict {
    None,
    Found(Found),
    OutOfBudget,
}

/// How big the search was. Only tests read it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Size {
    #[cfg_attr(not(test), allow(dead_code))]
    pub states: usize,
}

/// The class of the character before a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Before {
    Start,
    Cr,
    Lf,
    Other,
}

/// The class of the character after a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum After {
    End,
    Cr,
    Lf,
    Other,
}

/// The position tests, on classes instead of on a text. A unit test checks
/// this against the VM's own `holds` for every combination.
pub(super) fn holds(assertion: Assertion, before: Before, after: After) -> bool {
    match assertion {
        Assertion::StartOfText => before == Before::Start,
        Assertion::EndOfText => after == After::End,
        Assertion::StartOfLine => {
            matches!(before, Before::Start | Before::Lf)
                || (before == Before::Cr && after != After::Lf)
        }
        Assertion::EndOfLine => {
            matches!(after, After::End | After::Cr) || (after == After::Lf && before != Before::Cr)
        }
    }
}

/// Where a reader stops between two characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Leaf {
    /// At an instruction that consumes a character.
    Consume(usize),
    /// Accepted.
    Match,
    /// Left the choice it was told to stay inside.
    Exit,
}

/// The slots saved on the way, sorted.
type Saved = Rc<Vec<usize>>;

/// Everything one reader can do without consuming.
pub(super) struct Closure {
    /// At most two different `Saved` per leaf.
    pub leaves: Vec<(Leaf, Saved)>,
    /// Choices reached.
    pub sites: Vec<usize>,
}

#[derive(Clone, Copy)]
enum Mode {
    Same,
    Armed(Arm),
    Conflict(Option<Overlap>),
}

/// Which choice two armed readers are inside.
#[derive(Clone, Copy)]
struct Arm {
    site: usize,
    branches: (usize, usize),
    from: usize,
}

/// One state of the pair, with the way back to the start.
struct State {
    pcs: (usize, usize),
    before: Before,
    mode: Mode,
    parent: usize,
    read: Option<char>,
    depth: usize,
}

type Key = (usize, usize, Before, (u8, usize, usize, usize));

fn key(pcs: (usize, usize), before: Before, mode: &Mode) -> Key {
    let tag = match *mode {
        Mode::Same => (0, 0, 0, 0),
        Mode::Conflict(_) => (1, 0, 0, 0),
        Mode::Armed(arm) => (2, arm.site, arm.branches.0, arm.branches.1),
    };
    (pcs.0, pcs.1, before, tag)
}

/// How many times its size a growing table or vector is charged. While it
/// grows, the old allocation (1x) and the new one (2x) are both live.
pub(super) const GROWTH: usize = 3;

/// Bytes charged for one stored state: the state and its visited key.
pub(super) const STATE_BYTES: usize = GROWTH * (size_of::<State>() + size_of::<Key>());

/// The smallest capacity a `Vec` of small elements allocates.
const MIN_CAPACITY: usize = 4;

/// The counters in front of an `Rc`'s value.
const RC_BYTES: usize = 2 * size_of::<usize>();

/// An empty capture-slot set: an `Rc` around an empty `Vec`.
const SAVED_BYTES: usize = RC_BYTES + size_of::<Vec<usize>>();

/// Bytes for one instruction's entry in the closure scratch: the entry, its
/// (at most two, allocated as four) sets, and the choice index.
const SCRATCH_BYTES: usize =
    size_of::<(u64, Vec<Saved>)>() + MIN_CAPACITY * size_of::<Saved>() + size_of::<Option<usize>>();

/// The bytes of a `Vec` that was grown one push at a time.
fn grown<T>(length: usize) -> usize {
    if length == 0 {
        0
    } else {
        length.max(MIN_CAPACITY).saturating_mul(2 * size_of::<T>())
    }
}

type ClosureKey = (usize, Before, After, Option<usize>);

struct Search<'a> {
    program: &'a Program,
    sites: &'a [Site],
    /// The choice starting at each instruction.
    site_at: Vec<Option<usize>>,
    budget: &'a mut Budget,
    rules: Rules,
    states: Vec<State>,
    visited: HashSet<Key, Fixed>,
    /// Closures by (pc, before, after, stop).
    closures: HashMap<ClosureKey, Rc<Closure>, Fixed>,
    /// A shared character for two consuming instructions, by class.
    common: BTreeMap<(usize, usize, After), Option<char>>,
    /// Scratch for `closure`: per instruction, the generation it was last
    /// seen in and the sets it arrived with.
    seen: Vec<(u64, Vec<Saved>)>,
    generation: u64,
}

/// An accepting conflict, if one was reached: its overlap, or `None` inside
/// for differing captures.
type Accept = Option<Option<Overlap>>;

impl<'a> Search<'a> {
    fn new(program: &'a Program, layout: &'a Layout, budget: &'a mut Budget, rules: Rules) -> Self {
        let length = program.insts.len();
        let mut site_at = vec![None; length];
        for (index, site) in layout.sites.iter().enumerate() {
            site_at[site.start] = Some(index);
        }
        Self {
            program,
            sites: &layout.sites,
            site_at,
            budget,
            rules,
            states: Vec::new(),
            visited: HashSet::default(),
            closures: HashMap::default(),
            common: BTreeMap::new(),
            seen: vec![(0, Vec::new()); length],
            generation: 0,
        }
    }

    fn closure(
        &mut self,
        from: usize,
        before: Before,
        after: After,
        stop: Option<usize>,
    ) -> Result<Rc<Closure>, Exhausted> {
        if let Some(known) = self.closures.get(&(from, before, after, stop)) {
            return Ok(known.clone());
        }
        self.generation += 1;
        self.budget.keep(SAVED_BYTES)?;
        let mut out = Closure {
            leaves: Vec::new(),
            sites: Vec::new(),
        };
        let mut stack: Vec<(usize, Saved)> = vec![(from, Rc::new(Vec::new()))];
        while let Some((pc, saved)) = stack.pop() {
            self.budget.charge(1 + saved.len() as u64)?;
            let entry = &mut self.seen[pc];
            if entry.0 != self.generation {
                // Cleared, not replaced: its capacity was paid for in `new`.
                entry.0 = self.generation;
                entry.1.clear();
                if stop != Some(pc) {
                    out.sites.extend(self.site_at[pc]);
                }
            }
            if entry.1.len() >= 2 || entry.1.contains(&saved) {
                continue;
            }
            entry.1.try_reserve(1).map_err(|_| Exhausted)?;
            entry.1.push(saved.clone());
            // A leaf or up to two more stack entries, charged before the push.
            self.budget.keep(2 * size_of::<(Leaf, Saved)>())?;
            stack.try_reserve(2).map_err(|_| Exhausted)?;
            out.leaves.try_reserve(1).map_err(|_| Exhausted)?;
            if stop == Some(pc) {
                out.leaves.push((Leaf::Exit, saved));
                continue;
            }
            match self.program.insts[pc] {
                Inst::Char(_) | Inst::Class(_) => out.leaves.push((Leaf::Consume(pc), saved)),
                Inst::Match => out.leaves.push((Leaf::Match, saved)),
                Inst::Jmp(target) => stack.push((target, saved)),
                Inst::Split(first, second) => {
                    if self.rules.every_split {
                        stack.push((second, saved.clone()));
                    }
                    stack.push((first, saved));
                }
                Inst::Assert(assertion) => {
                    if holds(assertion, before, after) {
                        stack.push((pc + 1, saved));
                    }
                }
                Inst::Save(slot) => {
                    // The new set, with its `Rc` counters and `Vec` header.
                    self.budget
                        .keep(SAVED_BYTES + grown::<usize>(saved.len() + 1) / 2)?;
                    let mut grown = (*saved).clone();
                    if let Err(at) = grown.binary_search(&slot) {
                        grown.insert(at, slot);
                    }
                    stack.push((pc + 1, Rc::new(grown)));
                }
            }
        }
        // The table slot, the closure behind its `Rc`, and its two vectors.
        // Each `Saved` was charged where it was made.
        self.budget.keep(
            GROWTH * size_of::<(ClosureKey, Rc<Closure>)>()
                + RC_BYTES
                + size_of::<Closure>()
                + grown::<(Leaf, Saved)>(out.leaves.len())
                + grown::<usize>(out.sites.len()),
        )?;
        self.closures.try_reserve(1).map_err(|_| Exhausted)?;
        let out = Rc::new(out);
        self.closures
            .insert((from, before, after, stop), out.clone());
        Ok(out)
    }

    /// The scalar ranges a consuming instruction accepts. Borrowed from the
    /// program, or written into `one`: nothing is allocated.
    fn accepts<'b>(
        program: &'b Program,
        pc: usize,
        one: &'b mut [(u32, u32); 1],
    ) -> &'b [(u32, u32)] {
        match program.insts[pc] {
            Inst::Char(c) => {
                one[0] = (c.into(), c.into());
                one
            }
            Inst::Class(i) => &program.classes[i],
            _ => &[],
        }
    }

    /// A character of class `after` that both instructions accept, choosing a
    /// readable one.
    fn shared_char(&mut self, a: usize, b: usize, after: After) -> Result<Option<char>, Exhausted> {
        if let Some(&known) = self.common.get(&(a, b, after)) {
            self.budget.charge(1)?;
            return Ok(known);
        }
        let program = self.program;
        let (mut one_a, mut one_b) = ([(0, 0)], [(0, 0)]);
        let x = Self::accepts(program, a, &mut one_a);
        let y = Self::accepts(program, b, &mut one_b);
        self.budget
            .charge((x.len() as u64).saturating_add(y.len() as u64))?;
        // Both lists are sorted and disjoint: walk them together, and stop at
        // the first shared range with a character of the wanted kind.
        let preferred = [(97, 122), (48, 57), (65, 90), (32, 126), (0, 0x10_FFFF)];
        let mut best: Option<(usize, char)> = None;
        let (mut i, mut j) = (0, 0);
        while i < x.len() && j < y.len() {
            let (low, high) = (x[i].0.max(y[j].0), x[i].1.min(y[j].1));
            if low <= high {
                let has = |c: u32| low <= c && c <= high;
                match after {
                    After::End => {}
                    After::Cr if has(13) => best = Some((0, '\r')),
                    After::Lf if has(10) => best = Some((0, '\n')),
                    After::Cr | After::Lf => {}
                    After::Other => {
                        // The most readable class first, then the lowest.
                        let limit = best.map_or(preferred.len(), |(rank, _)| rank);
                        for (rank, &(from, to)) in preferred.iter().enumerate().take(limit) {
                            let mut c = low.max(from);
                            // Step over the two line breaks, which have
                            // classes of their own.
                            while c == 10 || c == 13 {
                                c += 1;
                            }
                            let found = (c <= high.min(to)).then(|| char::from_u32(c)).flatten();
                            if let Some(found) = found {
                                best = Some((rank, found));
                                break;
                            }
                        }
                    }
                }
            }
            if x[i].1 < y[j].1 {
                i += 1;
            } else {
                j += 1;
            }
        }
        let found = best.map(|(_, c)| c);
        self.budget
            .keep(GROWTH * size_of::<((usize, usize, After), Option<char>)>())?;
        self.common.insert((a, b, after), found);
        Ok(found)
    }

    fn push(&mut self, state: State) -> Result<(), Exhausted> {
        // A conflict state can do everything a `Same` state can, and needs
        // nothing more, so it stands for both.
        if matches!(state.mode, Mode::Same)
            && self
                .visited
                .contains(&key(state.pcs, state.before, &Mode::Conflict(None)))
        {
            return Ok(());
        }
        let key = key(state.pcs, state.before, &state.mode);
        if !self.visited.contains(&key) {
            self.budget.charge(1)?;
            // Twice each: growing a table or a vector can double it.
            self.budget.keep(STATE_BYTES)?;
            self.visited.try_reserve(1).map_err(|_| Exhausted)?;
            self.states.try_reserve(1).map_err(|_| Exhausted)?;
            self.visited.insert(key);
            self.states.push(state);
        }
        Ok(())
    }

    /// Both readers consume the next character.
    fn step(
        &mut self,
        id: usize,
        pcs: (usize, usize),
        after: After,
        mode: Mode,
    ) -> Result<(), Exhausted> {
        let Some(c) = self.shared_char(pcs.0, pcs.1, after)? else {
            return Ok(());
        };
        let before = match after {
            After::Cr => Before::Cr,
            After::Lf => Before::Lf,
            _ => Before::Other,
        };
        // The readers are interchangeable, except while armed.
        let mut pcs = (pcs.0 + 1, pcs.1 + 1);
        if !matches!(mode, Mode::Armed(_)) && pcs.0 > pcs.1 {
            pcs = (pcs.1, pcs.0);
        }
        let depth = self.states[id].depth + 1;
        self.push(State {
            pcs,
            before,
            mode,
            parent: id,
            read: Some(c),
            depth,
        })
    }

    /// Do two readers save different slots here? Two sets behind one `Rc`
    /// are equal at once; otherwise comparing them reads up to the shorter.
    fn saved_differ(&mut self, a: &Saved, b: &Saved) -> Result<bool, Exhausted> {
        if !self.rules.capture_tags || Rc::ptr_eq(a, b) {
            return Ok(false);
        }
        self.budget.charge(a.len().min(b.len()) as u64)?;
        Ok(a != b)
    }

    /// Pair up what two free (not armed) readers can do at this position.
    /// `conflict` is `None` while their results agree.
    fn pair(
        &mut self,
        id: usize,
        closures: (&Closure, &Closure),
        after: After,
        conflict: Accept,
    ) -> Result<Accept, Exhausted> {
        for (x, saved_x) in &closures.0.leaves {
            // The outer step is work too, even if there is nothing to pair.
            self.budget.charge(1)?;
            for (y, saved_y) in &closures.1.leaves {
                self.budget.charge(1)?;
                let differ = self.saved_differ(saved_x, saved_y)?;
                let conflict = conflict.or(differ.then_some(None));
                match (*x, *y) {
                    (Leaf::Match, Leaf::Match) => {
                        if after == After::End && conflict.is_some() {
                            return Ok(conflict);
                        }
                    }
                    (Leaf::Consume(a), Leaf::Consume(b)) if after != After::End => {
                        let mode = conflict.map_or(Mode::Same, Mode::Conflict);
                        self.step(id, (a, b), after, mode)?;
                    }
                    _ => {}
                }
            }
        }
        Ok(None)
    }

    /// Pair up what two readers in different branches of one choice can do.
    fn armed(
        &mut self,
        id: usize,
        pcs: (usize, usize),
        after: After,
        arm: Arm,
    ) -> Result<Accept, Exhausted> {
        let before = self.states[id].before;
        let exit = self.sites[arm.site].end;
        let x = self.closure(pcs.0, before, after, Some(exit))?;
        let y = self.closure(pcs.1, before, after, Some(exit))?;
        for (a, saved_a) in &x.leaves {
            self.budget.charge(1)?;
            for (b, saved_b) in &y.leaves {
                self.budget.charge(1)?;
                match (*a, *b) {
                    (Leaf::Exit, Leaf::Exit) => {
                        // Two branches matched the same text. From here one
                        // continuation serves both.
                        let overlap = Overlap {
                            site: arm.site,
                            branches: arm.branches,
                            from: arm.from,
                            to: self.states[id].depth,
                        };
                        let rest = self.closure(exit, before, after, None)?;
                        let found = self.pair(id, (&rest, &rest), after, Some(Some(overlap)))?;
                        if found.is_some() {
                            return Ok(found);
                        }
                    }
                    (Leaf::Consume(a), Leaf::Consume(b)) if after != After::End => {
                        let mode = if self.saved_differ(saved_a, saved_b)? {
                            Mode::Conflict(None)
                        } else {
                            Mode::Armed(arm)
                        };
                        self.step(id, (a, b), after, mode)?;
                    }
                    // One branch left before the other: not the same text.
                    // The free pair already covers this.
                    _ => {}
                }
            }
        }
        Ok(None)
    }

    /// Everything one state can do at its position, for one next class.
    fn expand(&mut self, id: usize, after: After) -> Result<Accept, Exhausted> {
        let State {
            pcs, before, mode, ..
        } = self.states[id];
        let conflict = match mode {
            Mode::Armed(arm) => return self.armed(id, pcs, after, arm),
            Mode::Same => None,
            Mode::Conflict(overlap) => Some(overlap),
        };
        let x = self.closure(pcs.0, before, after, None)?;
        let y = self.closure(pcs.1, before, after, None)?;
        let found = self.pair(id, (&x, &y), after, conflict)?;
        if found.is_some() || conflict.is_some() || pcs.0 != pcs.1 || !self.rules.branch_overlap {
            return Ok(found);
        }
        // A single reading has reached these choices: send a second reader
        // down another branch.
        let from = self.states[id].depth;
        for &site in &x.sites {
            let count = self.sites[site].entries.len();
            for i in 0..count {
                for j in i + 1..count {
                    self.budget.charge(1)?;
                    let entries = &self.sites[site].entries;
                    let pcs = (entries[i], entries[j]);
                    let arm = Arm {
                        site,
                        branches: (i, j),
                        from,
                    };
                    let found = self.armed(id, pcs, after, arm)?;
                    if found.is_some() {
                        return Ok(found);
                    }
                }
            }
        }
        Ok(None)
    }

    fn run(&mut self) -> Result<Option<Found>, Exhausted> {
        // Inside one line there are no break characters.
        let afters: &[After] = if matches!(self.program.extent, Extent::EachLine(_)) {
            &[After::End, After::Other]
        } else {
            &[After::End, After::Cr, After::Lf, After::Other]
        };
        self.push(State {
            pcs: (0, 0),
            before: Before::Start,
            mode: Mode::Same,
            parent: 0,
            read: None,
            depth: 0,
        })?;
        // `states` is also the queue: it is in breadth-first order.
        let mut id = 0;
        while id < self.states.len() {
            for &after in afters {
                if let Some(overlap) = self.expand(id, after)? {
                    return Ok(Some(Found {
                        witness: self.witness(id)?,
                        overlap,
                    }));
                }
            }
            id += 1;
        }
        Ok(None)
    }

    fn witness(&mut self, mut id: usize) -> Result<String, Exhausted> {
        // `depth` scalars, held once reversed and once as the string.
        let depth = self.states[id].depth;
        self.budget
            .keep(depth.saturating_mul(size_of::<char>() + 4))?;
        let mut reversed = Vec::new();
        reversed.try_reserve_exact(depth).map_err(|_| Exhausted)?;
        while let Some(c) = self.states[id].read {
            reversed.push(c);
            id = self.states[id].parent;
        }
        let mut out = String::new();
        out.try_reserve_exact(reversed.len() * 4)
            .map_err(|_| Exhausted)?;
        out.extend(reversed.into_iter().rev());
        Ok(out)
    }
}

/// Run `pair` once on two given closures, with nothing else in the search.
/// `false` if the budget ran out.
#[cfg(test)]
pub(super) fn pair_alone(
    program: &Program,
    layout: &Layout,
    budget: &mut Budget,
    closures: (&Closure, &Closure),
) -> bool {
    let mut search = Search::new(program, layout, budget, Rules::default());
    search.pair(0, closures, After::Other, None).is_ok()
}

/// Search for a shortest text with two results.
pub(super) fn search(
    program: &Program,
    layout: &Layout,
    budget: &mut Budget,
    rules: Rules,
) -> (Verdict, Size) {
    let length = program.insts.len();
    // The tables below are linear in the program; charge them first.
    if budget.charge(length as u64).is_err()
        || budget.keep(length.saturating_mul(SCRATCH_BYTES)).is_err()
    {
        return (Verdict::OutOfBudget, Size::default());
    }
    let mut search = Search::new(program, layout, budget, rules);
    let verdict = match search.run() {
        Ok(Some(found)) => Verdict::Found(found),
        Ok(None) => Verdict::None,
        Err(Exhausted) => Verdict::OutOfBudget,
    };
    let size = Size {
        states: search.states.len(),
    };
    (verdict, size)
}
