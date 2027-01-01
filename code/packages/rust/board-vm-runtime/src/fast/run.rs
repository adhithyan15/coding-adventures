//! # The fast loop
//!
//! The loop of BVM25's design, on a real [`Runtime`]: the handle table, the
//! release rules, the HAL and the bridged capability arms are the very ones
//! the stack interpreter uses.
//!
//! ```text
//!   loop {
//!       word = code[pc & (len-1)]          never out of bounds
//!       match word & 63 {
//!           TRAP  => BoardFault
//!           ADD   => s[a] = s[b] + s[c]    every index masked to the frame
//!           JNZ   => counter -= n; if s[a] != 0 { pc += off; check point }
//!           ...
//!       }
//!   }
//! ```
//!
//! ## Who owns what
//!
//! | Thing | Owner | Why |
//! |-------|-------|-----|
//! | the image and the frame ([`FastForm`]) | the board, one static | too big for a board's stack |
//! | the paused cursor | the [`Runtime`] | so that every run start and every release ends it, with no call a board could forget |
//! | which pause a [`RunCursor`] means | a serial in the cursor | a copy of an older cursor resumes nothing |
//!
//! ## Which loop runs
//!
//! Decided once, when a run starts. Anything the fast form cannot do exactly
//! ([`Refusal`]) is run by the stack interpreter instead; nothing is
//! clamped or half done.
//!
//! ## The counter
//!
//! `counter` starts at `limit + H`, `H = 255 * len`, and the slice is spent
//! when `counter <= H`. Between two check points each word runs at most once,
//! so at most `H` is subtracted and the counter cannot wrap. All arithmetic
//! on values the image supplies is total: nothing here can panic, whatever
//! the words are.
//!
//! ## Timed slices
//!
//! BVM27 2.2's rules are not written again here: the slice entry
//! (`enter_timed`), the test after a waiting call (`after_timed_call`) and
//! the untimed finish of an owed sleep (`leave_timing`) are the stack
//! interpreter's own, so both loops read the clock and sleep at the same
//! places. What differs is where a run is: a word, not a source offset. An
//! error raised before its offset is known carries a placeholder, replaced
//! by the replay's before it leaves.

use board_vm_ir::{
    signature::{call_signature, gpio_mode_is_valid, HandleKind as Kind, TypeSet},
    FeatureSet, Module, FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES, MAX_LOCALS,
};

use super::op;
use super::translate::{replay, Entry, Workspace};
use super::{ImageInfo, ImageKey, ImageSlot, NoImage, Port, Request, FRAME_SLOTS};
use crate::{
    hal_error_kind, is_fresh,
    timed::{AfterCall, TimedEntry},
    BoardHal, ByteBuffer, Handle, HandleKind, Level, RunCursor, RunEnd, RunReport, RunStatus,
    Runtime, RuntimeError, RuntimeErrorKind, SliceLimits, Slot, Value, CAP_TIME_NOW_MS,
    CAP_TIME_SLEEP_MS,
};

/// The offset a bridged arm or a sleep is given: "the call that paused or
/// faulted". It never leaves this module: a fault's offset is replaced by the
/// replayed one.
const PLACEHOLDER_IP: usize = usize::MAX;

/// The same for "the next instruction of a paused run".
const NEXT_IP: usize = usize::MAX - 1;

/// Why a new run is not the fast form's; the stack interpreter runs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NoImage,
    /// The image was made for another program, capability set or stack size.
    StaleImage,
    /// The run would keep its stack, and the image is not keepable.
    NotKeepable,
    /// The slice limit leaves no headroom in the counter.
    SliceLimitTooLarge,
    /// The operand stack is not the validated entry state.
    EntryStack,
}

/// Which program a fast entry is running: its slot, and that slot's upload
/// generation. An image is used only for the program it was translated from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgramId {
    pub slot: u8,
    pub generation: u32,
}

impl ProgramId {
    fn is(self, key: ImageKey) -> bool {
        key.slot == self.slot && key.generation == self.generation
    }
}

/// Which loop the last run entry ran in, for a bench to check: a figure for
/// the fast loop must come from the fast loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RanIn {
    Fast,
    /// The stack interpreter; with the reason when a fast entry fell back to
    /// it at the start of a run.
    Stack(Option<Refusal>),
}

/// How a run through [`Runtime::run_module_fast_slice`] can fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FastRunError {
    /// The run failed, exactly as it would have in the stack interpreter.
    Run(RuntimeError),
    /// A paused run whose cursor is gone or does not match the image. It has
    /// been ended and released.
    CursorInvalidated,
}

/// The one paused fast run of a [`Runtime`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Paused {
    /// Also in the [`RunCursor`] that may resume it. Never 0.
    serial: u32,
    pc: u32,
    key: ImageKey,
    /// The check-point word that paused the run; `None` if nothing has run.
    pause_word: Option<u16>,
}

/// What a slice left behind for [`Runtime::finish_fast`].
struct Ran {
    stop: Stop,
    next_pc: u32,
    key: ImageKey,
    end: RunEnd,
}

/// How a slice stopped.
enum Stop {
    Halted {
        word: usize,
        depth: u8,
        value: Value,
    },
    Budget {
        word: usize,
    },
    Fault {
        word: usize,
        kind: RuntimeErrorKind,
    },
    #[cfg(feature = "fast-test-hooks")]
    DidNotEnd,
}

/// The board's memory for the fast form: the image cache and the frame.
pub struct FastForm<'a> {
    image: ImageSlot<'a>,
    frame: [u32; FRAME_SLOTS],
    /// The serial of the pause whose values the frame holds.
    holds: u32,
    /// A bound on operations per slice, for images that need not end (the
    /// random-image tests). A board has none.
    #[cfg(feature = "fast-test-hooks")]
    pub step_bound: Option<u64>,
    /// Set when a slice reached `step_bound`.
    #[cfg(feature = "fast-test-hooks")]
    pub did_not_end: bool,
}

impl<'a> FastForm<'a> {
    /// `const`, so that a board's frame is laid out in its static and never
    /// built on the stack.
    pub const fn new(words: &'a mut [u32]) -> Self {
        Self {
            image: ImageSlot::new(words),
            frame: [0; FRAME_SLOTS],
            holds: 0,
            #[cfg(feature = "fast-test-hooks")]
            step_bound: None,
            #[cfg(feature = "fast-test-hooks")]
            did_not_end: false,
        }
    }

    pub fn image(&self) -> &ImageSlot<'a> {
        &self.image
    }

    /// Write the cache. A new image has a new key, so every paused run of the
    /// old one is over.
    pub fn translate(
        &mut self,
        request: Request<'_>,
        workspace: &mut Workspace,
    ) -> Result<ImageInfo, NoImage> {
        workspace.reset_exit();
        self.image.translate(request, workspace)
    }

    /// Translate the board's immutable embedded module. A witness is
    /// published only after the normal image check succeeds. Existing
    /// users with borrowed source retain ordinary replay.
    pub fn translate_static(
        &mut self,
        request: Request<'_>,
        source: Module<'static>,
        workspace: &mut Workspace,
    ) -> Result<ImageInfo, NoImage> {
        let info = self.translate(request, workspace)?;
        if let Some(key) = self.image.key() {
            if info.keepable && source == *request.module {
                workspace.bind_exit(source, key, self.image.words.len());
            }
        }
        Ok(info)
    }

    /// A commit to program slot `slot`.
    pub fn committed(&mut self, slot: u8) {
        self.image.committed(slot);
    }

    /// The board's capability set is now `capabilities`.
    pub fn capabilities_are(&mut self, capabilities: FeatureSet) {
        self.image.capabilities_are(capabilities);
    }

    /// Put words in the cache **without the image check** and name them an
    /// image. Only for the containment tests, which ask what a corrupted
    /// cache can do. Authority is not bounded for such an image.
    #[cfg(feature = "fast-test-hooks")]
    pub fn load_unchecked(&mut self, words: &[u32], key: ImageKey, info: ImageInfo) {
        for (slot, word) in self.image.words.iter_mut().zip(words) {
            *slot = *word;
        }
        self.image.info = info;
        self.image.key = Some(key);
    }

    fn headroom(&self) -> u32 {
        255 * self.image.words.len() as u32
    }

    fn word(&self, at: u16) -> u32 {
        let words = &self.image.words;
        words[usize::from(at) & (words.len() - 1)]
    }
}

fn encode_handle(handle: Handle) -> u32 {
    u32::from(handle.index) | u32::from(handle.generation) << 8
}

fn decode_handle(value: u32) -> Handle {
    Handle {
        index: value as u8,
        generation: (value >> 8) as u8,
    }
}

/// The tagged value a slot holds, given its type code.
fn value_of(tag: u32, slot: u32) -> Option<Value> {
    Some(match u8::try_from(tag).ok()? {
        op::TAG_UNIT => Value::Unit,
        op::TAG_BOOL => Value::Bool(slot != 0),
        op::TAG_U8 => Value::U8(slot as u8),
        op::TAG_U16 => Value::U16(slot as u16),
        op::TAG_U32 => Value::U32(slot),
        op::TAG_I16 => Value::I16(slot as i16),
        op::TAG_HANDLE => Value::Handle(decode_handle(slot)),
        _ => return None,
    })
}

fn slot_of(value: Value) -> Option<u32> {
    Some(match value {
        Value::Unit => 0,
        Value::Bool(b) => u32::from(b),
        Value::U8(v) => u32::from(v),
        Value::U16(v) => u32::from(v),
        Value::U32(v) => v,
        Value::I16(v) => i32::from(v) as u32,
        Value::Handle(handle) => encode_handle(handle),
        Value::Bytes(_) => return None,
    })
}

fn handle_kind(kind: Kind) -> HandleKind {
    match kind {
        Kind::Gpio => HandleKind::Gpio,
        Kind::I2c => HandleKind::I2c,
        Kind::Spi => HandleKind::Spi,
        Kind::Uart => HandleKind::Uart,
        Kind::Can => HandleKind::Can,
        Kind::NetworkTcp => HandleKind::NetworkTcp,
        Kind::NetworkUdp => HandleKind::NetworkUdp,
    }
}

/// The frame and the counter of a slice.
struct Machine<'f> {
    frame: &'f mut [u32; FRAME_SLOTS],
    /// The port's frame size minus one.
    mask: usize,
}

// dispatch-form: begin (hashed, see `DISPATCH_FORM`)
impl Machine<'_> {
    fn index(&self, slot: u8) -> usize {
        (usize::from(slot) & self.mask) % FRAME_SLOTS
    }

    fn get(&self, slot: u8) -> u32 {
        self.frame[self.index(slot)]
    }

    fn set(&mut self, slot: u8, value: u32) {
        let index = self.index(slot);
        self.frame[index] = value;
    }
    // dispatch-form: end

    /// "Closing rewrites the copies": every slot the masks name that equals
    /// the closed handle becomes its generation-0 tombstone.
    #[inline(never)]
    #[cfg_attr(
        all(feature = "hot-path-in-ram", target_arch = "arm"),
        link_section = ".data.board_vm_tombstone"
    )]
    fn tombstone(&mut self, handle: Handle, locals: u32, stack: u32) {
        let closed = encode_handle(handle);
        let tombstone = u32::from(handle.index);
        // The original order is local slots first, then stack slots.
        // Ignore bits above the local range even in an unchecked image.
        for (base, mut bits) in [
            (0, locals & ((1u32 << MAX_LOCALS) - 1)),
            (Port::STACK_BASE, stack),
        ] {
            while bits != 0 {
                let slot = base + bits.trailing_zeros() as u8;
                bits &= bits - 1;
                if self.get(slot) == closed {
                    self.set(slot, tombstone);
                }
            }
        }
    }
}

impl<H: BoardHal, const S: usize, const N: usize> Runtime<H, S, N> {
    /// Run or resume `module` for at most `instruction_budget` instructions,
    /// in the fast form if `form` holds its image and the run can be done
    /// there exactly, and otherwise as [`Self::run_module_slice`] does.
    ///
    /// `form`'s image must be the translation of `module`: the board
    /// translates a program when it commits it. The form is chosen when a
    /// run starts and never changes during it; `cursor` remembers it.
    ///
    /// | cursor                    | what happens                                 |
    /// |---------------------------|----------------------------------------------|
    /// | fresh, nothing refuses it | a fast run starts                            |
    /// | fresh, a [`Refusal`]      | the stack interpreter runs it                |
    /// | a paused fast run's       | it goes on, or ends as `CursorInvalidated`   |
    /// | a paused stack run's      | the stack interpreter goes on                |
    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    pub fn run_module_fast_slice(
        &mut self,
        form: &mut FastForm<'_>,
        program: ProgramId,
        module: &Module<'_>,
        workspace: &mut Workspace,
        cursor: &mut RunCursor,
        instruction_budget: u32,
        end: RunEnd,
    ) -> Result<RunReport, FastRunError> {
        if cursor.fast != 0 {
            return self.resume_fast(
                form,
                program,
                module,
                workspace,
                cursor,
                instruction_budget,
                end,
            );
        }
        let refusal = if is_fresh(cursor) {
            self.fast_refusal(form, program, module, instruction_budget, end)
        } else {
            None
        };
        if !is_fresh(cursor) || refusal.is_some() {
            let outcome = self.run_module_slice(module, cursor, instruction_budget, end);
            self.note_fallback(refusal);
            return outcome.map_err(FastRunError::Run);
        }
        self.ran_in = None;
        self.start_fast(form, module, workspace, cursor, instruction_budget, end)
            .map_err(FastRunError::Run)
    }

    /// [`Self::run_module_fast_slice`] for one timed slice (BVM27 2.2): as
    /// [`Self::run_module_timed_slice`], in the fast form when it can be.
    /// A port must derive `limits` from measurements of this build's
    /// exact [dispatch form](crate::DISPATCH_FORM). This entry does not
    /// select a port's limits. An instruction limit above `u32::MAX - H`
    /// leaves the run to the stack interpreter.
    #[allow(clippy::too_many_arguments)]
    pub fn run_module_fast_timed_slice(
        &mut self,
        form: &mut FastForm<'_>,
        program: ProgramId,
        module: &Module<'_>,
        workspace: &mut Workspace,
        cursor: &mut RunCursor,
        limits: &SliceLimits,
        keep: bool,
    ) -> Result<RunReport, FastRunError> {
        let end = RunEnd {
            background: true,
            keep,
        };
        let resuming = cursor.fast != 0;
        let refusal = if !resuming && is_fresh(cursor) {
            self.fast_refusal(form, program, module, limits.instructions, end)
        } else {
            None
        };
        if !resuming && (!is_fresh(cursor) || refusal.is_some()) {
            let outcome = self.run_module_timed_slice(module, cursor, limits, keep);
            self.note_fallback(refusal);
            return outcome.map_err(FastRunError::Run);
        }
        self.ran_in = None;
        let flagged = module.flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0;
        let end = RunEnd {
            keep: keep || flagged,
            ..end
        };
        let (key, from) = if resuming {
            let Some(paused) = self.take_paused(form, program, cursor) else {
                return Err(self.invalidated(cursor));
            };
            let Some(word) = paused.pause_word else {
                // Nothing has run: this is still the start of the run. What
                // the cursor saw of the clock stays.
                let clock = cursor.clock;
                *cursor = RunCursor::new();
                cursor.clock = clock;
                return self.run_module_fast_timed_slice(
                    form, program, module, workspace, cursor, limits, keep,
                );
            };
            (paused.key, Some((paused.pc, word)))
        } else {
            self.fast_paused = None;
            self.ensure_cleanup_complete().map_err(FastRunError::Run)?;
            let Some(key) = form.image.key() else {
                return Err(FastRunError::Run(lost(module)));
            };
            (key, None)
        };
        self.timed_fast(form, module, workspace, cursor, key, end, limits, from)
            .map_err(FastRunError::Run)
    }

    /// One timed slice of a fast run: from its start (`from` is `None`) or
    /// from a pause.
    #[allow(clippy::too_many_arguments)]
    fn timed_fast(
        &mut self,
        form: &mut FastForm<'_>,
        module: &Module<'_>,
        workspace: &mut Workspace,
        cursor: &mut RunCursor,
        key: ImageKey,
        end: RunEnd,
        limits: &SliceLimits,
        from: Option<(u32, u16)>,
    ) -> Result<RunReport, RuntimeError> {
        let next = if from.is_some() { NEXT_IP } else { 0 };
        let entry = match self.enter_timed(cursor.clock, limits, next) {
            Ok(entry) => entry,
            Err(error) => {
                self.end_timed(cursor);
                let pause_word = from.map(|(_, word)| word);
                let error = locate(form, module, workspace, key, pause_word, error);
                return self.fail_fast(cursor, error);
            }
        };
        // Code remains after every pause but the one at a last sleep.
        let at_end = from.is_some_and(|(_, word)| is_last_sleep(form.word(word)));
        match (entry, from) {
            (TimedEntry::Asleep, Some((pc, word))) => {
                self.end_timed(cursor);
                Ok(self.pause_again(form, cursor, pc, key, word))
            }
            (
                TimedEntry::Run {
                    woke_late: true, ..
                },
                Some((pc, word)),
            ) if !at_end => {
                self.end_timed(cursor);
                Ok(self.pause_again(form, cursor, pc, key, word))
            }
            // A run that has not started owes no sleep.
            // Unreachable while that holds; it ends like any other failure
            // here, so that no slice stays open and nothing stays held.
            (TimedEntry::Asleep, None) => {
                self.end_timed(cursor);
                self.fail_fast(cursor, lost(module))
            }
            (TimedEntry::Run { budget, .. }, None) => {
                if budget == 0 {
                    self.clear_locals();
                    self.pause_fast(form, cursor, 0, key, None);
                    self.end_timed(cursor);
                    return Ok(self.report(RunStatus::BudgetExceeded, 0, Value::Unit));
                }
                self.prepare_fast(form);
                self.slice_fast(form, module, workspace, cursor, key, budget, end, 0, None)
            }
            (TimedEntry::Run { budget, .. }, Some((pc, word))) => {
                let budget = budget.min(u32::MAX - form.headroom());
                self.slice_fast(
                    form,
                    module,
                    workspace,
                    cursor,
                    key,
                    budget,
                    end,
                    pc,
                    Some(word),
                )
            }
        }
    }

    /// Record the same pause again, for a slice that ran nothing.
    fn pause_again(
        &mut self,
        form: &mut FastForm<'_>,
        cursor: &mut RunCursor,
        pc: u32,
        key: ImageKey,
        word: u16,
    ) -> RunReport {
        self.pause_fast(form, cursor, pc, key, Some(word));
        let mut report = self.report(
            RunStatus::BudgetExceeded,
            cursor.instructions_executed,
            cursor.return_value,
        );
        report.stack_depth = op::pause_depth(form.word(word));
        report
    }

    /// The end of a run that failed outside the loop.
    fn fail_fast(
        &mut self,
        cursor: &mut RunCursor,
        error: RuntimeError,
    ) -> Result<RunReport, RuntimeError> {
        *cursor = RunCursor::new();
        Err(release_after(self, error.ip).err().unwrap_or(error))
    }

    /// The paused run `cursor` names, if `form` can still run it.
    fn take_paused(
        &mut self,
        form: &FastForm<'_>,
        program: ProgramId,
        cursor: &RunCursor,
    ) -> Option<Paused> {
        let paused = self.fast_paused.take()?;
        let holds = paused.serial == cursor.fast
            && paused.serial == form.holds
            && Some(paused.key) == form.image.key()
            && program.is(paused.key)
            && paused.key.capabilities == H::FEATURES
            && (paused.pause_word.is_none() || self.stack_len == 0);
        holds.then_some(paused)
    }

    /// End a run whose cursor no longer names one.
    fn invalidated(&mut self, cursor: &mut RunCursor) -> FastRunError {
        *cursor = RunCursor::new();
        // A release that fails leaves cleanup pending, which refuses every
        // later run.
        let _ = self.release_all();
        FastRunError::CursorInvalidated
    }

    /// What a new run finds: a zeroed frame, and the entry handle moved into
    /// its slot.
    #[inline(always)]
    fn prepare_fast(&mut self, form: &mut FastForm<'_>) {
        let entry = match &self.stack[..self.stack_len] {
            [Slot::Handle(handle)] => Some(*handle),
            _ => None,
        };
        self.clear_locals();
        form.frame = [0; FRAME_SLOTS];
        if let Some(handle) = entry {
            form.frame[usize::from(Port::STACK_BASE)] = encode_handle(handle);
            self.stack = [Slot::Unit; S];
            self.stack_len = 0;
        }
    }

    /// Why a new run of `module` with these limits would not be the fast
    /// form's. `None` means it would.
    pub fn fast_refusal(
        &self,
        form: &FastForm<'_>,
        program: ProgramId,
        module: &Module<'_>,
        instruction_budget: u32,
        end: RunEnd,
    ) -> Option<Refusal> {
        let (Some(key), Some(info)) = (form.image.key(), form.image.info()) else {
            return Some(Refusal::NoImage);
        };
        // The port comes from the key, so that the loop and the replay use
        // the one the image was translated for; it must also be this
        // runtime's.
        if !program.is(key)
            || key.capabilities != H::FEATURES
            || usize::from(key.port.max_stack) != S
            || key.port.pin_count != H::PIN_COUNT
        {
            return Some(Refusal::StaleImage);
        }
        if instruction_budget > u32::MAX - form.headroom() {
            return Some(Refusal::SliceLimitTooLarge);
        }
        let flagged = module.flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0;
        if (end.keep || flagged) && !info.keepable {
            return Some(Refusal::NotKeepable);
        }
        match (flagged, &self.stack[..self.stack_len]) {
            (false, []) | (true, [Slot::Handle(_)]) => None,
            _ => Some(Refusal::EntryStack),
        }
    }

    /// Start a run that [`Self::fast_refusal`] has accepted.
    #[inline(always)]
    fn start_fast(
        &mut self,
        form: &mut FastForm<'_>,
        module: &Module<'_>,
        workspace: &mut Workspace,
        cursor: &mut RunCursor,
        instruction_budget: u32,
        end: RunEnd,
    ) -> Result<RunReport, RuntimeError> {
        self.fast_paused = None;
        self.ensure_cleanup_complete()?;
        let (Some(key), flagged) = (
            form.image.key(),
            module.flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0,
        ) else {
            return Err(RuntimeError {
                ip: module.code.len(),
                kind: RuntimeErrorKind::BoardFault,
            });
        };
        let end = RunEnd {
            keep: end.keep || flagged,
            ..end
        };
        if instruction_budget == 0 {
            // A slice of nothing executes nothing and takes nothing.
            self.clear_locals();
            if end.background {
                self.pause_fast(form, cursor, 0, key, None);
            } else if let Err(error) = self.release_all() {
                return Err(cleanup_failed(0, error));
            }
            return Ok(self.report(RunStatus::BudgetExceeded, 0, Value::Unit));
        }
        self.prepare_fast(form);
        self.slice_fast(
            form,
            module,
            workspace,
            cursor,
            key,
            instruction_budget,
            end,
            0,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    fn resume_fast(
        &mut self,
        form: &mut FastForm<'_>,
        program: ProgramId,
        module: &Module<'_>,
        workspace: &mut Workspace,
        cursor: &mut RunCursor,
        instruction_budget: u32,
        end: RunEnd,
    ) -> Result<RunReport, FastRunError> {
        self.ran_in = None;
        let Some(paused) = self.take_paused(form, program, cursor) else {
            return Err(self.invalidated(cursor));
        };
        if paused.pause_word.is_none() {
            // Nothing has run: this is still the start of the run.
            *cursor = RunCursor::new();
            return self.run_module_fast_slice(
                form,
                program,
                module,
                workspace,
                cursor,
                instruction_budget,
                end,
            );
        }
        // A run left inside a sleep by a timed slice sleeps the rest of it.
        if let Err(error) = self.leave_timing(cursor) {
            let error = locate(
                form,
                module,
                workspace,
                paused.key,
                paused.pause_word,
                error,
            );
            return self.fail_fast(cursor, error).map_err(FastRunError::Run);
        }
        // A paused run is a background run, so a shorter slice than asked
        // for only pauses sooner.
        let limit = instruction_budget.min(u32::MAX - form.headroom());
        let flagged = module.flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0;
        let end = RunEnd {
            keep: end.keep || flagged,
            ..end
        };
        self.slice_fast(
            form,
            module,
            workspace,
            cursor,
            paused.key,
            limit,
            end,
            paused.pc,
            paused.pause_word,
        )
        .map_err(FastRunError::Run)
    }

    /// Which loop the last run entry ran in. `None` before any run, and
    /// after an entry that refused before either loop.
    pub fn ran_in(&self) -> Option<RanIn> {
        self.ran_in
    }

    /// A fast entry handed its run to the stack interpreter, which has
    /// recorded that it ran if it did.
    fn note_fallback(&mut self, refusal: Option<Refusal>) {
        if self.ran_in == Some(RanIn::Stack(None)) {
            self.ran_in = Some(RanIn::Stack(refusal));
        }
    }

    /// Record a pause, under a serial no earlier cursor holds.
    fn pause_fast(
        &mut self,
        form: &mut FastForm<'_>,
        cursor: &mut RunCursor,
        pc: u32,
        key: ImageKey,
        pause_word: Option<u16>,
    ) {
        self.ran_in = Some(RanIn::Fast);
        self.fast_serial = super::next_counter(self.fast_serial);
        self.fast_paused = Some(Paused {
            serial: self.fast_serial,
            pc,
            key,
            pause_word,
        });
        form.holds = self.fast_serial;
        cursor.fast = self.fast_serial;
    }

    /// One slice and what follows it. Xtensa's RAM path keeps slice
    /// completion in its own section so the port can place its data tables
    /// separately from the caller's tables.
    #[allow(clippy::too_many_arguments)]
    #[cfg_attr(
        all(feature = "hot-path-in-ram", target_arch = "xtensa"),
        inline(never),
        link_section = ".iram1.board_vm_finish"
    )]
    #[cfg_attr(
        not(all(feature = "hot-path-in-ram", target_arch = "xtensa")),
        inline(always)
    )]
    fn slice_fast(
        &mut self,
        form: &mut FastForm<'_>,
        module: &Module<'_>,
        workspace: &mut Workspace,
        cursor: &mut RunCursor,
        key: ImageKey,
        limit: u32,
        end: RunEnd,
        pc: u32,
        pause_word: Option<u16>,
    ) -> Result<RunReport, RuntimeError> {
        self.ran_in = Some(RanIn::Fast);
        cursor.fast = 0;
        let (stop, next_pc, counted) =
            self.execute_fast(form, module, key.port, limit, pc, pause_word);
        cursor.instructions_executed = cursor.instructions_executed.saturating_add(counted);
        self.counter = self.counter.wrapping_add(counted);
        // Before anything that may reset the cursor.
        self.end_timed(cursor);
        let ran = Ran {
            stop,
            next_pc,
            key,
            end,
        };
        let outcome = self.finish_fast(form, cursor, module, workspace, ran);
        // A run that is over leaves no cursor to resume.
        if cursor.fast == 0 && !matches!(outcome, Ok(r) if r.status == RunStatus::Halted) {
            *cursor = RunCursor::new();
        }
        if matches!(outcome, Ok(r) if r.status == RunStatus::Halted) {
            // As in the stack interpreter, a cursor that has halted has
            // nothing left to run.
            cursor.ip = module.code.len();
        }
        outcome
    }

    // With `hot-path-in-ram` the loop runs from RAM, as the stack
    // interpreter's does and for the same reason (see
    // `run_code_slice_with_const_pool`): a board must not time one loop from
    // RAM against the other from flash. Never inlined, because a section
    // belongs to a function. The attributes sit above the marker: they say
    // where the loop is placed, not what it does. `fast_size.py` checks that
    // the loop's symbol did land in this section.
    #[cfg_attr(feature = "hot-path-in-ram", inline(never))]
    #[cfg_attr(
        all(feature = "hot-path-in-ram", target_arch = "xtensa"),
        link_section = ".iram1.board_vm_fast_run"
    )]
    #[cfg_attr(
        all(feature = "hot-path-in-ram", target_arch = "arm"),
        link_section = ".data.board_vm_fast_run"
    )]
    // dispatch-form: begin (hashed, see `DISPATCH_FORM`)
    /// The loop. Returns how it stopped, where to go on, and the instructions
    /// this slice counted.
    fn execute_fast(
        &mut self,
        form: &mut FastForm<'_>,
        module: &Module<'_>,
        port: Port,
        limit: u32,
        entry_pc: u32,
        pause_word: Option<u16>,
    ) -> (Stop, u32, u32) {
        // Match each operand form before decoding any operands.
        const ADD_REG: u8 = op::BINARY_REG + op::Binary::Add as u8;
        const ADD_SMALL: u8 = op::BINARY_SMALL + op::Binary::Add as u8;
        const ADD_LITERAL: u8 = op::BINARY_LITERAL + op::Binary::Add as u8;
        const SUB_REG: u8 = op::BINARY_REG + op::Binary::Sub as u8;
        const SUB_SMALL: u8 = op::BINARY_SMALL + op::Binary::Sub as u8;
        const SUB_LITERAL: u8 = op::BINARY_LITERAL + op::Binary::Sub as u8;
        const MUL_REG: u8 = op::BINARY_REG + op::Binary::Mul as u8;
        const MUL_SMALL: u8 = op::BINARY_SMALL + op::Binary::Mul as u8;
        const MUL_LITERAL: u8 = op::BINARY_LITERAL + op::Binary::Mul as u8;
        const AND_REG: u8 = op::BINARY_REG + op::Binary::And as u8;
        const AND_SMALL: u8 = op::BINARY_SMALL + op::Binary::And as u8;
        const AND_LITERAL: u8 = op::BINARY_LITERAL + op::Binary::And as u8;
        const OR_REG: u8 = op::BINARY_REG + op::Binary::Or as u8;
        const OR_SMALL: u8 = op::BINARY_SMALL + op::Binary::Or as u8;
        const OR_LITERAL: u8 = op::BINARY_LITERAL + op::Binary::Or as u8;
        const XOR_REG: u8 = op::BINARY_REG + op::Binary::Xor as u8;
        const XOR_SMALL: u8 = op::BINARY_SMALL + op::Binary::Xor as u8;
        const XOR_LITERAL: u8 = op::BINARY_LITERAL + op::Binary::Xor as u8;
        const SHL_REG: u8 = op::BINARY_REG + op::Binary::Shl as u8;
        const SHL_SMALL: u8 = op::BINARY_SMALL + op::Binary::Shl as u8;
        const SHL_LITERAL: u8 = op::BINARY_LITERAL + op::Binary::Shl as u8;
        const SHR_REG: u8 = op::BINARY_REG + op::Binary::Shr as u8;
        const SHR_SMALL: u8 = op::BINARY_SMALL + op::Binary::Shr as u8;
        const SHR_LITERAL: u8 = op::BINARY_LITERAL + op::Binary::Shr as u8;
        const EQ_REG: u8 = op::BINARY_REG + op::Binary::Eq as u8;
        const EQ_SMALL: u8 = op::BINARY_SMALL + op::Binary::Eq as u8;
        const EQ_LITERAL: u8 = op::BINARY_LITERAL + op::Binary::Eq as u8;
        const LT_REG: u8 = op::BINARY_REG + op::Binary::Lt as u8;
        const LT_SMALL: u8 = op::BINARY_SMALL + op::Binary::Lt as u8;
        const LT_LITERAL: u8 = op::BINARY_LITERAL + op::Binary::Lt as u8;
        let headroom = form.headroom();
        let words: &[u32] = form.image.words;
        let wrap = words.len() - 1;
        let mut machine = Machine {
            frame: &mut form.frame,
            mask: port.frame_slots() - 1,
        };
        let start = limit + headroom;
        let mut counter = start;
        let mut pc = entry_pc as usize;
        #[cfg(feature = "fast-test-hooks")]
        let mut steps = 0u64;

        // Check point: slice entry. Only a limit of 0 stops here, and only
        // while code remains: after a last sleep there is just the `HALT`.
        let at_end = pause_word.is_some_and(|word| is_last_sleep(words[usize::from(word) & wrap]));
        if counter <= headroom && !at_end {
            let word = usize::from(pause_word.unwrap_or(0));
            return (Stop::Budget { word }, entry_pc, 0);
        }

        let fault = |word, kind| Stop::Fault { word, kind };
        let stop = loop {
            #[cfg(feature = "fast-test-hooks")]
            {
                if form.step_bound.is_some_and(|bound| steps >= bound) {
                    break Stop::DidNotEnd;
                }
                steps += 1;
            }
            let mut at = pc & wrap;
            let word = words[at];
            pc = at + 1;
            let [code, a, b, c] = word.to_le_bytes();
            let code = (u32::from(code) & op::OP_MASK) as u8;
            macro_rules! literal {
                () => {{
                    let value = words[pc & wrap];
                    pc = (pc & wrap) + 1;
                    value
                }};
            }
            // Count `$n` instructions.
            macro_rules! count {
                ($n:expr) => {
                    counter = counter.wrapping_sub(u32::from($n))
                };
            }
            // Take a jump of `$offset` words; a backward one is a check point.
            macro_rules! jump {
                ($n:expr, $offset:expr) => {{
                    let offset = $offset as i8;
                    if offset < 0 && $n == 0 {
                        break fault(at, RuntimeErrorKind::BoardFault);
                    }
                    pc = pc.wrapping_add_signed(isize::from(offset)) & wrap;
                    if offset < 0 && counter <= headroom {
                        break Stop::Budget { word: at };
                    }
                }};
            }
            // The check point after a waiting call `$id`, BVM27's two tests.
            // A timed slice also sleeps and reads the clock here; a long
            // sleep pauses whether or not code remains.
            macro_rules! waited {
                ($id:expr, $code_remains:expr) => {{
                    let mut late = false;
                    if self.active.is_some() {
                        let executed = start.wrapping_sub(counter);
                        match self.after_timed_call($id, PLACEHOLDER_IP, $code_remains, executed) {
                            Ok(AfterCall::SleepOwed) => break Stop::Budget { word: at },
                            Ok(AfterCall::Returned { wall_passed }) => late = wall_passed,
                            Err(error) => break fault(at, error.kind),
                        }
                    }
                    if $code_remains && (counter <= headroom || late) {
                        break Stop::Budget { word: at };
                    }
                }};
            }
            macro_rules! call {
                ($result:expr) => {
                    match $result {
                        Ok(value) => value,
                        Err(kind) => break fault(at, kind),
                    }
                };
            }
            // Call the same operation as the generic loop, with a known
            // operator and right operand kind at each dispatch arm.
            macro_rules! binary {
                ($operation:ident, $right:expr) => {{
                    let right = $right;
                    machine.set(a, op::Binary::$operation.apply(machine.get(b), right));
                }};
            }
            // Execute a second ordinary image word when the next opcode
            // matches. The second fetch wraps exactly as at loop entry.
            // A miss changes neither the cursor nor the meter. This keeps
            // the original words and all legal jump destinations intact.
            macro_rules! adjacent {
                ($expected:expr, $x:ident, $y:ident, $z:ident, $body:block) => {{
                    let next = pc & wrap;
                    let [raw, $x, $y, $z] = words[next].to_le_bytes();
                    if raw & op::OP_MASK as u8 == $expected {
                        #[cfg(feature = "fast-test-hooks")]
                        {
                            if form.step_bound.is_some_and(|bound| steps >= bound) {
                                break Stop::DidNotEnd;
                            }
                            steps += 1;
                        }
                        pc = next + 1;
                        $body
                    }
                }};
            }
            // Use the ordinary sleep path for both entry points. The
            // fault and pause location must name the sleep, not the write.
            macro_rules! sleep {
                ($duration:expr, $charge:expr, $more:expr) => {{
                    count!($charge);
                    let duration = machine.get($duration) as u16;
                    if let Some(slice) = self.active.as_mut() {
                        slice.asked_sleep_ms = duration;
                    } else {
                        call!(self.hal.sleep_ms(duration).map_err(hal_error_kind));
                    }
                    waited!(CAP_TIME_SLEEP_MS, $more);
                }};
            }
            match code {
                op::TRAP => break fault(at, RuntimeErrorKind::BoardFault),
                op::COUNT => count!(a),
                op::MOV => machine.set(a, machine.get(b)),
                op::LOADK => {
                    machine.set(a, u32::from(u16::from_le_bytes([b, c])));
                    adjacent!(op::COUNT, n, _b, _c, {
                        count!(n);
                    });
                }
                op::LOADK32 => {
                    let value = literal!();
                    machine.set(a, value);
                }
                ADD_REG => binary!(Add, machine.get(c)),
                ADD_SMALL => binary!(Add, u32::from(c)),
                ADD_LITERAL => binary!(Add, literal!()),
                SUB_REG => binary!(Sub, machine.get(c)),
                SUB_SMALL => {
                    binary!(Sub, u32::from(c));
                    adjacent!(op::MOV, dst, src, _c, {
                        machine.set(dst, machine.get(src));
                        // The jump still reads the post-copy frame. Do not
                        // assume its condition aliases either arithmetic
                        // operand, even if the code is an unchecked image.
                        adjacent!(op::JNZ, condition, charge, offset, {
                            at = pc - 1;
                            count!(charge);
                            if machine.get(condition) != 0 {
                                jump!(charge, offset);
                            }
                        });
                    });
                }
                SUB_LITERAL => binary!(Sub, literal!()),
                MUL_REG => binary!(Mul, machine.get(c)),
                MUL_SMALL => binary!(Mul, u32::from(c)),
                MUL_LITERAL => binary!(Mul, literal!()),
                AND_REG => binary!(And, machine.get(c)),
                AND_SMALL => binary!(And, u32::from(c)),
                AND_LITERAL => binary!(And, literal!()),
                OR_REG => binary!(Or, machine.get(c)),
                OR_SMALL => binary!(Or, u32::from(c)),
                OR_LITERAL => binary!(Or, literal!()),
                XOR_REG => binary!(Xor, machine.get(c)),
                XOR_SMALL => binary!(Xor, u32::from(c)),
                XOR_LITERAL => binary!(Xor, literal!()),
                SHL_REG => binary!(Shl, machine.get(c)),
                SHL_SMALL => binary!(Shl, u32::from(c)),
                SHL_LITERAL => binary!(Shl, literal!()),
                SHR_REG => binary!(Shr, machine.get(c)),
                SHR_SMALL => binary!(Shr, u32::from(c)),
                SHR_LITERAL => binary!(Shr, literal!()),
                EQ_REG => binary!(Eq, machine.get(c)),
                EQ_SMALL => binary!(Eq, u32::from(c)),
                EQ_LITERAL => binary!(Eq, literal!()),
                LT_REG => binary!(Lt, machine.get(c)),
                LT_SMALL => binary!(Lt, u32::from(c)),
                LT_LITERAL => binary!(Lt, literal!()),
                op::NEZ => machine.set(a, u32::from(machine.get(b) != 0)),
                op::JMP => {
                    count!(b);
                    jump!(b, c);
                }
                op::JZ | op::JNZ => {
                    count!(b);
                    if (machine.get(a) != 0) == (code == op::JNZ) {
                        jump!(b, c);
                    }
                }
                op::GPIO_OPEN => {
                    count!(c);
                    let mode = machine.get(literal!() as u8);
                    let pin = machine.get(b) as u16;
                    let handle = call!(open_gpio(self, pin, mode));
                    machine.set(a, encode_handle(handle));
                }
                op::GPIO_WRITE => {
                    count!(c);
                    let handle = decode_handle(machine.get(a));
                    let level = if machine.get(b) != 0 {
                        Level::High
                    } else {
                        Level::Low
                    };
                    let token = call!(token(self, handle, HandleKind::Gpio));
                    call!(self.hal.gpio_write(token, level).map_err(hal_error_kind));
                    adjacent!(op::SLEEP, duration_slot, n, _depth, {
                        at = pc - 1;
                        sleep!(duration_slot, n, true);
                    });
                }
                op::GPIO_READ => {
                    count!(c);
                    let handle = decode_handle(machine.get(b));
                    let token = call!(token(self, handle, HandleKind::Gpio));
                    let level = call!(self.hal.gpio_read(token).map_err(hal_error_kind));
                    machine.set(a, u32::from(level == Level::High));
                }
                op::GPIO_CLOSE => {
                    count!(c);
                    let stack = literal!();
                    let handle = decode_handle(machine.get(a));
                    let token = call!(token(self, handle, HandleKind::Gpio));
                    call!(self.hal.gpio_close(token).map_err(hal_error_kind));
                    call!(self
                        .close_handle(handle, PLACEHOLDER_IP)
                        .map_err(|e| e.kind));
                    machine.tombstone(handle, u32::from(b), stack);
                }
                op::SLEEP | op::SLEEP_LAST => sleep!(a, b, code == op::SLEEP),
                op::NOW => {
                    count!(b);
                    let now = self.hal.now_ms();
                    machine.set(a, now);
                    // The program's own reading counts as one the runtime
                    // saw.
                    let count = self.counter.wrapping_add(start.wrapping_sub(counter));
                    if let Some(slice) = self.active.as_mut() {
                        slice.saw(now, count);
                    }
                }
                op::BRIDGE => {
                    count!(c);
                    let header = literal!();
                    let id = header as u16;
                    let arguments = (header >> 16) as usize;
                    // The capability test is made again, at run time.
                    let row = call_signature(id)
                        .filter(|_| H::FEATURES.runs_call(id))
                        // Sleeping and the clock have words of their own.
                        .filter(|_| !matches!(id, CAP_TIME_SLEEP_MS | CAP_TIME_NOW_MS))
                        .filter(|row| row.operands.len() == arguments && arguments <= 8);
                    let Some(row) = row else {
                        break fault(at, RuntimeErrorKind::BoardFault);
                    };
                    let mut words_of = [0u32; 8];
                    for slot in words_of.iter_mut().take(arguments) {
                        *slot = literal!();
                    }
                    let masks = if b & op::BRIDGE_CLOSES != 0 {
                        Some((literal!(), literal!()))
                    } else {
                        None
                    };
                    let closed = row
                        .operands
                        .iter()
                        .position(|&set| set == TypeSet::HANDLE)
                        .map(|i| decode_handle(machine.get((words_of[i] >> 8) as u8)));
                    call!(push_arguments(
                        self,
                        &machine,
                        module.const_pool,
                        &words_of[..arguments]
                    ));
                    call!(self.call(id, PLACEHOLDER_IP).map_err(|e| e.kind));
                    if b & op::BRIDGE_HAS_RESULT != 0 {
                        let result = call!(self.pop(PLACEHOLDER_IP).map_err(|e| e.kind));
                        let Some(value) = slot_of(result) else {
                            break fault(at, RuntimeErrorKind::BoardFault);
                        };
                        machine.set(a, value);
                    }
                    if let (Some((locals, stack)), Some(handle)) = (masks, closed) {
                        machine.tombstone(handle, locals, stack);
                    }
                    if b & op::BRIDGE_CHECK_POINT != 0 {
                        waited!(id, true);
                    }
                }
                op::HALT => {
                    count!(a);
                    break Stop::Halted {
                        word: at,
                        depth: b,
                        value: Value::Unit,
                    };
                }
                op::RETURN => {
                    count!(b);
                    let tag = literal!();
                    let Some(value) = value_of(tag, machine.get(a)) else {
                        break fault(at, RuntimeErrorKind::BoardFault);
                    };
                    break Stop::Halted {
                        word: at,
                        depth: c,
                        value,
                    };
                }
                _ => break fault(at, RuntimeErrorKind::BoardFault),
            }
        };
        (stop, (pc & wrap) as u32, start.wrapping_sub(counter))
    }
    // dispatch-form: end

    /// Apply the release table, rebuilding from the replay only what the
    /// image does not store.
    #[inline(always)]
    fn finish_fast(
        &mut self,
        form: &mut FastForm<'_>,
        cursor: &mut RunCursor,
        module: &Module<'_>,
        workspace: &mut Workspace,
        ran: Ran,
    ) -> Result<RunReport, RuntimeError> {
        let Ran {
            stop,
            next_pc,
            key,
            end,
        } = ran;
        let size = form.image.words.len();
        let replayed =
            |workspace: &mut Workspace, word| replay(module, key.port, size, word, workspace);
        // A replay that fails ends the run with a board fault. It is never
        // reported at offset 0, and no partial stack is written.
        let lost = lost(module);
        match stop {
            #[cfg(feature = "fast-test-hooks")]
            Stop::DidNotEnd => {
                form.did_not_end = true;
                Err(lost)
            }
            Stop::Fault { word, kind } => {
                let error = match replayed(workspace, word) {
                    Some(hit) => RuntimeError { ip: hit.ip, kind },
                    None => lost,
                };
                Err(release_after(self, error.ip).err().unwrap_or(error))
            }
            Stop::Budget { word } => {
                if !end.background {
                    if let Err(error) = self.release_all() {
                        let ip = replayed(workspace, word).map_or(lost.ip, |hit| hit.resume_ip);
                        return Err(cleanup_failed(ip, error));
                    }
                    return Ok(self.report(
                        RunStatus::BudgetExceeded,
                        cursor.instructions_executed,
                        Value::Unit,
                    ));
                }
                // Nothing is replayed or rebuilt at a pause: the check-point
                // word says the depth.
                let depth = op::pause_depth(form.image.words[word & (size - 1)]);
                self.pause_fast(form, cursor, next_pc, key, Some(word as u16));
                let mut report = self.report(
                    RunStatus::BudgetExceeded,
                    cursor.instructions_executed,
                    Value::Unit,
                );
                // No tagged stack is built at a pause; only its depth is
                // reported.
                report.stack_depth = depth;
                Ok(report)
            }
            Stop::Halted { word, depth, value } => {
                if !end.keep {
                    if let Err(error) = self.release_all() {
                        let ip = replayed(workspace, word).map_or(lost.ip, |hit| hit.resume_ip);
                        return Err(cleanup_failed(ip, error));
                    }
                } else {
                    // The word's own depth must be the replay's: a halt whose
                    // depth field is not what the source says keeps nothing.
                    let retained_depth =
                        if depth == 0 && workspace.proves_empty(module, key, size, word) {
                            // rebuild consumes only depth. For an empty stack
                            // it never reads the workspace picture or tags.
                            Some(0)
                        } else {
                            replayed(workspace, word).map(|hit| hit.depth)
                        };
                    let kept = retained_depth
                        .filter(|&d| d == depth)
                        .and_then(|d| self.rebuild(form, d, workspace));
                    if kept.is_none() {
                        return Err(release_after(self, lost.ip).err().unwrap_or(lost));
                    }
                }
                cursor.return_value = value;
                Ok(self.report(RunStatus::Halted, cursor.instructions_executed, value))
            }
        }
    }

    /// Write the tagged stack a kept halt leaves. All of it or none.
    #[inline(always)]
    fn rebuild(&mut self, form: &FastForm<'_>, depth: u8, workspace: &Workspace) -> Option<()> {
        // Both push_all_or_none loops are empty, and zero fits every stack.
        if depth == 0 {
            return Some(());
        }
        let depth = usize::from(depth);
        let entries = workspace.picture();
        if depth > S.min(entries.len()) {
            return None;
        }
        // A value is worked out each time it is asked for rather than kept
        // in an array: 32 tagged values hold a byte buffer each, which made
        // this the largest frame of a fast slice (1.4 KB of 1.5 KB on the
        // Uno R4).
        let value_at = |i: usize| -> Option<Value> {
            let slot = match entries[i] {
                Entry::Home => form.frame[(usize::from(Port::STACK_BASE) + i) % FRAME_SLOTS],
                Entry::Local(n) => form.frame[usize::from(n) % MAX_LOCALS],
                Entry::Small(k) => u32::from(k),
                Entry::Literal { value, .. } => value,
                Entry::Bytes { .. } => return None,
            };
            value_of(workspace.position_type(i), slot)
        };
        push_all_or_none(depth, value_at, |value| {
            self.push(value, PLACEHOLDER_IP).ok()
        })
    }
}

/// Push `value_at(0..depth)`. **All or none, as far as the values go**: every
/// one is asked for before the first is pushed, so a value that cannot be kept
/// pushes nothing. `value_at` must answer the same both times, which it does
/// when what it reads is borrowed for the whole call.
///
/// A push that itself fails (a full stack) is not covered: what was pushed
/// before it stays. The caller treats `None` of either kind as a lost run and
/// releases everything (`release_after`), and `release_all` empties the stack.
fn push_all_or_none(
    depth: usize,
    value_at: impl Fn(usize) -> Option<Value>,
    mut push: impl FnMut(Value) -> Option<()>,
) -> Option<()> {
    for i in 0..depth {
        value_at(i)?;
    }
    for i in 0..depth {
        push(value_at(i)?)?;
    }
    Some(())
}

/// What a run that cannot say where it was ends with: a board fault at
/// offset `code.len()`, which is no instruction's.
fn lost(module: &Module<'_>) -> RuntimeError {
    RuntimeError {
        ip: module.code.len(),
        kind: RuntimeErrorKind::BoardFault,
    }
}

/// Whether a pause at `word` leaves no code to run.
fn is_last_sleep(word: u32) -> bool {
    word.to_le_bytes()[0] & op::OP_MASK as u8 == op::SLEEP_LAST
}

/// Give an error raised outside the loop its source offset.
fn locate(
    form: &FastForm<'_>,
    module: &Module<'_>,
    workspace: &mut Workspace,
    key: ImageKey,
    pause_word: Option<u16>,
    error: RuntimeError,
) -> RuntimeError {
    if error.ip != PLACEHOLDER_IP && error.ip != NEXT_IP {
        return error;
    }
    let size = form.image.words.len();
    let hit =
        pause_word.and_then(|word| replay(module, key.port, size, usize::from(word), workspace));
    match hit {
        Some(hit) if error.ip == NEXT_IP => RuntimeError {
            ip: hit.resume_ip,
            ..error
        },
        Some(hit) => RuntimeError {
            ip: hit.ip,
            ..error
        },
        None => lost(module),
    }
}

/// `CleanupFailed` replaces a fault's own kind (BVM22).
fn cleanup_failed(ip: usize, _release: RuntimeError) -> RuntimeError {
    RuntimeError {
        ip,
        kind: RuntimeErrorKind::CleanupFailed,
    }
}

fn release_after<H: BoardHal, const S: usize, const N: usize>(
    runtime: &mut Runtime<H, S, N>,
    ip: usize,
) -> Result<(), RuntimeError> {
    runtime
        .release_all()
        .map_err(|error| cleanup_failed(ip, error))
}

fn token<H: BoardHal, const S: usize, const N: usize>(
    runtime: &Runtime<H, S, N>,
    handle: Handle,
    kind: HandleKind,
) -> Result<u32, RuntimeErrorKind> {
    runtime
        .handle_token(handle, kind, PLACEHOLDER_IP)
        .map_err(|e| e.kind)
}

/// `gpio.open`, in the interpreter's order: the mode, then the pin's
/// availability, then the HAL.
fn open_gpio<H: BoardHal, const S: usize, const N: usize>(
    runtime: &mut Runtime<H, S, N>,
    pin: u16,
    mode: u32,
) -> Result<Handle, RuntimeErrorKind> {
    if !gpio_mode_is_valid(mode) {
        return Err(RuntimeErrorKind::TypeMismatch);
    }
    // The staging push would first check capacity. The immediately
    // following pop restores stack_len and writes Unit to this same cell.
    // A U8 uses no byte side table. Pass its tag directly to the common
    // interpreter decoder and preserve the final slot state.
    if runtime.stack_len >= S {
        return Err(RuntimeErrorKind::StackOverflow);
    }
    runtime.stack[runtime.stack_len] = Slot::Unit;
    let mode = runtime
        .decode_gpio_mode_slot(Slot::U8(mode), PLACEHOLDER_IP)
        .map_err(|e| e.kind)?;
    let kind = handle_kind(Kind::Gpio);
    let slot = runtime
        .free_slot_for(kind, pin, PLACEHOLDER_IP)
        .map_err(|e| e.kind)?;
    let token = runtime.hal.gpio_open(pin, mode).map_err(hal_error_kind)?;
    Ok(runtime.alloc_handle(slot, kind, token, pin))
}

/// Write a bridged call's arguments onto the tagged stack, the last popped
/// first, tagged from the types the type pass proved.
fn push_arguments<H: BoardHal, const S: usize, const N: usize>(
    runtime: &mut Runtime<H, S, N>,
    machine: &Machine<'_>,
    pool: &[u8],
    arguments: &[u32],
) -> Result<(), RuntimeErrorKind> {
    for &argument in arguments.iter().rev() {
        let value = if argument as u8 == op::TAG_BYTES {
            let offset = usize::from((argument >> 8) as u16);
            let len = (argument >> 24) as usize;
            pool.get(offset..offset + len)
                .and_then(|bytes| ByteBuffer::from_slice(bytes).ok())
                .map(Value::Bytes)
        } else {
            value_of(argument & 0xFF, machine.get((argument >> 8) as u8))
        };
        let value = value.ok_or(RuntimeErrorKind::BoardFault)?;
        runtime.push(value, PLACEHOLDER_IP).map_err(|e| e.kind)?;
    }
    Ok(())
}

#[cfg(feature = "fast-test-hooks")]
impl<H: BoardHal, const S: usize, const N: usize> Runtime<H, S, N> {
    /// The operand stack's value at `index` from the bottom, for comparing
    /// what two interpreters left.
    pub fn kept_value(&self, index: usize) -> Option<Value> {
        let slot = *self.stack[..self.stack_len].get(index)?;
        let bytes = self.stack_bytes.get(index)?;
        Some(slot.join(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::{op, push_all_or_none, replay, FastForm, Port, Request, Value, Workspace};
    use board_vm_ir::{FeatureSet, Module};

    #[test]
    fn empty_retained_exit_requires_the_bound_source_image_and_word() {
        // PUSH_FALSE; JUMP_IF_TRUE_S8 back to the push; HALT.
        static CODE: [u8; 4] = [0x10, 0x32, 0xfd, 0x00];
        let source = Module {
            flags: 0,
            max_stack: 16,
            code: &CODE,
            const_pool: &[],
        };
        let request = Request {
            slot: 0,
            generation: 1,
            module: &source,
            capabilities: FeatureSet::blink_mvp(),
            port: Port::for_max_stack(16, 32),
        };
        let mut words = [0; 64];
        let mut workspace = Workspace::new();
        let mut form = FastForm::new(&mut words);
        let info = form
            .translate_static(request, source, &mut workspace)
            .unwrap();
        let image = form.image();
        let size = image.words().len();
        let word = image.words()[..usize::from(info.words)]
            .iter()
            .position(|encoded| encoded & op::OP_MASK == u32::from(op::HALT))
            .unwrap();
        let key = image.key().unwrap();
        assert_eq!(
            replay(&source, key.port, size, word, &mut Workspace::new())
                .unwrap()
                .depth,
            0
        );
        assert!(workspace.proves_empty(&source, key, size, word));

        let mut stale = key;
        stale.epoch = super::super::next_counter(key.epoch);
        assert!(!workspace.proves_empty(&source, stale, size, word));
        assert!(!workspace.proves_empty(&source, key, size / 2, word));
        assert!(!workspace.proves_empty(&source, key, size, word + 1));
        let copy = CODE;
        let same_bytes = Module {
            code: &copy,
            ..source
        };
        assert_eq!(same_bytes, source);
        assert!(!workspace.proves_empty(&same_bytes, key, size, word));

        form.translate(request, &mut workspace).unwrap();
        assert!(!workspace.proves_empty(&source, key, size, word));
        assert!(!workspace.proves_empty(&source, form.image().key().unwrap(), size, word));
    }

    /// A kept stack is written whole or not at all, wherever the value that
    /// cannot be kept is: here the last of the deepest stack, after 31 that
    /// could have been pushed.
    #[test]
    fn a_bad_entry_at_the_last_index_pushes_nothing() {
        const DEPTH: usize = 32;
        let mut pushed = 0;
        let outcome = push_all_or_none(
            DEPTH,
            |i| (i + 1 < DEPTH).then_some(Value::U8(i as u8)),
            |_| {
                pushed += 1;
                Some(())
            },
        );
        assert_eq!((outcome, pushed), (None, 0));
    }

    #[test]
    fn good_entries_are_pushed_in_order() {
        let mut pushed = [0u8; 4];
        let mut next = 0;
        let outcome = push_all_or_none(
            4,
            |i| Some(Value::U8(10 + i as u8)),
            |value| {
                if let Value::U8(v) = value {
                    pushed[next] = v;
                    next += 1;
                }
                Some(())
            },
        );
        assert_eq!((outcome, pushed, next), (Some(()), [10, 11, 12, 13], 4));
    }
}
