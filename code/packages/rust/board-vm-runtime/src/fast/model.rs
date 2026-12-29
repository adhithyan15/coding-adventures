//! # A host model of the fast loop
//!
//! This is the loop of BVM25's design, written to be **checked**, not to be
//! fast: it runs a checked image on a real [`Runtime`], so the handle table,
//! the release rules, the HAL and the bridged capability arms are the very
//! ones the stack interpreter uses, and the two can be compared effect for
//! effect. The runtime's run path does not call it; the on-board loop is
//! work item 5.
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
//! ## The counter
//!
//! `counter` starts at `limit + H`, `H = 255 * len`, and the slice is spent
//! when `counter <= H`. Between two check points each word runs at most once,
//! so at most `H` is subtracted and the counter cannot wrap. All arithmetic
//! on values the image supplies is total: nothing here can panic, whatever
//! the words are.
//!
//! ## Not modelled
//!
//! Owed sleeps (BVM27 W5) do not exist in the stack interpreter yet, so they
//! do not exist here either.

use board_vm_ir::{
    signature::{call_signature, gpio_mode_is_valid, HandleKind as Kind, TypeSet},
    Module, FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES, MAX_LOCALS,
};

use super::op;
use super::translate::{replay, Entry, Hit, Workspace};
use super::{ImageInfo, ImageKey, ImageSlot, NoImage, Port, Request, FRAME_SLOTS};
use crate::{
    hal_error_kind, BoardHal, ByteBuffer, Handle, HandleKind, Level, RunEnd, RunReport, RunStatus,
    Runtime, RuntimeError, RuntimeErrorKind, Slot, Value,
};

/// The offset a bridged arm is given. It never leaves this module: a fault's
/// offset is replaced by the replayed one.
const PLACEHOLDER_IP: usize = usize::MAX;

/// One slice's limits.
pub struct Slice<'c> {
    /// Instructions the slice may count.
    pub limit: u32,
    /// A clock and the slice's wall-time limit in its ticks, tested after a
    /// waiting call. `None` is an unlimited slice.
    pub wall: Option<(&'c mut dyn FnMut() -> u32, u32)>,
}

impl Slice<'_> {
    pub fn instructions(limit: u32) -> Self {
        Self { limit, wall: None }
    }
}

/// Why this run is not the fast form's. The caller runs the stack
/// interpreter, except after `CursorInvalidated`, where the run is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NoImage,
    /// The image was made for another capability set or stack size.
    StaleImage,
    /// The run would keep its stack, and the image is not keepable.
    NotKeepable,
    /// The slice limit leaves no headroom in the counter.
    SliceLimitTooLarge,
    /// The operand stack is not the validated entry state.
    EntryStack,
    /// A paused run whose cursor is gone or does not match the image. The
    /// run has been ended and released.
    CursorInvalidated,
    /// Only with a test's step bound: the image did not end within it.
    DidNotEnd,
}

/// A paused fast run: its frame stays where it is, and this says where to go
/// on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FastCursor {
    pub pc: u32,
    pub instructions_executed: u32,
    pub key: ImageKey,
    /// The check-point word that paused the run; `None` if nothing has run.
    pub pause_word: Option<u16>,
}

/// What a slice left behind for [`FastBoard::finish`].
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

/// The board's side of the fast form: the cache, the frame, and the one
/// paused cursor.
pub struct FastBoard<'a> {
    image: ImageSlot<'a>,
    frame: [u32; FRAME_SLOTS],
    paused: Option<FastCursor>,
    /// Instructions counted in the current run, over all its slices.
    executed: u32,
    /// A bound on operations per slice, for images that need not end (the
    /// random-image tests). A board has none.
    #[cfg(feature = "fast-test-hooks")]
    pub step_bound: Option<u64>,
}

type Outcome = Result<Result<RunReport, RuntimeError>, Refusal>;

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

impl<'a> FastBoard<'a> {
    pub fn new(words: &'a mut [u32]) -> Self {
        Self {
            image: ImageSlot::new(words),
            frame: [0; FRAME_SLOTS],
            paused: None,
            executed: 0,
            #[cfg(feature = "fast-test-hooks")]
            step_bound: None,
        }
    }

    pub fn image(&self) -> &ImageSlot<'a> {
        &self.image
    }

    pub fn paused(&self) -> Option<FastCursor> {
        self.paused
    }

    /// Write the cache. Every write of it ends every paused run.
    pub fn translate(
        &mut self,
        request: Request<'_>,
        workspace: &mut Workspace,
    ) -> Result<ImageInfo, NoImage> {
        self.paused = None;
        self.image.translate(request, workspace)
    }

    /// A commit to program slot `slot`.
    pub fn committed(&mut self, slot: u8) {
        self.image.committed(slot);
        self.invalidate();
    }

    /// The board's capability set is now `capabilities`.
    pub fn capabilities_are(&mut self, capabilities: board_vm_ir::CapabilitySet) {
        self.image.capabilities_are(capabilities);
        self.invalidate();
    }

    /// Put words in the cache **without the image check** and name them an
    /// image. Only for the containment tests, which ask what a corrupted
    /// cache can do. Authority is not bounded for such an image.
    #[cfg(feature = "fast-test-hooks")]
    pub fn load_unchecked(&mut self, words: &[u32], key: ImageKey, info: ImageInfo) {
        self.paused = None;
        for (slot, word) in self.image.words.iter_mut().zip(words) {
            *slot = *word;
        }
        self.image.info = info;
        self.image.key = Some(key);
    }

    /// Put back a cursor, as a board's run record would hold it. `resume`
    /// still compares its key with the image's, field for field.
    ///
    /// A cursor's `pc` is **trusted state**: `resume` compares the key, not
    /// the program counter. On a board the cursor is the board's own and no
    /// host command supplies one (BVM25, precondition 3).
    #[cfg(feature = "fast-test-hooks")]
    pub fn restore_cursor(&mut self, cursor: FastCursor) {
        self.paused = Some(cursor);
    }

    /// Any run starting, any release and `RESET_VM` clear the saved cursor.
    ///
    /// The model clears it itself for its own runs and for writes of the
    /// cache. It cannot see what else happens to the [`Runtime`]: **a run in
    /// the stack interpreter, and `release_all`, must call this** (wiring for
    /// BVM25 work item 5). A missed call does not reach hardware through a
    /// stale handle, which the handle test refuses, but it would resume a run
    /// that is over.
    pub fn invalidate(&mut self) {
        self.paused = None;
    }

    /// Start a run of `module`, whose translation the cache holds.
    pub fn run<H: BoardHal, const S: usize, const N: usize>(
        &mut self,
        runtime: &mut Runtime<H, S, N>,
        module: &Module<'_>,
        workspace: &mut Workspace,
        slice: Slice<'_>,
        end: RunEnd,
    ) -> Outcome {
        self.invalidate();
        self.executed = 0;
        self.enter(runtime, module, workspace, slice, end, None)
    }

    /// Go on with a paused run.
    pub fn resume<H: BoardHal, const S: usize, const N: usize>(
        &mut self,
        runtime: &mut Runtime<H, S, N>,
        module: &Module<'_>,
        workspace: &mut Workspace,
        slice: Slice<'_>,
        end: RunEnd,
    ) -> Outcome {
        let matching = self
            .paused
            .filter(|cursor| Some(cursor.key) == self.image.key());
        let Some(cursor) = matching else {
            self.paused = None;
            let _ = runtime.release_all();
            return Err(Refusal::CursorInvalidated);
        };
        if cursor.pause_word.is_none() {
            // Nothing has run: this is still the start of the run.
            return self.enter(runtime, module, workspace, slice, end, None);
        }
        self.enter(runtime, module, workspace, slice, end, Some(cursor))
    }

    fn headroom(&self) -> u32 {
        255 * self.image.words.len() as u32
    }

    fn enter<H: BoardHal, const S: usize, const N: usize>(
        &mut self,
        runtime: &mut Runtime<H, S, N>,
        module: &Module<'_>,
        workspace: &mut Workspace,
        slice: Slice<'_>,
        end: RunEnd,
        cursor: Option<FastCursor>,
    ) -> Outcome {
        let key = self.image.key().ok_or(Refusal::NoImage)?;
        let info = self.image.info().ok_or(Refusal::NoImage)?;
        // The port comes from the key, so that the loop and the replay use
        // the one the image was translated for; it must also be this
        // runtime's.
        let port = key.port;
        if key.capabilities != runtime.hal.capabilities()
            || usize::from(port.max_stack) != S
            || port.pin_count != H::PIN_COUNT
        {
            return Err(Refusal::StaleImage);
        }
        if slice.limit > u32::MAX - self.headroom() {
            return Err(Refusal::SliceLimitTooLarge);
        }
        let flagged = module.flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0;
        let keep = end.keep || flagged;
        if keep && !info.keepable {
            return Err(Refusal::NotKeepable);
        }
        let end = RunEnd { keep, ..end };
        if let Err(error) = runtime.ensure_cleanup_complete() {
            return Ok(Err(error));
        }

        let pc = match cursor {
            Some(cursor) => cursor.pc,
            None => {
                let entry = match (flagged, &runtime.stack[..runtime.stack_len]) {
                    (false, []) => None,
                    (true, [Slot::Handle(handle)]) => Some(*handle),
                    _ => return Err(Refusal::EntryStack),
                };
                runtime.clear_locals();
                if slice.limit == 0 {
                    // A slice of nothing executes nothing and takes nothing.
                    return self.stopped_before_start(runtime, key, end);
                }
                self.frame = [0; FRAME_SLOTS];
                if let Some(handle) = entry {
                    self.frame[usize::from(Port::STACK_BASE)] = encode_handle(handle);
                    runtime.stack = [Slot::Unit; S];
                    runtime.stack_len = 0;
                }
                0
            }
        };

        self.paused = None;
        let (stop, next_pc, counted) = self.execute(runtime, module, port, slice, pc, cursor);
        self.executed = self.executed.saturating_add(counted);
        let ran = Ran {
            stop,
            next_pc,
            key,
            end,
        };
        self.finish(runtime, module, workspace, ran)
    }

    fn stopped_before_start<H: BoardHal, const S: usize, const N: usize>(
        &mut self,
        runtime: &mut Runtime<H, S, N>,
        key: ImageKey,
        end: RunEnd,
    ) -> Outcome {
        if end.background {
            self.paused = Some(FastCursor {
                pc: 0,
                instructions_executed: 0,
                key,
                pause_word: None,
            });
        } else if let Err(error) = runtime.release_all() {
            return Ok(Err(cleanup_failed(0, error)));
        }
        Ok(Ok(runtime.report(
            RunStatus::BudgetExceeded,
            0,
            Value::Unit,
        )))
    }

    /// The loop. Returns how it stopped, where to go on, and the instructions
    /// this slice counted.
    fn execute<H: BoardHal, const S: usize, const N: usize>(
        &mut self,
        runtime: &mut Runtime<H, S, N>,
        module: &Module<'_>,
        port: Port,
        mut slice: Slice<'_>,
        entry_pc: u32,
        cursor: Option<FastCursor>,
    ) -> (Stop, u32, u32) {
        let headroom = self.headroom();
        let words: &[u32] = self.image.words;
        let wrap = words.len() - 1;
        let mut machine = Machine {
            frame: &mut self.frame,
            mask: port.frame_slots() - 1,
        };
        let start = slice.limit + headroom;
        let mut counter = start;
        let mut pc = entry_pc as usize;
        let began = slice.wall.as_mut().map_or(0, |(clock, _)| clock());
        #[cfg(feature = "fast-test-hooks")]
        let mut steps = 0u64;

        // Check point: slice entry. Only a limit of 0 stops here.
        if counter <= headroom {
            let word = cursor.and_then(|c| c.pause_word).unwrap_or(0);
            let word = usize::from(word);
            return (Stop::Budget { word }, entry_pc, 0);
        }

        let fault = |word, kind| Stop::Fault { word, kind };
        let stop = loop {
            #[cfg(feature = "fast-test-hooks")]
            {
                if self.step_bound.is_some_and(|bound| steps >= bound) {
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
            // The check point after a waiting call.
            macro_rules! waited {
                () => {{
                    let late = slice
                        .wall
                        .as_mut()
                        .is_some_and(|(clock, limit)| clock().wrapping_sub(began) >= *limit);
                    if counter <= headroom || late {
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
                    let handle = call!(open_gpio(runtime, pin, mode));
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
                    let token = call!(token(runtime, handle, HandleKind::Gpio));
                    call!(runtime.hal.gpio_write(token, level).map_err(hal_error_kind));
                }
                op::GPIO_READ => {
                    count!(c);
                    let handle = decode_handle(machine.get(b));
                    let token = call!(token(runtime, handle, HandleKind::Gpio));
                    let level = call!(runtime.hal.gpio_read(token).map_err(hal_error_kind));
                    machine.set(a, u32::from(level == Level::High));
                }
                op::GPIO_CLOSE => {
                    count!(c);
                    let stack = literal!();
                    let handle = decode_handle(machine.get(a));
                    let token = call!(token(runtime, handle, HandleKind::Gpio));
                    call!(runtime.hal.gpio_close(token).map_err(hal_error_kind));
                    call!(runtime
                        .close_handle(handle, PLACEHOLDER_IP)
                        .map_err(|e| e.kind));
                    machine.tombstone(handle, u32::from(b), stack);
                }
                op::SLEEP | op::SLEEP_LAST => {
                    count!(b);
                    let duration = machine.get(a) as u16;
                    call!(runtime.hal.sleep_ms(duration).map_err(hal_error_kind));
                    if code == op::SLEEP {
                        waited!();
                    }
                }
                op::NOW => {
                    count!(b);
                    let now = runtime.hal.now_ms();
                    machine.set(a, now);
                }
                op::BRIDGE => {
                    count!(c);
                    let header = literal!();
                    let id = header as u16;
                    let arguments = (header >> 16) as usize;
                    // The capability test is made again, at run time.
                    let row = call_signature(id)
                        .filter(|_| runtime.hal.capabilities().supports(id))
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
                        runtime,
                        &machine,
                        module.const_pool,
                        &words_of[..arguments]
                    ));
                    call!(runtime.call(id, PLACEHOLDER_IP).map_err(|e| e.kind));
                    if b & op::BRIDGE_HAS_RESULT != 0 {
                        let result = call!(runtime.pop(PLACEHOLDER_IP).map_err(|e| e.kind));
                        let Some(value) = slot_of(result) else {
                            break fault(at, RuntimeErrorKind::BoardFault);
                        };
                        machine.set(a, value);
                    }
                    if let (Some((locals, stack)), Some(handle)) = (masks, closed) {
                        machine.tombstone(handle, locals, stack);
                    }
                    if b & op::BRIDGE_CHECK_POINT != 0 {
                        waited!();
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

    /// Apply the release table, rebuilding from the replay only what the
    /// image does not store.
    fn finish<H: BoardHal, const S: usize, const N: usize>(
        &mut self,
        runtime: &mut Runtime<H, S, N>,
        module: &Module<'_>,
        workspace: &mut Workspace,
        ran: Ran,
    ) -> Outcome {
        let Ran {
            stop,
            next_pc,
            key,
            end,
        } = ran;
        let size = self.image.words.len();
        let replayed =
            |workspace: &mut Workspace, word| replay(module, key.port, size, word, workspace);
        // A replay that fails ends the run with a board fault. It is never
        // reported at offset 0, and no partial stack is written.
        let lost = RuntimeError {
            ip: module.code.len(),
            kind: RuntimeErrorKind::BoardFault,
        };
        match stop {
            #[cfg(feature = "fast-test-hooks")]
            Stop::DidNotEnd => Err(Refusal::DidNotEnd),
            Stop::Fault { word, kind } => {
                let error = match replayed(workspace, word) {
                    Some(hit) => RuntimeError { ip: hit.ip, kind },
                    None => lost,
                };
                Ok(Err(release_after(runtime, error.ip).err().unwrap_or(error)))
            }
            Stop::Budget { word } => {
                if !end.background {
                    if let Err(error) = runtime.release_all() {
                        let ip = replayed(workspace, word).map_or(lost.ip, |hit| hit.resume_ip);
                        return Ok(Err(cleanup_failed(ip, error)));
                    }
                    return Ok(Ok(runtime.report(
                        RunStatus::BudgetExceeded,
                        self.executed,
                        Value::Unit,
                    )));
                }
                // Nothing is replayed or rebuilt at a pause: the check-point
                // word says the depth.
                let depth = op::pause_depth(self.image.words[word & (size - 1)]);
                self.paused = Some(FastCursor {
                    pc: next_pc,
                    instructions_executed: self.executed,
                    key,
                    pause_word: Some(word as u16),
                });
                let mut report =
                    runtime.report(RunStatus::BudgetExceeded, self.executed, Value::Unit);
                // No tagged stack is built at a pause; only its depth is
                // reported.
                report.stack_depth = depth;
                Ok(Ok(report))
            }
            Stop::Halted { word, depth, value } => {
                if !end.keep {
                    if let Err(error) = runtime.release_all() {
                        let ip = replayed(workspace, word).map_or(lost.ip, |hit| hit.resume_ip);
                        return Ok(Err(cleanup_failed(ip, error)));
                    }
                } else {
                    // The word's own depth must be the replay's: a halt whose
                    // depth field is not what the source says keeps nothing.
                    let hit = replayed(workspace, word).filter(|hit| hit.depth == depth);
                    let kept = hit.and_then(|hit| self.rebuild(runtime, &hit, workspace));
                    if kept.is_none() {
                        return Ok(Err(release_after(runtime, lost.ip).err().unwrap_or(lost)));
                    }
                }
                Ok(Ok(runtime.report(RunStatus::Halted, self.executed, value)))
            }
        }
    }

    /// Write the tagged stack a kept halt leaves. All of it or none.
    fn rebuild<H: BoardHal, const S: usize, const N: usize>(
        &mut self,
        runtime: &mut Runtime<H, S, N>,
        hit: &Hit,
        workspace: &Workspace,
    ) -> Option<()> {
        let depth = usize::from(hit.depth);
        let entries = workspace.picture();
        if depth > S.min(entries.len()) {
            return None;
        }
        let mut values = [Value::Unit; 32];
        for (i, value) in values.iter_mut().enumerate().take(depth) {
            let slot = match entries[i] {
                Entry::Home => self.frame[(usize::from(Port::STACK_BASE) + i) % FRAME_SLOTS],
                Entry::Local(n) => self.frame[usize::from(n) % MAX_LOCALS],
                Entry::Small(k) => u32::from(k),
                Entry::Literal { value, .. } => value,
                Entry::Bytes { .. } => return None,
            };
            *value = value_of(workspace.position_type(i), slot)?;
        }
        for &value in &values[..depth] {
            runtime.push(value, PLACEHOLDER_IP).ok()?;
        }
        Some(())
    }
}

impl<H: BoardHal, const S: usize, const N: usize> Runtime<H, S, N> {
    /// The operand stack's value at `index` from the bottom, for comparing
    /// what two interpreters left.
    pub fn kept_value(&self, index: usize) -> Option<Value> {
        let slot = *self.stack[..self.stack_len].get(index)?;
        let bytes = self.stack_bytes.get(index)?;
        Some(slot.join(bytes))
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
