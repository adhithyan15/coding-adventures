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
    CapabilitySet, Module, FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES, MAX_LOCALS,
};

use super::op;
use super::translate::{replay, Entry, Hit, Workspace};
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
        self.image.translate(request, workspace)
    }

    /// A commit to program slot `slot`.
    pub fn committed(&mut self, slot: u8) {
        self.image.committed(slot);
    }

    /// The board's capability set is now `capabilities`.
    pub fn capabilities_are(&mut self, capabilities: CapabilitySet) {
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
    fn tombstone(&mut self, handle: Handle, locals: u32, stack: u32) {
        let closed = encode_handle(handle);
        let tombstone = u32::from(handle.index);
        let named = (0..MAX_LOCALS)
            .filter(|n| locals & (1 << n) != 0)
            .map(|n| n as u8)
            .chain(
                (0..32u8)
                    .filter(|i| stack & (1 << i) != 0)
                    .map(|i| Port::STACK_BASE + i),
            );
        for slot in named {
            if self.get(slot) == closed {
                self.set(slot, tombstone);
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
    /// A port's `limits.instructions` above `u32::MAX - H` leaves the run to
    /// the stack interpreter.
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
            && paused.key.capabilities == self.hal.capabilities()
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
            || key.capabilities != self.hal.capabilities()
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

    /// One slice and what follows it.
    #[allow(clippy::too_many_arguments)]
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
            let at = pc & wrap;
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
            match code {
                op::TRAP => break fault(at, RuntimeErrorKind::BoardFault),
                op::COUNT => count!(a),
                op::MOV => machine.set(a, machine.get(b)),
                op::LOADK => machine.set(a, u32::from(u16::from_le_bytes([b, c]))),
                op::LOADK32 => {
                    let value = literal!();
                    machine.set(a, value);
                }
                _ if (op::BINARY_REG..op::NEZ).contains(&code) => {
                    let form = (code - op::BINARY_REG) / 10;
                    let binary = op::Binary::ALL[usize::from((code - op::BINARY_REG) % 10)];
                    let right = match form {
                        0 => machine.get(c),
                        1 => u32::from(c),
                        _ => literal!(),
                    };
                    machine.set(a, binary.apply(machine.get(b), right));
                }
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
                op::SLEEP | op::SLEEP_LAST => {
                    count!(b);
                    let duration = machine.get(a) as u16;
                    // A timed slice sleeps in `after_timed_call`.
                    if let Some(slice) = self.active.as_mut() {
                        slice.asked_sleep_ms = duration;
                    } else {
                        call!(self.hal.sleep_ms(duration).map_err(hal_error_kind));
                    }
                    waited!(CAP_TIME_SLEEP_MS, code == op::SLEEP);
                }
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
                        .filter(|_| self.hal.capabilities().supports(id))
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
                    let hit = replayed(workspace, word).filter(|hit| hit.depth == depth);
                    let kept = hit.and_then(|hit| self.rebuild(form, &hit, workspace));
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
    fn rebuild(&mut self, form: &FastForm<'_>, hit: &Hit, workspace: &Workspace) -> Option<()> {
        let depth = usize::from(hit.depth);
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
    // The interpreter's own reading of the four mode numbers.
    runtime
        .push_slot(Slot::U8(mode), PLACEHOLDER_IP)
        .map_err(|e| e.kind)?;
    let mode = runtime.pop_gpio_mode(PLACEHOLDER_IP).map_err(|e| e.kind)?;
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
    use super::{push_all_or_none, Value};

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
