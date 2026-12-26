//! The N-way lock-step runner.
//!
//! [`run_lockstep`] drives every oracle one instruction at a time over the same
//! program, normalises each oracle's report into a [`TraceRow`], and compares
//! the rows field by field.  The first disagreement ends the run with a
//! [`Divergence`]: the step, the oracles that are out of line, a field-by-field
//! diff, and the last [`HISTORY_DEPTH`] rows of every oracle (a ring buffer, so
//! memory stays constant however long the run).
//!
//! ```text
//!   reset+load all oracles
//!   (every compare: the PF46 tuple, then ExtState between the oracles that vote)
//!   step 0:  compare the power-on states          (catches a bad reset)
//!   step 1..=max_steps:
//!       every oracle.step()                       (all must retire, or it is a divergence)
//!       normalise -> rows -> compare              (first difference stops the run)
//!       all halted?  stop: Agree
//!   bound reached without halting: Agree, Termination::BoundReached
//!   termination: compare the final PC             (the tuple only holds pc_before)
//! ```
//!
//! ## One step bound, for everyone
//!
//! PF46 section 10.1 records that a mismatched `max_steps` once produced a
//! *false* divergence.  So the bound is a single required parameter of
//! [`run_lockstep`], applied to all oracles by construction; there is no per-oracle
//! bound to get wrong, and no default, and no unbounded variant.
//!
//! ## Who is "the odd one out"?
//!
//! For each differing field the *plurality* value wins (ties go to the value
//! the earliest oracle holds); every oracle holding another value is listed as
//! disagreeing.  With two oracles that is just "the second one"; with three it
//! points at the single dissenter, which is what you want when triaging.

use crate::ext::{ExtFieldSet, ExtState, DOES_NOT_VOTE, EXT_FIELD_COUNT, EXT_FIELD_NAMES};
use crate::oracle::{Oracle, OracleError, Retired};
use crate::state::{normalise, ArchState, TraceRow, FIELD_COUNT, FIELD_NAMES};
use std::collections::VecDeque;

/// Largest program image accepted: 4 KiB, the 12-bit address space of the 4004
/// (and of Ingot-4).
pub const MAX_PROGRAM_BYTES: usize = 4096;
/// Largest step bound accepted.  A hard cap (CWE-400/770): one million
/// instructions is far above the longest golden program (180 steps) and keeps
/// even a never-halting program bounded in wall-clock time.
pub const MAX_STEP_BOUND: u64 = 1_000_000;
/// Most oracles one run accepts.
pub const MAX_ORACLES: usize = 8;
/// How many trailing rows per oracle a [`Divergence`] keeps (PF46: "the last 5").
pub const HISTORY_DEPTH: usize = 5;

/// Why a run could not even produce a verdict.  Every variant is a clean
/// refusal; the runner never panics on caller input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockstepError {
    /// Fewer than two oracles: there is nothing to compare.
    TooFewOracles { given: usize },
    /// More than [`MAX_ORACLES`].
    TooManyOracles { given: usize, max: usize },
    /// `max_steps` was 0.
    ZeroStepBound,
    /// `max_steps` exceeded [`MAX_STEP_BOUND`].
    StepBoundTooLarge { given: u64, max: u64 },
    /// The program image was empty.
    EmptyProgram,
    /// The program image exceeded [`MAX_PROGRAM_BYTES`].
    ProgramTooLarge { len: usize, max: usize },
    /// An oracle refused to load the program.
    Load { oracle: String, message: String },
    /// An oracle failed to report its state.
    State { oracle: String, message: String },
    /// Every oracle failed the same step (for example an unknown opcode): a
    /// harness error, not a divergence.
    AllOraclesFailed {
        step: u64,
        errors: Vec<(String, String)>,
    },
    /// The run stopped at the step bound without halting (from
    /// [`Run::require_halted`]).
    DidNotHalt { steps: u64 },
    /// The run agreed, but some required extended fields were compared fewer
    /// than `required` times (from [`Run::require_ext_compared`]).  `fields`
    /// holds each such field's name and the number of comparisons it got.
    ExtNotCompared {
        required: u64,
        fields: Vec<(&'static str, u64)>,
    },
    /// The oracles diverged (from [`Verdict::into_agreement`]).
    Diverged(Box<Divergence>),
    /// A mutation sweep ran the *healthy* design first and it already
    /// disagrees with the reference at `step`.  Every mutant would then look
    /// "killed" for free, so no mutant was run.
    BaselineDiverged { step: u64 },
    /// The mutable oracle offers more mutants than
    /// [`MAX_MUTANTS`](crate::mutation::MAX_MUTANTS).
    TooManyMutants { given: usize, max: usize },
    /// The sweep would run `(mutants + 1) * max_steps` steps, more than
    /// [`MAX_SWEEP_STEPS`](crate::mutation::MAX_SWEEP_STEPS) (or the product
    /// overflowed).  Nothing was run.
    SweepTooLarge {
        mutants: usize,
        max_steps: u64,
        max: u64,
    },
    /// After `set_mutation(Some(index))` and `reset()` the oracle no longer
    /// reports `index` as active: its `reset()` clears the fault, so the
    /// sweep would silently run healthy designs.
    MutationLostOnReset { index: usize },
}

impl std::fmt::Display for LockstepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooFewOracles { given } => write!(f, "need at least 2 oracles, got {given}"),
            Self::TooManyOracles { given, max } => {
                write!(f, "{given} oracles exceeds the limit of {max}")
            }
            Self::ZeroStepBound => f.write_str("step bound must be at least 1"),
            Self::StepBoundTooLarge { given, max } => {
                write!(f, "step bound {given} exceeds the limit of {max}")
            }
            Self::EmptyProgram => f.write_str("program image is empty"),
            Self::ProgramTooLarge { len, max } => {
                write!(f, "program image of {len} bytes exceeds the limit of {max}")
            }
            Self::Load { oracle, message } => write!(f, "{oracle} refused the program: {message}"),
            Self::State { oracle, message } => {
                write!(f, "{oracle} could not report its state: {message}")
            }
            Self::AllOraclesFailed { step, errors } => {
                write!(f, "every oracle failed step {step}:")?;
                for (name, message) in errors {
                    write!(f, " [{name}: {message}]")?;
                }
                Ok(())
            }
            Self::DidNotHalt { steps } => write!(f, "did not halt within {steps} steps"),
            Self::ExtNotCompared { required, fields } => {
                write!(
                    f,
                    "extended state compared fewer than {required} times:"
                )?;
                for (name, count) in fields {
                    write!(f, " {name} ({count})")?;
                }
                Ok(())
            }
            Self::Diverged(d) => write!(f, "{d}"),
            Self::BaselineDiverged { step } => write!(
                f,
                "the healthy design already diverges from the reference at step {step}; no mutant was run"
            ),
            Self::TooManyMutants { given, max } => {
                write!(f, "{given} mutants exceeds the limit of {max}")
            }
            Self::SweepTooLarge {
                mutants,
                max_steps,
                max,
            } => write!(
                f,
                "a sweep of {mutants} mutants (plus the baseline) at {max_steps} steps each exceeds the limit of {max} total steps"
            ),
            Self::MutationLostOnReset { index } => write!(
                f,
                "mutant {index} was lost by reset(): the oracle's reset must keep the active mutation"
            ),
        }
    }
}

impl std::error::Error for LockstepError {}

/// One differing field: its name and every oracle's rendered value, in the
/// same order as the run's oracles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldDiff {
    /// Field name, one of [`FIELD_NAMES`] or [`EXT_FIELD_NAMES`], or `"step"` / `"pc"` for the two
    /// non-tuple checks.
    pub field: String,
    /// One value per oracle, index-aligned with [`Divergence::history`].  For
    /// an extended field, an oracle that lacks it shows [`DOES_NOT_VOTE`].
    pub values: Vec<String>,
}

/// The last rows one oracle produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OracleHistory {
    /// The oracle's name.
    pub oracle: String,
    /// Up to [`HISTORY_DEPTH`] rows, oldest first; the last is the diverging step.
    pub last: Vec<TraceRow>,
}

/// The first point where the oracles disagree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Divergence {
    /// Step at which they disagree (0 = the power-on state).
    pub step: u64,
    /// Names of the oracles that differ from the plurality in at least one field.
    pub disagreeing: Vec<String>,
    /// Field-by-field diff (only the fields that differ).
    pub fields: Vec<FieldDiff>,
    /// Trailing rows of every oracle.
    pub history: Vec<OracleHistory>,
}

impl std::fmt::Display for Divergence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(
            f,
            "divergence at step {}: {} disagree",
            self.step,
            self.disagreeing.join(", ")
        )?;
        for d in &self.fields {
            writeln!(f, "  {:<9} {}", d.field, d.values.join(" | "))?;
        }
        for h in &self.history {
            writeln!(f, "  last rows of {}:", h.oracle)?;
            for r in &h.last {
                writeln!(
                    f,
                    "    #{} pc={} {} acc={} cy={} r={:?} sp={} stack={:?} halted={}",
                    r.step,
                    r.pc_before,
                    r.mnemonic,
                    r.acc,
                    u8::from(r.carry),
                    r.regs,
                    r.stack_ptr,
                    r.stack_slots,
                    u8::from(r.halted)
                )?;
                if r.ext != ExtState::NONE {
                    write!(f, "      ext")?;
                    for (name, value) in EXT_FIELD_NAMES.iter().zip(r.ext.fields()) {
                        if let Some(value) = value {
                            write!(f, " {name}={value}")?;
                        }
                    }
                    writeln!(f)?;
                }
            }
        }
        Ok(())
    }
}

/// How an agreeing run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Termination {
    /// Every oracle executed `HLT`.
    Halted,
    /// The step bound ran out first (a program that does not halt).
    BoundReached,
}

/// A run on which every oracle agreed at every step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    /// Instructions retired (including `HLT`).
    pub steps: u64,
    /// Why the run stopped.
    pub termination: Termination,
    /// The state all oracles agree on at the end.
    pub final_state: ArchState,
    /// The oracles' names.
    pub oracles: Vec<String>,
    /// For each extended field ([`EXT_FIELD_NAMES`] order), the number of rows,
    /// the power-on row included, at which at least two oracles voted on it and
    /// so it was actually compared.  0 means the run says nothing about it.
    /// Check it with [`Run::require_ext_compared`].
    pub ext_compared: [u64; EXT_FIELD_COUNT],
}

impl Run {
    /// `Ok(self)` if the program halted, else [`LockstepError::DidNotHalt`].
    pub fn require_halted(&self) -> Result<&Run, LockstepError> {
        match self.termination {
            Termination::Halted => Ok(self),
            Termination::BoundReached => Err(LockstepError::DidNotHalt { steps: self.steps }),
        }
    }

    /// `Ok(self)` if every field in `fields` was compared at least `min` times,
    /// else [`LockstepError::ExtNotCompared`] naming each field that was not.
    ///
    /// Agreement alone says nothing about an extended field: an oracle that does
    /// not vote (on purpose, or because a wrapper forgot to forward
    /// `ext_state`) is never compared.  A `min` of 0 is treated as 1, so the
    /// check cannot be vacuous for a named field.  To require every row, the
    /// power-on row included, pass `run.steps + 1`.
    pub fn require_ext_compared(
        &self,
        fields: ExtFieldSet,
        min: u64,
    ) -> Result<&Run, LockstepError> {
        let required = min.max(1);
        let short: Vec<(&'static str, u64)> = (0..EXT_FIELD_COUNT)
            .filter(|&i| fields.contains_index(i) && self.ext_compared[i] < required)
            .map(|i| (EXT_FIELD_NAMES[i], self.ext_compared[i]))
            .collect();
        if short.is_empty() {
            Ok(self)
        } else {
            Err(LockstepError::ExtNotCompared {
                required,
                fields: short,
            })
        }
    }
}

/// The result of a run that completed: agreement or the first divergence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// All oracles agreed throughout.
    Agree(Run),
    /// They disagreed; here is where.
    Diverged(Divergence),
}

impl Verdict {
    /// Turn a divergence into an `Err`, for callers that want `?`.
    ///
    /// `Ok` covers the PF46 tuple and whatever extended state happened to have
    /// two voters; use [`Run::require_ext_compared`] on the result for the rest.
    pub fn into_agreement(self) -> Result<Run, LockstepError> {
        match self {
            Verdict::Agree(run) => Ok(run),
            Verdict::Diverged(d) => Err(LockstepError::Diverged(Box::new(d))),
        }
    }
}

/// A fixed-depth history of rows; pushing past [`HISTORY_DEPTH`] drops the oldest.
#[derive(Debug, Default, Clone)]
struct Ring(VecDeque<TraceRow>);

impl Ring {
    fn push(&mut self, row: TraceRow) {
        if self.0.len() == HISTORY_DEPTH {
            self.0.pop_front();
        }
        self.0.push_back(row);
    }
}

/// Run `oracles` in lock step over `program`, for at most `max_steps`
/// instructions.
///
/// `max_steps` must be in `1..=`[`MAX_STEP_BOUND`]; `program` must be
/// `1..=`[`MAX_PROGRAM_BYTES`] bytes; there must be 2 to [`MAX_ORACLES`]
/// oracles.  Anything else is a [`LockstepError`], returned before any oracle
/// runs.
pub fn run_lockstep(
    oracles: &mut [&mut dyn Oracle],
    program: &[u8],
    max_steps: u64,
) -> Result<Verdict, LockstepError> {
    // --- 1. validate every caller-chosen size before touching an oracle -----
    if oracles.len() < 2 {
        return Err(LockstepError::TooFewOracles {
            given: oracles.len(),
        });
    }
    if oracles.len() > MAX_ORACLES {
        return Err(LockstepError::TooManyOracles {
            given: oracles.len(),
            max: MAX_ORACLES,
        });
    }
    if max_steps == 0 {
        return Err(LockstepError::ZeroStepBound);
    }
    if max_steps > MAX_STEP_BOUND {
        return Err(LockstepError::StepBoundTooLarge {
            given: max_steps,
            max: MAX_STEP_BOUND,
        });
    }
    if program.is_empty() {
        return Err(LockstepError::EmptyProgram);
    }
    if program.len() > MAX_PROGRAM_BYTES {
        return Err(LockstepError::ProgramTooLarge {
            len: program.len(),
            max: MAX_PROGRAM_BYTES,
        });
    }

    // --- 2. power on --------------------------------------------------------
    // Names come from the adapters, so they are cleaned like everything else an
    // oracle supplies: every report and error carries these copies only.
    let names: Vec<String> = oracles.iter().map(|o| sanitise(o.name())).collect();
    for (o, name) in oracles.iter_mut().zip(&names) {
        o.reset();
        o.load(program).map_err(|e| LockstepError::Load {
            oracle: name.clone(),
            message: sanitise(&e.0),
        })?;
    }
    let mut rings = vec![Ring::default(); oracles.len()];
    let mut states = read_states(oracles, &names)?;
    let mut rows: Vec<TraceRow> = states.iter().map(|s| normalise(0, 0, "RESET", s)).collect();
    let mut ext_compared = [0u64; EXT_FIELD_COUNT];
    read_ext(oracles, &names, &mut rows, &mut ext_compared)?;
    if let Some(d) = compare(0, &names, rows, &mut rings) {
        return Ok(Verdict::Diverged(d));
    }

    // --- 3. the bounded lock-step loop -------------------------------------
    let mut steps = 0u64;
    while steps < max_steps && !states[0].halted {
        steps += 1;
        let results: Vec<Result<Retired, OracleError>> =
            oracles.iter_mut().map(|o| o.step()).collect();
        if results.iter().all(Result::is_err) {
            let errors = names
                .iter()
                .zip(&results)
                .map(|(n, r)| (n.clone(), r.as_ref().err().map(|e| sanitise(&e.0)).unwrap()))
                .collect();
            return Err(LockstepError::AllOraclesFailed {
                step: steps,
                errors,
            });
        }
        if results.iter().any(Result::is_err) {
            let values = results
                .iter()
                .map(|r| match r {
                    Ok(_) => "ok".to_string(),
                    Err(e) => format!("error: {}", sanitise(&e.0)),
                })
                .collect();
            let diffs = vec![FieldDiff {
                field: "step".to_string(),
                values,
            }];
            return Ok(Verdict::Diverged(build(steps, &names, diffs, &rings)));
        }
        states = read_states(oracles, &names)?;
        let mut rows: Vec<TraceRow> = results
            .iter()
            .zip(&states)
            .map(|(r, s)| {
                let r = r.as_ref().unwrap();
                normalise(steps, r.pc_before, &r.mnemonic, s)
            })
            .collect();
        read_ext(oracles, &names, &mut rows, &mut ext_compared)?;
        if let Some(d) = compare(steps, &names, rows, &mut rings) {
            return Ok(Verdict::Diverged(d));
        }
    }

    // --- 4. the tuple holds pc_before only: compare the final PC too ---------
    let pcs: Vec<u16> = states.iter().map(|s| s.pc).collect();
    if pcs.iter().any(|p| *p != pcs[0]) {
        let diffs = vec![FieldDiff {
            field: "pc".to_string(),
            values: pcs.iter().map(u16::to_string).collect(),
        }];
        return Ok(Verdict::Diverged(build(steps, &names, diffs, &rings)));
    }
    let termination = if states[0].halted {
        Termination::Halted
    } else {
        Termination::BoundReached
    };
    Ok(Verdict::Agree(Run {
        steps,
        termination,
        final_state: states[0],
        oracles: names,
        ext_compared,
    }))
}

/// Read every oracle's state, naming the culprit on failure.
fn read_states(
    oracles: &[&mut dyn Oracle],
    names: &[String],
) -> Result<Vec<ArchState>, LockstepError> {
    oracles
        .iter()
        .zip(names)
        .map(|(o, name)| {
            o.state().map_err(|e| LockstepError::State {
                oracle: name.clone(),
                message: sanitise(&e.0),
            })
        })
        .collect()
}

/// Attach every oracle's extended state to its row, and count the fields that
/// have at least two voters (those are the ones [`compare`] compares).
fn read_ext(
    oracles: &[&mut dyn Oracle],
    names: &[String],
    rows: &mut [TraceRow],
    compared: &mut [u64; EXT_FIELD_COUNT],
) -> Result<(), LockstepError> {
    let mut voters = [0usize; EXT_FIELD_COUNT];
    for ((o, name), row) in oracles.iter().zip(names).zip(rows) {
        row.ext = o.ext_state().map_err(|e| LockstepError::State {
            oracle: name.clone(),
            message: sanitise(&e.0),
        })?;
        for (count, value) in voters.iter_mut().zip(row.ext.fields()) {
            *count += usize::from(value.is_some());
        }
    }
    for (total, count) in compared.iter_mut().zip(voters) {
        *total += u64::from(count >= 2);
    }
    Ok(())
}

/// The extended fields on which the voting oracles differ.
fn ext_diffs(rows: &[TraceRow]) -> Vec<FieldDiff> {
    let columns: Vec<[Option<String>; EXT_FIELD_COUNT]> =
        rows.iter().map(|r| r.ext.fields()).collect();
    (0..EXT_FIELD_COUNT)
        .filter(|&i| {
            let mut votes = columns.iter().filter_map(|c| c[i].as_ref());
            let first = votes.next();
            votes.any(|v| Some(v) != first)
        })
        .map(|i| FieldDiff {
            field: EXT_FIELD_NAMES[i].to_string(),
            values: columns
                .iter()
                .map(|c| c[i].clone().unwrap_or_else(|| DOES_NOT_VOTE.to_string()))
                .collect(),
        })
        .collect()
}

/// Keep oracle-supplied text (error messages, oracle names, mutation labels)
/// printable and short before it goes in a report (CWE-117).
///
/// A whitelist, not a blacklist: only printable ASCII (`' '..='~'`) passes,
/// and every other character becomes a space.  Stripping only control
/// characters would let Unicode format and separator characters through
/// (U+202E RIGHT-TO-LEFT OVERRIDE can make a log line read backwards; U+2028
/// LINE SEPARATOR starts a new line in some viewers), and an oracle adapter
/// written later is free to emit any of them.
pub(crate) fn sanitise(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c == ' ' || c.is_ascii_graphic() {
                c
            } else {
                ' '
            }
        })
        .take(120)
        .collect()
}

/// Push this step's rows into the rings and diff them.
fn compare(
    step: u64,
    names: &[String],
    rows: Vec<TraceRow>,
    rings: &mut [Ring],
) -> Option<Divergence> {
    let equal = rows.iter().all(|r| r.same_tuple(&rows[0]));
    // Cheap test first: only render the extended fields if any differ at all.
    let ext = if rows.iter().all(|r| r.ext == rows[0].ext) {
        Vec::new()
    } else {
        ext_diffs(&rows)
    };
    let columns: Vec<[String; FIELD_COUNT]> = if equal {
        Vec::new()
    } else {
        rows.iter().map(TraceRow::fields).collect()
    };
    for (ring, row) in rings.iter_mut().zip(rows) {
        ring.push(row);
    }
    if equal && ext.is_empty() {
        return None;
    }
    let mut diffs: Vec<FieldDiff> = (0..FIELD_COUNT)
        .filter(|&i| columns.iter().any(|c| c[i] != columns[0][i]))
        .map(|i| FieldDiff {
            field: FIELD_NAMES[i].to_string(),
            values: columns.iter().map(|c| c[i].clone()).collect(),
        })
        .collect();
    diffs.extend(ext);
    // A tuple field or a voted extended field differs, so `diffs` is non-empty.
    Some(build(step, names, diffs, rings))
}

/// Assemble a [`Divergence`] from diffs and the rings.
fn build(step: u64, names: &[String], fields: Vec<FieldDiff>, rings: &[Ring]) -> Divergence {
    let mut dissent = vec![false; names.len()];
    for diff in &fields {
        let plurality = plurality_index(&diff.values);
        for (i, v) in diff.values.iter().enumerate() {
            // An oracle that does not vote cannot be out of line.
            if v != DOES_NOT_VOTE && *v != diff.values[plurality] {
                dissent[i] = true;
            }
        }
    }
    Divergence {
        step,
        disagreeing: names
            .iter()
            .zip(&dissent)
            .filter(|(_, d)| **d)
            .map(|(n, _)| n.clone())
            .collect(),
        fields,
        history: names
            .iter()
            .zip(rings)
            .map(|(n, r)| OracleHistory {
                oracle: n.clone(),
                last: r.0.iter().cloned().collect(),
            })
            .collect(),
    }
}

/// Index of the first holder of the most common value (ties: earliest).
fn plurality_index(values: &[String]) -> usize {
    let mut best = 0;
    let mut best_count = 0;
    for (i, v) in values
        .iter()
        .enumerate()
        .filter(|(_, v)| *v != DOES_NOT_VOTE)
    {
        let count = values.iter().filter(|w| *w == v).count();
        if count > best_count {
            best = i;
            best_count = count;
        }
    }
    best
}
