//! # The Pike VM (SAFEX21 §5.2)
//!
//! A backtracking engine tries one path, fails, backs up and tries another;
//! on `(a|a)*b` the number of paths doubles with every character. A Pike VM
//! walks the input **once** and carries all paths along as threads:
//!
//! ```text
//! input:     a         a         a
//! threads:  {pc..} -> {pc..} -> {pc..} -> ...   never more than one per pc
//! ```
//!
//! ## Why it is safe to drop a second thread at the same instruction
//!
//! In M1 a thread's future depends only on (instruction, position). What it
//! did to get there never matters: no instruction looks at its history. So two
//! threads at one instruction and position will do exactly the same things,
//! and only one of them can be reported. We keep the one that leftmost-longest
//! prefers:
//!
//! 1. **the earliest start**, and among equal starts
//! 2. the higher `Split` priority (which only chooses captures, since the
//!    spans are identical).
//!
//! No comparison is needed: the thread list is always ordered by start,
//! because successors are appended in the list's order and the new start
//! thread is appended last. So "first to arrive wins" is the rule.
//!
//! ## Leftmost-first
//!
//! The same thread list, one rule changed. The list is also ordered by
//! priority, so when a thread matches, every thread **after** it is dropped
//! and those before it run on; the last match recorded is the answer
//! (`a|ab` on `ab` answers `a`, `ab|a` answers `ab`).
//!
//! ## Leftmost-longest
//!
//! When a thread matches we remember `(start, end)`, replacing it only for an
//! earlier start, or the same start and a later end. A match from a later
//! start never stops an earlier thread that is still running. Threads that
//! started after the recorded start can no longer win and are dropped. The
//! search ends when no thread is left.
//!
//! ## Passing over what cannot begin a match
//!
//! When no thread is alive, the only thing a position can do is start one, and
//! for many patterns the character there cannot begin a match. The VM then
//! jumps to the next one that can, and **charges the meters exactly what
//! walking there would have** ([`crate::skip`] says when the cost of a
//! position is a constant, so that this is possible).
//!
//! ## Iteration
//!
//! `find_all`, `split` and `replace` also remember the states that led nowhere
//! (see [`crate::memo`]), so that the next search does not try them again.
//!
//! ## `text up to`
//!
//! A `Scan` thread asks whether a stop begins at its position. The answer
//! comes from one automaton per stop set ([`crate::scan`]) that reads ahead
//! of the threads, at most the longest stop, and notes in a bit per byte
//! where stops begin. It only ever moves forward through a call (through a
//! line, under `each line`), so however many threads and searches ask, the
//! text is read once for each stop set.
//!
//! The answer depends on the position alone, so two threads at one `Scan`
//! still have the same future.
//!
//! ## Meters
//!
//! Work is charged **before** it is done, to counters that belong to the whole
//! call: they are never reset for a new start position or a new line. At most
//! two successors are considered per charged instruction, so the uncharged
//! "already has a thread" checks are proportional to charged work.

use crate::class::{self, AsciiSet};
use crate::error::{MatchError, MatchResource};
use crate::execution::ExecutionReport;
use crate::ir::MatchPolicy;
use crate::limits::Limits;
use crate::memo::{Memo, Rule};
use crate::program::{is_word, Assertion, Inst, Program};
use crate::skip::{SkipMode, StartSkip};
use crate::skip_scan::{self, StartScan};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::BuildHasherDefault;
use std::rc::Rc;

/// What a traced instruction did, as bits (`trace` feature).
pub(crate) mod did {
    /// Ran without reading.
    pub const RAN: u8 = 1;
    /// Waited for a character.
    pub const WAITED: u8 = 2;
    /// A test held, or a character was accepted.
    pub const PASSED: u8 = 4;
    /// A test failed, or a character was refused.
    pub const FAILED: u8 = 8;
}

/// An unset capture slot.
pub(crate) const UNSET: usize = usize::MAX;

/// Capture offsets, shared between threads and copied only on `Save`.
type Slots = Option<Rc<Vec<usize>>>;

struct Thread {
    pc: usize,
    start: usize,
    slots: Slots,
    /// At an `EqualText`: how many bytes of the capture have been matched.
    progress: usize,
}

/// A thread standing at an `EqualText`: the instruction, and how far into the
/// comparison it is.
type State = (usize, usize);

/// The best match found so far.
pub(crate) struct Found {
    pub start: usize,
    pub end: usize,
    slots: Slots,
}

impl Found {
    /// A capture-free result, only after its computation has been checked.
    pub(crate) fn uncaptured(start: usize, end: usize) -> Self {
        Self {
            start,
            end,
            slots: None,
        }
    }
    /// The offsets of capture `index`, if it took part.
    pub(crate) fn capture(&self, index: usize) -> Option<(usize, usize)> {
        let slots = self.slots.as_ref()?;
        let (a, b) = (*slots.get(2 * index)?, *slots.get(2 * index + 1)?);
        (a != UNSET && b != UNSET).then_some((a, b))
    }
}

/// What one call has consumed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// Weighted VM steps.
    pub steps: u64,
    /// Input scalars read.
    pub decode_steps: u64,
    /// Most threads in a list at once.
    pub peak_threads: usize,
    /// Conservative charged workspace under the reference model. Actual backend
    /// allocations can differ; this is not a process-memory measurement.
    pub workspace_bytes: u64,
    /// The most bytes an iteration's memo of dead states held at once, on top
    /// of `workspace_bytes`; the two together stay within
    /// `max_vm_workspace_bytes`.
    pub memo_bytes: u64,
}

/// How far one stop set's automaton has read, and where it has seen stops
/// begin.
struct Scanner {
    /// The window end it is reading up to (the line's end under `each line`).
    limit: usize,
    /// The byte offset it has read to.
    at: usize,
    state: u32,
    /// Bit `p`: a stop begins at byte `p`.
    begins: Vec<u64>,
}

/// The call-wide counters.
pub(crate) struct Meters {
    pub usage: Usage,
    pub(crate) execution: ExecutionReport,
    /// Of `usage.steps`, those spent reading ahead for `text up to`.
    scan_steps: u64,
    step_resource: MatchResource,
    step_limit: u64,
    decode_limit: u64,
    /// Positions passed without being run, so that tests can tell that the
    /// start skip did something.
    #[cfg(test)]
    pub(crate) skipped: u64,
    /// Test-only count of post-match scalar-width requests, not VM decodes.
    #[cfg(test)]
    pub(crate) scalar_peeks: usize,
    /// One byte of [`did`] bits per instruction, when a trace was asked for.
    #[cfg(feature = "trace")]
    pub(crate) trace: Vec<u8>,
}

fn exceeded(resource: MatchResource, limit: u64) -> MatchError {
    MatchError::LimitExceeded { resource, limit }
}

impl Meters {
    /// `iteration` selects which work budget this call draws on.
    pub(crate) fn new(limits: &Limits, iteration: bool) -> Self {
        let (step_resource, step_limit) = if iteration {
            (MatchResource::IterationSteps, limits.max_iteration_steps)
        } else {
            (MatchResource::MatchSteps, limits.max_match_steps)
        };
        Self {
            usage: Usage::default(),
            execution: ExecutionReport::default(),
            scan_steps: 0,
            step_resource,
            step_limit,
            decode_limit: limits.max_decode_steps,
            #[cfg(test)]
            skipped: 0,
            #[cfg(test)]
            scalar_peeks: 0,
            #[cfg(feature = "trace")]
            trace: Vec::new(),
        }
    }

    /// Note what the instruction at `pc` did. Nothing without the `trace`
    /// feature.
    #[inline]
    fn note(&mut self, _pc: usize, _bits: u8) {
        #[cfg(feature = "trace")]
        if let Some(seen) = self.trace.get_mut(_pc) {
            *seen |= _bits;
        }
    }

    #[inline]
    pub(crate) fn charge(&mut self, steps: u64) -> Result<(), MatchError> {
        // Past `u64::MAX` is past every limit, `u64::MAX` included.
        self.usage.steps = self
            .usage
            .steps
            .checked_add(steps)
            .filter(|&next| next <= self.step_limit)
            .ok_or(exceeded(self.step_resource, self.step_limit))?;
        Ok(())
    }

    /// Charge for `positions` passed by the start skip, each `per_position`
    /// match steps and one decode step, as one charge: all of it, or, if
    /// either budget cannot take it, nothing at all and `false`.
    pub(crate) fn pass(&mut self, positions: u64, per_position: u64) -> bool {
        let steps = positions
            .checked_mul(per_position)
            .and_then(|cost| self.usage.steps.checked_add(cost))
            .filter(|&next| next <= self.step_limit);
        let decodes = self
            .usage
            .decode_steps
            .checked_add(positions)
            .filter(|&next| next <= self.decode_limit);
        let (Some(steps), Some(decodes)) = (steps, decodes) else {
            return false;
        };
        self.usage.steps = steps;
        self.usage.decode_steps = decodes;
        true
    }

    /// Charge one step of a `text up to` automaton.
    fn scan(&mut self, steps: u64) -> Result<(), MatchError> {
        self.charge(steps)?;
        self.scan_steps = self.scan_steps.saturating_add(steps);
        Ok(())
    }

    /// Charge for reading one scalar.
    #[inline]
    pub(crate) fn decode(&mut self) -> Result<(), MatchError> {
        self.usage.decode_steps = self
            .usage
            .decode_steps
            .checked_add(1)
            .filter(|&next| next <= self.decode_limit)
            .ok_or(exceeded(MatchResource::DecodeSteps, self.decode_limit))?;
        Ok(())
    }
}

/// Does a position test hold at byte offset `at` of the **whole** input?
///
/// ```text
/// "a \r \n b"   offsets: 1 is an end of line, 3 is a start of line,
///   0 1  2  3   and 2 (between CR and LF) is neither.
/// ```
pub(crate) fn holds(assertion: Assertion, text: &str, at: usize) -> bool {
    let bytes = text.as_bytes();
    let before = at.checked_sub(1).and_then(|i| bytes.get(i)).copied();
    let after = bytes.get(at).copied();
    let word = |byte: Option<u8>| byte.is_some_and(is_word);
    match assertion {
        Assertion::WordBoundary => word(before) != word(after),
        Assertion::NotWordBoundary => word(before) == word(after),
        Assertion::StartOfText => at == 0,
        Assertion::EndOfText => at == text.len(),
        Assertion::StartOfLine => {
            at == 0 || before == Some(b'\n') || (before == Some(b'\r') && after != Some(b'\n'))
        }
        Assertion::EndOfLine => {
            at == text.len()
                || after == Some(b'\r')
                || (after == Some(b'\n') && before != Some(b'\r'))
        }
    }
}

/// One search: which bytes may be consumed, and where threads may start.
pub(crate) struct Window {
    /// First start offset.
    pub from: usize,
    /// No instruction consumes past this offset.
    pub to: usize,
    /// Start a thread at every position, or only at `from`.
    pub unanchored: bool,
    /// Stop at the first match found (enough for a yes/no answer). Such a
    /// search also records no captures, unless an instruction reads them.
    pub first_is_enough: bool,
}

/// The reusable state of one call.
pub(crate) struct Vm<'a> {
    program: &'a Program,
    text: &'a str,
    /// `P`, for the bound each search is checked against in a debug build (0
    /// otherwise). Found once a call: it takes a walk of the program, and a
    /// call may search every line.
    per_position: u64,
    max_threads: usize,
    current: Vec<Thread>,
    next: Vec<Thread>,
    /// `seen[pc] == generation` means `pc` already has a thread at the
    /// position being built.
    seen: Vec<u64>,
    generation: u64,
    stack: Vec<(usize, Slots)>,
    /// For each `EqualText` state ever met, the last position (generation)
    /// that had a thread in it. Every other instruction is marked in `seen`.
    /// Never cleared, so beginning a position costs nothing; its entries are
    /// bounded by the program (`K` per `EqualText`) and charged to the
    /// workspace. It grows only through `try_reserve`.
    states: HashMap<State, u64, BuildHasherDefault<DefaultHasher>>,
    /// The `EqualText` states that have a thread at this position.
    live_states: u64,
    best: Option<Found>,
    /// Under `leftmost-first`: a match was just recorded, so every thread of
    /// lower priority than the one that made it is to be dropped.
    cut: bool,
    /// Only during an iteration that may search more than once.
    memo: Option<Memo>,
    /// Owned setup observations and a deliberately forced legacy probe.
    /// Neither field exists in a shipping VM.
    #[cfg(test)]
    memo_eligibility_probes: usize,
    #[cfg(test)]
    force_disabled_memo_probe: bool,
    /// Set for an unanchored search that may pass over positions.
    skip: Option<(&'a StartSkip, SkipMode)>,
    /// An injected byte scan for the skip, and whether it is trusted.
    scanner: Option<(&'static dyn StartScan, bool)>,
    /// The most bytes past the offset the injected scanner is handed next:
    /// see [`FIRST_WINDOW`].
    window: usize,
    /// The ASCII map of each class, or none: the test then searches.
    class_sets: &'a [AsciiSet],
    /// One per `text up to` table.
    scanners: Vec<Scanner>,
    /// What `after` / `before` windows are run in.
    looks: crate::look::Scratch,
    /// The window of the search being run.
    from: usize,
    to: usize,
    /// The bytes reserved for this call.
    workspace: u64,
    /// `max_vm_workspace_bytes`.
    max_workspace: u64,
    /// Does this search record captures? Not for a yes/no answer
    /// ([`Window::first_is_enough`]), unless the program holds `EqualText`,
    /// the one instruction that reads them. A `Save` is charged its weight
    /// either way, so steps, and every bound on them, are the same.
    keep_captures: bool,
}

/// An injected scanner is handed a **growing window** (SAFEX21 §5.2). Its
/// reading is not metered, and it may stop early, to be asked again at the
/// next position: handed the whole remaining budget each time, one that reads
/// all it is given would do work quadratic in it. So it is handed at most this
/// many bytes past the offset at first, twice as many after it used them all,
/// and otherwise twice what it passed, never fewer than this:
///
/// ```text
/// passes 1 byte a time:   64, 64, 64, ...            at most 64 a call
/// passes all it is given: 64, 128, 256, 512, ...     at most 2 x passed
/// ```
///
/// Either way the sum is bounded by the calls and the bytes passed. A short
/// window is only an early stop, so no answer or meter depends on it.
const FIRST_WINDOW: usize = 64;

/// The sizes the workspace formula is made of (SAFEX21 §5.2).
///
/// A budget that was computed with `size_of` would change whenever a structure
/// did: the same call would report another [`Usage::workspace_bytes`], and a
/// pattern admitted today might be refused tomorrow, or on a 32-bit target.
/// So the formula is over these numbers. They are what the structures measure
/// on a 64-bit target; a test compares them, so that a structure which grows
/// cannot be priced below its size unnoticed.
pub(crate) mod frozen {
    /// A machine word: one `usize`, such as a capture offset.
    pub const WORD: u64 = 8;
    /// A thread in a list.
    pub const THREAD: u64 = 32;
    /// An entry of the closure stack: an instruction and its capture slots.
    pub const STACK_ENTRY: u64 = 16;
    /// An `EqualText` state: an instruction and a distance.
    pub const STATE: u64 = 16;
    /// A kept `EqualText` state with the position it was last seen at.
    pub const STATE_ENTRY: u64 = 24;
    /// One word of a scanner's bit set.
    pub const SCAN_WORD: u64 = 8;
    /// The automaton state of one `text up to` table.
    pub const SCANNER: u64 = 48;
}

// No structure may be priced below its size, on any target: a build where one
// is does not compile.
const _: () = {
    use std::mem::size_of;
    assert!(size_of::<usize>() as u64 <= frozen::WORD);
    assert!(size_of::<Thread>() as u64 <= frozen::THREAD);
    assert!(size_of::<(usize, Slots)>() as u64 <= frozen::STACK_ENTRY);
    assert!(size_of::<State>() as u64 <= frozen::STATE);
    assert!(size_of::<(State, u64)>() as u64 <= frozen::STATE_ENTRY);
    assert!(size_of::<u64>() as u64 <= frozen::SCAN_WORD);
    assert!(size_of::<Scanner>() as u64 <= frozen::SCANNER);
};

/// What the scanners of a text of `length` bytes add to the workspace.
fn scanner_bytes(program: &Program, length: usize) -> Option<u64> {
    let each = (length as u64 / 64 + 1) * frozen::SCAN_WORD + frozen::SCANNER;
    (program.scans.len() as u64).checked_mul(each)
}

/// The bytes one call's workspace takes for `program`, before the scanners'
/// bit per input byte. It depends only on the program, so [`crate::CheckedPattern::compile`] refuses a pattern whose
/// every call would fail, and each call reports it in [`Usage`]. `None` if it does
/// not fit a `u64`: that is over every budget.
pub(crate) fn workspace_bytes(program: &Program) -> Option<u64> {
    let n = program.insts.len();
    let word = frozen::WORD;
    let slot_vector = if program.slot_count == 0 {
        0
    } else {
        // The offsets, plus the Rc counters and the Vec header.
        (program.slot_count as u64 + 5) * word
    };
    // Two lists, the seen marks, the closure stack (two successors per
    // instruction), and at most one live slot vector per list entry, per
    // `Save` executed at a position, and for the best match.
    let looks = crate::look::Scratch::bytes(program);
    let per_inst = 2 * frozen::THREAD + 8 + 2 * frozen::STACK_ENTRY + 3 * slot_vector;
    (n as u64)
        .checked_mul(per_inst)?
        .checked_add(4 * slot_vector)?
        .checked_add(frozen::STACK_ENTRY)?
        .checked_add(looks?)
}

fn reserve<T>(capacity: usize) -> Result<Vec<T>, MatchError> {
    let mut v = Vec::new();
    v.try_reserve_exact(capacity)
        .map_err(|_| MatchError::AllocationFailed)?;
    Ok(v)
}

impl<'a> Vm<'a> {
    /// Admit the workspace against its budget, then reserve it.
    pub(crate) fn new(
        program: &'a Program,
        text: &'a str,
        limits: &Limits,
        meters: &mut Meters,
    ) -> Result<Self, MatchError> {
        let n = program.insts.len();
        let needed = workspace_bytes(program)
            .zip(scanner_bytes(program, text.len()))
            .and_then(|(search, scanners)| search.checked_add(scanners))
            .filter(|&needed| needed <= limits.max_vm_workspace_bytes)
            .ok_or(exceeded(
                MatchResource::WorkspaceBytes,
                limits.max_vm_workspace_bytes,
            ))?;
        meters.usage.workspace_bytes = needed;
        let mut seen = reserve(n)?;
        seen.resize(n, 0);
        let mut scanners = reserve(program.scans.len())?;
        for _ in &program.scans {
            let words = text.len() / 64 + 1;
            let mut begins = reserve(words)?;
            begins.resize(words, 0);
            scanners.push(Scanner {
                limit: usize::MAX,
                at: 0,
                state: 0,
                begins,
            });
        }
        Ok(Self {
            program,
            text,
            per_position: if cfg!(debug_assertions) {
                program.weighted_size()
            } else {
                0
            },
            max_threads: limits.max_live_threads,
            current: reserve(n)?,
            next: reserve(n)?,
            seen,
            generation: 0,
            stack: reserve(2 * n + 1)?,
            states: HashMap::default(),
            live_states: 0,
            best: None,
            cut: false,
            memo: None,
            #[cfg(test)]
            memo_eligibility_probes: 0,
            #[cfg(test)]
            force_disabled_memo_probe: false,
            skip: None,
            scanner: None,
            window: FIRST_WINDOW,
            class_sets: &[],
            scanners,
            looks: crate::look::Scratch::new(program)?,
            from: 0,
            to: text.len(),
            workspace: needed,
            max_workspace: limits.max_vm_workspace_bytes,
            keep_captures: true,
        })
    }

    /// Does a stop of table `table` begin at byte `at`, and end within the
    /// window? Reads on as far as it takes to know, charging each scalar.
    ///
    /// Within one search the positions asked about never go back, and no later
    /// search asks about one before where it starts.
    fn stop_begins(
        &mut self,
        meters: &mut Meters,
        table: usize,
        at: usize,
    ) -> Result<bool, MatchError> {
        let stops = &self.program.scans[table];
        let scanner = &mut self.scanners[table];
        // A new line, or a search that starts past all that was read: nothing
        // behind it will ever be asked about.
        if scanner.limit != self.to || scanner.at < self.from {
            scanner.limit = self.to;
            scanner.at = self.from;
            scanner.state = 0;
        }
        // A stop beginning at `at` ends within the longest stop of it.
        let enough = at.saturating_add(stops.longest_bytes()).min(self.to);
        while scanner.at < enough {
            let Some(c) = self.text[scanner.at..].chars().next() else {
                break;
            };
            meters.decode()?;
            meters.scan(stops.step_cost())?;
            scanner.state = stops.step(scanner.state, c);
            scanner.at += c.len_utf8();
            let (bytes, _) = stops.ends[scanner.state as usize];
            if bytes > 0 {
                let begin = scanner.at - bytes as usize;
                scanner.begins[begin / 64] |= 1 << (begin % 64);
            }
        }
        Ok(scanner.begins[at / 64] >> (at % 64) & 1 == 1)
    }

    /// Remember dead states across the searches of this call, in what the
    /// fixed workspace left of `max_vm_workspace_bytes`.
    ///
    /// Only for searches that all end their window at the same place: a state
    /// dead under one end need not be dead under another.
    ///
    /// And only for a program whose threads carry no history
    /// ([`Program::memo_admissible`]): otherwise there is no memo at all.
    pub(crate) fn remember_dead_states(&mut self, rule: Rule, limits: &Limits) {
        // With no memo to clear, Off has no state change to make. Avoid walking
        // the program to prove the eligibility of a memo we will not create.
        // An existing memo still takes the old eligibility/reset path below.
        let idle_off = rule == Rule::Off && self.memo.is_none();
        #[cfg(test)]
        let idle_off = idle_off && !self.force_disabled_memo_probe;
        if idle_off {
            return;
        }
        #[cfg(test)]
        {
            self.memo_eligibility_probes += 1;
        }
        if !self.program.memo_admissible() {
            return;
        }
        let room = limits.max_vm_workspace_bytes.saturating_sub(self.workspace);
        self.memo = (rule != Rule::Off).then(|| Memo::new(rule, room));
    }

    /// Let the searches of this call pass over positions where no match can
    /// begin. Only for unanchored searches; `skip` must be of this program.
    pub(crate) fn skip_starts(&mut self, skip: &'a StartSkip, mode: SkipMode) {
        self.skip = (mode != SkipMode::Off).then_some((skip, mode));
    }

    /// Scan with `scanner` where the skip would use the built-in scan; see
    /// [`skip_scan::scan_injected`] for what is checked.
    pub(crate) fn use_start_scan(&mut self, scanner: &'static dyn StartScan, trusted: bool) {
        self.scanner = Some((scanner, trusted));
    }

    /// Test ASCII characters against these maps, which must be those of this
    /// program's classes ([`class::ascii_sets`]).
    pub(crate) fn use_class_sets(&mut self, sets: &'a [AsciiSet]) {
        self.class_sets = sets;
    }

    /// Is the skip one of the variants a test broke on purpose? Those may
    /// break what [`Self::search`] asserts.
    fn broken_on_purpose(&self) -> bool {
        self.skip.is_some_and(|(_, mode)| mode != SkipMode::Exact)
    }

    /// Called where a thread is about to be started at `at`, with `seen` clean,
    /// no thread waiting and no match recorded. Pass over the positions from
    /// `at` whose character no thread of the start closure accepts, charging
    /// each what running it would have cost. Returns where to start the thread
    /// and how many positions were passed.
    ///
    /// Running one such position would have done, in order: start the
    /// closure (part of `q`, leaving `W` threads waiting), read the character
    /// (one decode step), test the `W` threads (the rest of `q`), none going
    /// on. The state after it is the state before it, one character on. So
    /// `k` of them are `k x q` steps and `k` decode steps.
    ///
    /// Only whole positions that **both** budgets can pay for are passed, so
    /// this never raises an error itself: the charge that fails is the same
    /// one, at the same counts, as when every position is run. The budget
    /// also bounds the bytes read here before they are charged.
    fn skip_ahead(&mut self, meters: &mut Meters, at: usize, to: usize) -> (usize, u64) {
        let stay = (at, 0);
        let Some((skip, mode)) = self.skip else {
            return stay;
        };
        // The seed would fail: let it.
        if skip.threads > self.max_threads {
            return stay;
        }
        #[cfg(not(test))]
        let _ = mode;
        // A dead state is dropped without charge, so where the memo can prune
        // a position does not cost `q`.
        let prunes = self.memo.as_ref().is_some_and(|m| m.may_prune_from(at));
        #[cfg(test)]
        let prunes = prunes && mode != SkipMode::IgnoresMemo;
        if prunes {
            return stay;
        }
        // A trace records what each position did.
        #[cfg(feature = "trace")]
        if !meters.trace.is_empty() {
            return stay;
        }
        // The common case on dense text: one bit test, before any division.
        let bytes = self.text.as_bytes();
        match bytes.get(at) {
            Some(&byte) if at < to && !skip.lead.contains(byte) => {}
            _ => return stay,
        }
        let q = skip.per_position;
        let budget = || {
            // A count never passes its limit; saturating all the same.
            (meters.step_limit.saturating_sub(meters.usage.steps) / q).min(
                meters
                    .decode_limit
                    .saturating_sub(meters.usage.decode_steps),
            )
        };
        #[cfg(not(test))]
        let budget = budget();
        #[cfg(test)]
        let budget = if mode == SkipMode::Unbounded {
            u64::MAX
        } else {
            budget()
        };
        let max_bytes = usize::try_from(budget).unwrap_or(usize::MAX);
        let window = bytes.get(..to).unwrap_or(bytes);
        // A scanner's reading is not metered, so it is handed no more than
        // the budget pays for: the text ends at the last character boundary at
        // or below `at + max_bytes`. `at` is a boundary, so this stops there
        // at the latest, after at most three steps back.
        let mut cut = at.saturating_add(max_bytes).min(window.len());
        // An injected one, no more than its growing window either.
        let grows = self.scanner.is_some();
        #[cfg(test)]
        let grows = grows && !matches!(mode, SkipMode::Unbounded | SkipMode::NoGrowth);
        if grows {
            cut = cut.min(at.saturating_add(self.window));
        }
        while !self.text.is_char_boundary(cut) {
            cut -= 1;
        }
        let handed = window.get(..cut).unwrap_or(window);
        #[cfg(test)]
        let handed = if mode == SkipMode::Uncut {
            window
        } else {
            handed
        };
        let (landing, passed) = match self.scanner {
            None => skip_scan::scan(handed, at, max_bytes, &skip.lead),
            Some((scanner, trusted)) => {
                let lead = &skip.lead;
                // It is given the bytes from `at` on, as offset 0, so that
                // there is nothing before `at` for it to read. A landing that
                // does not fit when `at` is added back is as bad as any other.
                let tail = handed.get(at..).unwrap_or(&[]);
                let answer = skip_scan::scan_injected(scanner, trusted, tail, 0, max_bytes, lead)
                    .and_then(|(landing, passed)| Some((at.checked_add(landing)?, passed)));
                match answer {
                    Some((landing, passed)) => {
                        self.window = if landing == handed.len() {
                            self.window.saturating_mul(2)
                        } else {
                            // `landing >= at`: it was checked.
                            FIRST_WINDOW.max(landing.saturating_sub(at).saturating_mul(2))
                        };
                        (landing, passed)
                    }
                    // It broke its contract. Walk for the rest of the call, so
                    // that a broken one costs one wasted scan, not one at
                    // every position.
                    None => {
                        self.skip = None;
                        return stay;
                    }
                }
            }
        };
        #[cfg(test)]
        let (landing, passed) = match mode {
            SkipMode::Scanner(fault) => {
                skip_scan::scan_with(handed, at, max_bytes, &skip.lead, fault)
            }
            _ => (landing, passed),
        };
        if passed == 0 {
            return stay;
        }
        // `passed <= budget`, so this fits; if it ever did not, nothing is
        // written and the position is run instead.
        let fits = meters.pass(passed, q);
        // Broken on purpose: charge what no budget pays for.
        #[cfg(test)]
        let fits = fits || {
            if mode == SkipMode::Unbounded {
                let steps = passed.saturating_mul(q);
                meters.usage.steps = meters.usage.steps.saturating_add(steps);
                meters.usage.decode_steps = meters.usage.decode_steps.saturating_add(passed);
            }
            mode == SkipMode::Unbounded
        };
        if !fits {
            return stay;
        }
        #[cfg(test)]
        if mode == SkipMode::OneStepShort {
            meters.usage.steps -= 1;
        }
        // What the first passed position's seed would have reached.
        meters.usage.peak_threads = meters.usage.peak_threads.max(skip.threads);
        #[cfg(test)]
        {
            meters.skipped += passed;
        }
        self.advance();
        (landing, passed)
    }

    /// Begin the thread list of a new position.
    fn advance(&mut self) {
        self.generation += 1;
        self.live_states = 0;
    }

    /// Is this the first thread in this state at this position?
    ///
    /// The state is the instruction and, at an `EqualText`, how far into the
    /// comparison the thread is. **What it captured is not part of it**, even
    /// though a comparison reads the captures. That is safe because of what
    /// the ambiguity check decided ([`crate::ambiguity`]): the pattern, with
    /// each comparison replaced by a copy of what was captured, gives no text
    /// two results.
    ///
    /// Suppose two threads are in one state with different captures, and one
    /// of them, `A`, can still match with the rest of the text. In the copy
    /// pattern the other, `B`, has read the same text so far and is at the
    /// same place (mid-comparison it may follow `A`'s path through the copy,
    /// which read the very same characters). So `B` followed by `A`'s ending
    /// is a second result for one text, which the check ruled out. Therefore
    /// **neither can match**, and dropping either changes nothing.
    ///
    /// So the states are fixed in number by the program, one per instruction
    /// and at most `K` per `EqualText`: the step bound does not depend on the
    /// check, only the answers do. `EqualText` states are not known at
    /// admission, so each is charged to the workspace budget before it is
    /// kept.
    #[inline]
    fn first(
        &mut self,
        meters: &mut Meters,
        pc: usize,
        progress: usize,
    ) -> Result<bool, MatchError> {
        if !matches!(self.program.insts[pc], Inst::EqualText(..)) {
            if self.seen[pc] == self.generation {
                return Ok(false);
            }
            self.seen[pc] = self.generation;
            return Ok(true);
        }
        self.first_equal_text(meters, pc, progress)
    }

    /// Equality tracks progress in a map. Keep this accounting and allocation
    /// path out of the ordinary instruction's small generation-mark check.
    #[cold]
    #[inline(never)]
    fn first_equal_text(
        &mut self,
        meters: &mut Meters,
        pc: usize,
        progress: usize,
    ) -> Result<bool, MatchError> {
        let state = (pc, progress);
        let known = self.states.get(&state).copied();
        if known == Some(self.generation) {
            return Ok(false);
        }
        // This state and, in the lists for this position and the last, its
        // thread and capture slots; three times over for container room.
        let slot_vector = (self.program.slot_count as u64 + 5) * frozen::WORD;
        let each = 3 * (frozen::STATE + 2 * frozen::THREAD) + 2 * slot_vector;
        // And an entry for every state met before, which the table keeps.
        let entry = 3 * frozen::STATE_ENTRY;
        let entries = self.states.len() as u64 + u64::from(known.is_none());
        let needed = each
            .checked_mul(self.live_states + 1)
            .and_then(|threads| self.workspace.checked_add(threads))
            .zip(entry.checked_mul(entries))
            .and_then(|(sum, table)| sum.checked_add(table))
            .filter(|&needed| needed <= self.max_workspace)
            .ok_or(exceeded(MatchResource::WorkspaceBytes, self.max_workspace))?;
        meters.usage.workspace_bytes = meters.usage.workspace_bytes.max(needed);
        if known.is_none() {
            self.states
                .try_reserve(1)
                .map_err(|_| MatchError::AllocationFailed)?;
        }
        self.states.insert(state, self.generation);
        self.live_states += 1;
        Ok(true)
    }

    /// Queue a thread that waits for the next character.
    fn wait(&mut self, meters: &mut Meters, thread: Thread) -> Result<(), MatchError> {
        if self.next.len() >= self.max_threads {
            return Err(exceeded(
                MatchResource::LiveThreads,
                self.max_threads as u64,
            ));
        }
        self.next
            .try_reserve(1)
            .map_err(|_| MatchError::AllocationFailed)?;
        self.next.push(thread);
        meters.usage.peak_threads = meters.usage.peak_threads.max(self.next.len());
        Ok(())
    }

    /// The bytes an `EqualText` compares against: what the capture at `slot`
    /// recorded, or `None` if it recorded nothing, and then the thread dies.
    fn recorded(
        &self,
        slots: &Slots,
        slot: usize,
        bound: u32,
    ) -> Result<Option<(usize, usize)>, MatchError> {
        let Some(slots) = slots else {
            return Ok(None);
        };
        let (Some(&from), Some(&to)) = (slots.get(slot), slots.get(slot + 1)) else {
            return Err(MatchError::Invariant);
        };
        if from == UNSET || to == UNSET {
            return Ok(None);
        }
        // A scalar is at most four bytes.
        match to.checked_sub(from) {
            Some(length) if length as u64 <= 4 * u64::from(bound) && to <= self.text.len() => {
                Ok(Some((from, to)))
            }
            _ => Err(MatchError::Invariant),
        }
    }

    /// Follow every non-consuming instruction from `pc` at offset `at`, adding
    /// the threads that now wait for a character to `self.next`. An explicit
    /// stack, popped in priority order.
    #[inline(always)]
    fn add(
        &mut self,
        meters: &mut Meters,
        pc: usize,
        start: usize,
        slots: Slots,
        at: usize,
    ) -> Result<(), MatchError> {
        // A straight continuation has priority over every pending branch.
        // Keep it here: storing and loading it through the vector adds no
        // information. Only alternatives need the pending-branch stack.
        let mut immediate = Some((pc, slots));
        while let Some((pc, mut slots)) = immediate.take().or_else(|| self.stack.pop()) {
            if !self.first(meters, pc, 0)? {
                continue;
            }
            if let Some(memo) = &mut self.memo {
                // The program's length fits: `memo_admissible` checked it.
                let state = pc as u32;
                if memo.is_dead(state, at) {
                    continue;
                }
                if let Some(best) = &self.best {
                    memo.visited(state, at, best.end);
                }
            }
            let inst = self.program.insts[pc];
            let waits = match inst {
                Inst::Char(_) | Inst::Class(_) | Inst::Switch(_) => true,
                // Where a stop begins it goes on; anywhere else it reads on.
                Inst::Scan(table) => !self.stop_begins(meters, table, at)?,
                // An empty capture is equal to the empty text, at once.
                Inst::EqualText(slot, bound) => self
                    .recorded(&slots, slot, bound)?
                    .is_some_and(|(from, to)| from < to),
                _ => false,
            };
            meters.note(pc, if waits { did::WAITED } else { did::RAN });
            if waits {
                // Charged when it is tested against a character.
                let thread = Thread {
                    pc,
                    start,
                    slots,
                    progress: 0,
                };
                self.wait(meters, thread)?;
                continue;
            }
            meters.charge(self.program.thread_cost(inst))?;
            match inst {
                // Here without waiting: the capture is empty (go on) or was
                // never recorded (die).
                Inst::EqualText(slot, bound) => {
                    if self.recorded(&slots, slot, bound)?.is_some() {
                        immediate = Some((pc + 1, slots));
                    }
                }
                Inst::Scan(_) => immediate = Some((pc + 1, slots)),
                Inst::Look(window) => {
                    let passes = self.looks.test(
                        self.program,
                        self.class_sets,
                        self.text,
                        pc,
                        window,
                        at,
                        |cost| meters.charge(cost),
                    )?;
                    meters.note(pc, if passes { did::PASSED } else { did::FAILED });
                    if passes {
                        immediate = Some((self.program.looks[window].exit, slots));
                    }
                }
                // The VM's program has none; a thread that met one would die.
                Inst::Oblige(..) => {}
                Inst::Jmp(target) => immediate = Some((target, slots)),
                Inst::Split(first, second) => {
                    // Keep the conservative two-successor reservation;
                    // the first successor itself stays local.
                    self.stack
                        .try_reserve(2)
                        .map_err(|_| MatchError::AllocationFailed)?;
                    self.stack.push((second, slots.clone()));
                    immediate = Some((first, slots));
                }
                Inst::Assert(assertion) => {
                    let passes = holds(assertion, self.text, at);
                    meters.note(pc, if passes { did::PASSED } else { did::FAILED });
                    if passes {
                        immediate = Some((pc + 1, slots));
                    }
                }
                Inst::Save(slot) => {
                    // The vector is made by the first `Save`, whose weight
                    // (1 + slot count) pays for it. A start that saves
                    // nothing allocates nothing, and neither does a search
                    // that keeps no captures: a yes/no answer reads none.
                    if self.keep_captures {
                        let count = self.program.slot_count;
                        let shared = slots.get_or_insert_with(|| Rc::new(vec![UNSET; count]));
                        Rc::make_mut(shared)[slot] = at;
                    }
                    immediate = Some((pc + 1, slots));
                }
                Inst::Match => {
                    // Under leftmost-first the threads still running are all
                    // of higher priority than any that matched before, so the
                    // newest match is the one.
                    let first = self.program.policies.match_policy == MatchPolicy::LeftmostFirst;
                    let better = first
                        || self
                            .best
                            .as_ref()
                            .is_none_or(|b| start < b.start || (start == b.start && at > b.end));
                    if better {
                        if let Some(memo) = &mut self.memo {
                            memo.extended();
                        }
                        self.best = Some(Found {
                            start,
                            end: at,
                            slots,
                        });
                    }
                    if first {
                        // What is left on the stack has lower priority.
                        self.stack.clear();
                        self.cut = true;
                    }
                }
                #[cfg(test)]
                Inst::RecallStart => {
                    let recalled = slots.as_ref().is_some_and(|slots| {
                        let first = self.text.get(slots[0]..).and_then(|s| s.chars().next());
                        let here = self.text[..at].char_indices().next_back();
                        here.is_some_and(|(i, c)| i > slots[0] && Some(c) == first)
                    });
                    if recalled {
                        immediate = Some((pc + 1, slots));
                    }
                }
                Inst::Char(_) | Inst::Class(_) | Inst::Switch(_) => {}
            }
        }
        Ok(())
    }

    /// Move the offsets of each `trimmed` capture of the chosen match inwards
    /// (see [`crate::trim`]). Only here, after matching: `the same text as`
    /// reads the raw offsets while it runs.
    fn trim_captures(&mut self, meters: &mut Meters) -> Result<(), MatchError> {
        let program = self.program;
        let text = self.text;
        let Some(Found {
            slots: Some(slots), ..
        }) = self.best.as_mut()
        else {
            return Ok(());
        };
        for &capture in &program.trimmed {
            let (Some(&from), Some(&to)) = (slots.get(2 * capture), slots.get(2 * capture + 1))
            else {
                continue;
            };
            // A capture that took no part has no value to trim.
            if from == UNSET || to == UNSET {
                continue;
            }
            let (from, to) = crate::trim::trimmed(meters, text, from, to)?;
            let slots = Rc::make_mut(slots);
            slots[2 * capture] = from;
            slots[2 * capture + 1] = to;
        }
        Ok(())
    }

    /// Run one search over `window`, drawing on the call's meters.
    pub(crate) fn search(
        &mut self,
        meters: &mut Meters,
        window: &Window,
    ) -> Result<Option<Found>, MatchError> {
        self.best = None;
        self.current.clear();
        self.next.clear();
        self.stack.clear();
        if let Some(memo) = &mut self.memo {
            memo.begin(window.from);
        }
        (self.from, self.to) = (window.from, window.to);
        self.keep_captures = !window.first_is_enough || self.program.history;
        let before = meters.usage.steps - meters.scan_steps;
        let mut positions = 1_u64;
        let mut at = window.from;
        self.advance();
        if window.unanchored {
            let (landing, passed) = self.skip_ahead(meters, at, window.to);
            at = landing;
            positions += passed;
        }
        self.add(meters, 0, at, None, at)?;

        loop {
            // The threads of lower priority than a match are those not yet
            // stepped; the list being built holds only higher ones.
            self.cut = false;
            std::mem::swap(&mut self.current, &mut self.next);
            self.next.clear();
            if window.first_is_enough && self.best.is_some() {
                break;
            }
            // With no thread left, only a new start could still matter.
            let may_seed = window.unanchored && self.best.is_none();
            if at >= window.to || (self.current.is_empty() && !may_seed) {
                break;
            }
            let Some(c) = self.text[at..].chars().next() else {
                break;
            };
            meters.decode()?;
            let after = at + c.len_utf8();
            positions += 1;
            self.advance();
            // Did any thread read `c` and go on? If so `seen` and `next` are
            // not clean, and nothing may be skipped at the next position.
            let mut advanced = false;

            let mut threads = std::mem::take(&mut self.current);
            for thread in threads.drain(..) {
                if self.best.as_ref().is_some_and(|b| thread.start > b.start) {
                    continue;
                }
                let inst = self.program.insts[thread.pc];
                meters.charge(self.program.thread_cost(inst))?;
                // Where a thread that consumes `c` goes on.
                let mut progress = 0;
                let on = match inst {
                    Inst::EqualText(slot, bound) => {
                        let Some((from, to)) = self.recorded(&thread.slots, slot, bound)? else {
                            continue;
                        };
                        let done = from + thread.progress;
                        let expected = self.text[..to].get(done..).and_then(|s| s.chars().next());
                        if expected != Some(c) {
                            None
                        } else if done + c.len_utf8() == to {
                            Some(thread.pc + 1)
                        } else {
                            progress = thread.progress + c.len_utf8();
                            Some(thread.pc)
                        }
                    }
                    // Asked before and told no: it reads on.
                    Inst::Scan(_) => Some(thread.pc),
                    Inst::Char(expected) => (c == expected).then_some(thread.pc + 1),
                    // Charged above, by its ranges, however it is tested.
                    Inst::Class(class) => {
                        class::contains(self.class_sets.get(class), &self.program.classes[class], c)
                            .then_some(thread.pc + 1)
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
                meters.note(
                    thread.pc,
                    if on.is_some() {
                        did::PASSED
                    } else {
                        did::FAILED
                    },
                );
                if let Some(pc) = on {
                    advanced = true;
                    if progress > 0 {
                        // Still comparing: it waits at the same instruction.
                        if self.first(meters, pc, progress)? {
                            self.wait(meters, Thread { progress, ..thread })?;
                        }
                        continue;
                    }
                    self.add(meters, pc, thread.start, thread.slots, after)?;
                    if self.cut {
                        break;
                    }
                }
            }
            self.current = threads;
            at = after;
            if window.unanchored && self.best.is_none() {
                #[cfg(test)]
                let advanced =
                    advanced && !matches!(self.skip, Some((_, SkipMode::IgnoresAdvance)));
                if !advanced {
                    debug_assert!(self.broken_on_purpose() || self.next.is_empty());
                    let (landing, passed) = self.skip_ahead(meters, at, window.to);
                    at = landing;
                    positions += passed;
                }
                self.add(meters, 0, at, None, at)?;
            }
        }

        // The modelled bound, checked against this run's real positions.
        // Reading ahead for `text up to` belongs to the call, not to one
        // search, and is left out here.
        debug_assert!(
            self.broken_on_purpose()
                || meters.usage.steps - meters.scan_steps - before
                    <= self.per_position.saturating_mul(positions),
            "metered steps exceeded the modelled P x (N + 1) bound"
        );
        if let Some(memo) = &mut self.memo {
            memo.commit();
            meters.usage.memo_bytes = meters.usage.memo_bytes.max(memo.peak());
        }
        // A yes or no answer hands no capture back, so nothing is read.
        if !window.first_is_enough {
            self.trim_captures(meters)?;
        }
        Ok(self.best.take())
    }
}

#[cfg(kani)]
#[path = "vm_proofs.rs"]
mod proofs;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{Extent, Ir};
    use crate::lower::lower;
    use crate::trie::Sharing;
    use crate::validate::validate;

    #[test]
    fn disabled_memo_setup_keeps_the_old_state_matrix_without_an_idle_probe() {
        let limits = Limits::default();
        for history in [false, true] {
            let mut program = comparing(if history {
                vec![Inst::EqualText(0, 1), Inst::Match]
            } else {
                vec![Inst::Char('a'), Inst::Match]
            });
            program.extent = Extent::Search;
            assert_eq!(program.memo_admissible(), !history);
            for rule in [
                Rule::Off,
                Rule::Sound,
                Rule::IgnorePosition,
                Rule::OneEarly,
                Rule::AtTheEnd,
            ] {
                for existing in [false, true] {
                    let mut meters = Meters::new(&limits, false);
                    let mut vm = Vm::new(&program, "a", &limits, &mut meters).unwrap();
                    assert!(vm.memo.is_none(), "a fresh VM has no memo");
                    if existing {
                        let mut memo = Memo::new(Rule::Sound, u64::MAX);
                        memo.visited(0, 2, 0);
                        memo.commit();
                        assert!(memo.is_dead(0, 2));
                        vm.memo = Some(memo);
                    }
                    let before = meters.usage;
                    vm.remember_dead_states(rule, &limits);
                    let expected_probe = usize::from(rule != Rule::Off || existing);
                    assert_eq!(vm.memo_eligibility_probes, expected_probe);
                    assert_eq!(meters.usage, before, "setup has no meter event");
                    if history {
                        assert_eq!(vm.memo.is_some(), existing);
                        if let Some(memo) = &vm.memo {
                            assert!(memo.is_dead(0, 2), "ineligible state is untouched");
                        }
                    } else if rule == Rule::Off {
                        assert!(vm.memo.is_none(), "Off clears an eligible old memo");
                    } else {
                        let memo = vm.memo.as_ref().unwrap();
                        assert_eq!(memo.peak(), 0, "enabled setup replaces old marks");
                        assert!(!memo.is_dead(0, 2));
                    }
                }
            }
        }
    }

    #[test]
    fn disabled_memo_owned_forced_probe_is_observable() {
        let program = comparing(vec![Inst::Char('a'), Inst::Match]);
        let limits = Limits::default();
        let mut meters = Meters::new(&limits, false);
        let mut vm = Vm::new(&program, "", &limits, &mut meters).unwrap();
        vm.force_disabled_memo_probe = true;
        assert!(vm.force_disabled_memo_probe);
        let before = meters.usage;
        vm.remember_dead_states(Rule::Off, &limits);
        assert_eq!(vm.memo_eligibility_probes, 1, "the old probe was forced");
        assert!(vm.memo.is_none());
        assert_eq!(meters.usage, before);
    }

    #[test]
    fn disabled_memo_probe_changes_no_search_result_usage_error_or_trace() {
        let mut programs = Vec::new();
        for kind in 0..4 {
            let mut ir = Ir::new();
            let root = match kind {
                0 => ir.literal("ab"),
                1 => {
                    let a = ir.literal("a");
                    let b = ir.literal("b");
                    ir.choice(&[a, b])
                }
                2 => {
                    let a = ir.literal("a");
                    ir.capture("picked", a)
                }
                _ => {
                    let a = ir.literal("a");
                    let saved = ir.capture("picked", a);
                    let same = ir.same_text("picked");
                    ir.seq(&[saved, same])
                }
            };
            let extent = if kind == 3 {
                Extent::AtStart
            } else {
                Extent::Search
            };
            let pattern = ir.finish(root, extent);
            let checked = crate::CheckedPattern::compile(&pattern, Limits::default()).unwrap();
            programs.push(checked.program().clone());
        }
        for program in &programs {
            let required = workspace_bytes(program).unwrap();
            for text in ["", "a", "ab", "aa", "x", "🙂a"] {
                for yes_no in [false, true] {
                    for resource in 0..4 {
                        let edge = if resource == 0 { required } else { 2 };
                        for cap in [0, edge.saturating_sub(1), edge, edge + 1] {
                            let mut limits = Limits::default();
                            match resource {
                                0 => limits.max_vm_workspace_bytes = cap,
                                1 => limits.max_match_steps = cap,
                                2 => limits.max_decode_steps = cap,
                                _ => limits.max_live_threads = cap as usize,
                            }
                            let run = |force| {
                                let mut meters = Meters::new(&limits, false);
                                #[cfg(feature = "trace")]
                                {
                                    meters.trace = vec![0; program.insts.len()];
                                }
                                meters
                                    .execution
                                    .enter(crate::execution::ExecutionBackend::Reference);
                                let result = (|| {
                                    let mut vm = Vm::new(program, text, &limits, &mut meters)?;
                                    vm.force_disabled_memo_probe = force;
                                    vm.remember_dead_states(Rule::Off, &limits);
                                    vm.search(
                                        &mut meters,
                                        &Window {
                                            from: 0,
                                            to: text.len(),
                                            unanchored: program.extent == Extent::Search,
                                            first_is_enough: yes_no,
                                        },
                                    )
                                    .map(|found| {
                                        found.map(|one| {
                                            (
                                                one.start,
                                                one.end,
                                                (0..program.slot_count / 2)
                                                    .map(|i| one.capture(i))
                                                    .collect::<Vec<_>>(),
                                            )
                                        })
                                    })
                                })();
                                #[cfg(feature = "trace")]
                                let trace = meters.trace;
                                #[cfg(not(feature = "trace"))]
                                let trace: Vec<u8> = Vec::new();
                                (result, meters.usage, meters.execution, trace)
                            };
                            assert_eq!(run(false), run(true), "{text:?}, {resource}, {cap}");
                        }
                    }
                }
            }
        }
    }

    /// The workspace formula's constants are the sizes of the structures
    /// today. A change that makes this fail changes `Usage.workspace_bytes`
    /// only if it also changes a constant: a structure that shrank may keep
    /// its price (make its line `<=`), one that grew may not.
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn the_workspace_constants_are_todays_sizes() {
        use std::mem::size_of;
        for (name, constant, size) in [
            ("usize", frozen::WORD, size_of::<usize>()),
            ("Thread", frozen::THREAD, size_of::<Thread>()),
            (
                "stack entry",
                frozen::STACK_ENTRY,
                size_of::<(usize, Slots)>(),
            ),
            ("State", frozen::STATE, size_of::<State>()),
            (
                "state entry",
                frozen::STATE_ENTRY,
                size_of::<(State, u64)>(),
            ),
            ("scan word", frozen::SCAN_WORD, size_of::<u64>()),
            ("Scanner", frozen::SCANNER, size_of::<Scanner>()),
        ] {
            assert_eq!(constant, size as u64, "{name}");
        }
    }

    /// Kani's finding: a count that saturated was not above a limit of
    /// `u64::MAX`, so a spent budget went on accepting charges.
    #[test]
    fn a_spent_budget_of_every_u64_refuses_another_step() {
        let limits = Limits {
            max_match_steps: u64::MAX,
            max_decode_steps: u64::MAX,
            ..Limits::default()
        };
        let mut meters = Meters::new(&limits, false);
        meters.charge(u64::MAX).unwrap();
        assert!(meters.charge(1).is_err());
        meters.usage.decode_steps = u64::MAX;
        assert!(meters.decode().is_err());
    }

    /// All matches by repeated searches, as `find_all` would make them (no
    /// empty matches occur here).
    fn iterate(vm: &mut Vm<'_>, meters: &mut Meters) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut from = 0;
        loop {
            let window = Window {
                from,
                to: vm.text.len(),
                unanchored: true,
                first_is_enough: false,
            };
            let Some(found) = vm.search(meters, &window).unwrap() else {
                return out;
            };
            out.push((found.start, found.end));
            from = found.end;
        }
    }

    /// The regression test of the memo's gate. `(x: any) any* any recall | "a"`
    /// searched in `"abb"`: the first search (x = `a`) finds only `"a"` and
    /// reads on in vain; the second (x = `b`) matches `"bb"` **through the
    /// same instruction and offsets**, because what it may do there depends on
    /// its capture. A memo would have written those states off.
    #[test]
    fn a_program_with_history_gets_no_memo() {
        let program = Program {
            version: crate::program::ISA_VERSION,
            extent: Extent::Search,
            policies: crate::ir::Policies::default(),
            insts: vec![
                Inst::Split(1, 9), // the recalling branch, or "a"
                Inst::Save(0),     // open x
                Inst::Class(0),
                Inst::Save(1),     // close x
                Inst::Split(5, 7), // any*
                Inst::Class(0),
                Inst::Jmp(4),
                Inst::Class(0), // at least one more
                Inst::Jmp(11),  // to the recall
                Inst::Char('a'),
                Inst::Jmp(12), // out
                Inst::RecallStart,
                Inst::Match,
            ],
            classes: vec![vec![(0, 0x7F)].into_boxed_slice()],
            tables: Vec::new(),
            scans: Vec::new(),
            looks: Vec::new(),
            obliging: false,
            slot_count: 2,
            history: false,
            trimmed: Vec::new(),
        };
        assert!(!program.memo_admissible());
        let limits = Limits::default();
        let run = |force: bool| {
            let mut meters = Meters::new(&limits, true);
            let mut vm = Vm::new(&program, "abb", &limits, &mut meters).unwrap();
            vm.remember_dead_states(Rule::Sound, &limits);
            assert!(vm.memo.is_none(), "the gate");
            // The control: push a memo past the gate.
            if force {
                vm.memo = Some(Memo::new(Rule::Sound, u64::MAX));
            }
            iterate(&mut vm, &mut meters)
        };
        assert_eq!(run(false), [(0, 1), (1, 3)]);
        assert_eq!(run(true), [(0, 1)], "without the gate a match is lost");
    }

    /// `any(x) EqualText x`, as the whole text.
    fn comparing(insts: Vec<Inst>) -> Program {
        Program {
            version: crate::program::ISA_VERSION,
            extent: Extent::AtStart,
            policies: crate::ir::Policies::default(),
            insts,
            classes: vec![vec![(0, 0x7F)].into_boxed_slice()],
            tables: Vec::new(),
            scans: Vec::new(),
            looks: Vec::new(),
            obliging: false,
            slot_count: 2,
            history: true,
            trimmed: Vec::new(),
        }
    }

    /// The memo's gate fires for the instruction SafeX emits, not only for the
    /// test-only one above: no memo is made for a program with `EqualText`.
    #[test]
    fn equal_text_gets_no_memo() {
        let program = comparing(vec![
            Inst::Assert(Assertion::StartOfText),
            Inst::Save(0),
            Inst::Class(0),
            Inst::Save(1),
            Inst::EqualText(0, 1),
            Inst::Match,
        ]);
        let limits = Limits::default();
        program.validate(&limits).unwrap();
        assert!(!program.memo_admissible());
        let mut meters = Meters::new(&limits, true);
        let mut vm = Vm::new(&program, "aa", &limits, &mut meters).unwrap();
        vm.remember_dead_states(Rule::Sound, &limits);
        assert!(vm.memo.is_none());
        let found = iterate(&mut vm, &mut meters);
        assert_eq!(found.first(), Some(&(0, 2)));
    }

    /// Validation makes an unrecorded capture unreachable. If a program had
    /// one all the same, the thread dies: it is not read as empty text.
    #[test]
    fn a_comparison_with_nothing_recorded_matches_nothing() {
        let program = comparing(vec![
            Inst::Assert(Assertion::StartOfText),
            Inst::Split(2, 5),
            Inst::Save(0),
            Inst::Class(0),
            Inst::Save(1),
            Inst::EqualText(0, 4),
            Inst::Match,
        ]);
        let limits = Limits::default();
        program.validate(&limits).unwrap();
        for text in ["", "b"] {
            let mut meters = Meters::new(&limits, true);
            let mut vm = Vm::new(&program, text, &limits, &mut meters).unwrap();
            assert_eq!(iterate(&mut vm, &mut meters), [], "{text:?}");
        }
    }

    /// A thread that has not reached a `Save` must own no slot vector:
    /// seeding one per start position would be work nothing charges for.
    #[test]
    fn capture_slots_are_allocated_by_the_first_save_only() {
        let mut ir = Ir::new();
        let a = ir.literal("a");
        let b = ir.literal("b");
        let b = ir.capture("x", b);
        let root = ir.seq(&[a, b]);
        let pattern = ir.finish(root, Extent::Search);
        let limits = Limits::default();
        let facts = validate(&pattern, &limits).unwrap();
        let (program, _) = lower(&pattern, &facts, Sharing::Off).unwrap();
        let mut meters = Meters::new(&limits, false);
        let mut vm = Vm::new(&program, "ab", &limits, &mut meters).unwrap();

        vm.advance();
        vm.add(&mut meters, 0, 0, None, 0).unwrap();
        assert!(vm.next.iter().all(|t| t.slots.is_none()), "waiting for `a`");
        // Past `a`, the `Save` has run.
        vm.advance();
        vm.next.clear();
        vm.add(&mut meters, 1, 0, None, 1).unwrap();
        assert!(vm.next.iter().all(|t| t.slots.is_some()), "waiting for `b`");
    }

    /// A yes/no search keeps no captures, and does the same work: the same
    /// span, and the same steps, as the search that keeps them.
    #[test]
    fn a_yes_no_search_records_no_captures_and_takes_the_same_steps() {
        let mut ir = Ir::new();
        let a = ir.literal("a");
        let b = ir.set(&[('b', 'c')]);
        let b = ir.repeat(b, 1, None);
        let b = ir.capture("x", b);
        let d = ir.literal("d");
        let root = ir.seq(&[a, b, d]);
        let pattern = ir.finish(root, Extent::Search);
        let limits = Limits::default();
        let facts = validate(&pattern, &limits).unwrap();
        let (program, _) = lower(&pattern, &facts, Sharing::Off).unwrap();
        // The control keeps captures, as a program that reads them would.
        let mut keeping = program.clone();
        keeping.history = true;
        let text = "xxabcbcd yy abd";
        let run = |program: &Program| {
            let mut meters = Meters::new(&limits, false);
            let mut vm = Vm::new(program, text, &limits, &mut meters).unwrap();
            let window = Window {
                from: 0,
                to: text.len(),
                unanchored: true,
                first_is_enough: true,
            };
            let found = vm.search(&mut meters, &window).unwrap().unwrap();
            (found.start, found.end, found.slots.is_some(), meters.usage)
        };
        let (start, end, slots, usage) = run(&program);
        let (k_start, k_end, k_slots, k_usage) = run(&keeping);
        assert_eq!((start, end), (2, 8));
        assert_eq!((start, end), (k_start, k_end));
        assert!(!slots && k_slots, "only the control keeps a slot vector");
        assert_eq!(usage.steps, k_usage.steps);
        assert_eq!(usage.decode_steps, k_usage.decode_steps);
    }

    /// The negative control: a comparison reads its capture, so a yes/no
    /// search of a program that holds one keeps captures. Dropping them
    /// would make every `EqualText` thread die, and `"aa"` would not match.
    #[test]
    fn a_yes_no_search_keeps_the_captures_a_comparison_reads() {
        let mut ir = Ir::new();
        let a = ir.literal("a");
        let b = ir.literal("b");
        let either = ir.choice(&[a, b]);
        let x = ir.capture("x", either);
        let same = ir.same_text("x");
        let root = ir.seq(&[x, same]);
        // A comparison needs one candidate start: anchored.
        let pattern = ir.finish(root, Extent::AtStart);
        let checked = crate::CheckedPattern::compile(&pattern, Limits::default()).unwrap();
        for (text, expected) in [("aa", true), ("bbx", true), ("ab", false), ("xaa", false)] {
            assert_eq!(checked.is_match(text).unwrap(), expected, "{text}");
            assert_eq!(checked.find(text).unwrap().is_some(), expected, "{text}");
        }
    }

    /// On generated patterns with captures, a yes/no answer is still the
    /// answer `find` gives.
    #[test]
    fn is_match_agrees_with_find_on_patterns_with_captures() {
        use crate::support::generate::Gen;
        use coding_adventures_test_bootstrap::prng::SplitMix64;
        let (mut compared, mut with_captures) = (0_u64, 0_u64);
        // Many generated patterns are refused as ambiguous; enough are not.
        for index in 0..10_000_u64 {
            let mut g = Gen::small(0x5AFE_CA97 ^ index.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let pattern = g.keyword_pattern();
            let alphabet = g.alphabet();
            let Ok(checked) = crate::CheckedPattern::compile(&pattern, Limits::default()) else {
                continue;
            };
            with_captures += u64::from(!checked.capture_names().is_empty());
            let mut rng = SplitMix64::new(index);
            for _ in 0..4 {
                let text: String = (0..rng.bounded(16))
                    .map(|_| alphabet[rng.bounded(alphabet.len() as u64) as usize])
                    .collect();
                assert_eq!(
                    checked.is_match(&text).unwrap(),
                    checked.find(&text).unwrap().is_some(),
                    "{index}: {text:?}"
                );
                compared += 1;
            }
        }
        assert!(
            compared > 12_000 && with_captures > 900,
            "{compared} {with_captures}"
        );
    }
}
