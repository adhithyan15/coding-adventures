//! # Timed slices change when a run pauses, never what it does
//!
//! BVM27 2.2, work item W5. The properties, and how far each is shown here:
//!
//! | Property | Test | Status |
//! |----------|------|--------|
//! | L5, sliced equals unsliced on a clock that advances | `sliced_runs_end_exactly_like_unsliced_ones` | shown for programs whose path does not read the clock |
//! | L5 on the counted clock: `time.now_ms` values and `elapsed_ms` equal | none | **open** until W9a adds the counted clock |
//! | L7, every sleep length on a moving clock | `every_sleep_length_lasts_as_long_as_it_says`, `an_early_returning_sleep_still_lasts_its_time` | shown |
//! | L7, a stopped clock | `a_stopped_clock_ends_any_sleep_at_the_stated_call` | shown |
//! | L23 (a), the constant derived from each `PORT_LIMITS` | none | **open** until W1 |
//! | L23 (b), a working clock is never accused, on the counted clock, the virtual board and the TCP server | none | **open** until W9a |
//! | L23 (b) to (e) against the runtime alone | `a_stopped_clock_ends_compute_at_one_instruction`, `a_working_clock_is_not_accused`, `a_clock_that_stops_part_way_is_found_in_bounded_time` | shown with a clock that ticks as the runtime reads it |
//! | L24, a slice ending inside a sleep, and later runs | `a_sleep_at_any_offset_of_a_block_is_no_false_fault`, `later_runs_do_not_inherit_the_count` | shown; the counter's wrap is a unit test beside it |
//! | L24 on the counted clock, the virtual board and the TCP server | none | **open** until W9a |
//!
//! The port sizes used here (a poll interval of 10 ms) are BVM27 W0's. The
//! stuck-clock limit is small so that the tests are quick.

use std::cell::{Cell, RefCell};

use board_vm_ir::{
    encode_op, FeatureSet, Module, Op, CAP_GPIO_OPEN, CAP_TIME_NOW_MS, CAP_TIME_SLEEP_MS,
};
use board_vm_runtime::{
    BusKind, BusLines, GpioMode, HalError, Level, RunCursor, RunEnd, RunReport, RunStatus, Runtime,
    RuntimeError, RuntimeErrorKind, SliceLimits,
};

use board_vm_runtime as hal_runtime;
#[path = "support/fake_hal.rs"]
mod fake_hal;
use fake_hal::{FakeHal, HalModel};

/// What the program did to the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Open(u16),
    Write(bool),
    Sleep(u64),
}

/// How the fake clock moves.
#[derive(Debug, Clone, Copy)]
enum Clock {
    /// Only sleeping moves it, by `percent` of what was asked (so below 100
    /// the sleep returns early), at least 1 ms for a sleep that is not 0.
    Sleeps { percent: u32 },
    /// It never moves.
    Stopped,
    /// It ticks on every `per`th read and on sleeps, until read `until`.
    Ticks { per: u32, until: u32 },
    /// It ticks once, on the read of this number.
    Once { read: u32 },
    /// It stands still for this many sleeps, then moves with sleeping.
    StartsAfter { sleeps: usize },
    /// It moves with this many sleeps, then stands still.
    StopsAfter { sleeps: usize },
}

struct Board {
    clock: Clock,
    now: Cell<u32>,
    reads: Cell<u32>,
    events: RefCell<Vec<Event>>,
    sleeps: Vec<u16>,
    /// Fail the sleep of this number, counting from 1.
    fail_sleep_at: Option<usize>,
    fail_close: bool,
}

impl Board {
    fn new(clock: Clock) -> Self {
        Self {
            clock,
            now: Cell::new(1_000),
            reads: Cell::new(0),
            events: RefCell::new(Vec::new()),
            sleeps: Vec::new(),
            fail_sleep_at: None,
            fail_close: false,
        }
    }

    /// The same board with its clock at `now`.
    fn at(clock: Clock, now: u32) -> Self {
        let board = Self::new(clock);
        board.now.set(now);
        board
    }

    /// The events with each run of consecutive sleeps added up: the quanta of
    /// one long sleep are the same as the sleep.
    fn merged(&self) -> Vec<Event> {
        let mut merged: Vec<Event> = Vec::new();
        for &event in self.events.borrow().iter() {
            match (merged.last_mut(), event) {
                (Some(Event::Sleep(total)), Event::Sleep(more)) => *total += more,
                (_, Event::Sleep(0)) => {}
                _ => merged.push(event),
            }
        }
        merged
    }
}

impl HalModel for Board {
    const PIN_COUNT: u16 = 256;
    const FEATURES: FeatureSet = FeatureSet::blink_mvp();

    fn gpio_open(&mut self, pin: u16, _mode: GpioMode) -> Result<u32, HalError> {
        self.events.borrow_mut().push(Event::Open(pin));
        Ok(u32::from(pin))
    }
    fn gpio_write(&mut self, _token: u32, level: Level) -> Result<(), HalError> {
        self.events
            .borrow_mut()
            .push(Event::Write(level == Level::High));
        Ok(())
    }
    fn gpio_read(&mut self, _token: u32) -> Result<Level, HalError> {
        Ok(Level::Low)
    }
    fn gpio_close(&mut self, _token: u32) -> Result<(), HalError> {
        if self.fail_close {
            return Err(HalError::BoardFault);
        }
        Ok(())
    }
    fn fault_stop(&mut self) -> bool {
        true
    }
    fn bus_lines(&self, _kind: BusKind, _bus: u16) -> BusLines {
        BusLines::NONE
    }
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
    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.events
            .borrow_mut()
            .push(Event::Sleep(duration_ms.into()));
        self.sleeps.push(duration_ms);
        if self.fail_sleep_at == Some(self.sleeps.len()) {
            return Err(HalError::BoardFault);
        }
        let passed = match self.clock {
            Clock::Stopped => 0,
            Clock::Ticks { until, .. } if self.reads.get() >= until => 0,
            Clock::Ticks { .. } => duration_ms.into(),
            Clock::Once { .. } => 0,
            Clock::StartsAfter { sleeps } if self.sleeps.len() <= sleeps => 0,
            Clock::StartsAfter { .. } => duration_ms.into(),
            Clock::StopsAfter { sleeps } if self.sleeps.len() <= sleeps => duration_ms.into(),
            Clock::StopsAfter { .. } => 0,
            Clock::Sleeps { percent } => {
                (u32::from(duration_ms) * percent / 100).max(u32::from(duration_ms.min(1)))
            }
        };
        self.now.set(self.now.get().wrapping_add(passed));
        Ok(())
    }
    fn now_ms(&self) -> u32 {
        let read = self.reads.get() + 1;
        self.reads.set(read);
        if let Clock::Ticks { per, until } = self.clock {
            if read <= until && read.is_multiple_of(per) {
                self.now.set(self.now.get().wrapping_add(1));
            }
        }
        if matches!(self.clock, Clock::Once { read: at } if at == read) {
            self.now.set(self.now.get().wrapping_add(1));
        }
        self.now.get()
    }
}

type Vm = Runtime<FakeHal<Board>, 16, 4>;

fn new_vm(board: Board) -> Vm {
    Runtime::new(FakeHal::from_model(board))
}

/// Clock readings a test starts at: ordinary, and each side of the wrap.
const STARTS: [u32; 5] = [1_000, 0, u32::MAX - 25, u32::MAX - 3, u32::MAX];

const NO_WALL: u32 = u32::MAX;
const NO_STUCK: u32 = u32::MAX;

fn limits(instructions: u32, wall_ms: u32, stuck: u32) -> SliceLimits {
    SliceLimits {
        instructions,
        wall_ms,
        poll_interval_ms: 10,
        stuck_clock_instructions: stuck,
    }
}

fn code(ops: &[Op]) -> Vec<u8> {
    let mut code = Vec::new();
    for &op in ops {
        let mut buffer = [0u8; 8];
        let len = encode_op(op, &mut buffer).expect("opcode fits");
        code.extend_from_slice(&buffer[..len]);
    }
    code
}

fn sleep(ms: u16) -> [Op; 2] {
    [Op::PushU16(ms), Op::CallU8(CAP_TIME_SLEEP_MS as u8)]
}

/// Drive a run the way a device will: slices of at most `quantum`
/// instructions until the run's `budget` is used up, it halts or it faults.
/// Returns the outcome and the number of slices.
fn drive(
    vm: &mut Vm,
    code: &[u8],
    budget: u32,
    quantum: u32,
    wall_ms: u32,
    stuck: u32,
) -> (Result<RunReport, RuntimeError>, u32) {
    let mut cursor = RunCursor::new();
    let mut slices = 0;
    loop {
        slices += 1;
        assert!(slices < 1_000_000, "the run does not end");
        let left = budget - cursor.instructions_executed.min(budget);
        let limits = limits(quantum.min(left), wall_ms, stuck);
        let outcome = vm.run_code_timed_slice(code, &mut cursor, &limits, false);
        let over = match outcome {
            Err(_) => true,
            Ok(report) => {
                report.status == RunStatus::Halted
                    || (cursor.instructions_executed >= budget && !cursor.sleep_owed())
            }
        };
        if over {
            return (outcome, slices);
        }
    }
}

/// What two runs must agree on. A budget stop is the caller's to release, so
/// the stack and handle counts are compared before any release.
fn result(outcome: Result<RunReport, RuntimeError>) -> (Option<RunReport>, Option<RuntimeError>) {
    match outcome {
        Ok(report) => (Some(report), None),
        Err(error) => (None, Some(error)),
    }
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// A program of pure instructions, pin writes and sleeps, ending in a halt or
/// looping back to its start. The stack is left as each piece found it, so a
/// loop can run for ever.
fn random_program(random: &mut Random) -> Vec<u8> {
    // The pin's handle stays at the bottom of the stack.
    let mut ops = vec![
        Op::PushU8(13),
        Op::PushU8(1),
        Op::CallU8(CAP_GPIO_OPEN as u8),
    ];
    let prologue = code(&ops).len();
    for _ in 0..random.below(8) {
        match random.below(4) {
            0 => ops.extend([Op::PushU8(1), Op::Dup, Op::Drop, Op::Drop]),
            1 => ops.extend([Op::Dup, Op::PushTrue, Op::CallU8(2)]),
            2 => ops.extend(sleep([0, 1, 9, 10, 11, 25, 40][random.below(7) as usize])),
            _ => ops.extend([
                Op::CallU8(CAP_TIME_NOW_MS as u8),
                Op::Drop,
                Op::Nop,
                Op::Nop,
            ]),
        }
    }
    if random.below(2) == 0 {
        ops.push(Op::Halt);
        code(&ops)
    } else {
        let back = code(&ops).len() - prologue + 2;
        ops.push(Op::JumpS8(-(back as i8)));
        code(&ops)
    }
}

#[test]
fn sliced_runs_end_exactly_like_unsliced_ones() {
    let mut random = Random(0x5EED_0001);
    let mut paused_runs = 0;
    for case in 0..3_000 {
        let program = random_program(&mut random);
        let budget = random.below(120) as u32;

        let start = STARTS[random.below(5) as usize];
        let mut whole = new_vm(Board::at(Clock::Sleeps { percent: 100 }, start));
        // One slice, one HAL call a sleep: the interpreter as it was.
        let mut cursor = RunCursor::new();
        let expected = whole.run_code_slice(&program, &mut cursor, budget, RunEnd::BACKGROUND);

        let quantum = 1 + random.below(20) as u32;
        let wall = [0, 1, 10, 30, NO_WALL][random.below(5) as usize];
        let percent = [100, 100, 40, 300][random.below(4) as usize];
        let mut sliced = new_vm(Board::at(Clock::Sleeps { percent }, start));
        let (actual, slices) = drive(&mut sliced, &program, budget, quantum, wall, NO_STUCK);
        paused_runs += u32::from(slices > 1);

        assert_eq!(result(actual), result(expected), "case {case}");
        if percent == 100 {
            assert_eq!(sliced.hal().merged(), whole.hal().merged(), "case {case}");
            assert_eq!(sliced.hal().now, whole.hal().now, "case {case}");
        }
    }
    assert!(paused_runs > 1_000, "{paused_runs}");
}

#[test]
fn every_sleep_length_lasts_as_long_as_it_says() {
    for duration in 0..=u16::MAX {
        // A long poll interval keeps the exhaustive pass quick.
        let limits = SliceLimits {
            instructions: 100,
            wall_ms: NO_WALL,
            poll_interval_ms: 1_000,
            stuck_clock_instructions: NO_STUCK,
        };
        let program = code(&sleep(duration));
        let start = STARTS[usize::from(duration) % STARTS.len()];
        let mut vm = new_vm(Board::at(Clock::Sleeps { percent: 100 }, start));
        let mut cursor = RunCursor::new();
        loop {
            let report = vm
                .run_code_timed_slice(&program, &mut cursor, &limits, false)
                .unwrap();
            if report.status == RunStatus::Halted {
                assert_eq!(report.instructions_executed, 2);
                break;
            }
            assert!(cursor.sleep_owed(), "{duration}");
        }
        let slept: u32 = vm.hal().sleeps.iter().map(|&ms| u32::from(ms)).sum();
        assert_eq!(slept, u32::from(duration));
        assert_eq!(vm.hal().now.get().wrapping_sub(start), u32::from(duration));
        assert_eq!(
            vm.hal().sleeps.len(),
            usize::from(duration.div_ceil(1_000).max(1))
        );
    }
}

#[test]
fn an_early_returning_sleep_still_lasts_its_time() {
    for percent in [1, 10, 33, 99, 250, 100_000] {
        for duration in [11, 100, 1_000, u16::MAX] {
            for start in STARTS {
                let program = code(&sleep(duration));
                let mut vm = new_vm(Board::at(Clock::Sleeps { percent }, start));
                let (outcome, _) = drive(&mut vm, &program, 100, 100, NO_WALL, NO_STUCK);
                assert_eq!(outcome.unwrap().status, RunStatus::Halted);
                let passed = vm.hal().now.get().wrapping_sub(start);
                assert!(passed >= u32::from(duration), "{percent} {start}");
                if percent <= 100 {
                    assert!(passed < u32::from(duration) + 10, "{percent} {start}");
                }
            }
        }
    }
}

#[test]
fn a_stopped_clock_ends_any_sleep_at_the_stated_call() {
    let stuck_error = |ip| RuntimeError {
        ip,
        kind: RuntimeErrorKind::ClockStuck,
    };
    // One long sleep: the third quantum. One ms at a time: the 21st.
    for (duration, repeats, calls) in [(u16::MAX, 1, 3), (25, 1, 3), (1, 30, 21), (10, 5, 3)] {
        let mut ops = Vec::new();
        for _ in 0..repeats {
            ops.extend(sleep(duration));
            ops.push(Op::Nop);
        }
        let mut vm = new_vm(Board::new(Clock::Stopped));
        let (outcome, _) = drive(&mut vm, &code(&ops), 1_000, 7, NO_WALL, NO_STUCK);
        assert_eq!(outcome.unwrap_err().kind, RuntimeErrorKind::ClockStuck);
        assert_eq!(vm.hal().sleeps.len(), calls, "{duration} x {repeats}");
    }
    // A sleep longer than the poll interval cannot complete on a stopped
    // clock even if the sum alone would not say so yet.
    let mut vm = new_vm(Board::new(Clock::Stopped));
    let (outcome, _) = drive(&mut vm, &code(&sleep(11)), 10, 10, NO_WALL, NO_STUCK);
    assert_eq!(outcome, Err(stuck_error(3)));
    // Zero sleeps add nothing.
    let mut ops = Vec::new();
    for _ in 0..50 {
        ops.extend(sleep(0));
    }
    let mut vm = new_vm(Board::new(Clock::Stopped));
    let (outcome, _) = drive(&mut vm, &code(&ops), 1_000, 7, NO_WALL, NO_STUCK);
    assert_eq!(outcome.unwrap().status, RunStatus::Halted);
    // Whatever was open is released.
    let ops = [
        Op::PushU8(13),
        Op::PushU8(1),
        Op::CallU8(CAP_GPIO_OPEN as u8),
        Op::PushU16(100),
        Op::CallU8(CAP_TIME_SLEEP_MS as u8),
    ];
    let mut vm = new_vm(Board::new(Clock::Stopped));
    let (outcome, _) = drive(&mut vm, &code(&ops), 1_000, 100, NO_WALL, NO_STUCK);
    assert!(outcome.is_err());
    assert_eq!(vm.stack_depth(), 0);
}

#[test]
fn a_stopped_clock_ends_compute_at_one_instruction() {
    // loop { NOP; NOP; NOP; jump } : 4 instructions a lap.
    let program = code(&[Op::Nop, Op::Nop, Op::Nop, Op::JumpS8(-5)]);
    for stuck in [99, 100, 101] {
        let mut counts = Vec::new();
        for quantum in [1, 4, 7, 64, u32::MAX] {
            let mut vm = new_vm(Board::new(Clock::Stopped));
            let mut cursor = RunCursor::new();
            let error = loop {
                let limits = limits(quantum, NO_WALL, stuck);
                let before = cursor.instructions_executed;
                match vm.run_code_timed_slice(&program, &mut cursor, &limits, false) {
                    Ok(_) => {
                        assert!(cursor.instructions_executed > before);
                        assert!(cursor.instructions_executed < 10_000, "no fault");
                    }
                    Err(error) => {
                        counts.push(before);
                        break error;
                    }
                }
            };
            assert_eq!(error.kind, RuntimeErrorKind::ClockStuck);
        }
        // The first check point at or past `stuck + 1`, whatever the quantum.
        let expected = (stuck + 1).div_ceil(4) * 4;
        assert!(
            counts.iter().all(|&count| count == expected),
            "{counts:?} {expected}"
        );
    }
}

#[test]
fn a_working_clock_is_not_accused() {
    let program = code(&[Op::Nop, Op::Nop, Op::Nop, Op::JumpS8(-5)]);
    // A tick at every read, a read at every slice entry, and no slice may
    // run more than one past the limit: the clock always moves in time.
    for quantum in [1, 10, 100, 1_000] {
        let mut vm = new_vm(Board::new(Clock::Ticks {
            per: 1,
            until: u32::MAX,
        }));
        let (outcome, _) = drive(&mut vm, &program, 10_000, quantum, NO_WALL, 100);
        assert_eq!(outcome.unwrap().status, RunStatus::BudgetExceeded);
    }
}

#[test]
fn a_clock_that_stops_part_way_is_found_in_bounded_time() {
    let program = code(&[Op::Nop, Op::Nop, Op::Nop, Op::JumpS8(-5)]);
    for until in [2, 5, 50] {
        for quantum in [1, 9, 32] {
            let mut vm = new_vm(Board::new(Clock::Ticks { per: 2, until }));
            let mut cursor = RunCursor::new();
            // The count before the slice in which the clock stopped: no more
            // than the count at the stop.
            let mut at_stop = None;
            let ran = loop {
                let limits = limits(quantum, NO_WALL, 100);
                let before = cursor.instructions_executed;
                let outcome = vm.run_code_timed_slice(&program, &mut cursor, &limits, false);
                if at_stop.is_none() && vm.hal().reads.get() >= until {
                    at_stop = Some(before);
                }
                // A fault resets the cursor, so keep the count from before.
                if outcome.is_err() {
                    break before;
                }
                assert!(cursor.instructions_executed < 100_000);
            };
            // BVM27 L23 (d): stuck + quantum + 2 code lengths (and here the
            // slice the stop fell in).
            let ran = ran - at_stop.expect("the clock stopped");
            assert!(ran <= 100 + 2 * quantum + 2 * program.len() as u32, "{ran}");
        }
    }
}

#[test]
fn a_sleep_at_any_offset_of_a_block_is_no_false_fault() {
    // Forty instructions of straight code with a long sleep somewhere in
    // them, and a limit far below what ran before the sleep. The clock moves
    // during the sleep, so the count starts again at the sleep's call: from
    // the exact count, not from the count at the slice's start.
    for offset in 0..40 {
        let mut ops = vec![Op::Nop; offset];
        ops.extend(sleep(35));
        ops.extend(vec![Op::Nop; 40 - offset]);
        ops.push(Op::Halt);
        let mut vm = new_vm(Board::new(Clock::Sleeps { percent: 100 }));
        let (outcome, _) = drive(&mut vm, &code(&ops), 1_000, 1_000, NO_WALL, 5);
        assert_eq!(outcome.unwrap().status, RunStatus::Halted, "{offset}");
    }
}

#[test]
fn later_runs_do_not_inherit_the_count() {
    let program = code(&[Op::Nop, Op::Nop, Op::Nop, Op::JumpS8(-5)]);
    let mut vm = new_vm(Board::new(Clock::Stopped));
    for _ in 0..100 {
        // Each run is just short of the limit on a clock that never moves.
        let (outcome, _) = drive(&mut vm, &program, 100, 13, NO_WALL, 100);
        assert_eq!(outcome.unwrap().status, RunStatus::BudgetExceeded);
    }
}

#[test]
fn the_wall_limit_ends_a_slice_at_a_waiting_call_only() {
    let mut ops = Vec::new();
    for _ in 0..4 {
        ops.extend(sleep(6));
    }
    let program = code(&ops);
    for start in STARTS {
        // 6 ms is inside a 10 ms wall and 12 ms is past it: two sleeps a
        // slice, and the last sleep is the program's last instruction. A
        // wall of 6 is reached by one sleep, a wall of 7 is not.
        for (wall, expected) in [(10, 2), (6, 4), (7, 2)] {
            let mut vm = new_vm(Board::at(Clock::Sleeps { percent: 100 }, start));
            let (outcome, slices) = drive(&mut vm, &program, 100, 100, wall, NO_STUCK);
            assert_eq!(outcome.unwrap().status, RunStatus::Halted);
            assert_eq!(slices, expected, "start {start} wall {wall}");
        }
    }
}

#[test]
fn an_untimed_resume_sleeps_out_what_is_owed() {
    let program = code(&sleep(100));
    for start in STARTS {
        let mut vm = new_vm(Board::at(Clock::Sleeps { percent: 100 }, start));
        let mut cursor = RunCursor::new();
        vm.run_code_timed_slice(&program, &mut cursor, &limits(10, NO_WALL, NO_STUCK), false)
            .unwrap();
        assert!(cursor.sleep_owed());
        let report = vm
            .run_code_slice(&program, &mut cursor, 10, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(report.status, RunStatus::Halted);
        assert!(!cursor.sleep_owed());
        assert_eq!(vm.hal().sleeps, [10, 90], "start {start}");
    }
}

#[test]
fn a_timed_module_run_is_validated_and_keeps_only_when_asked() {
    let program = code(&[
        Op::PushU8(13),
        Op::PushU8(1),
        Op::CallU8(CAP_GPIO_OPEN as u8),
        Op::Halt,
    ]);
    let module = Module {
        flags: 0,
        max_stack: 4,
        const_pool: &[],
        code: &program,
    };
    for keep in [false, true] {
        let mut vm = new_vm(Board::new(Clock::Sleeps { percent: 100 }));
        let report = vm
            .run_module_timed_slice(
                &module,
                &mut RunCursor::new(),
                &limits(100, NO_WALL, NO_STUCK),
                keep,
            )
            .unwrap();
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.open_handles, u8::from(keep));
        // A new run on a stack that was kept is refused, and changes nothing.
        let again = vm.run_module_timed_slice(
            &module,
            &mut RunCursor::new(),
            &limits(100, NO_WALL, NO_STUCK),
            keep,
        );
        if keep {
            assert_eq!(
                again.unwrap_err().kind,
                RuntimeErrorKind::EntryDepthMismatch
            );
            assert_eq!(vm.stack_depth(), 1);
        }
    }
    let invalid = Module {
        max_stack: 200,
        ..module
    };
    let mut vm = new_vm(Board::new(Clock::Sleeps { percent: 100 }));
    let refused = vm.run_module_timed_slice(
        &invalid,
        &mut RunCursor::new(),
        &limits(100, NO_WALL, NO_STUCK),
        false,
    );
    assert_eq!(
        refused.unwrap_err().kind,
        RuntimeErrorKind::ValidationFailed
    );
    // A paused run whose module no longer validates is over and released.
    let mut cursor = RunCursor::new();
    vm.run_module_timed_slice(&module, &mut cursor, &limits(0, NO_WALL, NO_STUCK), false)
        .unwrap();
    vm.run_module_timed_slice(&module, &mut cursor, &limits(3, NO_WALL, NO_STUCK), false)
        .unwrap();
    let refused = vm.run_module_timed_slice(
        &invalid,
        &mut cursor,
        &limits(100, NO_WALL, NO_STUCK),
        false,
    );
    assert_eq!(
        refused.unwrap_err().kind,
        RuntimeErrorKind::ValidationFailed
    );
}

#[test]
fn a_failed_sleep_is_a_fault_at_the_call_wherever_it_happens() {
    let mut ops = vec![
        Op::PushU8(13),
        Op::PushU8(1),
        Op::CallU8(CAP_GPIO_OPEN as u8),
    ];
    ops.extend(sleep(100));
    let program = code(&ops);
    let call_ip = program.len() - 2;
    // The first quantum, a later one, and the untimed rest.
    for (fail_at, untimed_resume) in [(1, false), (3, false), (2, true)] {
        let mut board = Board::new(Clock::Sleeps { percent: 100 });
        board.fail_sleep_at = Some(fail_at);
        let mut vm = new_vm(board);
        let mut cursor = RunCursor::new();
        let limits = limits(100, NO_WALL, NO_STUCK);
        let error = loop {
            let outcome = if untimed_resume && cursor.sleep_owed() {
                vm.run_code_slice(&program, &mut cursor, 100, RunEnd::BACKGROUND)
            } else {
                vm.run_code_timed_slice(&program, &mut cursor, &limits, false)
            };
            match outcome {
                Ok(report) => assert_eq!(report.status, RunStatus::BudgetExceeded),
                Err(error) => break error,
            }
        };
        assert_eq!(
            error,
            RuntimeError {
                ip: call_ip,
                kind: RuntimeErrorKind::BoardFault
            }
        );
        assert!(!cursor.sleep_owed());
        assert_eq!(vm.stack_depth(), 0);
    }
}

#[test]
fn a_sleep_the_clock_has_already_passed_costs_no_more_sleeping() {
    let program = code(&sleep(100));
    for untimed in [false, true] {
        let mut vm = new_vm(Board::new(Clock::Sleeps { percent: 100 }));
        let mut cursor = RunCursor::new();
        vm.run_code_timed_slice(&program, &mut cursor, &limits(10, NO_WALL, NO_STUCK), false)
            .unwrap();
        // The caller was away for a long time.
        vm.hal().now.set(50_000);
        let report = if untimed {
            vm.run_code_slice(&program, &mut cursor, 10, RunEnd::BACKGROUND)
        } else {
            vm.run_code_timed_slice(&program, &mut cursor, &limits(10, NO_WALL, NO_STUCK), false)
        };
        assert_eq!(report.unwrap().status, RunStatus::Halted);
        assert_eq!(vm.hal().sleeps, [10]);
    }
}

#[test]
fn a_poll_interval_of_zero_still_makes_progress() {
    let limits = SliceLimits {
        poll_interval_ms: 0,
        ..limits(10, NO_WALL, NO_STUCK)
    };
    let program = code(&sleep(5));
    let mut vm = new_vm(Board::new(Clock::Sleeps { percent: 100 }));
    let mut cursor = RunCursor::new();
    for _ in 0..10 {
        vm.run_code_timed_slice(&program, &mut cursor, &limits, false)
            .unwrap();
    }
    assert_eq!(vm.hal().sleeps, [1; 5]);
}

#[test]
fn a_tick_the_program_saw_counts_from_where_it_saw_it() {
    // now_ms; DROP; loop { NOP; NOP; NOP; jump }. The only tick is the one
    // the program's own reading sees (the first read is the slice entry's).
    let program = code(&[
        Op::CallU8(CAP_TIME_NOW_MS as u8),
        Op::Drop,
        Op::Nop,
        Op::Nop,
        Op::Nop,
        Op::JumpS8(-5),
    ]);
    let mut vm = new_vm(Board::new(Clock::Once { read: 2 }));
    let mut cursor = RunCursor::new();
    let limits = limits(40, NO_WALL, 100);
    let mut last = 0;
    while let Ok(report) = vm.run_code_timed_slice(&program, &mut cursor, &limits, false) {
        last = report.instructions_executed;
        assert!(last < 1_000, "no fault");
    }
    // 101 instructions after the reading, at the next check point. Counted
    // from the following slice instead it would be past 140.
    assert!((98..=110).contains(&last), "{last}");
}

#[test]
fn a_sleep_that_ends_past_the_wall_limit_ends_the_slice() {
    let mut ops = sleep(35).to_vec();
    ops.push(Op::Halt);
    // The sleep ends 5 ms into the fourth slice. The starts near the wrap
    // put it between any two of the clock reads.
    for start in STARTS
        .into_iter()
        .chain((0..=40).map(|back| u32::MAX - back))
    {
        for (wall, expected) in [(1, 5), (5, 5), (6, 4)] {
            let mut vm = new_vm(Board::at(Clock::Sleeps { percent: 100 }, start));
            let (outcome, slices) = drive(&mut vm, &code(&ops), 100, 100, wall, NO_STUCK);
            assert_eq!(outcome.unwrap().status, RunStatus::Halted);
            assert_eq!(slices, expected, "start {start} wall {wall}");
        }
    }
}

#[test]
fn a_tick_during_a_short_sleep_counts_from_the_sleep() {
    // Forty NOPs; a sleep short enough not to pause; then a loop. The slice
    // ends at the sleep, which is past its quantum.
    let mut ops = vec![Op::Nop; 40];
    ops.extend(sleep(5));
    ops.extend([Op::Nop, Op::Nop, Op::JumpS8(-4)]);
    let program = code(&ops);
    let mut vm = new_vm(Board::new(Clock::Sleeps { percent: 100 }));
    let mut cursor = RunCursor::new();
    let limits = limits(1_000, NO_WALL, 30);
    for _ in 0..2 {
        // Nothing has run since the clock moved, so the next slice is fine,
        // though forty-two instructions ran in this one.
        let report = vm
            .run_code_timed_slice(&program, &mut cursor, &limits, false)
            .unwrap();
        assert_eq!(report.status, RunStatus::BudgetExceeded);
    }
}

#[test]
fn a_tick_starts_the_sleep_sum_again() {
    // Two sleeps of one poll interval on a stopped clock (sum 20), one tick,
    // then stopped again: the sum starts from 0, so the fifth sleep is the
    // one that takes it past 20.
    let mut ops = Vec::new();
    for _ in 0..6 {
        ops.extend(sleep(10));
    }
    ops.push(Op::Halt);
    let program = code(&ops);
    let mut vm = new_vm(Board::new(Clock::Stopped));
    let mut cursor = RunCursor::new();
    let limits = limits(100, 0, NO_STUCK);
    let mut slices = 0;
    let error = loop {
        slices += 1;
        if slices == 3 {
            vm.hal().now.set(vm.hal().now.get() + 1);
        }
        match vm.run_code_timed_slice(&program, &mut cursor, &limits, false) {
            Ok(_) => assert!(slices < 20, "no fault"),
            Err(error) => break error,
        }
    };
    assert_eq!(error.kind, RuntimeErrorKind::ClockStuck);
    assert_eq!(vm.hal().sleeps.len(), 5);
}

#[test]
fn no_instruction_test_is_made_while_a_sleep_is_owed() {
    // Forty NOPs, then a long sleep, with a limit far below what has run. The
    // clock stands still for the first two quanta, so the second slice ends
    // with the sleep still owed and no tick since the NOPs, and moves from
    // the third.
    let mut ops = vec![Op::Nop; 40];
    ops.extend(sleep(35));
    ops.push(Op::Halt);
    let mut vm = new_vm(Board::new(Clock::StartsAfter { sleeps: 2 }));
    let (outcome, _) = drive(&mut vm, &code(&ops), 1_000, 1_000, NO_WALL, 5);
    assert_eq!(outcome.unwrap().status, RunStatus::Halted);
}

#[test]
fn a_sleep_of_exactly_the_poll_interval_is_one_hal_sleep() {
    // So on a stopped clock it completes: only a longer sleep is owed.
    let mut vm = new_vm(Board::new(Clock::Stopped));
    let (outcome, slices) = drive(&mut vm, &code(&sleep(10)), 100, 100, NO_WALL, NO_STUCK);
    assert_eq!(outcome.unwrap().status, RunStatus::Halted);
    assert_eq!((slices, vm.hal().sleeps.len()), (1, 1));
}

#[test]
fn a_stopped_clock_found_at_slice_entry_names_the_next_instruction() {
    // NOP; loop { NOP; NOP; jump }: the check point is offset 1.
    let program = code(&[Op::Nop, Op::Nop, Op::Nop, Op::JumpS8(-4)]);
    let mut vm = new_vm(Board::new(Clock::Stopped));
    let (outcome, _) = drive(&mut vm, &program, 1_000, 13, NO_WALL, 100);
    assert_eq!(
        outcome,
        Err(RuntimeError {
            ip: 1,
            kind: RuntimeErrorKind::ClockStuck
        })
    );
}

#[test]
fn a_clock_that_jumps_backwards_never_holds_a_sleep_for_ever() {
    let program = code(&sleep(100));
    // Two quanta, then the clock is set back. A jump to before the sleep's
    // start ends it at the next read; a smaller one makes it longer.
    for (back, expected_sleeps) in [(5, 11), (15, 12), (21, 2), (100_000, 2)] {
        let mut vm = new_vm(Board::new(Clock::Sleeps { percent: 100 }));
        let mut cursor = RunCursor::new();
        let limits = limits(10, NO_WALL, NO_STUCK);
        for _ in 0..2 {
            vm.run_code_timed_slice(&program, &mut cursor, &limits, false)
                .unwrap();
        }
        vm.hal().now.set(vm.hal().now.get().wrapping_sub(back));
        let mut slices = 0;
        loop {
            slices += 1;
            assert!(slices < 100, "the sleep does not end");
            let report = vm
                .run_code_timed_slice(&program, &mut cursor, &limits, false)
                .unwrap();
            if report.status == RunStatus::Halted {
                break;
            }
        }
        assert_eq!(vm.hal().sleeps.len(), expected_sleeps, "back {back}");
    }
}

#[test]
fn a_release_still_owed_refuses_both_timed_entries() {
    let program = code(&[
        Op::PushU8(13),
        Op::PushU8(1),
        Op::CallU8(CAP_GPIO_OPEN as u8),
        Op::Halt,
    ]);
    let module = Module {
        flags: 0,
        max_stack: 4,
        const_pool: &[],
        code: &program,
    };
    let mut board = Board::new(Clock::Sleeps { percent: 100 });
    board.fail_close = true;
    let mut vm = new_vm(board);
    let limits = limits(100, NO_WALL, NO_STUCK);
    let failed = vm.run_code_timed_slice(&program, &mut RunCursor::new(), &limits, false);
    assert_eq!(failed.unwrap_err().kind, RuntimeErrorKind::CleanupFailed);
    for refused in [
        vm.run_code_timed_slice(&program, &mut RunCursor::new(), &limits, false),
        vm.run_module_timed_slice(&module, &mut RunCursor::new(), &limits, false),
    ] {
        assert_eq!(refused.unwrap_err().kind, RuntimeErrorKind::CleanupPending);
    }
}

#[test]
fn an_untimed_run_after_a_timed_slice_is_untimed() {
    let mut vm = new_vm(Board::new(Clock::Sleeps { percent: 100 }));
    let program = code(&sleep(100));
    let mut cursor = RunCursor::new();
    vm.run_code_timed_slice(&program, &mut cursor, &limits(10, NO_WALL, NO_STUCK), false)
        .unwrap();
    let report = vm.run_code(&program, 10).unwrap();
    assert_eq!(report.status, RunStatus::Halted);
    // The quantum of the timed slice, then one HAL call for the whole sleep.
    assert_eq!(vm.hal().sleeps, [10, 100]);
}

#[test]
fn a_sleep_that_moved_the_clock_is_not_in_the_stopped_sum() {
    // One sleep moves the clock, then it stops. The sum is of the sleeps
    // since: 10, 20, then 30, so the fourth HAL sleep faults.
    let mut ops = Vec::new();
    for _ in 0..6 {
        ops.extend(sleep(10));
    }
    ops.push(Op::Halt);
    let mut vm = new_vm(Board::new(Clock::StopsAfter { sleeps: 1 }));
    let (outcome, _) = drive(&mut vm, &code(&ops), 1_000, 1_000, NO_WALL, NO_STUCK);
    assert_eq!(outcome.unwrap_err().kind, RuntimeErrorKind::ClockStuck);
    assert_eq!(vm.hal().sleeps.len(), 4);
}

#[test]
fn a_sleep_that_completes_in_its_first_quantum_is_not_owed_across_the_wrap() {
    // The HAL oversleeps: 10 ms asked, 20 pass, so sleep(15) is over when
    // its call returns, wherever the wrap falls.
    for back in 0..=25 {
        let board = Board::at(Clock::Sleeps { percent: 200 }, u32::MAX - back);
        let mut vm = new_vm(board);
        let (outcome, slices) = drive(&mut vm, &code(&sleep(15)), 100, 100, NO_WALL, NO_STUCK);
        assert_eq!(outcome.unwrap().status, RunStatus::Halted);
        assert_eq!((slices, vm.hal().sleeps.len()), (1, 1), "back {back}");
    }
}
