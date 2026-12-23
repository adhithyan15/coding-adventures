//! # Compare: where do two patterns disagree?
//!
//! "Disagree" means about **membership**: one accepts a text
//! ([`is_match`](crate::CheckedPattern::is_match)) and the other does not.
//! Spans and captures are not compared.
//!
//! ## The product
//!
//! Each pattern is a finite machine. After reading some text, all that matters
//! about it is the set of instructions its threads wait at. Run both machines
//! over every text at once, breadth first:
//!
//! ```text
//! state = (threads of A, threads of B, kind of the last character)
//!
//!            "" ──a──▶ "a" ──a──▶ "aa"       texts that lead to a state
//!              └──g──▶ "g" ...               already seen are not followed
//! ```
//!
//! Breadth first means the first text at which the answers differ is a
//! shortest one. When no new state is left, **every** text has been decided,
//! and the answer is exact for all lengths ([`Coverage::Complete`]).
//! Otherwise it holds up to a length ([`Coverage::UpToLength`]), which is part
//! of the answer and is never to be read as "equivalent".
//!
//! Position tests look at the next character, so a state is stored *before*
//! they are decided and decided once the next character (or the end) is known.
//!
//! ## When there is no finite state to store
//!
//! `text up to`, `after` / `before` windows and `the same text as` make what a
//! thread will do depend on more than its instruction. Then every text is
//! simply tried, shortest first, over one character of each kind (and, for
//! equality, several): exact as far as it gets, which is not far.

use super::alphabet::{representatives, Ranges};
use super::{GenerateError, GenerateResource, GenerationLimits, Meter};
use crate::ambiguity::{holds, After, Before};
use crate::checked::CheckedPattern;
use crate::ir::Extent;
use crate::program::{is_word, Assertion, Inst, Program};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap};
use std::hash::BuildHasherDefault;
use std::mem::size_of;
use std::rc::Rc;

/// The shortest disagreements found, one for each direction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    /// A shortest text the first pattern accepts and the second refuses.
    pub only_first: Option<String>,
    /// A shortest text the second pattern accepts and the first refuses.
    pub only_second: Option<String>,
    /// How far the search got. `None` in a direction means "none within
    /// this".
    pub coverage: Coverage,
}

/// The texts a [`Comparison`] speaks about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    /// Every text, of any length.
    ///
    /// This speaks about the two **pattern languages**. Runtime limits are not
    /// part of them: a text longer than `max_input_bytes`, or one that costs
    /// more than `max_match_steps`, gets an error from a real call, whatever
    /// the comparison says about it.
    Complete,
    /// Every text of at most this many characters.
    UpToLength(usize),
}

impl Comparison {
    /// The two accept exactly the same texts, of every length.
    pub fn is_equivalent(&self) -> bool {
        self.coverage == Coverage::Complete
            && self.only_first.is_none()
            && self.only_second.is_none()
    }

    fn done(&self) -> bool {
        self.only_first.is_some() && self.only_second.is_some()
    }

    fn missing(&self, first: bool, second: bool) -> bool {
        first != second
            && if first {
                self.only_first.is_none()
            } else {
                self.only_second.is_none()
            }
    }

    fn record(&mut self, first: bool, text: String) {
        if first {
            self.only_first = Some(text);
        } else {
            self.only_second = Some(text);
        }
    }
}

/// Switches that exist so that tests can show their checks notice.
#[derive(Clone, Copy, Debug)]
pub(super) struct Rules {
    /// Follow both targets of a `Split`.
    pub every_split: bool,
    /// Use the product when both programs allow it.
    pub product: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            every_split: true,
            product: true,
        }
    }
}

/// Is there a finite state: does a thread's future depend only on its
/// instruction and the neighbouring characters' kinds?
fn regular(program: &Program) -> bool {
    program.insts.iter().all(|inst| {
        matches!(
            inst,
            Inst::Char(_)
                | Inst::Class(_)
                | Inst::Switch(_)
                | Inst::Assert(_)
                | Inst::Save(_)
                | Inst::Split(..)
                | Inst::Jmp(_)
                | Inst::Match
        )
    })
}

/// Every set of characters either program can tell from the rest.
fn alphabet_sets(
    programs: [&Program; 2],
    meter: &mut Meter,
) -> Result<BTreeSet<Ranges>, GenerateError> {
    let one = |c: char| vec![(u32::from(c), u32::from(c))];
    let mut sets = BTreeSet::from([one('\r'), one('\n')]);
    for program in programs {
        for inst in &program.insts {
            meter.work(1)?;
            match *inst {
                Inst::Char(c) => {
                    sets.insert(one(c));
                }
                Inst::Assert(Assertion::WordBoundary | Assertion::NotWordBoundary) => {
                    sets.insert(
                        [(48, 57), (65, 90), (95, 95), (97, 122)]
                            .into_iter()
                            .collect(),
                    );
                }
                _ => {}
            }
        }
        for class in &program.classes {
            meter.work(class.len() as u64)?;
            sets.insert(class.to_vec());
        }
        for table in &program.tables {
            meter.work(table.len() as u64)?;
            sets.extend(table.iter().map(|&(c, _)| one(c)));
        }
        for stops in &program.scans {
            sets.extend(stops.alphabet.iter().map(|&c| one(c)));
        }
    }
    Ok(sets)
}

fn after_of(c: char, words: bool) -> After {
    match c {
        '\r' => After::Cr,
        '\n' => After::Lf,
        _ if words && u8::try_from(c).is_ok_and(is_word) => After::Word,
        _ => After::Other,
    }
}

fn before_of(after: After) -> Before {
    match after {
        After::Cr => Before::Cr,
        After::Lf => Before::Lf,
        After::Word => Before::Word,
        _ => Before::Other,
    }
}

/// One machine's part of a product state.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Side {
    /// It has matched, whatever follows.
    accepted: bool,
    /// Instructions reached by the last character, sorted.
    kernel: Rc<[u32]>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct State {
    before: Before,
    sides: [Side; 2],
}

/// Scratch for following the instructions that consume nothing.
struct Closer<'a> {
    program: &'a Program,
    seen: Vec<u64>,
    generation: u64,
    stack: Vec<usize>,
    every_split: bool,
}

/// What a closure reached.
#[derive(Default)]
struct Closed {
    matched: bool,
    /// Instructions waiting for a character.
    leaves: Vec<usize>,
}

impl<'a> Closer<'a> {
    fn new(program: &'a Program, rules: Rules) -> Self {
        Self {
            program,
            seen: vec![0; program.insts.len()],
            generation: 0,
            stack: Vec::new(),
            every_split: rules.every_split,
        }
    }

    fn close(
        &mut self,
        kernel: &[u32],
        before: Before,
        after: After,
        meter: &mut Meter,
    ) -> Result<Closed, GenerateError> {
        self.generation += 1;
        self.stack.clear();
        self.stack.extend(kernel.iter().map(|&pc| pc as usize));
        // A search starts a thread at every position; the others have only
        // the one the initial kernel holds.
        if self.program.extent == Extent::Search {
            self.stack.push(0);
        }
        meter.work(1 + self.stack.len() as u64)?;
        let mut closed = Closed::default();
        while let Some(pc) = self.stack.pop() {
            meter.work(1)?;
            if self.seen[pc] == self.generation {
                continue;
            }
            self.seen[pc] = self.generation;
            match self.program.insts[pc] {
                Inst::Char(_) | Inst::Class(_) | Inst::Switch(_) => closed.leaves.push(pc),
                Inst::Match => closed.matched = true,
                Inst::Jmp(to) => self.stack.push(to),
                Inst::Split(a, b) => {
                    self.stack.push(a);
                    if self.every_split {
                        self.stack.push(b);
                    }
                }
                Inst::Save(_) => self.stack.push(pc + 1),
                Inst::Assert(assertion) => {
                    if holds(assertion, before, after) {
                        self.stack.push(pc + 1);
                    }
                }
                // `regular` refused these.
                _ => return Err(GenerateError::Invariant),
            }
        }
        Ok(closed)
    }

    /// The instructions that `c` leads on to.
    fn step(&self, closed: &Closed, c: char, meter: &mut Meter) -> Result<Vec<u32>, GenerateError> {
        let mut on = Vec::new();
        for &pc in &closed.leaves {
            meter.work(1)?;
            let to = match self.program.insts[pc] {
                Inst::Char(expected) => (c == expected).then_some(pc + 1),
                Inst::Class(class) => {
                    let ranges = &self.program.classes[class];
                    meter.work(ranges.len() as u64)?;
                    ranges
                        .iter()
                        .any(|&(low, high)| (low..=high).contains(&u32::from(c)))
                        .then_some(pc + 1)
                }
                Inst::Switch(table) => {
                    let table = &self.program.tables[table];
                    table
                        .binary_search_by_key(&c, |&(c, _)| c)
                        .ok()
                        .map(|i| table[i].1 as usize)
                }
                _ => None,
            };
            if let Some(to) = to {
                on.push(u32::try_from(to).map_err(|_| GenerateError::Invariant)?);
            }
        }
        on.sort_unstable();
        on.dedup();
        Ok(on)
    }
}

fn start(program: &Program) -> Side {
    let kernel: &[u32] = if program.extent == Extent::Search {
        &[]
    } else {
        &[0]
    };
    Side {
        accepted: false,
        kernel: kernel.into(),
    }
}

/// Nothing this side reads from now on can change its answer.
fn settled(side: &Side, program: &Program) -> bool {
    side.accepted
        || (side.kernel.is_empty() && matches!(program.extent, Extent::WholeText | Extent::AtStart))
}

fn each_line(program: &Program) -> bool {
    matches!(program.extent, Extent::EachLine(_))
}

/// Would the pattern accept a text that ended here?
fn ends(
    closer: &mut Closer<'_>,
    side: &Side,
    before: Before,
    meter: &mut Meter,
) -> Result<bool, GenerateError> {
    Ok(side.accepted
        || closer
            .close(&side.kernel, before, After::End, meter)?
            .matched)
}

struct Node {
    state: State,
    parent: usize,
    read: char,
}

/// The bytes charged for one state whose two kernels hold `kernels`
/// instructions: the node and its key, three times over for growing
/// containers, and the shared kernels.
pub(super) fn state_charge(kernels: usize) -> usize {
    3 * (size_of::<Node>() + size_of::<State>()) + kernels * size_of::<u32>() + 64
}

fn spell(nodes: &[Node], mut at: usize) -> String {
    let mut chars = Vec::new();
    while at != 0 {
        chars.push(nodes[at].read);
        at = nodes[at].parent;
    }
    chars.into_iter().rev().collect()
}

fn product(
    programs: [&Program; 2],
    alphabet: &[char],
    words: bool,
    rules: Rules,
    meter: &mut Meter,
) -> Result<Comparison, GenerateError> {
    let limits = *meter.limits();
    let mut closers = programs.map(|p| Closer::new(p, rules));
    let mut found = Comparison {
        only_first: None,
        only_second: None,
        coverage: Coverage::Complete,
    };
    let mut nodes: Vec<Node> = Vec::new();
    let mut seen: HashMap<State, (), BuildHasherDefault<DefaultHasher>> = HashMap::default();
    let mut bytes = 0_u64;

    // Keep a new state, and see whether the two differ at it.
    let mut admit = |state: State,
                     parent: usize,
                     read: char,
                     nodes: &mut Vec<Node>,
                     closers: &mut [Closer<'_>; 2],
                     found: &mut Comparison,
                     meter: &mut Meter|
     -> Result<(), GenerateError> {
        meter.work(1 + (state.sides[0].kernel.len() + state.sides[1].kernel.len()) as u64)?;
        if seen.contains_key(&state) {
            return Ok(());
        }
        if nodes.len() >= limits.max_states {
            return Err(Meter::exceeded(
                GenerateResource::States,
                limits.max_states as u64,
            ));
        }
        let kernels = state.sides[0].kernel.len() + state.sides[1].kernel.len();
        bytes = bytes
            .checked_add(state_charge(kernels) as u64)
            .filter(|&total| total <= limits.max_state_bytes)
            .ok_or_else(|| Meter::exceeded(GenerateResource::StateBytes, limits.max_state_bytes))?;
        seen.try_reserve(1)
            .map_err(|_| GenerateError::AllocationFailed)?;
        nodes
            .try_reserve(1)
            .map_err(|_| GenerateError::AllocationFailed)?;
        let [a, b] = closers;
        let first = ends(a, &state.sides[0], state.before, meter)?;
        let second = ends(b, &state.sides[1], state.before, meter)?;
        seen.insert(state.clone(), ());
        nodes.push(Node {
            state,
            parent,
            read,
        });
        if found.missing(first, second) {
            found.record(first, spell(nodes, nodes.len() - 1));
        }
        Ok(())
    };

    let initial = State {
        before: Before::Start,
        sides: programs.map(start),
    };
    admit(initial, 0, ' ', &mut nodes, &mut closers, &mut found, meter)?;

    // States `level..next_level` are those reached by `length` characters.
    let (mut level, mut length) = (0, 0);
    while level < nodes.len() && !found.done() {
        if length >= limits.max_length {
            found.coverage = Coverage::UpToLength(length);
            return Ok(found);
        }
        let next_level = nodes.len();
        for at in level..next_level {
            let state = nodes[at].state.clone();
            if settled(&state.sides[0], programs[0]) && settled(&state.sides[1], programs[1]) {
                continue;
            }
            // The closure depends on the next character's kind only.
            let mut closed: [Vec<(After, Rc<Closed>)>; 2] = [Vec::new(), Vec::new()];
            for &c in alphabet {
                let after = after_of(c, words);
                let mut sides = state.sides.clone();
                let mut before = before_of(after);
                for i in 0..2 {
                    let side = &mut sides[i];
                    if side.accepted {
                        continue;
                    }
                    let lines = each_line(programs[i]);
                    // Between CR and LF there is no position of its own.
                    if lines && c == '\n' && state.before == Before::Cr {
                        continue;
                    }
                    let found_closure = closed[i].iter().find(|(a, _)| *a == after);
                    let reached = match found_closure {
                        Some((_, reached)) => reached.clone(),
                        None => {
                            let reached =
                                match closers[i].close(&side.kernel, state.before, after, meter) {
                                    Ok(reached) => Rc::new(reached),
                                    Err(e) => return stopped(found, length, e),
                                };
                            closed[i].push((after, reached.clone()));
                            reached
                        }
                    };
                    if reached.matched {
                        side.accepted = true;
                        side.kernel = [].into();
                    } else if lines && (c == '\r' || c == '\n') {
                        // The next line starts afresh.
                        side.kernel = [0].into();
                    } else {
                        side.kernel = match closers[i].step(&reached, c, meter) {
                            Ok(on) => on.into(),
                            Err(e) => return stopped(found, length, e),
                        };
                    }
                }
                // Only a CR before an LF matters to a finished side.
                if sides.iter().all(|s| s.accepted) {
                    before = Before::Other;
                }
                let next = State { before, sides };
                if let Err(e) = admit(next, at, c, &mut nodes, &mut closers, &mut found, meter) {
                    return stopped(found, length, e);
                }
                if found.done() {
                    // Both directions are answered. Only texts of `length`
                    // characters were all decided.
                    found.coverage = Coverage::UpToLength(length);
                    return Ok(found);
                }
            }
        }
        level = next_level;
        length += 1;
    }
    Ok(found)
}

/// A budget ran out after every text of `length` characters was decided. With
/// a witness in hand that is a result; with none it is an error, so that
/// nobody reads "nothing found" as an answer.
fn stopped(
    mut found: Comparison,
    length: usize,
    error: GenerateError,
) -> Result<Comparison, GenerateError> {
    match error {
        GenerateError::Budget {
            resource, limit, ..
        } => {
            if found.only_first.is_none() && found.only_second.is_none() {
                return Err(GenerateError::Budget {
                    resource,
                    limit,
                    decided_length: Some(length),
                });
            }
            found.coverage = Coverage::UpToLength(length);
            Ok(found)
        }
        other => Err(other),
    }
}

/// Try every text, shortest first.
fn enumerate(
    patterns: [&CheckedPattern; 2],
    sets: &BTreeSet<Ranges>,
    equality: bool,
    meter: &mut Meter,
) -> Result<Comparison, GenerateError> {
    let max_length = meter.limits().max_length;
    let mut found = Comparison {
        only_first: None,
        only_second: None,
        coverage: Coverage::Complete,
    };
    for length in 0..=max_length {
        // Equality tells apart the characters of one kind; a text of this
        // length holds at most `length` different ones.
        let each = if equality { length.max(1) } else { 1 };
        let alphabet = match representatives(sets, each, meter) {
            Ok(alphabet) => alphabet,
            // Nothing at all has been decided before the empty text.
            Err(e) if length == 0 => return Err(e),
            Err(e) => return stopped(found, length - 1, e),
        };
        // An odometer over the alphabet.
        let mut digits = vec![0_usize; length];
        loop {
            let text: String = digits.iter().map(|&d| alphabet[d]).collect();
            let answers = judge_both(patterns, &text, meter);
            let (first, second) = match answers {
                Ok(answers) => answers,
                // The empty text is decided before anything can run out, or
                // nothing is.
                Err(e) if length > 0 => return stopped(found, length - 1, e),
                Err(e) => return Err(e),
            };
            if found.missing(first, second) {
                found.record(first, text);
                if found.done() {
                    found.coverage = Coverage::UpToLength(length.saturating_sub(1));
                    return Ok(found);
                }
            }
            let mut place = length;
            while place > 0 && digits[place - 1] + 1 == alphabet.len() {
                digits[place - 1] = 0;
                place -= 1;
            }
            if place == 0 {
                break;
            }
            digits[place - 1] += 1;
        }
    }
    found.coverage = Coverage::UpToLength(max_length);
    Ok(found)
}

fn judge_both(
    [a, b]: [&CheckedPattern; 2],
    text: &str,
    meter: &mut Meter,
) -> Result<(bool, bool), GenerateError> {
    meter.work(1 + text.len() as u64)?;
    Ok((meter.judge(a, text)?, meter.judge(b, text)?))
}

/// The shortest texts on which `first` and `second` disagree.
///
/// Each witness is run through both patterns before it is returned. That
/// confirmation has an allowance of its own, of the same size as the search's
/// (so that a search which spent its budget can still confirm what it found):
/// one call can spend up to **twice** `max_work` and `max_vm_steps`.
///
/// ```
/// use safex_vm::generate::{compare, GenerationLimits};
/// use safex_vm::{CheckedPattern, Extent, Ir, Limits};
///
/// let hex = |high| {
///     let mut ir = Ir::new();
///     let digit = ir.set(&[('0', '9'), ('a', high)]);
///     let pattern = ir.finish(digit, Extent::WholeText);
///     CheckedPattern::compile(&pattern, Limits::default()).unwrap()
/// };
/// let found = compare(&hex('z'), &hex('f'), &GenerationLimits::default()).unwrap();
/// assert_eq!(found.only_first.as_deref(), Some("g"));
/// assert_eq!(found.only_second, None);
/// ```
///
/// # Errors
///
/// A budget ran out before any difference was found
/// ([`GenerateError::Budget`] says up to which length there was none), or a
/// run of a pattern stopped on the pattern's own budgets.
pub fn compare(
    first: &CheckedPattern,
    second: &CheckedPattern,
    limits: &GenerationLimits,
) -> Result<Comparison, GenerateError> {
    compare_under(first, second, limits, Rules::default())
}

pub(super) fn compare_under(
    first: &CheckedPattern,
    second: &CheckedPattern,
    limits: &GenerationLimits,
    rules: Rules,
) -> Result<Comparison, GenerateError> {
    let meter = &mut Meter::new(*limits);
    // Each text of an exhaustive search is one candidate; the step budget is
    // what bounds it.
    let patterns = [first, second];
    let programs = [first.program(), second.program()];
    let sets = alphabet_sets(programs, meter)?;
    let found = if rules.product && programs.iter().all(|p| regular(p)) {
        let words = programs.iter().any(|p| {
            p.insts.iter().any(|i| {
                matches!(
                    i,
                    Inst::Assert(Assertion::WordBoundary | Assertion::NotWordBoundary)
                )
            })
        });
        let alphabet = representatives(&sets, 1, meter)?;
        product(programs, &alphabet, words, rules, meter)?
    } else {
        let equality = programs.iter().any(|p| p.history);
        enumerate(patterns, &sets, equality, meter)?
    };
    // A witness is only as good as the two patterns' own answers to it.
    let confirm = &mut Meter::new(*limits);
    for (text, expected) in [(&found.only_first, true), (&found.only_second, false)] {
        if let Some(text) = text {
            let (a, b) = judge_both(patterns, text, confirm)?;
            if a != expected || b == expected {
                return Err(GenerateError::Invariant);
            }
        }
    }
    Ok(found)
}
