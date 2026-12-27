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
//! ## Which pairs of branches are tried
//!
//! The search walks a [`Graph`] in which the literal branches of a choice
//! share one trie, so a keyword list costs what its trie costs. For the
//! branches that are left, two can only match the same text if the characters
//! they can start with overlap, or both can match nothing. Only those pairs
//! are started: a sweep over the sorted first-character ranges, so the work
//! follows the number of overlapping pairs and not the square of the number
//! of branches.
//!
//! The same holds inside one state. Two readers step together only on a
//! character both accept, so a closure with many consuming leaves (a trie root
//! with a thousand children) is indexed by character and each leaf is paired
//! only with those it shares one with.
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

use super::graph::Graph;
use crate::ir::Extent;
use crate::lower::Layout;
use crate::program::{is_word, Assertion, Inst, Program};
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
    ///
    /// Callers size requests with saturating arithmetic, so a request of
    /// `usize::MAX` means "does not fit": it is over every budget, one of
    /// `u64::MAX` included.
    pub(super) fn keep(&mut self, bytes: usize) -> Result<(), Exhausted> {
        let fits = (bytes != usize::MAX).then_some(bytes as u64);
        match fits.and_then(|bytes| self.bytes_left.checked_sub(bytes)) {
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

    /// Charge work. As for [`Self::keep`], `u64::MAX` is a saturated count,
    /// over every budget.
    pub(super) fn charge(&mut self, steps: u64) -> Result<(), Exhausted> {
        let fits = (steps != u64::MAX).then_some(steps);
        match fits.and_then(|steps| self.left.checked_sub(steps)) {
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
    /// Keep a second copy of a keyword beside the trie.
    pub keep_duplicates: bool,
    /// Try branch pairs that can both match nothing.
    pub empty_pairs: bool,
    /// Index closures with more consuming leaves than this. Not a rule that
    /// may change an answer: tests move it to compare the two ways.
    pub indexed_above: usize,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            capture_tags: true,
            every_split: true,
            branch_overlap: true,
            keep_duplicates: true,
            empty_pairs: true,
            indexed_above: INDEXED,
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
    /// Where in `witness` both readings begin.
    pub begin: usize,
    /// The bytes of `witness` the two readings cover. Anything after is there
    /// only to meet a `text up to`.
    pub covered: usize,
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
    /// The modelled bound on `states` for the graph that was walked.
    #[cfg_attr(not(test), allow(dead_code))]
    pub bound: usize,
}

/// The class of the character before a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Before {
    Start,
    Cr,
    Lf,
    /// A word character. Told apart from `Other` only in a program that tests
    /// for word boundaries.
    Word,
    Other,
}

/// The class of the character after a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum After {
    End,
    Cr,
    Lf,
    /// As [`Before::Word`].
    Word,
    Other,
}

/// The class of `c`; `words` says whether word characters are a class of their
/// own.
fn class_of(words: bool, c: char) -> After {
    match c {
        '\r' => After::Cr,
        '\n' => After::Lf,
        _ if words && u8::try_from(c).is_ok_and(is_word) => After::Word,
        _ => After::Other,
    }
}

/// The word set, most readable first ([`is_word`]).
const WORD_RANGES: [(u32, u32); 4] = [(97, 122), (48, 57), (65, 90), (95, 95)];

/// The position tests, on classes instead of on a text. A unit test checks
/// this against the VM's own `holds` for every combination.
pub(crate) fn holds(assertion: Assertion, before: Before, after: After) -> bool {
    match assertion {
        Assertion::WordBoundary => (before == Before::Word) != (after == After::Word),
        Assertion::NotWordBoundary => (before == Before::Word) == (after == After::Word),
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

/// What a reader did without consuming, besides moving.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Marks {
    /// The capture slots saved, sorted.
    pub slots: Vec<usize>,
    /// The `text up to` steps left here, sorted: what the text must now show.
    pub obliged: Vec<Obligation>,
}

type Saved = Rc<Marks>;

/// "A stop of table `table` begins `read` characters back, and none began
/// before it since the scan was entered": the automaton, carried on over the
/// text until a stop ends. It must then be exactly as long as `read`.
///
/// It is a condition on the **text**, which both readers share, so the pair
/// keeps one set of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Obligation {
    table: u32,
    state: u32,
    read: u32,
}

/// A set of obligations, by its number in [`Search::sets`]. 0 is empty.
type SetId = u32;

/// A closure with more consuming leaves than this gets a [`LeafIndex`]; with
/// fewer, trying every pair is cheaper than looking any of them up.
const INDEXED: usize = 8;

/// The leaves of one closure by what they can pair with, so that a consuming
/// leaf is tried only against leaves that share a character with it. Without
/// this, a trie root with 1,000 children costs 1,000 × 1,000 pairs at every
/// position, although only the 1,000 on the diagonal can step.
pub(super) struct LeafIndex {
    /// Leaves at a `Char`: (the character, the leaf), sorted.
    singles: Vec<(u32, u32)>,
    /// Leaves at a `Class`, ascending. They are tried against every consumer.
    classes: Vec<u32>,
    /// Leaves that consume nothing (accept, or leave the choice), ascending.
    others: Vec<u32>,
}

/// Everything one reader can do without consuming.
pub(super) struct Closure {
    /// At most two different `Saved` per leaf.
    pub leaves: Vec<(Leaf, Saved)>,
    /// Choices reached.
    /// The choices reached, each with the marks of the way there: what a
    /// `text up to` left **before** the choice binds every branch of it.
    pub sites: Vec<(usize, Saved)>,
    /// Present when there are many consuming leaves.
    pub index: Option<LeafIndex>,
}

#[derive(Clone, Copy)]
enum Mode {
    Same,
    Armed(Arm),
    Conflict(Option<Matched>),
}

// A state is stored for every pair the search reaches, so its fields are
// 32 bits wide. [`search`] refuses a graph whose indices would not fit, and
// every index below is one of: an instruction, a choice, a branch (at most one
// per instruction) or a depth (at most one per state, which the step budget
// and [`Search::push`] keep in range).

/// Which choice two armed readers are inside.
#[derive(Clone, Copy)]
struct Arm {
    site: u32,
    branches: (u32, u32),
    from: u32,
}

/// An [`Overlap`] in the width states are stored in.
#[derive(Clone, Copy)]
struct Matched {
    arm: Arm,
    to: u32,
}

impl Matched {
    fn overlap(self) -> Overlap {
        Overlap {
            site: self.arm.site as usize,
            branches: (self.arm.branches.0 as usize, self.arm.branches.1 as usize),
            from: self.arm.from as usize,
            to: self.to as usize,
        }
    }
}

/// `n` in 32 bits. A value that does not fit ends the search as not analysed.
fn narrow(n: usize) -> Result<u32, Exhausted> {
    u32::try_from(n).map_err(|_| Exhausted)
}

/// One state of the pair, with the way back to the start.
struct State {
    pcs: (u32, u32),
    before: Before,
    mode: Mode,
    parent: u32,
    read: Option<char>,
    depth: u32,
    oblige: SetId,
}

type Key = (u32, u32, Before, (u8, u32, u32, u32), SetId);

fn key(pcs: (u32, u32), before: Before, mode: &Mode, oblige: SetId) -> Key {
    let tag = match *mode {
        Mode::Same => (0, 0, 0, 0),
        Mode::Conflict(_) => (1, 0, 0, 0),
        Mode::Armed(arm) => (2, arm.site, arm.branches.0, arm.branches.1),
    };
    (pcs.0, pcs.1, before, tag, oblige)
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

/// Empty marks: an `Rc` around two empty `Vec`s.
const SAVED_BYTES: usize = RC_BYTES + size_of::<Marks>();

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

/// What can tell the branches of one choice apart before any is walked.
struct Firsts {
    /// Every range a branch can consume first, sorted by its low end.
    ranges: Vec<(u32, u32, usize)>,
    /// The branches that can match nothing.
    nullable: Vec<usize>,
}

/// Bytes for one instruction's entry in the scratch of [`Search::firsts`].
const VISIT_BYTES: usize = size_of::<u64>() + GROWTH * size_of::<usize>();

struct Search<'a> {
    program: &'a Program,
    graph: &'a Graph,
    /// Per choice, computed when first needed.
    first_sets: Vec<Option<Rc<Firsts>>>,
    /// Scratch for `firsts`, like `seen`.
    visited_first: Vec<u64>,
    /// The choice starting at each instruction.
    site_at: Vec<Option<usize>>,
    budget: &'a mut Budget,
    rules: Rules,
    states: Vec<State>,
    visited: HashSet<Key, Fixed>,
    /// Closures by (pc, before, after, stop).
    closures: HashMap<ClosureKey, Rc<Closure>, Fixed>,
    /// Closures that met no position test, and so are the same whatever
    /// surrounds the position: by (pc, stop).
    plain: HashMap<(usize, Option<usize>), Rc<Closure>, Fixed>,
    /// A shared character for two consuming instructions, by class.
    common: BTreeMap<(usize, usize, After), Option<char>>,
    /// Scratch for `partners`: the lists in use, one per nesting of `pair`
    /// inside `armed`.
    spare: Vec<Vec<u32>>,
    /// Scratch for `closure`: per instruction, the generation it was last
    /// seen in and the sets it arrived with.
    seen: Vec<(u64, Vec<Saved>)>,
    generation: u64,
    /// The distinct obligation sets met, and their numbers.
    sets: Vec<Rc<[Obligation]>>,
    set_ids: HashMap<Rc<[Obligation]>, SetId, Fixed>,
    /// What a witness must go on with for the accepted pair's obligations.
    tail: String,
    /// Does the program test for word boundaries?
    words: bool,
}

/// An accepting conflict, if one was reached: its overlap, or `None` inside
/// for differing captures.
type Accept = Option<Option<Matched>>;

impl<'a> Search<'a> {
    fn new(program: &'a Program, graph: &'a Graph, budget: &'a mut Budget, rules: Rules) -> Self {
        let length = graph.insts.len();
        let words = program.insts.iter().any(|i| {
            matches!(
                i,
                Inst::Assert(Assertion::WordBoundary | Assertion::NotWordBoundary)
            )
        });
        let mut site_at = vec![None; length];
        for (index, site) in graph.sites.iter().enumerate() {
            site_at[site.start] = Some(index);
        }
        Self {
            program,
            graph,
            first_sets: vec![None; graph.sites.len()],
            visited_first: vec![0; length],
            site_at,
            budget,
            rules,
            states: Vec::new(),
            visited: HashSet::default(),
            closures: HashMap::default(),
            plain: HashMap::default(),
            common: BTreeMap::new(),
            spare: Vec::new(),
            seen: vec![(0, Vec::new()); length],
            generation: 0,
            sets: vec![Rc::from(Vec::new())],
            set_ids: HashMap::default(),
            tail: String::new(),
            words,
        }
    }

    /// The number of this set, sorted and without repeats.
    fn intern(&mut self, mut set: Vec<Obligation>) -> Result<SetId, Exhausted> {
        if set.is_empty() {
            return Ok(0);
        }
        self.budget.charge(1 + set.len() as u64)?;
        set.sort_unstable();
        set.dedup();
        if let Some(&known) = self.set_ids.get(set.as_slice()) {
            return Ok(known);
        }
        self.budget.keep(
            RC_BYTES
                + GROWTH * size_of::<(Rc<[Obligation]>, SetId)>()
                + GROWTH * size_of::<Rc<[Obligation]>>()
                + set.len() * size_of::<Obligation>(),
        )?;
        let id = narrow(self.sets.len())?;
        let set: Rc<[Obligation]> = set.into();
        self.sets.try_reserve(1).map_err(|_| Exhausted)?;
        self.set_ids.try_reserve(1).map_err(|_| Exhausted)?;
        self.sets.push(set.clone());
        self.set_ids.insert(set, id);
        Ok(id)
    }

    /// The set `base` with what two readers just took on.
    fn union(&mut self, base: SetId, x: &Saved, y: &Saved) -> Result<SetId, Exhausted> {
        if x.obliged.is_empty() && y.obliged.is_empty() {
            return Ok(base);
        }
        let held = self.sets[base as usize].clone();
        let length = held.len() + x.obliged.len() + y.obliged.len();
        self.budget.charge(length as u64)?;
        let mut all = Vec::new();
        all.try_reserve_exact(length).map_err(|_| Exhausted)?;
        all.extend_from_slice(&held);
        all.extend_from_slice(&x.obliged);
        all.extend_from_slice(&y.obliged);
        self.intern(all)
    }

    /// What is left of the set after reading `c`: `None` if `c` breaks one of
    /// its obligations.
    fn advance(&mut self, set: SetId, c: char) -> Result<Option<SetId>, Exhausted> {
        if set == 0 {
            return Ok(Some(0));
        }
        let held = self.sets[set as usize].clone();
        let program = self.program;
        let mut left = Vec::new();
        left.try_reserve_exact(held.len()).map_err(|_| Exhausted)?;
        for &o in held.iter() {
            let stops = &program.scans[o.table as usize];
            self.budget.charge(stops.step_cost())?;
            let state = stops.step(o.state, c);
            let read = o.read.checked_add(1).ok_or(Exhausted)?;
            let (_, ended) = stops.ends[state as usize];
            if ended > 0 {
                // It began where the scan stopped, or the reading is wrong.
                if ended != read {
                    return Ok(None);
                }
            } else if read >= stops.longest_chars() {
                return Ok(None);
            } else {
                left.push(Obligation { state, read, ..o });
            }
        }
        self.intern(left).map(Some)
    }

    /// The characters that can matter to the set's obligations, sorted.
    fn relevant(&mut self, set: SetId) -> Result<Vec<char>, Exhausted> {
        let program = self.program;
        let mut out = Vec::new();
        for o in self.sets[set as usize].iter() {
            let alphabet = &program.scans[o.table as usize].alphabet;
            self.budget.charge(alphabet.len() as u64)?;
            self.budget
                .keep(alphabet.len().saturating_mul(2 * size_of::<char>()))?;
            out.try_reserve(alphabet.len()).map_err(|_| Exhausted)?;
            out.extend_from_slice(alphabet);
        }
        out.sort_unstable();
        out.dedup();
        Ok(out)
    }

    /// A shortest text, starting with a character of class `after`, that
    /// meets every obligation in `set`. Only characters of the stops can: any
    /// other sends the automaton back to the start, too late to begin there.
    fn discharge(&mut self, set: SetId, after: After) -> Result<Option<String>, Exhausted> {
        let in_line = matches!(self.program.extent, Extent::EachLine(_));
        // (set, the entry it came from, the character read)
        let mut queue: Vec<(SetId, usize, char)> = vec![(set, 0, '\0')];
        let mut seen: HashSet<SetId, Fixed> = HashSet::default();
        let mut id = 0;
        while id < queue.len() {
            let held = queue[id].0;
            for c in self.relevant(held)? {
                self.budget.charge(1)?;
                let class = class_of(self.words, c);
                if (in_line && matches!(class, After::Cr | After::Lf))
                    || (id == 0 && class != after)
                {
                    continue;
                }
                let Some(next) = self.advance(held, c)? else {
                    continue;
                };
                if next == 0 {
                    let mut out = vec![c];
                    let mut back = id;
                    while back != 0 {
                        out.push(queue[back].2);
                        back = queue[back].1;
                    }
                    self.budget.keep(out.len().saturating_mul(8))?;
                    return Ok(Some(out.into_iter().rev().collect()));
                }
                self.budget
                    .keep(GROWTH * (size_of::<(SetId, usize, char)>() + size_of::<SetId>()))?;
                seen.try_reserve(1).map_err(|_| Exhausted)?;
                if seen.insert(next) {
                    queue.try_reserve(1).map_err(|_| Exhausted)?;
                    queue.push((next, id, c));
                }
            }
            id += 1;
        }
        Ok(None)
    }

    fn closure(
        &mut self,
        from: usize,
        before: Before,
        after: After,
        stop: Option<usize>,
    ) -> Result<Rc<Closure>, Exhausted> {
        let known = self
            .plain
            .get(&(from, stop))
            .or_else(|| self.closures.get(&(from, before, after, stop)));
        if let Some(known) = known {
            return Ok(known.clone());
        }
        let mut tested = false;
        self.generation += 1;
        self.budget.keep(SAVED_BYTES)?;
        let mut out = Closure {
            leaves: Vec::new(),
            sites: Vec::new(),
            index: None,
        };
        let mut stack: Vec<(usize, Saved)> = vec![(from, Rc::new(Marks::default()))];
        while let Some((pc, saved)) = stack.pop() {
            self.budget
                .charge(1 + (saved.slots.len() + saved.obliged.len()) as u64)?;
            let entry = &mut self.seen[pc];
            if entry.0 != self.generation {
                // Cleared, not replaced: its capacity was paid for in `new`.
                entry.0 = self.generation;
                entry.1.clear();
            }
            // Two different slot sets are enough, among arrivals under the
            // same obligations.
            let mut alike = 0;
            let mut duplicate = false;
            for prior in &entry.1 {
                // Equality can inspect the shorter vector's entire prefix.
                // Pay before that work, including a length/identity check.
                self.budget.charge(
                    1_u64.saturating_add(prior.obliged.len().min(saved.obliged.len()) as u64),
                )?;
                if prior.obliged != saved.obliged {
                    continue;
                }
                alike += 1;
                self.budget.charge(
                    1_u64.saturating_add(prior.slots.len().min(saved.slots.len()) as u64),
                )?;
                duplicate = prior.slots == saved.slots;
                if duplicate || alike >= 2 {
                    break;
                }
            }
            if alike >= 2 || duplicate {
                continue;
            }
            if !saved.obliged.is_empty() {
                // Past the two entries `SCRATCH_BYTES` covers.
                self.budget.keep(GROWTH * size_of::<Saved>())?;
            }
            entry.1.try_reserve(1).map_err(|_| Exhausted)?;
            entry.1.push(saved.clone());
            // Once for each set of obligations the choice is reached under.
            if alike == 0 && stop != Some(pc) {
                if let Some(site) = self.site_at[pc] {
                    self.budget.keep(GROWTH * size_of::<(usize, Saved)>())?;
                    out.sites.try_reserve(1).map_err(|_| Exhausted)?;
                    out.sites.push((site, saved.clone()));
                }
            }
            // A leaf or up to two more stack entries, charged before the push.
            self.budget.keep(2 * size_of::<(Leaf, Saved)>())?;
            stack.try_reserve(2).map_err(|_| Exhausted)?;
            out.leaves.try_reserve(1).map_err(|_| Exhausted)?;
            if stop == Some(pc) {
                out.leaves.push((Leaf::Exit, saved));
                continue;
            }
            match self.graph.insts[pc] {
                Inst::Char(_) | Inst::Class(_) => out.leaves.push((Leaf::Consume(pc), saved)),
                // Only the program the VM runs has these, never the one
                // checked. Fail closed if one ever appears.
                Inst::Switch(_) | Inst::Scan(_) | Inst::Look(_) | Inst::EqualText(..) => {
                    return Err(Exhausted)
                }
                Inst::Oblige(table, state) => {
                    let mut marks = (*saved).clone();
                    self.budget.keep(
                        SAVED_BYTES
                            + grown::<usize>(marks.slots.len()) / 2
                            + grown::<Obligation>(marks.obliged.len() + 1) / 2,
                    )?;
                    let new = Obligation {
                        table: narrow(table)?,
                        state,
                        read: 0,
                    };
                    if let Err(at) = marks.obliged.binary_search(&new) {
                        marks.obliged.insert(at, new);
                    }
                    stack.push((pc + 1, Rc::new(marks)));
                }
                #[cfg(test)]
                Inst::RecallStart => return Err(Exhausted),
                Inst::Match => out.leaves.push((Leaf::Match, saved)),
                Inst::Jmp(target) => stack.push((target, saved)),
                Inst::Split(first, second) => {
                    if self.rules.every_split {
                        stack.push((second, saved.clone()));
                    }
                    stack.push((first, saved));
                }
                Inst::Assert(assertion) => {
                    tested = true;
                    if holds(assertion, before, after) {
                        stack.push((pc + 1, saved));
                    }
                }
                Inst::Save(slot) => {
                    // The new set, with its `Rc` counters and `Vec` headers.
                    self.budget.keep(
                        SAVED_BYTES
                            + grown::<usize>(saved.slots.len() + 1) / 2
                            + grown::<Obligation>(saved.obliged.len()) / 2,
                    )?;
                    let mut marks = (*saved).clone();
                    if let Err(at) = marks.slots.binary_search(&slot) {
                        marks.slots.insert(at, slot);
                    }
                    stack.push((pc + 1, Rc::new(marks)));
                }
            }
        }
        // A cached closure keeps no spare capacity: most have one leaf.
        out.leaves.shrink_to_fit();
        out.sites.shrink_to_fit();
        out.index = self.leaf_index(&out.leaves)?;
        // The table slot, the closure behind its `Rc`, and its two vectors.
        // Each `Saved` was charged where it was made.
        self.budget.keep(
            GROWTH * size_of::<(ClosureKey, Rc<Closure>)>()
                + RC_BYTES
                + size_of::<Closure>()
                + size_of::<(Leaf, Saved)>() * out.leaves.len().max(1)
                + size_of::<(usize, Saved)>() * out.sites.len(),
        )?;
        let out = Rc::new(out);
        if tested {
            self.closures.try_reserve(1).map_err(|_| Exhausted)?;
            self.closures
                .insert((from, before, after, stop), out.clone());
        } else {
            self.plain.try_reserve(1).map_err(|_| Exhausted)?;
            self.plain.insert((from, stop), out.clone());
        }
        Ok(out)
    }

    /// Index `leaves` if there are enough consuming ones to be worth it.
    fn leaf_index(&mut self, leaves: &[(Leaf, Saved)]) -> Result<Option<LeafIndex>, Exhausted> {
        let consuming = leaves
            .iter()
            .filter(|(leaf, _)| matches!(leaf, Leaf::Consume(_)))
            .count();
        if consuming <= self.rules.indexed_above {
            return Ok(None);
        }
        self.budget.charge(leaves.len() as u64)?;
        // The three lists, and the sort of the first one's scratch.
        self.budget
            .keep(leaves.len().saturating_mul(2 * size_of::<(u32, u32)>()))?;
        let mut index = LeafIndex {
            singles: Vec::new(),
            classes: Vec::new(),
            others: Vec::new(),
        };
        index
            .singles
            .try_reserve_exact(consuming)
            .map_err(|_| Exhausted)?;
        index
            .classes
            .try_reserve_exact(consuming)
            .map_err(|_| Exhausted)?;
        index
            .others
            .try_reserve_exact(leaves.len() - consuming)
            .map_err(|_| Exhausted)?;
        for (j, (leaf, _)) in leaves.iter().enumerate() {
            let j = narrow(j)?;
            match *leaf {
                Leaf::Consume(pc) => match self.graph.insts[pc] {
                    Inst::Char(c) => index.singles.push((c.into(), j)),
                    _ => index.classes.push(j),
                },
                Leaf::Match | Leaf::Exit => index.others.push(j),
            }
        }
        index.classes.shrink_to_fit();
        index.singles.sort_unstable();
        Ok(Some(index))
    }

    /// Put into `out`, ascending, the leaves of `y` that `x` could pair with
    /// when the next character has class `after`. Ascending keeps the order
    /// in which states are found the same as trying every leaf.
    fn partners(
        &mut self,
        x: Leaf,
        y: &Closure,
        after: After,
        out: &mut Vec<u32>,
    ) -> Result<(), Exhausted> {
        out.clear();
        let Some(index) = &y.index else {
            let all = narrow(y.leaves.len())?;
            out.try_reserve(y.leaves.len()).map_err(|_| Exhausted)?;
            out.extend(0..all);
            return Ok(());
        };
        out.try_reserve(y.leaves.len()).map_err(|_| Exhausted)?;
        let Leaf::Consume(pc) = x else {
            self.budget.charge(1)?;
            out.extend_from_slice(&index.others);
            return Ok(());
        };
        if after == After::End {
            return Ok(());
        }
        // Every `Char` leaf between `low` and `high`.
        let between = |low: u32, high: u32| {
            let from = index.singles.partition_point(|&(c, _)| c < low);
            let to = index.singles.partition_point(|&(c, _)| c <= high);
            index.singles.get(from..to).unwrap_or(&[])
        };
        match self.graph.insts[pc] {
            Inst::Char(c) => {
                let class = class_of(self.words, c);
                self.budget.charge(1)?;
                if class != after {
                    return Ok(());
                }
                out.extend(between(c.into(), c.into()).iter().map(|&(_, j)| j));
            }
            Inst::Class(i) => {
                let program = self.program;
                for &(low, high) in &program.classes[i] {
                    // The part of this range that has the wanted class.
                    let (low, high) = match after {
                        After::Cr => (low.max(13), high.min(13)),
                        After::Lf => (low.max(10), high.min(10)),
                        _ => (low, high),
                    };
                    self.budget.charge(1)?;
                    if low <= high {
                        let found = between(low, high);
                        self.budget.charge(found.len() as u64)?;
                        out.extend(found.iter().map(|&(_, j)| j));
                    }
                }
            }
            _ => return Ok(()),
        }
        out.extend_from_slice(&index.classes);
        self.budget.charge(out.len() as u64)?;
        out.sort_unstable();
        Ok(())
    }

    /// The scalar ranges a consuming instruction accepts. Borrowed from the
    /// program, or written into `one`: nothing is allocated.
    fn accepts<'b>(
        program: &'b Program,
        inst: Inst,
        one: &'b mut [(u32, u32); 1],
    ) -> &'b [(u32, u32)] {
        match inst {
            Inst::Char(c) => {
                one[0] = (c.into(), c.into());
                one
            }
            Inst::Class(i) => &program.classes[i],
            _ => &[],
        }
    }

    /// A character of class `after` that both instructions accept and that is
    /// not one of `avoid` (sorted), choosing a readable one.
    fn shared_char(
        &mut self,
        a: usize,
        b: usize,
        after: After,
        avoid: &[char],
    ) -> Result<Option<char>, Exhausted> {
        let avoided = |c: char| avoid.binary_search(&c).is_ok();
        // Two single characters, the common case in keyword lists: the answer
        // costs less than remembering it.
        if let (Inst::Char(x), Inst::Char(y)) = (self.graph.insts[a], self.graph.insts[b]) {
            self.budget.charge(1)?;
            let class = class_of(self.words, x);
            return Ok((x == y && class == after && !avoided(x)).then_some(x));
        }
        if let Some(&known) = self.common.get(&(a, b, after)).filter(|_| avoid.is_empty()) {
            self.budget.charge(1)?;
            return Ok(known);
        }
        let program = self.program;
        let (mut one_a, mut one_b) = ([(0, 0)], [(0, 0)]);
        let x = Self::accepts(program, self.graph.insts[a], &mut one_a);
        let y = Self::accepts(program, self.graph.insts[b], &mut one_b);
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
                    After::Cr if has(13) && !avoided('\r') => best = Some((0, '\r')),
                    After::Lf if has(10) && !avoided('\n') => best = Some((0, '\n')),
                    After::Cr | After::Lf => {}
                    After::Word | After::Other => {
                        let words = self.words;
                        let preferred: &[(u32, u32)] = if after == After::Word {
                            &WORD_RANGES
                        } else {
                            &preferred
                        };
                        // The most readable class first, then the lowest.
                        let limit = best.map_or(preferred.len(), |(rank, _)| rank);
                        for (rank, &(from, to)) in preferred.iter().enumerate().take(limit) {
                            let mut c = low.max(from);
                            // Step over the characters of other classes
                            // (line breaks and, where they matter, word
                            // characters) and what is avoided.
                            while char::from_u32(c)
                                .is_some_and(|c| class_of(words, c) != after || avoided(c))
                            {
                                self.budget.charge(1)?;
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
        if !avoid.is_empty() {
            return Ok(found);
        }
        self.budget
            .keep(GROWTH * size_of::<((usize, usize, After), Option<char>)>())?;
        self.common.insert((a, b, after), found);
        Ok(found)
    }

    fn push(&mut self, state: State) -> Result<(), Exhausted> {
        // A conflict state can do everything a `Same` state can, and needs
        // nothing more, so it stands for both.
        let conflict = Mode::Conflict(None);
        if matches!(state.mode, Mode::Same)
            && self
                .visited
                .contains(&key(state.pcs, state.before, &conflict, state.oblige))
        {
            return Ok(());
        }
        let key = key(state.pcs, state.before, &state.mode, state.oblige);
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
        oblige: SetId,
    ) -> Result<(), Exhausted> {
        if oblige == 0 {
            return match self.shared_char(pcs.0, pcs.1, after, &[])? {
                Some(c) => self.read(id, pcs, after, mode, c, 0),
                None => Ok(()),
            };
        }
        // Which character is read now matters: try each one of the stops, and
        // one that is none of them.
        let relevant = self.relevant(oblige)?;
        let other = self.shared_char(pcs.0, pcs.1, after, &relevant)?;
        for &c in relevant.iter().chain(other.iter()) {
            self.budget.charge(1)?;
            let class = class_of(self.words, c);
            if class != after || !(self.accepts_char(pcs.0, c)? && self.accepts_char(pcs.1, c)?) {
                continue;
            }
            if let Some(left) = self.advance(oblige, c)? {
                self.read(id, pcs, after, mode, c, left)?;
            }
        }
        Ok(())
    }

    /// Does the consuming instruction at `pc` accept `c`?
    fn accepts_char(&mut self, pc: usize, c: char) -> Result<bool, Exhausted> {
        let program = self.program;
        let mut one = [(0, 0)];
        let ranges = Self::accepts(program, self.graph.insts[pc], &mut one);
        self.budget.charge(1 + ranges.len() as u64)?;
        Ok(ranges
            .iter()
            .any(|&(low, high)| (low..=high).contains(&u32::from(c))))
    }

    /// Record the state after both readers read `c`.
    fn read(
        &mut self,
        id: usize,
        pcs: (usize, usize),
        after: After,
        mode: Mode,
        c: char,
        oblige: SetId,
    ) -> Result<(), Exhausted> {
        let before = match after {
            After::Cr => Before::Cr,
            After::Lf => Before::Lf,
            After::Word => Before::Word,
            _ => Before::Other,
        };
        // The readers are interchangeable, except while armed.
        let mut pcs = (pcs.0 + 1, pcs.1 + 1);
        if !matches!(mode, Mode::Armed(_)) && pcs.0 > pcs.1 {
            pcs = (pcs.1, pcs.0);
        }
        let depth = self.states[id].depth.checked_add(1).ok_or(Exhausted)?;
        self.push(State {
            pcs: (narrow(pcs.0)?, narrow(pcs.1)?),
            before,
            mode,
            parent: narrow(id)?,
            read: Some(c),
            depth,
            oblige,
        })
    }

    /// Do two readers save different slots here? Two sets behind one `Rc`
    /// are equal at once; otherwise comparing them reads up to the shorter.
    fn saved_differ(&mut self, a: &Saved, b: &Saved) -> Result<bool, Exhausted> {
        if !self.rules.capture_tags || Rc::ptr_eq(a, b) {
            return Ok(false);
        }
        self.budget
            .charge(a.slots.len().min(b.slots.len()) as u64)?;
        Ok(a.slots != b.slots)
    }

    /// Pair up what two free (not armed) readers can do at this position.
    /// `conflict` is `None` while their results agree.
    fn pair(
        &mut self,
        id: usize,
        closures: (&Closure, &Closure),
        after: After,
        conflict: Accept,
        base: SetId,
    ) -> Result<Accept, Exhausted> {
        let mut partners = self.spare.pop().unwrap_or_default();
        for (x, saved_x) in &closures.0.leaves {
            // The outer step is work too, even if there is nothing to pair.
            self.budget.charge(1)?;
            self.partners(*x, closures.1, after, &mut partners)?;
            for &j in &partners {
                let (y, saved_y) = &closures.1.leaves[j as usize];
                self.budget.charge(1)?;
                let differ = self.saved_differ(saved_x, saved_y)?;
                let conflict = conflict.or(differ.then_some(None));
                match (*x, *y) {
                    (Leaf::Match, Leaf::Match) => {
                        if conflict.is_some() {
                            let owed = self.union(base, saved_x, saved_y)?;
                            // Met obligations: ask about the text ending here,
                            // where every position test passes most easily.
                            // Unmet ones: the text goes on past the match.
                            if owed == 0 {
                                if after == After::End {
                                    return Ok(conflict);
                                }
                                // Except a word test: a match that may end
                                // inside the text can be followed by one.
                                if after == After::Word
                                    && matches!(
                                        self.program.extent,
                                        Extent::Search | Extent::AtStart
                                    )
                                {
                                    self.tail = "a".into();
                                    return Ok(conflict);
                                }
                            } else if after != After::End {
                                if let Some(tail) = self.discharge(owed, after)? {
                                    self.tail = tail;
                                    return Ok(conflict);
                                }
                            }
                        }
                    }
                    (Leaf::Consume(a), Leaf::Consume(b)) if after != After::End => {
                        let mode = conflict.map_or(Mode::Same, Mode::Conflict);
                        let owed = self.union(base, saved_x, saved_y)?;
                        self.step(id, (a, b), after, mode, owed)?;
                    }
                    _ => {}
                }
            }
        }
        self.spare.push(partners);
        Ok(None)
    }

    /// Pair up what two readers in different branches of one choice can do.
    fn armed(
        &mut self,
        id: usize,
        pcs: (usize, usize),
        after: After,
        arm: Arm,
        base: SetId,
    ) -> Result<Accept, Exhausted> {
        let before = self.states[id].before;
        let exit = self.graph.sites[arm.site as usize].end;
        let x = self.closure(pcs.0, before, after, Some(exit))?;
        let y = self.closure(pcs.1, before, after, Some(exit))?;
        let mut partners = self.spare.pop().unwrap_or_default();
        for (a, saved_a) in &x.leaves {
            self.budget.charge(1)?;
            self.partners(*a, &y, after, &mut partners)?;
            for &j in &partners {
                let (b, saved_b) = &y.leaves[j as usize];
                self.budget.charge(1)?;
                match (*a, *b) {
                    (Leaf::Exit, Leaf::Exit) => {
                        // Two branches matched the same text. From here one
                        // continuation serves both.
                        let overlap = Matched {
                            arm,
                            to: self.states[id].depth,
                        };
                        let rest = self.closure(exit, before, after, None)?;
                        let owed = self.union(base, saved_a, saved_b)?;
                        let found =
                            self.pair(id, (&rest, &rest), after, Some(Some(overlap)), owed)?;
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
                        let owed = self.union(base, saved_a, saved_b)?;
                        self.step(id, (a, b), after, mode, owed)?;
                    }
                    // One branch left before the other: not the same text.
                    // The free pair already covers this.
                    _ => {}
                }
            }
        }
        self.spare.push(partners);
        Ok(None)
    }

    /// Everything one state can do at its position, for one next class.
    fn expand(&mut self, id: usize, after: After) -> Result<Accept, Exhausted> {
        let State {
            pcs,
            before,
            mode,
            oblige,
            ..
        } = self.states[id];
        let pcs = (pcs.0 as usize, pcs.1 as usize);
        let conflict = match mode {
            Mode::Armed(arm) => return self.armed(id, pcs, after, arm, oblige),
            Mode::Same => None,
            Mode::Conflict(overlap) => Some(overlap),
        };
        let x = self.closure(pcs.0, before, after, None)?;
        let y = self.closure(pcs.1, before, after, None)?;
        let found = self.pair(id, (&x, &y), after, conflict, oblige)?;
        if found.is_some() || conflict.is_some() || pcs.0 != pcs.1 || !self.rules.branch_overlap {
            return Ok(found);
        }
        // A single reading has reached these choices: send a second reader
        // down another branch.
        let from = self.states[id].depth;
        for (site, marks) in &x.sites {
            let owed = self.union(oblige, marks, marks)?;
            let found = self.arm_site(id, after, *site, from, owed)?;
            if found.is_some() {
                return Ok(found);
            }
        }
        Ok(None)
    }

    /// Start two readers in two branches of one choice.
    fn arm(
        &mut self,
        id: usize,
        after: After,
        site: usize,
        branches: (usize, usize),
        from: u32,
        base: SetId,
    ) -> Result<Accept, Exhausted> {
        self.budget.charge(1)?;
        let entries = &self.graph.sites[site].entries;
        let pcs = (entries[branches.0], entries[branches.1]);
        let arm = Arm {
            site: narrow(site)?,
            branches: (narrow(branches.0)?, narrow(branches.1)?),
            from,
        };
        self.armed(id, pcs, after, arm, base)
    }

    /// Arm every pair of branches of `site` that could match the same text.
    fn arm_site(
        &mut self,
        id: usize,
        after: After,
        site: usize,
        from: u32,
        base: SetId,
    ) -> Result<Accept, Exhausted> {
        let firsts = self.firsts(site)?;
        // The ranges reaching past the current low end, as (high, branch).
        let mut active: Vec<(u32, usize)> = Vec::new();
        active
            .try_reserve_exact(firsts.ranges.len())
            .map_err(|_| Exhausted)?;
        for &(low, high, branch) in &firsts.ranges {
            self.budget.charge(1 + active.len() as u64)?;
            active.retain(|&(end, _)| end >= low);
            for &(_, other) in &active {
                if other != branch {
                    let pair = (other.min(branch), other.max(branch));
                    let found = self.arm(id, after, site, pair, from, base)?;
                    if found.is_some() {
                        return Ok(found);
                    }
                }
            }
            active.push((high, branch));
        }
        if self.rules.empty_pairs {
            for (i, &first) in firsts.nullable.iter().enumerate() {
                for &second in &firsts.nullable[i + 1..] {
                    let found = self.arm(id, after, site, (first, second), from, base)?;
                    if found.is_some() {
                        return Ok(found);
                    }
                }
            }
        }
        Ok(None)
    }

    /// The characters each branch of `site` can consume first, and which
    /// branches can consume none. Position tests are taken to pass, so the
    /// answer can only be too large.
    fn firsts(&mut self, site: usize) -> Result<Rc<Firsts>, Exhausted> {
        if let Some(known) = &self.first_sets[site] {
            return Ok(known.clone());
        }
        let graph = self.graph;
        let program = self.program;
        let choice = &graph.sites[site];
        let mut out = Firsts {
            ranges: Vec::new(),
            nullable: Vec::new(),
        };
        for (branch, &entry) in choice.entries.iter().enumerate() {
            self.generation += 1;
            let mut nullable = false;
            let mut stack = vec![entry];
            while let Some(pc) = stack.pop() {
                if pc == choice.end {
                    nullable = true;
                    continue;
                }
                if self.visited_first[pc] == self.generation {
                    continue;
                }
                self.visited_first[pc] = self.generation;
                self.budget.charge(1)?;
                stack.try_reserve(2).map_err(|_| Exhausted)?;
                let mut one = [(0, 0)];
                match graph.insts[pc] {
                    inst @ (Inst::Char(_) | Inst::Class(_)) => {
                        let ranges = Self::accepts(program, inst, &mut one);
                        self.budget.charge(ranges.len() as u64)?;
                        // Twice: here and in the sweep's list of open ranges.
                        self.budget
                            .keep(2 * GROWTH * ranges.len() * size_of::<(u32, u32, usize)>())?;
                        out.ranges
                            .try_reserve(ranges.len())
                            .map_err(|_| Exhausted)?;
                        out.ranges
                            .extend(ranges.iter().map(|&(low, high)| (low, high, branch)));
                    }
                    Inst::Jmp(target) => stack.push(target),
                    Inst::Split(first, second) => stack.extend([second, first]),
                    Inst::Assert(_) | Inst::Save(_) | Inst::Oblige(..) => stack.push(pc + 1),
                    Inst::Match => {}
                    Inst::Switch(_) | Inst::Scan(_) | Inst::Look(_) | Inst::EqualText(..) => {
                        return Err(Exhausted)
                    }
                    #[cfg(test)]
                    Inst::RecallStart => return Err(Exhausted),
                }
            }
            if nullable {
                self.budget.keep(GROWTH * size_of::<usize>())?;
                out.nullable.try_reserve(1).map_err(|_| Exhausted)?;
                out.nullable.push(branch);
            }
        }
        out.ranges.sort_unstable();
        // A branch that reaches one range by several instructions would
        // otherwise be paired once for each.
        out.ranges.dedup();
        self.budget.keep(RC_BYTES + size_of::<Firsts>())?;
        let out = Rc::new(out);
        self.first_sets[site] = Some(out.clone());
        Ok(out)
    }

    fn run(&mut self) -> Result<Option<Found>, Exhausted> {
        // Inside one line there are no break characters.
        let lines = matches!(self.program.extent, Extent::EachLine(_));
        let afters: &[After] = match (lines, self.words) {
            (true, false) => &[After::End, After::Other],
            (true, true) => &[After::End, After::Word, After::Other],
            (false, false) => &[After::End, After::Cr, After::Lf, After::Other],
            (false, true) => &[After::End, After::Cr, After::Lf, After::Word, After::Other],
        };
        self.push(State {
            pcs: (0, 0),
            before: Before::Start,
            mode: Mode::Same,
            parent: 0,
            read: None,
            depth: 0,
            oblige: 0,
        })?;
        // The other position tests only pass more easily at the start of the
        // text. A word test does not: a match that may begin inside the text
        // can also follow a word character.
        if self.words && self.program.extent == Extent::Search {
            self.push(State {
                pcs: (0, 0),
                before: Before::Word,
                mode: Mode::Same,
                parent: 0,
                read: None,
                // The word character the witness starts with.
                depth: 1,
                oblige: 0,
            })?;
        }
        // `states` is also the queue: it is in breadth-first order.
        let mut id = 0;
        while id < self.states.len() {
            for &after in afters {
                if let Some(overlap) = self.expand(id, after)? {
                    let (mut witness, begin) = self.witness(id)?;
                    let covered = witness.len();
                    witness
                        .try_reserve(self.tail.len())
                        .map_err(|_| Exhausted)?;
                    witness.push_str(&self.tail);
                    return Ok(Some(Found {
                        witness,
                        begin,
                        covered,
                        overlap: overlap.map(Matched::overlap),
                    }));
                }
            }
            id += 1;
        }
        Ok(None)
    }

    /// The text read on the way to state `id`, and where the match begins in
    /// it: after the word character, if the path assumed one.
    fn witness(&mut self, mut id: usize) -> Result<(String, usize), Exhausted> {
        // `depth` scalars, held once reversed and once as the string.
        let depth = self.states[id].depth as usize;
        self.budget
            .keep(depth.saturating_mul(size_of::<char>() + 4))?;
        let mut reversed = Vec::new();
        reversed.try_reserve_exact(depth).map_err(|_| Exhausted)?;
        while let Some(c) = self.states[id].read {
            reversed.push(c);
            id = self.states[id].parent as usize;
        }
        let begin = usize::from(self.states[id].before == Before::Word);
        let mut out = String::new();
        out.try_reserve_exact(reversed.len() * 4 + begin)
            .map_err(|_| Exhausted)?;
        out.extend(std::iter::repeat_n('a', begin));
        out.extend(reversed.into_iter().rev());
        Ok((out, begin))
    }
}

/// Run `pair` once on two given closures, with nothing else in the search.
/// `false` if the budget ran out.
#[cfg(test)]
pub(super) fn pair_alone(
    program: &Program,
    budget: &mut Budget,
    closures: (&Closure, &Closure),
) -> bool {
    let graph = Graph {
        insts: program.insts.clone(),
        sites: Vec::new(),
    };
    let mut search = Search::new(program, &graph, budget, Rules::default());
    search.pair(0, closures, After::Other, None, 0).is_ok()
}

/// The first-character ranges of the choice at `site`, as the sweep sees them.
#[cfg(test)]
pub(super) fn first_ranges(
    program: &Program,
    layout: &Layout,
    site: usize,
) -> Vec<(u32, u32, usize)> {
    let mut budget = Budget::new(u64::MAX, u64::MAX);
    let rules = Rules::default();
    let Ok(graph) = Graph::build(program, layout, &mut budget, rules) else {
        return Vec::new();
    };
    let mut search = Search::new(program, &graph, &mut budget, rules);
    search.firsts(site).map_or(Vec::new(), |f| f.ranges.clone())
}

/// Search for a shortest text with two results.
pub(super) fn search(
    program: &Program,
    layout: &Layout,
    budget: &mut Budget,
    rules: Rules,
) -> (Verdict, Size) {
    let Ok(graph) = Graph::build(program, layout, budget, rules) else {
        return (Verdict::OutOfBudget, Size::default());
    };
    let length = graph.insts.len();
    // States hold indices into the graph in 32 bits.
    if u32::try_from(length).is_err() {
        return (Verdict::OutOfBudget, Size::default());
    }
    // The tables below are linear in the graph; charge them first.
    if budget.charge(length as u64).is_err()
        || budget
            .keep(length.saturating_mul(SCRATCH_BYTES + VISIT_BYTES))
            .is_err()
    {
        return (Verdict::OutOfBudget, Size::default());
    }
    // `P²` pairs, 5 values of "read last" and 2 free modes, plus 4 per pair
    // of instructions for every pair of branches.
    let square = length.saturating_mul(length);
    let bound = graph
        .sites
        .iter()
        .fold(square.saturating_mul(10), |sum, s| {
            let n = s.entries.len();
            let pairs = n.saturating_mul(n.saturating_sub(1)) / 2;
            sum.saturating_add(square.saturating_mul(4).saturating_mul(pairs))
        });
    let mut search = Search::new(program, &graph, budget, rules);
    let found = search.run();
    let size = Size {
        states: search.states.len(),
        // Each state also names one set of obligations.
        bound: bound.saturating_mul(search.sets.len()),
    };
    let verdict = match found {
        Ok(Some(mut found)) => match found.overlap {
            None => Verdict::Found(found),
            Some(overlap) => {
                match graph.original(program, layout, overlap, &found.witness, budget) {
                    Ok(Some(overlap)) => {
                        found.overlap = Some(overlap);
                        Verdict::Found(found)
                    }
                    // A trie reading that spells no keyword cannot happen; if
                    // it did, refusing as not analysed is the safe answer.
                    Ok(None) | Err(Exhausted) => Verdict::OutOfBudget,
                }
            }
        },
        Ok(None) => Verdict::None,
        Err(Exhausted) => Verdict::OutOfBudget,
    };
    (verdict, size)
}
