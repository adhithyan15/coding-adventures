//! # `CheckedPattern`: the only way to run anything
//!
//! A [`CheckedPattern`] has private fields and one constructor,
//! [`CheckedPattern::compile`], which runs
//!
//! ```text
//! IR validator -> lowering -> program validator -> workspace -> ambiguity check
//! ```
//!
//! So holding one is evidence that all of them accepted the pattern. It carries
//! its budgets and the set of operations it permits.
//!
//! ## Operations
//!
//! | Operation | whole text, at start | search, each line |
//! |---|---|---|
//! | `is_match`, `find` | yes | yes |
//! | `find_all`, `split`, `replace` | `SFX-OP-001` | yes |
//!
//! A pattern pinned to offset 0 has at most one match, so iterating over it is
//! refused and `find` is the operation to use.
//!
//! ## Iteration rules
//!
//! - Matches do not overlap and come left to right.
//! - After an empty match the next search starts one scalar later.
//! - An empty match that starts exactly where the previous match ended is
//!   skipped. So `a*` on `"baaac"` yields `""` at 0, `"aaa"`, `""` at 5.
//!
//! ## Each line
//!
//! Lines are what lies between breaks (CR LF, LF, CR). Text ending in a break
//! therefore has a final empty line, and empty input is one empty line.
//! `is_match` asks whether **some** line matches; `find` returns the first
//! matching line; `find_all` returns every matching line.

use crate::ambiguity::{self, AmbiguityAnalysis};
use crate::class::{self, AsciiSet};
use crate::cpu_blocks::CpuBulkOptions;
use crate::error::{CompileError, DiagnosticId, MatchError, MatchResource, Operation};
use crate::execution::{
    self, BackendSelector, DefaultBackendSelector, ExecutionBackend, ExecutionError, ExecutionInfo,
    ExecutionMode, ExecutionObservation, ExecutionOutcome, ExecutionReport,
};
use crate::inspection::{
    self, InspectionError, InspectionLimits, InspectionSummary, InstructionVisitor,
};
use crate::ir::MatchPolicy;
use crate::ir::{AmbiguityPolicy, CapturePath, Extent, Pattern, Policies};
use crate::limits::Limits;
use crate::lower::{lower, lower_for_check};
use crate::memo::Rule;
use crate::plan::{
    self, BulkPlan, BulkPlanInfo, DefaultPlanBuilder, PlanBuilder, PlanLimits, PlanStorage,
    PlanningError, VecPlanStorage,
};
use crate::program::Program;
use crate::skip::{SkipMode, StartSkip};
use crate::skip_scan::StartScan;
use crate::trie::Sharing;
use crate::validate::validate;
use crate::vm::{workspace_bytes, Found, Meters, Usage, Vm, Window};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::{ControlFlow, Range};

/// The operations a pattern permits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AllowedOperations(u8);

impl AllowedOperations {
    fn single_start() -> Self {
        Self(1 << Operation::Matches as u8 | 1 << Operation::Find as u8)
    }

    fn for_extent(extent: Extent) -> Self {
        let bit = |o: Operation| 1_u8 << o as u8;
        let single = Self::single_start();
        match extent {
            Extent::WholeText | Extent::AtStart => single,
            Extent::Search | Extent::EachLine(_) => Self(
                single.0
                    | bit(Operation::FindAll)
                    | bit(Operation::Split)
                    | bit(Operation::Replace),
            ),
        }
    }

    /// Is `operation` permitted?
    pub fn allows(self, operation: Operation) -> bool {
        self.0 & (1 << operation as u8) != 0
    }
}

/// One match. Offsets are half-open UTF-8 byte ranges into the input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    /// The whole match.
    pub span: Range<usize>,
    /// One entry per capture, in [`CheckedPattern::capture_names`] order;
    /// `None` if it did not take part.
    pub captures: Vec<Option<Range<usize>>>,
}

/// A piece of a replacement. There is no template syntax here: parsing one is
/// a front end's job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TemplatePart {
    /// Copied as it is.
    Literal(String),
    /// The text of a capture; empty if it did not take part.
    Capture(CapturePath),
}

/// An operation, for [`CheckedPattern::probe`].
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    IsMatch,
    Find,
    FindAll,
    Split,
    Replace,
}

/// What one probed call did.
#[cfg(test)]
#[derive(Debug)]
pub(crate) struct Probed {
    /// The result, written out; or the error, with its resource and limit.
    pub answer: Result<String, MatchError>,
    /// The meters when it ended, however it ended.
    pub usage: Usage,
    /// Positions passed without being run.
    pub skipped: u64,
}

/// What is told about each match, with the call's meters so that work done
/// per match can be charged.
type Visit<'v, R> = dyn FnMut(Found, &mut Meters) -> Result<R, MatchError> + 'v;

/// Owned negative controls, never a public option or a retained provider.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LengthRule {
    Sound,
    #[cfg(test)]
    IgnoreFuel,
    #[cfg(test)]
    MisreportKernel,
}

/// A template part with its capture name already resolved to an index.
enum Resolved<'a> {
    Text(Cow<'a, str>),
    Group(usize),
}

/// `push_str`, but a refused allocation is an error rather than an abort.
fn append(to: &mut String, more: &str) -> Result<(), MatchError> {
    to.try_reserve(more.len())
        .map_err(|_| MatchError::AllocationFailed)?;
    to.push_str(more);
    Ok(())
}

/// A validated, lowered pattern with its budgets.
#[derive(Debug)]
pub struct CheckedPattern {
    program: Program,
    /// Configuration only: no selector or executable plan is retained.
    execution: ExecutionInfo,
    /// Target-independent prepared data, with no executor or host provider.
    bulk_plan: Option<BulkPlan>,
    /// CPU strategy belongs to execution configuration, never to semantic IR.
    cpu_bulk: CpuBulkOptions,
    capture_names: Vec<CapturePath>,
    limits: Limits,
    allowed: AllowedOperations,
    ambiguity: AmbiguityAnalysis,
    /// What an unanchored search may pass over ([`crate::skip`]), if anything.
    start_skip: Option<StartSkip>,
    /// Search needs only the initial start, without changing its public extent.
    start_anchored: bool,
    skip: SkipMode,
    /// An injected byte scan, and whether it is trusted; `None` for the
    /// built-in one.
    scanner: Option<(&'static dyn StartScan, bool)>,
    /// The ASCII map of each of the program's classes ([`crate::class`]).
    class_sets: Box<[AsciiSet]>,
}

impl CheckedPattern {
    /// Validate, lower, validate again, then check ambiguity (SAFEX20 §7).
    ///
    /// Under `ambiguity: reject` a pattern is accepted only if the check
    /// proved it unambiguous: an ambiguity is `SFX-AMBIG-*`, and running out
    /// of budget is `SFX-LIM-007`. Under `report` the outcome is only
    /// recorded.
    pub fn compile(pattern: &Pattern, limits: Limits) -> Result<Self, CompileError> {
        Self::compile_sharing(pattern, limits, Sharing::Trie)
    }

    /// [`Self::compile`] with the VM's treatment of keyword lists chosen by
    /// the caller; only tests choose anything but `Trie`.
    pub(crate) fn compile_sharing(
        pattern: &Pattern,
        limits: Limits,
        sharing: Sharing,
    ) -> Result<Self, CompileError> {
        let facts = validate(pattern, &limits)?;
        let lowered = |sharing| {
            let (program, layout) = lower(pattern, &facts, sharing).ok_or_else(|| {
                CompileError::global(DiagnosticId::CompilerInvariant, "lowering failed")
            })?;
            program.validate(&limits)?;
            Ok::<_, CompileError>((program, layout))
        };
        // The check reads the branches as written; the VM runs them shared.
        // Under leftmost-first a trie would change which branch is tried
        // first, so lowering shares only the choices where that cannot change
        // a result (`trie::order_free`).
        let (checked, layout) = lowered(Sharing::Off)?;
        let (program, _) = lowered(sharing)?;
        let first = pattern.policies.match_policy == MatchPolicy::LeftmostFirst;
        // A pattern whose every call would fail on workspace is refused now,
        // not at each call. The VM checks the same number again before it
        // allocates.
        if workspace_bytes(&program).is_none_or(|bytes| bytes > limits.max_vm_workspace_bytes) {
            return Err(CompileError::global(
                DiagnosticId::WorkspaceLimit,
                "matching this program would exceed max_vm_workspace_bytes",
            ));
        }
        // With `text up to`, the check reads a form of its own, which writes
        // the automata out; the witness is confirmed against the VM's.
        let ambiguity = if !facts.referenced.is_empty() {
            // `the same text as`: the check has rules of its own, under every
            // ambiguity policy (SAFEX21 §4.1).
            let saves: Vec<usize> = facts
                .referenced
                .iter()
                .map(|&node| 2 * facts.capture_index[node] + 1)
                .collect();
            match lower_for_check(pattern, &facts, limits.max_instructions) {
                Some((copied, copied_layout)) if copied.validate(&limits).is_ok() => {
                    ambiguity::analyse_equality((&copied, &copied_layout), &saves, &limits)?;
                    AmbiguityAnalysis::Unambiguous
                }
                _ => {
                    return Err(CompileError::global(
                        DiagnosticId::AmbiguityCheckLimit,
                        "the copies for the same text as are too large to check",
                    ))
                }
            }
        } else if first {
            AmbiguityAnalysis::NotApplicable
        } else if facts.scans.is_empty() && !facts.has_context {
            ambiguity::analyse(pattern, (&checked, &layout), (&checked, &layout), &limits)?
        } else {
            match lower_for_check(pattern, &facts, limits.max_instructions) {
                Some((expanded, expanded_layout)) if expanded.validate(&limits).is_ok() => {
                    ambiguity::analyse(
                        pattern,
                        (&expanded, &expanded_layout),
                        (&checked, &layout),
                        &limits,
                    )?
                }
                // Too large to write out: not analysed, never "unambiguous".
                _ => AmbiguityAnalysis::NotAnalysed,
            }
        };
        // Exhaustive on purpose: a new policy must say what it does with an
        // ambiguous pattern before this compiles. It cannot fail open.
        match pattern.policies.ambiguity {
            AmbiguityPolicy::Reject => ambiguity::reject(&ambiguity)?,
            AmbiguityPolicy::Report => {}
        }
        Ok(Self {
            ambiguity,
            start_skip: StartSkip::of(&program),
            start_anchored: crate::skip::requires_text_start(&program),
            skip: SkipMode::Exact,
            scanner: None,
            class_sets: class::ascii_sets(&program),
            // Equality allows only the operations with one candidate start,
            // which `each line` otherwise has more than.
            // By what the pattern says, even if no comparison was written out.
            allowed: if !facts.referenced.is_empty() {
                AllowedOperations::single_start()
            } else {
                AllowedOperations::for_extent(program.extent)
            },
            program,
            execution: ExecutionInfo::AUTO_REFERENCE,
            bulk_plan: None,
            cpu_bulk: CpuBulkOptions::default(),
            capture_names: facts.capture_names,
            limits,
        })
    }

    /// Read the selected backend and its reason, without running the pattern.
    ///
    /// This snapshot is not an instruction trace or evidence of SIMD execution.
    pub fn execution_info(&self) -> ExecutionInfo {
        self.execution
    }

    /// Prepare checked target-independent literal data without enabling execution.
    ///
    /// # Errors
    /// Refuses unsupported shapes, preparation limits or provider failures;
    /// previous plan and execution selection remain unchanged.
    pub fn prepare_bulk_plan(&mut self, limits: PlanLimits) -> Result<BulkPlanInfo, PlanningError> {
        self.prepare_bulk_plan_with(limits, &DefaultPlanBuilder, &mut VecPlanStorage)
    }

    /// Prepare using explicit metadata and storage providers, never retained.
    /// Provider work, allocations and panics are outside VM match budgets.
    ///
    /// # Errors
    /// Independently rejects invalid proposals or buffers before replacing a plan.
    pub fn prepare_bulk_plan_with(
        &mut self,
        limits: PlanLimits,
        builder: &dyn PlanBuilder,
        storage: &mut dyn PlanStorage,
    ) -> Result<BulkPlanInfo, PlanningError> {
        let candidate = plan::prepare(&self.program, limits, builder, storage)?;
        let info = candidate.info();
        self.bulk_plan = Some(candidate);
        Ok(info)
    }

    /// Read preparation metadata; no accelerated executor is enabled by a plan.
    pub fn bulk_plan_info(&self) -> Option<BulkPlanInfo> {
        self.bulk_plan.as_ref().map(BulkPlan::info)
    }

    /// Configure the CPU strategy without preparing a plan or selecting a backend.
    /// Block permission is distinct from actual block execution and SIMD evidence.
    pub fn set_cpu_bulk_options(&mut self, options: CpuBulkOptions) {
        self.cpu_bulk = options;
    }

    /// Read CPU backend configuration; this is not part of the pattern IR.
    pub fn cpu_bulk_options(&self) -> CpuBulkOptions {
        self.cpu_bulk
    }

    /// Inspect the actual validated VM program through a caller-owned visitor.
    ///
    /// Records contain opcode names and modelled logical charges, not raw
    /// literals/input/captures or native machine instructions. Inspection never
    /// changes selection or matching. The visitor is not retained or invoked by
    /// matching; its work, allocations and panics are the caller's responsibility.
    ///
    /// # Errors
    /// Returns an [`InspectionError`] before exceeding the delivery bound, or
    /// after a visitor refuses a record. No later callbacks occur on refusal.
    pub fn inspect_instructions(
        &self,
        limits: InspectionLimits,
        visitor: &mut dyn InstructionVisitor,
    ) -> Result<InspectionSummary, InspectionError> {
        inspection::inspect(&self.program, limits, visitor)
    }

    /// Select an execution mode with the default policy.
    ///
    /// Reference always exists. A prepared K1 plan permits explicit BulkRequired
    /// or Auto bulk selection; NativeRequired remains unavailable.
    ///
    /// # Errors
    /// Returns an [`ExecutionError`] when the requested backend is unavailable.
    pub fn set_execution_mode(&mut self, mode: ExecutionMode) -> Result<(), ExecutionError> {
        self.set_execution_mode_with(mode, &DefaultBackendSelector)
    }

    /// Inject a selection policy, then independently check its proposal.
    ///
    /// The callback receives no pattern or input, is called once here, and is
    /// not retained. Its work/panics are outside matching budgets. Matching
    /// never calls it. A refused proposal leaves the prior selection intact.
    ///
    /// # Errors
    /// Returns an [`ExecutionError`] for declined, unavailable, or incompatible
    /// proposals. A policy cannot provide an executor or bypass IR validation.
    pub fn set_execution_mode_with(
        &mut self,
        mode: ExecutionMode,
        selector: &dyn BackendSelector,
    ) -> Result<(), ExecutionError> {
        let selected = execution::select(mode, selector, self.bulk_plan.is_some())?;
        self.execution = selected;
        Ok(())
    }

    /// The same checked program under other run budgets, for tests.
    #[cfg(test)]
    pub(crate) fn with_limits(&self, limits: Limits) -> Self {
        Self {
            program: self.program.clone(),
            execution: self.execution,
            bulk_plan: self.bulk_plan.clone(),
            cpu_bulk: self.cpu_bulk,
            capture_names: self.capture_names.clone(),
            limits,
            allowed: self.allowed,
            ambiguity: self.ambiguity.clone(),
            start_skip: self.start_skip.clone(),
            start_anchored: self.start_anchored,
            skip: self.skip,
            scanner: self.scanner,
            class_sets: self.class_sets.clone(),
        }
    }

    /// The same checked program with the start skip in `mode`, which may be
    /// one of the broken ones.
    #[cfg(test)]
    pub(crate) fn with_skip(&self, mode: SkipMode) -> Self {
        let mut other = self.with_limits(self.limits);
        other.start_skip = StartSkip::build(&self.program, mode);
        other.skip = mode;
        other
    }

    /// What the start skip was built from the program, whether or not it is on.
    #[cfg(test)]
    pub(crate) fn start_skip(&self) -> Option<&StartSkip> {
        self.start_skip.as_ref()
    }

    /// Run `call` and report the meters, also after an error, which no public
    /// operation does.
    #[cfg(test)]
    pub(crate) fn probe(&self, call: Call, text: &str) -> Probed {
        let iteration = !matches!(call, Call::IsMatch | Call::Find);
        let mut meters = Meters::new(&self.limits, iteration);
        let answer = self.probe_into(call, text, &mut meters);
        Probed {
            answer,
            usage: meters.usage,
            skipped: meters.skipped,
        }
    }

    #[cfg(test)]
    fn probe_into(
        &self,
        call: Call,
        text: &str,
        meters: &mut Meters,
    ) -> Result<String, MatchError> {
        let mut found = Vec::new();
        let mut total = 0;
        match call {
            Call::IsMatch | Call::Find => {
                let yes_no = call == Call::IsMatch;
                let operation = if yes_no {
                    Operation::Matches
                } else {
                    Operation::Find
                };
                self.admit(operation, text)?;
                self.scan(text, meters, yes_no, Rule::Off, &mut |one, _| {
                    found.push(self.to_match(&one, &mut total)?);
                    Ok(ControlFlow::Break(()))
                })?;
                if yes_no {
                    return Ok(format!("{}", !found.is_empty()));
                }
                Ok(format!("{found:?}"))
            }
            Call::FindAll => {
                self.admit(Operation::FindAll, text)?;
                self.each_match(text, meters, Rule::Sound, &mut |one, _| {
                    found.push(self.to_match(&one, &mut total)?);
                    Ok(())
                })?;
                Ok(format!("{found:?}"))
            }
            Call::Split => {
                self.admit(Operation::Split, text)?;
                let pieces = self.split_metered(Rule::Sound, text, meters)?;
                Ok(format!("{pieces:?}"))
            }
            Call::Replace => {
                self.admit(Operation::Replace, text)?;
                let mut template = vec![TemplatePart::Literal("<".into())];
                template.extend(
                    self.capture_names
                        .iter()
                        .cloned()
                        .map(TemplatePart::Capture),
                );
                self.replace_metered(Rule::Sound, text, &template, meters)
            }
        }
    }

    /// The pattern's extent.
    pub fn extent(&self) -> Extent {
        self.program.extent
    }

    /// The policies it was compiled under.
    pub fn policies(&self) -> Policies {
        self.program.policies
    }

    /// The budgets every call is held to.
    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Which operations may be called.
    pub fn allowed_operations(&self) -> AllowedOperations {
        self.allowed
    }

    /// What the ambiguity check found. Under `ambiguity: reject` this is
    /// always [`AmbiguityAnalysis::Unambiguous`].
    pub fn ambiguity_analysis(&self) -> &AmbiguityAnalysis {
        &self.ambiguity
    }

    /// Capture names; a capture's index here is its index in
    /// [`Match::captures`].
    pub fn capture_names(&self) -> &[CapturePath] {
        &self.capture_names
    }

    /// Does an unanchored search of this pattern pass over the positions
    /// where no match can begin?
    ///
    /// Only a `search` pattern that cannot match empty, and whose first step
    /// is a character (or a set, or a list of words), can. It changes how long
    /// a call takes, never what it answers or what it is charged. A search
    /// may still walk every position, where the skip could not be exact
    /// (SAFEX21 §5.2).
    pub fn has_start_skip(&self) -> bool {
        self.skip != SkipMode::Off && self.start_skip.is_some()
    }

    /// The same pattern, walking every position: to measure what the skip is
    /// worth, or to compare with an engine that has none. Answers, [`Usage`]
    /// and errors do not change.
    #[doc(hidden)]
    #[must_use]
    pub fn without_start_skip(mut self) -> Self {
        self.skip = SkipMode::Off;
        self
    }

    /// Use `scanner` for the start skip instead of the built-in one, and
    /// **check all it answers**: no answer or [`Usage`] can change, whatever it
    /// does. An answer that breaks the [`StartScan`] contract is dropped and
    /// the rest of the call walks every position. The check reads the passed
    /// bytes again, so this is no faster than the built-in scan: it is for
    /// testing an implementation.
    #[must_use]
    pub fn with_start_scan(mut self, scanner: &'static dyn StartScan) -> Self {
        self.scanner = Some((scanner, false));
        self
    }

    /// Use `scanner` for the start skip and **rely on it never to land late**.
    ///
    /// The VM still checks that each answer is within the budget's cap and on
    /// a character boundary, and counts the passed characters itself. It does
    /// not check that no possible match was passed, so **a scanner that lands
    /// late gives wrong answers**. Run
    /// [`crate::conformance::check_start_scan`] on it first. This is the
    /// application's decision to make: the library never chooses it.
    #[must_use]
    pub fn with_trusted_start_scan(mut self, scanner: &'static dyn StartScan) -> Self {
        self.scanner = Some((scanner, true));
        self
    }

    /// `P`, the weighted program size used by [`crate::modelled_step_bound`].
    pub fn weighted_size(&self) -> u64 {
        self.program.weighted_size()
    }

    fn admit(&self, operation: Operation, text: &str) -> Result<(), MatchError> {
        if !self.allowed.allows(operation) {
            return Err(MatchError::OperationNotAllowed { operation });
        }
        if text.len() > self.limits.max_input_bytes {
            return Err(MatchError::LimitExceeded {
                resource: MatchResource::InputBytes,
                limit: self.limits.max_input_bytes as u64,
            });
        }
        Ok(())
    }

    /// A reference-program diagnostic, independent of the selected executor.
    /// The coverage signal of the fuzz targets: every instruction of the
    /// program, by opcode, with what it did while all of `text` was searched
    /// (bits: 1 ran, 2 waited, 4 passed, 8 failed). A run that ends in a
    /// budget error reports what it did first.
    #[cfg(feature = "trace")]
    #[doc(hidden)]
    pub fn visited(&self, text: &str) -> Vec<(&'static str, u8)> {
        let mut meters = Meters::new(&self.limits, true);
        meters.trace = vec![0; self.program.insts.len()];
        if text.len() <= self.limits.max_input_bytes {
            // The outcome is beside the point: a budget error still traced.
            let _ = self.scan(text, &mut meters, false, Rule::Off, &mut |_, _| {
                Ok(ControlFlow::Continue(()))
            });
        }
        self.program
            .insts
            .iter()
            .zip(&meters.trace)
            .map(|(inst, &bits)| (inst.name(), bits))
            .collect()
    }

    /// Visit matches left to right until the visitor says stop. This is the
    /// one place that knows about extents and iteration.
    fn scan(
        &self,
        text: &str,
        meters: &mut Meters,
        first_is_enough: bool,
        memo: Rule,
        visit: &mut Visit<'_, ControlFlow<()>>,
    ) -> Result<(), MatchError> {
        #[cfg(feature = "trace")]
        let reference_trace = !meters.trace.is_empty();
        #[cfg(not(feature = "trace"))]
        let reference_trace = false;
        if self.execution.backend() == ExecutionBackend::Bulk && !reference_trace {
            let plan = self.bulk_plan.as_ref().ok_or(MatchError::Invariant)?;
            if let Some(found) = crate::literal::run(
                plan,
                &self.program,
                text,
                &self.limits,
                meters,
                self.cpu_bulk,
            )? {
                let _ = visit(found, meters)?;
            }
            return Ok(());
        }
        meters.execution.enter(ExecutionBackend::Reference);
        let mut vm = Vm::new(&self.program, text, &self.limits, meters)?;
        vm.use_class_sets(&self.class_sets);
        if matches!(self.program.extent, Extent::EachLine(_)) {
            let mut from = 0;
            loop {
                // Find this line's end; reading is charged like any other.
                let mut to = text.len();
                let mut following = None;
                for (i, c) in text[from..].char_indices() {
                    meters.decode()?;
                    if c == '\r' || c == '\n' {
                        to = from + i;
                        let crlf = text[to..].starts_with("\r\n");
                        following = Some(to + if crlf { 2 } else { 1 });
                        break;
                    }
                }
                let window = Window {
                    from,
                    to,
                    unanchored: false,
                    first_is_enough: false,
                };
                if let Some(found) = vm.search(meters, &window)? {
                    if visit(found, meters)?.is_break() {
                        return Ok(());
                    }
                }
                match following {
                    Some(next) => from = next,
                    None => return Ok(()),
                }
            }
        }

        let unanchored = self.program.extent == Extent::Search && !self.start_anchored;
        if let Some(skip) = self.start_skip.as_ref().filter(|_| unanchored) {
            vm.skip_starts(skip, self.skip);
            if let Some((scanner, trusted)) = self.scanner {
                vm.use_start_scan(scanner, trusted);
            }
        }
        // Only an unanchored search is repeated over text it has read, and
        // every one of its windows ends at the end of the text.
        if unanchored {
            vm.remember_dead_states(memo, &self.limits);
        }
        let mut from = 0;
        let mut previous_end = None;
        loop {
            let window = Window {
                from,
                to: text.len(),
                unanchored,
                first_is_enough,
            };
            let Some(found) = vm.search(meters, &window)? else {
                return Ok(());
            };
            let (start, end) = (found.start, found.end);
            let empty = start == end;
            // One scalar past `end`, or past the text to finish.
            let step = text[end..].chars().next().map(char::len_utf8);
            if !(empty && previous_end == Some(end)) {
                if visit(found, meters)?.is_break() {
                    return Ok(());
                }
                previous_end = Some(end);
            }
            if !unanchored {
                return Ok(());
            }
            from = match (empty, step) {
                (false, _) => end,
                (true, Some(width)) => end + width,
                (true, None) => return Ok(()),
            };
        }
    }

    /// Charge `more` bytes of result memory, **before** it is allocated.
    fn result(&self, total: &mut usize, more: usize) -> Result<(), MatchError> {
        match total.checked_add(more) {
            Some(next) if next <= self.limits.max_result_bytes => {
                *total = next;
                Ok(())
            }
            _ => Err(MatchError::LimitExceeded {
                resource: MatchResource::ResultBytes,
                limit: self.limits.max_result_bytes as u64,
            }),
        }
    }

    /// Copy a VM result out. Its size is `Match` plus one slot per capture,
    /// whether or not the capture took part, so it is charged first and
    /// reserved fallibly.
    fn to_match(&self, found: &Found, total: &mut usize) -> Result<Match, MatchError> {
        let count = self.capture_names.len();
        let more = count
            .checked_mul(std::mem::size_of::<Option<Range<usize>>>())
            .and_then(|slots| slots.checked_add(std::mem::size_of::<Match>()))
            .ok_or(MatchError::LimitExceeded {
                resource: MatchResource::ResultBytes,
                limit: self.limits.max_result_bytes as u64,
            })?;
        self.result(total, more)?;
        let mut captures = Vec::new();
        captures
            .try_reserve_exact(count)
            .map_err(|_| MatchError::AllocationFailed)?;
        captures.extend((0..count).map(|i| found.capture(i).map(|(a, b)| a..b)));
        Ok(Match {
            span: found.start..found.end,
            captures,
        })
    }

    /// Does the pattern match?
    pub fn is_match(&self, text: &str) -> Result<bool, MatchError> {
        self.is_match_observed(text).result
    }

    /// Boolean matching with actual execution observations, without Usage.
    /// Detailed resource reporting can require a different amount of work.
    pub fn is_match_observed(&self, text: &str) -> ExecutionObservation<bool> {
        self.is_match_observed_rule(text, LengthRule::Sound)
    }

    fn is_match_observed_rule(&self, text: &str, rule: LengthRule) -> ExecutionObservation<bool> {
        let mut meters = Meters::new(&self.limits, false);
        let mut found = false;
        let result = self
            .admit(Operation::Matches, text)
            .and_then(|()| {
                if self.reject_bulk_length(text.len(), &mut meters.execution, rule) {
                    return Ok(());
                }
                self.scan(text, &mut meters, true, Rule::Off, &mut |_, _| {
                    found = true;
                    Ok(ControlFlow::Break(()))
                })
            })
            .map(|()| found);
        ExecutionObservation {
            result,
            execution: meters.execution,
        }
    }

    /// A target-independent necessary condition, only for the owning checked
    /// plan. This helper receives no input bytes. Its callers have already
    /// admitted the operation and input; it cannot authorize either of them.
    ///
    /// Start + N Char + end + Match is a conservative complete schedule, even
    /// though a wrong length cannot reach a successful Match. If every event
    /// fits, no first-failure prefix must be reproduced for an outcome-only
    /// negative answer. Exact-usage APIs never call this helper.
    fn reject_bulk_length(
        &self,
        text_bytes: usize,
        report: &mut ExecutionReport,
        _rule: LengthRule,
    ) -> bool {
        if self.execution.backend() != ExecutionBackend::Bulk {
            return false;
        }
        let Some(plan) = &self.bulk_plan else {
            return false;
        };
        let bytes = plan.info().literal_bytes();
        if bytes == text_bytes
            || self.limits.max_live_threads == 0
            || !workspace_bytes(&self.program)
                .is_some_and(|needed| needed <= self.limits.max_vm_workspace_bytes)
        {
            return false;
        }
        let Ok(decodes) = u64::try_from(bytes) else {
            return false;
        };
        #[cfg(test)]
        let ignore_fuel = _rule == LengthRule::IgnoreFuel;
        #[cfg(not(test))]
        let ignore_fuel = false;
        if !ignore_fuel
            && (decodes > self.limits.max_decode_steps
                || !decodes
                    .checked_add(3)
                    .is_some_and(|steps| steps <= self.limits.max_match_steps))
        {
            return false;
        }
        report.reject_length();
        #[cfg(test)]
        if _rule == LengthRule::MisreportKernel {
            // Simulated false metadata, not execution of invalid native code.
            report.cpu_block(crate::cpu_blocks::KERNEL_ID);
        }
        true
    }

    /// Boolean matching with usage after errors and actual executor entry.
    pub fn is_match_reported(&self, text: &str) -> ExecutionOutcome<bool> {
        let mut meters = Meters::new(&self.limits, false);
        let mut found = false;
        let result = self
            .admit(Operation::Matches, text)
            .and_then(|()| {
                self.scan(text, &mut meters, true, Rule::Off, &mut |_, _| {
                    found = true;
                    Ok(ControlFlow::Break(()))
                })
            })
            .map(|()| found);
        ExecutionOutcome {
            result,
            usage: meters.usage,
            execution: meters.execution,
        }
    }

    /// [`Self::is_match`], also reporting what it consumed.
    pub fn is_match_with_usage(&self, text: &str) -> Result<(bool, Usage), MatchError> {
        self.admit(Operation::Matches, text)?;
        let mut meters = Meters::new(&self.limits, false);
        let mut answer = false;
        self.scan(text, &mut meters, true, Rule::Off, &mut |_, _| {
            answer = true;
            Ok(ControlFlow::Break(()))
        })?;
        Ok((answer, meters.usage))
    }

    /// [`Self::is_match_with_usage`], held to at most `steps` match steps.
    /// Input generation spends one budget over many runs through this.
    pub(crate) fn is_match_within(
        &self,
        text: &str,
        steps: u64,
    ) -> Result<(bool, Usage), MatchError> {
        self.admit(Operation::Matches, text)?;
        let mut limits = self.limits;
        limits.max_match_steps = limits.max_match_steps.min(steps);
        let mut meters = Meters::new(&limits, false);
        let mut answer = false;
        self.scan(text, &mut meters, true, Rule::Off, &mut |_, _| {
            answer = true;
            Ok(ControlFlow::Break(()))
        })?;
        Ok((answer, meters.usage))
    }

    /// The program the VM runs, for [`crate::generate::compare`].
    pub(crate) fn program(&self) -> &Program {
        &self.program
    }

    /// The leftmost-longest match.
    pub fn find(&self, text: &str) -> Result<Option<Match>, MatchError> {
        self.find_observed(text).result
    }

    /// Find with observations of the ordinary query strategy, without Usage.
    /// Use [`Self::find_reported`] when exact logical counters are required.
    pub fn find_observed(&self, text: &str) -> ExecutionObservation<Option<Match>> {
        self.find_observed_rule(text, LengthRule::Sound)
    }

    fn find_observed_rule(
        &self,
        text: &str,
        rule: LengthRule,
    ) -> ExecutionObservation<Option<Match>> {
        let mut meters = Meters::new(&self.limits, false);
        let mut found = None;
        let mut total = 0;
        let result = self
            .admit(Operation::Find, text)
            .and_then(|()| {
                if self.reject_bulk_length(text.len(), &mut meters.execution, rule) {
                    return Ok(());
                }
                self.scan(text, &mut meters, false, Rule::Off, &mut |one, _| {
                    found = Some(self.to_match(&one, &mut total)?);
                    Ok(ControlFlow::Break(()))
                })
            })
            .map(|()| found);
        ExecutionObservation {
            result,
            execution: meters.execution,
        }
    }

    /// Find with logical usage after errors and actual executor observations.
    pub fn find_reported(&self, text: &str) -> ExecutionOutcome<Option<Match>> {
        let mut meters = Meters::new(&self.limits, false);
        let mut found = None;
        let mut total = 0;
        let result = self
            .admit(Operation::Find, text)
            .and_then(|()| {
                self.scan(text, &mut meters, false, Rule::Off, &mut |one, _| {
                    found = Some(self.to_match(&one, &mut total)?);
                    Ok(ControlFlow::Break(()))
                })
            })
            .map(|()| found);
        ExecutionOutcome {
            result,
            usage: meters.usage,
            execution: meters.execution,
        }
    }

    /// [`Self::find`], also reporting what it consumed.
    pub fn find_with_usage(&self, text: &str) -> Result<(Option<Match>, Usage), MatchError> {
        self.admit(Operation::Find, text)?;
        self.find_admitted(text, &self.limits)
    }

    /// [`Self::find_with_usage`], held to at most `steps` match steps.
    pub(crate) fn find_within(
        &self,
        text: &str,
        steps: u64,
    ) -> Result<(Option<Match>, Usage), MatchError> {
        self.admit(Operation::Find, text)?;
        let mut limits = self.limits;
        limits.max_match_steps = limits.max_match_steps.min(steps);
        self.find_admitted(text, &limits)
    }

    fn find_admitted(
        &self,
        text: &str,
        limits: &Limits,
    ) -> Result<(Option<Match>, Usage), MatchError> {
        let mut meters = Meters::new(limits, false);
        let mut first = None;
        let mut total = 0;
        self.scan(text, &mut meters, false, Rule::Off, &mut |found, _| {
            first = Some(self.to_match(&found, &mut total)?);
            Ok(ControlFlow::Break(()))
        })?;
        Ok((first, meters.usage))
    }

    /// Visit every match, holding the call to `max_matches`.
    fn each_match(
        &self,
        text: &str,
        meters: &mut Meters,
        memo: Rule,
        visit: &mut Visit<'_, ()>,
    ) -> Result<(), MatchError> {
        let mut count = 0_usize;
        self.scan(text, meters, false, memo, &mut |found, meters| {
            if count >= self.limits.max_matches {
                return Err(MatchError::LimitExceeded {
                    resource: MatchResource::Matches,
                    limit: self.limits.max_matches as u64,
                });
            }
            count += 1;
            visit(found, meters)?;
            Ok(ControlFlow::Continue(()))
        })
    }

    /// Every non-overlapping match.
    pub fn find_all(&self, text: &str) -> Result<Vec<Match>, MatchError> {
        self.find_all_with_usage(text).map(|(all, _)| all)
    }

    /// [`Self::find_all`], also reporting what it consumed.
    pub fn find_all_with_usage(&self, text: &str) -> Result<(Vec<Match>, Usage), MatchError> {
        self.find_all_under(Rule::Sound, text)
    }

    /// [`Self::find_all_with_usage`] with the memo of dead states chosen by
    /// the caller; only tests choose anything but `Sound`.
    pub(crate) fn find_all_under(
        &self,
        memo: Rule,
        text: &str,
    ) -> Result<(Vec<Match>, Usage), MatchError> {
        self.admit(Operation::FindAll, text)?;
        self.find_all_admitted(memo, text, &self.limits)
    }

    /// [`Self::find_all_with_usage`], held to at most `steps` iteration steps.
    pub(crate) fn find_all_within(
        &self,
        text: &str,
        steps: u64,
    ) -> Result<(Vec<Match>, Usage), MatchError> {
        self.admit(Operation::FindAll, text)?;
        let mut limits = self.limits;
        limits.max_iteration_steps = limits.max_iteration_steps.min(steps);
        self.find_all_admitted(Rule::Sound, text, &limits)
    }

    fn find_all_admitted(
        &self,
        memo: Rule,
        text: &str,
        limits: &Limits,
    ) -> Result<(Vec<Match>, Usage), MatchError> {
        let mut meters = Meters::new(limits, true);
        let mut all = Vec::new();
        let mut total = 0;
        self.each_match(text, &mut meters, memo, &mut |found, _| {
            let found = self.to_match(&found, &mut total)?;
            all.try_reserve(1)
                .map_err(|_| MatchError::AllocationFailed)?;
            all.push(found);
            Ok(())
        })?;
        Ok((all, meters.usage))
    }

    /// Fail before `total + more` would pass the output budget.
    fn output(&self, total: &mut usize, more: usize) -> Result<(), MatchError> {
        match total.checked_add(more) {
            Some(next) if next <= self.limits.max_output_bytes => {
                *total = next;
                Ok(())
            }
            _ => Err(MatchError::LimitExceeded {
                resource: MatchResource::OutputBytes,
                limit: self.limits.max_output_bytes as u64,
            }),
        }
    }

    /// The text between matches: always one more piece than there are matches.
    pub fn split<'t>(&self, text: &'t str) -> Result<Vec<&'t str>, MatchError> {
        self.split_under(Rule::Sound, text)
    }

    /// [`Self::split`] with the memo chosen by the caller.
    pub(crate) fn split_under<'t>(
        &self,
        memo: Rule,
        text: &'t str,
    ) -> Result<Vec<&'t str>, MatchError> {
        self.admit(Operation::Split, text)?;
        let mut meters = Meters::new(&self.limits, true);
        self.split_metered(memo, text, &mut meters)
    }

    /// The body of [`Self::split_under`], on meters the caller keeps.
    fn split_metered<'t>(
        &self,
        memo: Rule,
        text: &'t str,
        meters: &mut Meters,
    ) -> Result<Vec<&'t str>, MatchError> {
        let mut pieces = Vec::new();
        let (mut last, mut total, mut listed) = (0, 0, 0);
        let entry = std::mem::size_of::<&str>();
        self.each_match(text, meters, memo, &mut |found, _| {
            let piece = &text[last..found.start];
            self.output(&mut total, piece.len())?;
            self.result(&mut listed, entry)?;
            pieces
                .try_reserve(1)
                .map_err(|_| MatchError::AllocationFailed)?;
            pieces.push(piece);
            last = found.end;
            Ok(())
        })?;
        self.output(&mut total, text.len() - last)?;
        self.result(&mut listed, entry)?;
        pieces
            .try_reserve(1)
            .map_err(|_| MatchError::AllocationFailed)?;
        pieces.push(&text[last..]);
        Ok(pieces)
    }

    /// Look every capture name up once, drop empty literals and join
    /// neighbouring ones, so that no match repeats that work.
    ///
    /// Joining copies text, and nothing may be copied that no budget covers: a
    /// template of large literals could otherwise be duplicated in memory
    /// before any match is found, or with none at all. So at most
    /// `max_output_bytes` are copied here; past that, literals stay borrowed.
    fn resolve<'t>(&self, template: &'t [TemplatePart]) -> Result<Vec<Resolved<'t>>, MatchError> {
        let names: BTreeMap<&[String], usize> = self
            .capture_names
            .iter()
            .enumerate()
            .map(|(index, name)| (name.as_slice(), index))
            .collect();
        let mut parts = Vec::new();
        parts
            .try_reserve_exact(template.len())
            .map_err(|_| MatchError::AllocationFailed)?;
        let mut copied = 0_usize;
        for (part, piece) in template.iter().enumerate() {
            match piece {
                TemplatePart::Literal(s) if s.is_empty() => {}
                TemplatePart::Literal(s) => {
                    if let Some(Resolved::Text(joined)) = parts.last_mut() {
                        // A borrowed neighbour has to be copied too.
                        let first = match joined {
                            Cow::Borrowed(b) => b.len(),
                            Cow::Owned(_) => 0,
                        };
                        // This filter only chooses between joining and
                        // borrowing: the output budget itself is enforced as
                        // the text is appended. So one byte more or less here
                        // changes no result and no error, and no test can
                        // tell (an equivalent mutant).
                        let after = copied
                            .checked_add(first)
                            .and_then(|n| n.checked_add(s.len()))
                            .filter(|&after| after <= self.limits.max_output_bytes);
                        if let Some(after) = after {
                            let mut owned = match std::mem::take(joined) {
                                Cow::Owned(owned) => owned,
                                Cow::Borrowed(borrowed) => {
                                    let mut owned = String::new();
                                    append(&mut owned, borrowed)?;
                                    owned
                                }
                            };
                            append(&mut owned, s)?;
                            *joined = Cow::Owned(owned);
                            copied = after;
                            continue;
                        }
                    }
                    parts.push(Resolved::Text(Cow::Borrowed(s)));
                }
                TemplatePart::Capture(name) => parts.push(Resolved::Group(
                    *names
                        .get(name.as_slice())
                        .ok_or(MatchError::UnknownCapture { part })?,
                )),
            }
        }
        Ok(parts)
    }

    /// Replace every match. On any error there is no partial output.
    pub fn replace(&self, text: &str, template: &[TemplatePart]) -> Result<String, MatchError> {
        self.replace_under(Rule::Sound, text, template)
    }

    /// [`Self::replace`] with the memo chosen by the caller.
    pub(crate) fn replace_under(
        &self,
        memo: Rule,
        text: &str,
        template: &[TemplatePart],
    ) -> Result<String, MatchError> {
        self.admit(Operation::Replace, text)?;
        if template.len() > self.limits.max_template_parts {
            return Err(MatchError::LimitExceeded {
                resource: MatchResource::TemplateParts,
                limit: self.limits.max_template_parts as u64,
            });
        }
        let mut meters = Meters::new(&self.limits, true);
        self.replace_metered(memo, text, template, &mut meters)
    }

    /// The body of [`Self::replace_under`], on meters the caller keeps.
    fn replace_metered(
        &self,
        memo: Rule,
        text: &str,
        template: &[TemplatePart],
        meters: &mut Meters,
    ) -> Result<String, MatchError> {
        // Template work draws on the iteration budget (SAFEX00): one step per
        // part to resolve it, and one per part for every match. Parts that
        // write nothing still cost this.
        let template_steps = template.len() as u64;
        meters.charge(template_steps)?;
        let parts = self.resolve(template)?;
        let mut out = String::new();
        let (mut last, mut total) = (0, 0);
        self.each_match(text, meters, memo, &mut |found, meters| {
            meters.charge(template_steps)?;
            let kept = &text[last..found.start];
            self.output(&mut total, kept.len())?;
            append(&mut out, kept)?;
            for part in &parts {
                let s = match part {
                    Resolved::Text(literal) => literal.as_ref(),
                    Resolved::Group(index) => {
                        found.capture(*index).map_or("", |(a, b)| &text[a..b])
                    }
                };
                self.output(&mut total, s.len())?;
                append(&mut out, s)?;
            }
            last = found.end;
            Ok(())
        })?;
        self.output(&mut total, text.len() - last)?;
        append(&mut out, &text[last..])?;
        Ok(out)
    }
}

#[cfg(test)]
mod length_rejection_tests {
    use super::*;
    use crate::Ir;

    fn prepared() -> CheckedPattern {
        let mut ir = Ir::new();
        let root = ir.literal(&"a".repeat(32));
        let mut p = CheckedPattern::compile(&ir.finish(root, Extent::WholeText), Limits::default())
            .unwrap();
        p.prepare_bulk_plan(PlanLimits::default()).unwrap();
        p.set_execution_mode(ExecutionMode::BulkRequired).unwrap();
        p
    }

    fn length_receipt(report: ExecutionReport) -> bool {
        report.backend() == Some(ExecutionBackend::Bulk)
            && report.bulk_length_rejected()
            && report.cpu_block_calls() == 0
            && report.cpu_block_kernel_id().is_none()
            && report.bulk_scalar_tests() == 0
    }

    #[test]
    fn workspace_admission_is_not_elided_with_usage_collection() {
        let p = prepared();
        let text = "a".repeat(33);
        let needed = p.find_reported("").usage.workspace_bytes;
        for cap in [0, needed - 1, needed, needed + 1] {
            let p = p.with_limits(Limits {
                max_vm_workspace_bytes: cap,
                ..p.limits()
            });
            let observed = p.find_observed(&text);
            assert_eq!(observed.result, p.find_reported(&text).result);
            assert_eq!(observed.execution.bulk_length_rejected(), cap >= needed);
            assert_eq!(p.is_match(&text), p.is_match_reported(&text).result);
        }
    }

    #[test]
    fn operation_admission_precedes_the_length_predicate_and_input_limit() {
        let mut p = prepared();
        // Owned fixture: change only this pattern's private policy, not an
        // imported module or process-global setting.
        p.allowed = AllowedOperations(0);
        let p = p.with_limits(Limits {
            max_input_bytes: 0,
            ..p.limits()
        });
        let found = p.find_observed("wrong length");
        assert_eq!(
            found.result,
            Err(MatchError::OperationNotAllowed {
                operation: Operation::Find
            })
        );
        assert_eq!(found.execution.backend(), None);
        assert!(!found.execution.bulk_length_rejected());
        let boolean = p.is_match_observed("wrong length");
        assert_eq!(
            boolean.result,
            Err(MatchError::OperationNotAllowed {
                operation: Operation::Matches
            })
        );
        assert_eq!(boolean.execution.backend(), None);
    }

    #[test]
    fn negative_control_omitting_fuel_proof_changes_the_first_typed_result() {
        let p = prepared();
        let text = "a".repeat(33);
        for (steps, decodes, expected) in [
            (0, 32, MatchResource::MatchSteps),
            (35, 0, MatchResource::DecodeSteps),
        ] {
            let p = p.with_limits(Limits {
                max_match_steps: steps,
                max_decode_steps: decodes,
                ..p.limits()
            });
            let reference = p.find_reported(&text).result;
            assert!(
                matches!(reference, Err(MatchError::LimitExceeded { resource, .. }) if resource == expected)
            );
            assert_eq!(p.find_observed(&text).result, reference);
            let bad = p.find_observed_rule(&text, LengthRule::IgnoreFuel);
            assert_ne!(bad.result, reference);
            assert_eq!(bad.result, Ok(None));
            let bad_boolean = p.is_match_observed_rule(&text, LengthRule::IgnoreFuel);
            assert_ne!(bad_boolean.result, p.is_match_reported(&text).result);
        }
    }

    #[test]
    fn negative_control_a_fake_kernel_receipt_is_not_accepted_as_entry() {
        let p = prepared();
        let text = "a".repeat(33);
        assert!(length_receipt(p.find_observed(&text).execution));
        let bad = p.find_observed_rule(&text, LengthRule::MisreportKernel);
        assert_eq!(bad.result, Ok(None));
        assert!(!length_receipt(bad.execution));
        assert!(!length_receipt(
            p.is_match_observed_rule(&text, LengthRule::MisreportKernel)
                .execution
        ));
    }
}
