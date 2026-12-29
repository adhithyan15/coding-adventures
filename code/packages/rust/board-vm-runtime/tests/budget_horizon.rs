//! # The instruction budget, checked only where a program can go backwards
//!
//! The runtime does not compare its budget before every instruction. It
//! counts every instruction (one add) and checks the budget at three kinds
//! of *check point*: slice entry, immediately after a taken jump with a
//! negative offset, and when a capability call that may have waited returns
//! (BVM03, "Instruction Budget"). That is cheaper, and it is only acceptable
//! if three promises still hold. This file tests them.
//!
//! The third check point is not needed for any of the three: it only ever
//! stops a slice sooner. It bounds time, not instructions (a slice makes at
//! most one waiting call once its budget is reached), and the oracles here
//! include it because they predict exactly where a slice stops.
//!
//! 1. **The bound.** With `L` the code length in bytes and `b` the slice
//!    budget, a slice executes `0` instructions when `b = 0` and at most
//!    `b - 1 + L` otherwise. A slice that reports `BudgetExceeded` executed
//!    at least `b`.
//! 2. **Termination.** A program that loops for ever always ends in
//!    `BudgetExceeded`.
//! 3. **Exactness.** The reported instruction count is the exact number of
//!    instructions decoded and executed, and a slice stops at a point that
//!    depends only on the program, its inputs and the budget.
//!
//! ## How
//!
//! | Test | Programs | Oracle |
//! |------|----------|--------|
//! | `the_runtime_stops_where_a_reference_interpreter_stops` | seeded random, with loops, branches and errors | [`Reference`], a plain interpreter that counts one per instruction |
//! | `counted_loops_stop_at_the_first_check_point_that_reaches_the_budget` | loops that end by themselves | arithmetic on the loop's layout |
//! | `a_program_that_loops_for_ever_always_ends_in_budget_exceeded` | loops that never end | arithmetic on the loop's layout |
//! | `random_bytes_never_panic_and_never_pass_the_bound` | uniformly random bytes | the bound itself |
//! | `the_bound_is_reached_exactly` | two hand-made worst cases | the bound itself |
//!
//! The random tests are seeded and repeat exactly; a failure names its seed
//! and case. They are pseudo-random tests, not coverage-guided fuzzing.
//!
//! ## Negative control
//!
//! The oracles were run against a runtime with the backward-jump check point
//! removed (`jump` in `src/lib.rs` made to return `Ok(false)`), which leaves
//! only the check at slice entry:
//!
//! * `counted_loops_...` and `a_program_that_loops_for_ever_...` fail at
//!   their first case, on the expected stop: the slice runs past the lap
//!   end where it should have stopped and on to the next sleep (the loops'
//!   laps sleep, and the sleep's check point is still there), "left:
//!   (Budget, 9), right: (Budget, 7)".
//! * `the_runtime_stops_where_...` fails at its first case, on the bound:
//!   "budget 16, code length 24, executed 41: past the bound".
//! * `a_budget_stop_inside_a_loop_...` fails on the board's watchdog:
//!   [`CountingHal`] panics once a run has made more calls than any correct
//!   run could, "watchdog: 101 board calls, more than any budgeted run can
//!   make". Its loop only writes a pin, which is not a check point.
//! * `the_largest_budget_...` fails on its expected stop.
//! * `the_bound_is_reached_exactly` and `random_bytes_...` contain loops
//!   that make no board call, which the board's watchdog cannot see: on the
//!   broken runtime they spin. They run under [`must_finish`], a second
//!   watchdog that fails the test when its body is still running after
//!   [`PATIENCE`], "watchdog: still running after 120s". (Before that
//!   watchdog existed, `the_bound_is_reached_exactly` hung the whole test
//!   run.)
//!
//! So all seven tests fail on the broken runtime and none hangs. A test that
//! hangs reports nothing, which is why every test here whose programs can
//! loop has one of the two watchdogs.
//!
//! A second control removes the other check point instead (the one after a
//! waiting call, `call_is_check_point` made to return `false`). The three
//! tests whose programs sleep fail on their expected stop
//! (`counted_loops_...`, `a_program_that_loops_for_ever_...` and
//! `the_runtime_stops_where_...`); the other four pass, as they must: the
//! bound and termination do not depend on that check point.

use board_vm_ir::{
    decode_next, encode_op, CapabilitySet, Op, CAP_GPIO_OPEN, CAP_TIME_NOW_MS, CAP_TIME_SLEEP_MS,
    MAX_LOCALS,
};
use board_vm_runtime::{
    BoardHal, GpioMode, HalError, Level, RunCursor, RunEnd, RunStatus, Runtime, RuntimeErrorKind,
};

const STACK: usize = 6;

/// A board on which every operation succeeds and which counts its calls.
///
/// The count is this file's watchdog. An interpreter that failed to enforce
/// its budget would run a looping program for ever, and a test that never
/// returns reports nothing. Programs that are expected to loop make one call
/// per lap, and the board panics after `call_limit` calls, so a runaway
/// program fails its test instead of hanging it.
struct CountingHal {
    calls: u32,
    call_limit: u32,
}

impl CountingHal {
    fn new(call_limit: u32) -> Self {
        Self {
            calls: 0,
            call_limit,
        }
    }

    fn count(&mut self) {
        self.calls += 1;
        assert!(
            self.calls <= self.call_limit,
            "watchdog: {} board calls, more than any budgeted run can make; \
             the instruction budget is not being enforced",
            self.calls
        );
    }
}

impl BoardHal for CountingHal {
    // BVM22 release operations. This fake drives no real pins, so there is
    // nothing to return to a safe state.
    const PIN_COUNT: u16 = 256;
    fn pwm_release(&mut self, _pin: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn dac_release(&mut self, _pin: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn led_matrix_release(&mut self) -> Result<(), HalError> {
        Ok(())
    }
    fn i2c_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn spi_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn uart_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn can_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn fault_stop(&mut self) -> bool {
        true
    }

    /// No buses: nothing for a bus to hold.
    fn bus_lines(&self, _kind: board_vm_runtime::BusKind, _bus: u16) -> board_vm_runtime::BusLines {
        board_vm_runtime::BusLines::NONE
    }

    fn capabilities(&self) -> CapabilitySet {
        CapabilitySet::blink_mvp()
    }
    fn gpio_open(&mut self, pin: u16, _mode: GpioMode) -> Result<u32, HalError> {
        self.count();
        Ok(u32::from(pin))
    }
    fn gpio_write(&mut self, _token: u32, _level: Level) -> Result<(), HalError> {
        self.count();
        Ok(())
    }
    fn gpio_read(&mut self, _token: u32) -> Result<Level, HalError> {
        self.count();
        Ok(Level::High)
    }
    fn gpio_close(&mut self, _token: u32) -> Result<(), HalError> {
        self.count();
        Ok(())
    }
    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        self.count();
        Ok(())
    }
    fn now_ms(&self) -> u32 {
        7
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
    }
}

/// The second watchdog, for loops that make no board call.
///
/// [`CountingHal`] can only stop a runaway program that calls the board. A
/// lap of nothing but `NOP`s and a jump is invisible to it, and some tests
/// need exactly such laps (the tightest case of the bound has only one-byte
/// instructions). Nothing outside the runtime can count those instructions,
/// so the only independent limit left is time: the body runs on its own
/// thread, and if it has not finished in [`PATIENCE`] the test fails. The
/// limit is hundreds of times what the body takes, so a slow machine does not
/// trip it. A panic in the body is passed on unchanged.
///
/// The runaway thread is not stopped (a thread cannot be); it ends with the
/// test process, which exits once every test has reported.
fn must_finish(body: fn()) {
    let (done, finished) = std::sync::mpsc::channel::<()>();
    let worker = std::thread::spawn(move || {
        body();
        let _ = done.send(());
    });
    match finished.recv_timeout(PATIENCE) {
        Ok(()) => worker.join().expect("the body already finished"),
        // The sender was dropped without sending: the body panicked.
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            if let Err(panic) = worker.join() {
                std::panic::resume_unwind(panic);
            }
        }
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => panic!(
            "watchdog: still running after {PATIENCE:?}; \
             the instruction budget is not being enforced"
        ),
    }
}

/// How long [`must_finish`] waits. The slowest body takes well under a
/// second in a release build and a few seconds unoptimised.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(120);

type Vm = Runtime<CountingHal, STACK, 2>;

/// A fresh VM on a board that tolerates `call_limit` calls.
fn vm(call_limit: u32) -> Vm {
    Runtime::new(CountingHal::new(call_limit))
}

fn assemble(ops: &[Op]) -> Vec<u8> {
    let mut code = Vec::new();
    for &op in ops {
        let mut buffer = [0u8; 8];
        let len = encode_op(op, &mut buffer).expect("opcode fits");
        code.extend_from_slice(&buffer[..len]);
    }
    code
}

/// Marsaglia's xorshift64, seeded so a failing case can be replayed.
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % bound
    }
}

/// The bound of BVM03 for one slice: the most instructions a slice with
/// `budget` may execute over `code_len` bytes of code.
fn bound(budget: u32, code_len: usize) -> u64 {
    if budget == 0 {
        0
    } else {
        u64::from(budget) - 1 + code_len as u64
    }
}

/// How one slice ended, as a caller sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    Halted,
    Budget,
    /// The error's kind and the offset of the instruction that raised it.
    Failed(RuntimeErrorKind, usize),
}

/// Run one slice on the real runtime and check promise 1 on the spot.
/// Returns how it ended and how many instructions it executed. `context`
/// describes the case for a failure message; it is only called on failure,
/// because formatting a program for each of a million slices is most of the
/// test's time otherwise.
fn checked_slice(
    vm: &mut Vm,
    code: &[u8],
    cursor: &mut RunCursor,
    budget: u32,
    context: &dyn Fn() -> String,
) -> (Ended, u32) {
    let context = || context();
    let before = cursor.instructions_executed;
    let ended = match vm.run_code_slice(code, cursor, budget, RunEnd::BACKGROUND) {
        Ok(report) => {
            assert_eq!(
                report.instructions_executed,
                cursor.instructions_executed,
                "{}: report and cursor disagree",
                context()
            );
            match report.status {
                RunStatus::Halted => Ended::Halted,
                RunStatus::BudgetExceeded => Ended::Budget,
                RunStatus::Faulted => panic!("{}: these programs cannot fault a board", context()),
            }
        }
        Err(error) => Ended::Failed(error.kind, error.ip),
    };
    if let Ended::Failed(..) = ended {
        // A fault discards the cursor (BVM22, "Run-time faults and
        // release"), so how far the failing slice got is not observable;
        // the error's kind and offset are what the caller has.
        assert_eq!(
            *cursor,
            RunCursor::new(),
            "{}: a fault left a resumable cursor",
            context()
        );
        return (ended, 0);
    }
    let executed = cursor.instructions_executed - before;
    assert!(
        u64::from(executed) <= bound(budget, code.len()),
        "{}: budget {budget}, code length {}, executed {executed}: past the bound",
        context(),
        code.len()
    );
    if ended == Ended::Budget {
        assert!(
            executed >= budget,
            "{}: BudgetExceeded after {executed} of a budget of {budget}",
            context()
        );
        assert!(
            cursor.ip < code.len(),
            "{}: BudgetExceeded with no code left",
            context()
        );
    }
    (ended, executed)
}

// ---------------------------------------------------------------------------
// The reference interpreter
// ---------------------------------------------------------------------------

/// A value as far as the generated programs can tell values apart. The
/// arithmetic takes an integer of any width; `time.sleep_ms` takes only one
/// that was pushed as a `u8` or `u16`, so the reference keeps that one bit
/// of the width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Val {
    Unit,
    Bool(bool),
    /// Pushed by `PUSH_U8` or `PUSH_U16`.
    Small(u32),
    /// A `u32`: pushed by `PUSH_U32`, computed, or read from the clock.
    Int(u32),
}

/// What the test board's clock reads (`CountingHal::now_ms`).
const CLOCK_READS: u32 = 7;

/// BVM03's table of capabilities that return at once, by number: the four
/// pin operations and `time.now_ms`. Every other capability may wait, and
/// its return is a check point. Written out here from the specification
/// rather than imported, so that the runtime's own list is what is tested.
fn may_wait(capability_id: u16) -> bool {
    !matches!(capability_id, 0x01..=0x04 | 0x11)
}

/// A deliberately plain interpreter for the instructions [`random_program`]
/// emits. It shares the decoder with the runtime (the bytes mean what
/// `board-vm-ir` says they mean) and nothing else: a `Vec` for the stack, an
/// array of locals, and a budget rule written as BVM03 states it.
///
/// ```text
///   slice entry:        budget 0 and code left        -> stop (Budget)
///   each instruction:   executed += 1, then run it
///   after a taken jump  whose target is below the
///   jump's next_ip:     executed >= budget             -> stop (Budget)
///   after a call that   may wait, with code left:
///                       executed >= budget             -> stop (Budget)
/// ```
///
/// "Target below `next_ip`" is the same set of jumps as "negative offset",
/// stated from the other side.
struct Reference {
    stack: Vec<Val>,
    locals: [Val; MAX_LOCALS],
    ip: usize,
}

impl Reference {
    fn new() -> Self {
        Self {
            stack: Vec::new(),
            locals: [Val::Unit; MAX_LOCALS],
            ip: 0,
        }
    }

    fn push(&mut self, value: Val) -> Result<(), RuntimeErrorKind> {
        if self.stack.len() >= STACK {
            return Err(RuntimeErrorKind::StackOverflow);
        }
        self.stack.push(value);
        Ok(())
    }

    fn pop(&mut self) -> Result<Val, RuntimeErrorKind> {
        self.stack.pop().ok_or(RuntimeErrorKind::StackUnderflow)
    }

    fn pop_int(&mut self) -> Result<u32, RuntimeErrorKind> {
        match self.pop()? {
            Val::Int(value) | Val::Small(value) => Ok(value),
            _ => Err(RuntimeErrorKind::TypeMismatch),
        }
    }

    /// The two capabilities the generator emits. `time.sleep_ms` takes a
    /// small integer and returns nothing; `time.now_ms` pushes the clock.
    fn call(&mut self, capability_id: u16) -> Result<(), RuntimeErrorKind> {
        match capability_id {
            CAP_TIME_SLEEP_MS => match self.pop()? {
                Val::Small(_) => Ok(()),
                _ => Err(RuntimeErrorKind::TypeMismatch),
            },
            CAP_TIME_NOW_MS => self.push(Val::Int(CLOCK_READS)),
            other => panic!("the reference does not cover capability {other:#x}"),
        }
    }

    fn pop_bool(&mut self) -> Result<bool, RuntimeErrorKind> {
        match self.pop()? {
            Val::Bool(value) => Ok(value),
            _ => Err(RuntimeErrorKind::TypeMismatch),
        }
    }

    /// Top operand first, as the runtime pops them.
    fn binary(&mut self, result: impl Fn(u32, u32) -> Val) -> Result<(), RuntimeErrorKind> {
        let b = self.pop_int()?;
        let a = self.pop_int()?;
        self.push(result(a, b))
    }

    /// Where a jump lands, or the error for a target outside the code.
    fn target(next_ip: usize, offset: i8, code_len: usize) -> Result<usize, RuntimeErrorKind> {
        let target = next_ip as i64 + i64::from(offset);
        if target < 0 || target > code_len as i64 {
            return Err(RuntimeErrorKind::InvalidBytecode);
        }
        Ok(target as usize)
    }

    /// Run one instruction. `Ok(Some(target))` is a taken jump, `Ok(None)`
    /// anything else that continues; `Err(None)` is a clean end of the
    /// program and `Err(Some(kind))` an error.
    fn step(
        &mut self,
        op: Op,
        next_ip: usize,
        code_len: usize,
    ) -> Result<Option<usize>, Option<RuntimeErrorKind>> {
        let int = |value: u32| Val::Int(value);
        let done: Result<(), RuntimeErrorKind> = match op {
            Op::Halt => return Err(None),
            Op::Nop => Ok(()),
            Op::PushFalse => self.push(Val::Bool(false)),
            Op::PushTrue => self.push(Val::Bool(true)),
            Op::PushU8(value) => self.push(Val::Small(u32::from(value))),
            Op::PushU16(value) => self.push(Val::Small(u32::from(value))),
            Op::PushU32(value) => self.push(int(value)),
            Op::Dup => match self.stack.last().copied() {
                None => Err(RuntimeErrorKind::StackUnderflow),
                Some(top) => self.push(top),
            },
            Op::Over => {
                if self.stack.len() < 2 {
                    Err(RuntimeErrorKind::StackUnderflow)
                } else {
                    self.push(self.stack[self.stack.len() - 2])
                }
            }
            Op::Swap => {
                let depth = self.stack.len();
                if depth < 2 {
                    Err(RuntimeErrorKind::StackUnderflow)
                } else {
                    self.stack.swap(depth - 1, depth - 2);
                    Ok(())
                }
            }
            Op::Drop => self.pop().map(|_| ()),
            Op::JumpS8(offset) => {
                return Self::target(next_ip, offset, code_len)
                    .map(Some)
                    .map_err(Some)
            }
            Op::JumpIfFalseS8(offset) | Op::JumpIfTrueS8(offset) => {
                let wanted = matches!(op, Op::JumpIfTrueS8(_));
                return match self.pop_bool() {
                    Err(kind) => Err(Some(kind)),
                    Ok(condition) if condition == wanted => Self::target(next_ip, offset, code_len)
                        .map(Some)
                        .map_err(Some),
                    Ok(_) => Ok(None),
                };
            }
            Op::LocalGet(index) => match self.locals.get(usize::from(index)).copied() {
                None => Err(RuntimeErrorKind::InvalidBytecode),
                Some(value) => self.push(value),
            },
            Op::LocalSet(index) => self.pop().and_then(|value| {
                let local = self
                    .locals
                    .get_mut(usize::from(index))
                    .ok_or(RuntimeErrorKind::InvalidBytecode)?;
                *local = value;
                Ok(())
            }),
            Op::AddU32 => self.binary(|a, b| int(a.wrapping_add(b))),
            Op::SubU32 => self.binary(|a, b| int(a.wrapping_sub(b))),
            Op::MulU32 => self.binary(|a, b| int(a.wrapping_mul(b))),
            Op::AndU32 => self.binary(|a, b| int(a & b)),
            Op::OrU32 => self.binary(|a, b| int(a | b)),
            Op::XorU32 => self.binary(|a, b| int(a ^ b)),
            Op::ShlU32 => self.binary(|a, b| int(a << (b % 32))),
            Op::ShrU32 => self.binary(|a, b| int(a >> (b % 32))),
            Op::EqU32 => self.binary(|a, b| Val::Bool(a == b)),
            Op::LtU32 => self.binary(|a, b| Val::Bool(a < b)),
            Op::NezU32 => self
                .pop_int()
                .and_then(|value| self.push(Val::Bool(value != 0))),
            Op::BoolToU32 => self
                .pop_bool()
                .and_then(|value| self.push(int(u32::from(value)))),
            Op::CallU8(capability_id) => self.call(u16::from(capability_id)),
            Op::CallU16(capability_id) => self.call(capability_id),
            Op::ReturnTop => match self.pop() {
                Ok(_) => return Err(None),
                Err(kind) => Err(kind),
            },
            other => panic!("the reference does not cover {other:?}"),
        };
        done.map(|()| None).map_err(Some)
    }

    /// Run one slice. Returns how it ended and how many instructions it
    /// executed; `self.ip` is where a caller's cursor must now be.
    fn slice(&mut self, code: &[u8], budget: u32) -> (Ended, u32) {
        let mut executed = 0u32;
        if budget == 0 && self.ip < code.len() {
            return (Ended::Budget, executed);
        }
        while self.ip < code.len() {
            let instruction_ip = self.ip;
            let Ok((op, next_ip)) = decode_next(code, instruction_ip) else {
                // Not an instruction: not counted, and the ip stays on it.
                return (
                    Ended::Failed(RuntimeErrorKind::InvalidBytecode, instruction_ip),
                    executed,
                );
            };
            executed += 1;
            self.ip = next_ip;
            match self.step(op, next_ip, code.len()) {
                Ok(None) => {
                    let waited = match op {
                        Op::CallU8(capability_id) => may_wait(u16::from(capability_id)),
                        Op::CallU16(capability_id) => may_wait(capability_id),
                        _ => false,
                    };
                    if waited && next_ip < code.len() && executed >= budget {
                        return (Ended::Budget, executed);
                    }
                }
                Ok(Some(target)) => {
                    self.ip = target;
                    if target < next_ip && executed >= budget {
                        return (Ended::Budget, executed);
                    }
                }
                Err(None) => return (Ended::Halted, executed),
                Err(Some(kind)) => return (Ended::Failed(kind, instruction_ip), executed),
            }
        }
        (Ended::Halted, executed)
    }
}

// ---------------------------------------------------------------------------
// Random programs
// ---------------------------------------------------------------------------

/// A random program built from small phrases, most of which leave the stack
/// as they found it, so that runs survive long enough to loop. Jumps are
/// aimed at instruction starts in either direction. A few raw instructions
/// are mixed in so that underflow, overflow, type errors, bad locals and
/// out-of-range jumps all happen as well.
fn random_program(rng: &mut Rng) -> Vec<u8> {
    let mut ops: Vec<Op> = Vec::new();
    let phrases = 1 + rng.below(10);
    for _ in 0..phrases {
        let local = rng.below(3) as u8;
        match rng.below(19) {
            0 => ops.push(Op::Nop),
            1 => ops.extend([Op::PushU8(rng.below(4) as u8), Op::Drop]),
            2 => ops.extend([Op::PushU8(rng.below(5) as u8), Op::LocalSet(local)]),
            3 => ops.extend([Op::LocalGet(local), Op::LocalSet(rng.below(3) as u8)]),
            // A counter step: local -= 1, loop while it is not zero.
            4 | 5 => ops.extend([
                Op::LocalGet(local),
                Op::PushU8(1),
                Op::SubU32,
                Op::Dup,
                Op::LocalSet(local),
                Op::NezU32,
                Op::JumpIfTrueS8(0),
            ]),
            6 => ops.extend([Op::PushTrue, Op::JumpIfTrueS8(0)]),
            7 => ops.extend([Op::PushFalse, Op::JumpIfFalseS8(0)]),
            8 => ops.extend([Op::PushTrue, Op::JumpIfFalseS8(0)]),
            9 => ops.push(Op::JumpS8(0)),
            10 => ops.extend([
                Op::LocalGet(local),
                Op::PushU8(2),
                Op::LtU32,
                Op::JumpIfTrueS8(0),
            ]),
            11 => ops.extend([Op::PushU16(300), Op::PushU32(7), Op::XorU32, Op::Drop]),
            12 => ops.push(Op::Halt),
            // A call that may wait: a check point when it returns.
            13 | 14 => ops.extend([
                Op::PushU16(rng.below(3) as u16),
                Op::CallU8(CAP_TIME_SLEEP_MS as u8),
            ]),
            // A call that returns at once: not a check point.
            15 => ops.extend([Op::CallU8(CAP_TIME_NOW_MS as u8), Op::Drop]),
            // Raw instructions: these are what go wrong.
            _ => ops.push(match rng.below(19) {
                0 => Op::Drop,
                1 => Op::Dup,
                2 => Op::Over,
                3 => Op::Swap,
                4 => Op::AddU32,
                5 => Op::NezU32,
                6 => Op::BoolToU32,
                7 => Op::ReturnTop,
                8 => Op::LocalGet(MAX_LOCALS as u8),
                9 => Op::PushTrue,
                10 => Op::PushU8(1),
                11 => Op::MulU32,
                12 => Op::ShlU32,
                13 => Op::AndU32,
                14 => Op::OrU32,
                // Calls with whatever is on the stack, or nothing.
                15 => Op::CallU8(CAP_TIME_SLEEP_MS as u8),
                16 => Op::CallU16(CAP_TIME_SLEEP_MS),
                17 => Op::CallU16(CAP_TIME_NOW_MS),
                _ => Op::ShrU32,
            }),
        }
    }

    // Lay the program out, remembering where each instruction starts, then
    // aim every jump.
    let mut code = Vec::new();
    let mut starts = Vec::new();
    let mut jumps = Vec::new();
    for &op in &ops {
        starts.push(code.len());
        if matches!(
            op,
            Op::JumpS8(_) | Op::JumpIfFalseS8(_) | Op::JumpIfTrueS8(_)
        ) {
            jumps.push(code.len());
        }
        let mut buffer = [0u8; 8];
        let len = encode_op(op, &mut buffer).expect("opcode fits");
        code.extend_from_slice(&buffer[..len]);
    }
    starts.push(code.len());
    for &at in &jumps {
        let next = at + 2;
        code[at + 1] = match rng.below(12) {
            // Rarely, any offset at all: into an operand, or out of range.
            0 => rng.below(256) as u8,
            _ => {
                let target = starts[rng.below(starts.len() as u64) as usize];
                (target as isize - next as isize) as i8 as u8
            }
        };
    }
    code
}

#[test]
fn the_runtime_stops_where_a_reference_interpreter_stops() {
    must_finish(the_runtime_stops_where_a_reference_interpreter_stops_body);
}

fn the_runtime_stops_where_a_reference_interpreter_stops_body() {
    const SEED: u64 = 0x00B0_D6E7_0000_0001;
    let mut rng = Rng(SEED);
    // (halted, stopped by budget, failed, slices that ran past their budget)
    let mut seen = [0usize; 4];
    for case in 0..40_000 {
        let code = random_program(&mut rng);
        // These programs sleep in loops; the bound is their watchdog, and
        // `must_finish` is the test's.
        let mut runtime = vm(u32::MAX);
        let mut cursor = RunCursor::new();
        let mut reference = Reference::new();
        let mut total = 0u32;
        // A run cut into slices of random budgets, as a background run is.
        // Sixty slices are enough to finish most programs and to resume the
        // endless ones many times.
        for slice in 0..60 {
            let budget = match rng.below(8) {
                0 => 0,
                1 => 1,
                _ => 1 + rng.below(48) as u32,
            };
            let context = || format!("seed {SEED:#x} case {case} slice {slice}: {code:02x?}");
            let (ended, executed) =
                checked_slice(&mut runtime, &code, &mut cursor, budget, &context);
            let (expected, expected_executed) = reference.slice(&code, budget);
            assert_eq!(ended, expected, "{}: budget {budget}", context());
            if let Ended::Failed(..) = ended {
                seen[2] += 1;
                break;
            }
            assert_eq!(
                executed,
                expected_executed,
                "{}: budget {budget}",
                context()
            );
            assert_eq!(cursor.ip, reference.ip, "{}: budget {budget}", context());
            total += executed;
            assert_eq!(cursor.instructions_executed, total, "{}", context());
            if executed > budget {
                seen[3] += 1;
            }
            match ended {
                Ended::Budget => seen[1] += 1,
                Ended::Halted => {
                    seen[0] += 1;
                    break;
                }
                Ended::Failed(..) => {
                    seen[2] += 1;
                    break;
                }
            }
        }
    }
    // The generator must reach every ending often, or the comparison is
    // hollow.
    assert!(
        seen[0] > 5_000 && seen[1] > 20_000 && seen[2] > 5_000 && seen[3] > 20_000,
        "endings drawn too unevenly (halted, budget, failed, past budget): {seen:?}"
    );
    eprintln!("slices (halted, budget, failed, ran past budget): {seen:?}");
}

// ---------------------------------------------------------------------------
// Loops with a known layout
// ---------------------------------------------------------------------------

/// A loop body that leaves the stack as it found it, cannot fail, and makes
/// exactly one counted board call (the watchdog's tick). Returns the
/// instructions.
///
/// The tick is `time.sleep_ms`, a call that may wait, so its return is a
/// check point: the body always starts with the two instructions of
/// [`TICK`], and a slice can stop after them. The filler may read the clock
/// (`time.now_ms`, which returns at once and is not a check point; the test
/// board does not count it either).
fn neutral_body(rng: &mut Rng) -> Vec<Op> {
    let mut body = TICK.to_vec();
    for _ in 0..rng.below(8) {
        match rng.below(5) {
            0 => body.push(Op::Nop),
            1 => body.extend([Op::PushU8(3), Op::Drop]),
            2 => body.extend([Op::PushU32(9), Op::LocalSet(2)]),
            3 => body.extend([Op::CallU8(CAP_TIME_NOW_MS as u8), Op::Drop]),
            _ => body.extend([Op::LocalGet(2), Op::Drop]),
        }
    }
    body
}

/// The watchdog's tick: sleep one millisecond.
const TICK: [Op; 2] = [Op::PushU16(1), Op::CallU8(CAP_TIME_SLEEP_MS as u8)];
/// Instructions in [`TICK`]: a lap's call returns this many into the lap.
const TICK_LEN: u32 = 2;

/// The offset for a two-byte jump placed right after `body` that returns to
/// the body's first instruction.
fn back_over(body: &[Op]) -> i8 {
    -((assemble(body).len() + 2) as i8)
}

/// What a slice must do to a program whose check points (taken backward
/// jumps and returns of waiting calls) fall at the cumulative instruction
/// counts in `points`, in rising order, and which ends by itself after
/// `total` instructions (`None`: it never ends). The slice starts with
/// `start` instructions already executed. Returns how the slice ends and the
/// cumulative count it ends at.
///
/// ```text
///   budget 0                                  -> stop at once
///   first point p with p - start >= budget    -> stop there
///   no such point                             -> run to the end
/// ```
fn expected_stop(
    start: u32,
    budget: u32,
    points: impl Iterator<Item = u32>,
    total: Option<u32>,
) -> (Ended, u32) {
    if budget == 0 {
        return (Ended::Budget, start);
    }
    for point in points {
        if point > start && point - start >= budget {
            return (Ended::Budget, point);
        }
    }
    (
        Ended::Halted,
        total.expect("an endless loop always has another check point"),
    )
}

/// The check points of a loop whose laps are `lap_len` instructions long,
/// start with [`TICK`] and end in a taken backward jump, after `setup_len`
/// instructions of setup: for lap `n` (from 1), the tick's return and then
/// the lap's end.
///
/// ```text
///   setup | tick . . . . jump | tick . . . . jump | ...
///              ^            ^      ^            ^
/// ```
fn loop_points(setup_len: u32, lap_len: u32) -> impl Iterator<Item = (u32, Point)> {
    (1u32..).flat_map(move |n| {
        let lap_start = setup_len + (n - 1) * lap_len;
        [
            (lap_start + TICK_LEN, Point::Tick),
            (lap_start + lap_len, Point::LapEnd),
        ]
    })
}

/// Which kind of check point a slice stopped at; it decides where the
/// cursor is left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Point {
    /// After the tick's call: the cursor is past [`TICK`].
    Tick,
    /// After the backward jump: the cursor is at the top of the lap.
    LapEnd,
}

#[test]
fn counted_loops_stop_at_the_first_check_point_that_reaches_the_budget() {
    const SEED: u64 = 0x00C0_0417_ED00_0001;
    let mut rng = Rng(SEED);
    let mut past_budget = 0;
    for case in 0..2_000 {
        // setup: local 0 = laps.  lap: body; local 0 -= 1; loop while != 0.
        let laps = 1 + rng.below(6) as u32;
        let setup = [Op::PushU8(laps as u8), Op::LocalSet(0)];
        let mut lap = neutral_body(&mut rng);
        lap.extend([Op::LocalGet(0), Op::PushU8(1), Op::SubU32]);
        lap.extend([Op::Dup, Op::LocalSet(0), Op::NezU32]);
        lap.push(Op::JumpIfTrueS8(back_over(&lap)));
        let lap_len = lap.len() as u32;
        let mut ops = setup.to_vec();
        ops.extend(&lap);
        ops.push(Op::Halt);
        let code = assemble(&ops);

        // Every lap's tick is a check point; the jump is taken, and is one,
        // at the end of every lap but the last.
        let total = 2 + laps * lap_len + 1;
        let last_lap_end = 2 + laps * lap_len;
        let points = || {
            loop_points(2, lap_len)
                .take_while(move |&(at, _)| at < last_lap_end)
                .collect::<Vec<_>>()
        };
        let top_of_lap = assemble(&setup).len();
        let after_tick = top_of_lap + assemble(&TICK).len();
        // Where the cursor must be after a stop at cumulative count `at`.
        let ip_at = |at: u32| {
            let &(_, point) = points()
                .iter()
                .find(|&&(p, _)| p == at)
                .expect("a stop is at a check point");
            match point {
                Point::Tick => after_tick,
                Point::LapEnd => top_of_lap,
            }
        };
        let counts = || points().into_iter().map(|(at, _)| at);

        for budget in 0..=total + 2 {
            let context = || format!("seed {SEED:#x} case {case} budget {budget}: {ops:?}");
            let mut runtime = vm(laps);
            let mut cursor = RunCursor::new();
            let got = checked_slice(&mut runtime, &code, &mut cursor, budget, &context);
            let expected = expected_stop(0, budget, counts(), Some(total));
            assert_eq!(got, expected, "{}", context());
            if got.0 == Ended::Budget && budget > 0 {
                // Paused just past the check point, ready to resume.
                assert_eq!(cursor.ip, ip_at(got.1), "{}", context());
                past_budget += usize::from(got.1 > budget);
            }

            // Resumed with one unit of budget at a time, the run stops at
            // every check point that is left, in order, makes exactly the
            // same number of laps and ends with the exact total.
            let mut ended = got.0;
            while ended == Ended::Budget {
                let at = cursor.instructions_executed;
                let (wanted, wanted_at) = expected_stop(at, 1, counts(), Some(total));
                let (now, executed) = checked_slice(&mut runtime, &code, &mut cursor, 1, &context);
                assert_eq!((now, at + executed), (wanted, wanted_at), "{}", context());
                if now == Ended::Budget {
                    assert_eq!(cursor.ip, ip_at(wanted_at), "{}", context());
                }
                ended = now;
            }
            assert_eq!(ended, Ended::Halted, "{}", context());
            assert_eq!(cursor.instructions_executed, total, "{}", context());
            assert_eq!(runtime.hal().calls, laps, "{}", context());
        }
    }
    assert!(
        past_budget > 10_000,
        "only {past_budget} slices ran past their budget"
    );
}

#[test]
fn a_program_that_loops_for_ever_always_ends_in_budget_exceeded() {
    const SEED: u64 = 0x00F0_4E7E_4000_0001;
    let mut rng = Rng(SEED);
    for case in 0..2_000 {
        // Some straight-line setup, then a lap that always jumps back: by an
        // unconditional jump, or by a condition that is always met.
        let setup: Vec<Op> = (0..rng.below(4)).map(|_| Op::Nop).collect();
        let mut lap = neutral_body(&mut rng);
        match rng.below(3) {
            0 => lap.push(Op::JumpS8(back_over(&lap))),
            1 => {
                lap.push(Op::PushTrue);
                lap.push(Op::JumpIfTrueS8(back_over(&lap)));
            }
            _ => {
                lap.push(Op::PushFalse);
                lap.push(Op::JumpIfFalseS8(back_over(&lap)));
            }
        }
        let setup_len = setup.len() as u32;
        let lap_len = lap.len() as u32;
        let mut ops = setup.clone();
        ops.extend(&lap);
        let code = assemble(&ops);

        // Every small budget, and two large ones (the largest only for a
        // few programs: it is 65,537 instructions a slice).
        let large = [1_000, if case < 25 { 65_537 } else { 1_001 }];
        for budget in (0..=3 * lap_len + 6).chain(large) {
            let context = || format!("seed {SEED:#x} case {case} budget {budget}: {ops:?}");
            // One call per lap, so no correct run makes more than this many.
            let most_laps = budget / lap_len + 2;
            let mut runtime = vm(most_laps);
            let mut cursor = RunCursor::new();
            let got = checked_slice(&mut runtime, &code, &mut cursor, budget, &context);
            let points = || loop_points(setup_len, lap_len).map(|(at, _)| at);
            assert_eq!(
                got,
                expected_stop(0, budget, points(), None),
                "{}",
                context()
            );
            assert_eq!(got.0, Ended::Budget, "{}", context());

            // And again when resumed: it never gets away.
            for _ in 0..3 {
                let mut runtime_calls = vm(most_laps);
                core::mem::swap(runtime.hal_mut(), runtime_calls.hal_mut());
                let (ended, executed) =
                    checked_slice(&mut runtime, &code, &mut cursor, budget, &context);
                assert_eq!(ended, Ended::Budget, "{}", context());
                // From wherever the last slice stopped: on to the first
                // check point that reaches the budget again.
                let after = cursor.instructions_executed;
                let before = after - executed;
                assert_eq!(
                    (ended, after),
                    expected_stop(before, budget, points(), None),
                    "{}",
                    context()
                );
            }
        }
    }
}

#[test]
fn the_bound_is_reached_exactly() {
    must_finish(the_bound_is_reached_exactly_body);
}

fn the_bound_is_reached_exactly_body() {
    // Straight-line code reaches the bound for a run that halts: L one-byte
    // instructions on a budget of 1 all run, and 1 - 1 + L = L.
    for len in 1..=40usize {
        let code = vec![0x01; len];
        let mut cursor = RunCursor::new();
        let got = checked_slice(&mut vm(0), &code, &mut cursor, 1, &|| "straight".into());
        assert_eq!(got, (Ended::Halted, len as u32));
        assert_eq!(u64::from(got.1), bound(1, len));
    }

    // A run stopped by its budget can come within one of it. L - 2 NOPs and
    // a jump back to the start make a lap of L - 1 instructions. On a budget
    // of L the first lap falls one short, so a second runs: 2L - 2
    // instructions, which is budget + L - 2. (The bound itself, budget - 1 +
    // L, needs a block of L instructions, and a block that ends in a
    // two-byte jump has at most L - 1.)
    for len in 3..=40usize {
        let mut code = vec![0x01; len - 2];
        code.extend([0x30, (-(len as i8)) as u8]);
        let budget = len as u32;
        let mut cursor = RunCursor::new();
        let got = checked_slice(&mut vm(0), &code, &mut cursor, budget, &|| "looping".into());
        assert_eq!(got, (Ended::Budget, 2 * len as u32 - 2));
        assert_eq!(u64::from(got.1), bound(budget, len) - 1);
        assert_eq!(cursor.ip, 0);
    }
}

#[test]
fn the_largest_budget_and_a_saturated_count_change_nothing() {
    // local 0 = 5; do { local 0 -= 1 } while (local 0 != 0); halt
    let mut lap = vec![Op::LocalGet(0), Op::PushU8(1), Op::SubU32];
    lap.extend([Op::Dup, Op::LocalSet(0), Op::NezU32]);
    lap.push(Op::JumpIfTrueS8(back_over(&lap)));
    let mut ops = vec![Op::PushU8(5), Op::LocalSet(0)];
    ops.extend(&lap);
    ops.push(Op::Halt);
    let code = assemble(&ops);
    let total = 2 + 5 * 7 + 1;

    // The largest budget there is: the run simply finishes.
    let mut cursor = RunCursor::new();
    let got = checked_slice(&mut vm(0), &code, &mut cursor, u32::MAX, &|| {
        "max budget".into()
    });
    assert_eq!(got, (Ended::Halted, total));

    // A cursor whose cumulative count is already saturated neither grants
    // nor takes budget: the slice stops at the same lap end as a fresh one.
    let mut fresh = RunCursor::new();
    let mut fresh_vm = vm(0);
    let fresh_report = fresh_vm
        .run_code_slice(&code, &mut fresh, 10, RunEnd::BACKGROUND)
        .unwrap();
    assert_eq!(fresh_report.status, RunStatus::BudgetExceeded);
    assert_eq!(fresh_report.instructions_executed, 2 + 2 * 7);

    let mut saturated = RunCursor::new();
    saturated.ip = 4;
    saturated.instructions_executed = u32::MAX;
    let mut saturated_vm = vm(0);
    // Give the resumed run the state the first two instructions set up.
    saturated_vm
        .run_code_slice(
            &assemble(&[Op::PushU8(5), Op::LocalSet(0)]),
            &mut RunCursor::new(),
            5,
            // Kept, so the local survives the halt for the resumed run.
            RunEnd {
                background: true,
                keep: true,
            },
        )
        .unwrap();
    let report = saturated_vm
        .run_code_slice(&code, &mut saturated, 10, RunEnd::BACKGROUND)
        .unwrap();
    assert_eq!(report.status, RunStatus::BudgetExceeded);
    assert_eq!(report.instructions_executed, u32::MAX);
    // Two laps from the loop's top reach a budget of 10 (7, then 14).
    assert_eq!(saturated.ip, 4);
    let rest = saturated_vm
        .run_code_slice(&code, &mut saturated, u32::MAX, RunEnd::BACKGROUND)
        .unwrap();
    assert_eq!(rest.status, RunStatus::Halted);
}

// ---------------------------------------------------------------------------
// Random bytes
// ---------------------------------------------------------------------------

/// Bytes that are not a program. Half the time, a random program with a few
/// of its bytes overwritten, so that the damage lands inside something that
/// was looping; otherwise mostly opcode bytes (so that runs get somewhere),
/// with jumps over-represented, and anything at all for the rest. Nothing
/// here is validated.
fn random_bytes(rng: &mut Rng) -> Vec<u8> {
    if rng.below(2) == 0 {
        let mut code = random_program(rng);
        for _ in 0..rng.below(4) {
            let at = rng.below(code.len() as u64) as usize;
            code[at] = match rng.below(4) {
                // A capability call, to whatever the next byte names.
                0 => 0x40,
                1 => rng.below(8) as u8,
                2 => (256 - 1 - rng.below(12)) as u8,
                _ => rng.below(256) as u8,
            };
        }
        return code;
    }
    const OPCODES: [u8; 40] = [
        0x00, 0x01, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25,
        0x30, 0x31, 0x32, 0x30, 0x31, 0x32, 0x30, 0x32, 0x40, 0x41, 0x50, 0x60, 0x61, 0x62, 0x63,
        0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6A, 0x6B, 0x01, 0x11,
    ];
    let len = 1 + rng.below(48) as usize;
    (0..len)
        .map(|_| match rng.below(10) {
            0..=5 => OPCODES[rng.below(OPCODES.len() as u64) as usize],
            // Small values: plausible operands, capability ids and locals.
            6 => rng.below(8) as u8,
            // Small negative values: backward jump offsets.
            7 => (256 - 1 - rng.below(12)) as u8,
            _ => rng.below(256) as u8,
        })
        .collect()
}

#[test]
fn random_bytes_never_panic_and_never_pass_the_bound() {
    must_finish(random_bytes_never_panic_and_never_pass_the_bound_body);
}

fn random_bytes_never_panic_and_never_pass_the_bound_body() {
    const SEED: u64 = 0x00F0_22ED_B17E_0001;
    let mut rng = Rng(SEED);
    // Slices that (halted, were stopped by their budget, failed).
    let mut seen = [0usize; 3];
    for case in 0..100_000 {
        let code = random_bytes(&mut rng);
        let budgets: Vec<u32> = (0..8)
            .map(|_| match rng.below(6) {
                0 => 0,
                1 => 1,
                _ => 1 + rng.below(64) as u32,
            })
            .collect();
        let run = |context: &dyn Fn() -> String| {
            // These bytes can call the board on every lap for as long as
            // their budgets last; that is bounded by the bound itself.
            let mut runtime = vm(u32::MAX);
            let mut cursor = RunCursor::new();
            let mut trace = Vec::new();
            for &budget in &budgets {
                let (ended, executed) =
                    checked_slice(&mut runtime, &code, &mut cursor, budget, context);
                trace.push((ended, executed, cursor.ip));
                if ended != Ended::Budget {
                    break;
                }
            }
            trace
        };
        let context = || format!("seed {SEED:#x} case {case}: {code:02x?} budgets {budgets:?}");
        let first = run(&context);
        // Where a run stops depends on nothing but the bytes and the
        // budgets: a second run stops at the same places.
        assert_eq!(first, run(&context), "{}", context());
        for (ended, ..) in first {
            match ended {
                Ended::Halted => seen[0] += 1,
                Ended::Budget => seen[1] += 1,
                Ended::Failed(..) => seen[2] += 1,
            }
        }
    }
    assert!(
        seen.iter().all(|&n| n > 5_000),
        "endings drawn too unevenly (halted, budget, failed): {seen:?}"
    );
    eprintln!("slices (halted, budget, failed): {seen:?}");
}

/// A background slice stopped by its budget part-way through a loop still
/// owns what it opened: the report says so, and a release gives the pin
/// back. In the foreground the same stop ends the run and releases at once.
#[test]
fn a_budget_stop_inside_a_loop_keeps_handles_open_and_reset_closes_them() {
    // open(2, output); loop { write(handle, true) }
    let mut ops = vec![
        Op::PushU16(2),
        Op::PushU8(1),
        Op::CallU8(CAP_GPIO_OPEN as u8),
    ];
    let lap = [
        Op::Dup,
        Op::PushTrue,
        Op::CallU8(board_vm_ir::CAP_GPIO_WRITE as u8),
    ];
    ops.extend(lap);
    ops.push(Op::JumpS8(back_over(&lap)));
    let code = assemble(&ops);
    let mut runtime = vm(100);
    let report = runtime
        .run_code_slice(&code, &mut RunCursor::new(), 20, RunEnd::BACKGROUND)
        .unwrap();
    assert_eq!(report.status, RunStatus::BudgetExceeded);
    // Setup is 3, each lap 4: 3 + 4n >= 20 first at n = 5.
    assert_eq!(report.instructions_executed, 23);
    assert_eq!(report.open_handles, 1);
    assert_eq!(report.stack_depth, 1);
    runtime.release_all().unwrap();
    // open, five writes, close.
    assert_eq!(runtime.hal().calls, 7);
    assert_eq!(runtime.run_code(&[0x00], 1).unwrap().open_handles, 0);

    // The foreground: the same stop releases before the report is built.
    let mut runtime = vm(100);
    let report = runtime.run_code(&code, 20).unwrap();
    assert_eq!(report.status, RunStatus::BudgetExceeded);
    assert_eq!(report.instructions_executed, 23);
    assert_eq!((report.open_handles, report.stack_depth), (0, 0));
    assert_eq!(runtime.hal().calls, 7);
}
