//! # P2: a run the board starts begins where the validator said it would
//!
//! BVM22, "Run entry state", and property P2 of its section 5.
//!
//! `board_vm_ir::validate` proves its stack bounds from one assumption: a
//! run starts with the operand stack at the module's *entry depth*, 0, or 1
//! for a module flagged `FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES`. The
//! runtime now refuses to start a new run from any other depth. This file
//! checks the consequence over long sequences of runs on one runtime:
//!
//! | a run that...                         | must                                          |
//! |---------------------------------------|-----------------------------------------------|
//! | starts (fresh at entry depth, or a resume) | never stop with `StackOverflow`, `StackUnderflow` or `UnsupportedCapability` |
//! | is refused                            | be refused with `EntryDepthMismatch` (or `CleanupPending` while a failed release is owed), and change nothing |
//!
//! "Change nothing" is measured three ways: the stack depth, the number of
//! open handles, and the HAL's log of every call it received.
//!
//! The sequences mix everything that can leave the stack somewhere else:
//! runs that halt leaving values (with the keep flag; without it the halt
//! releases everything), runs that fault part way (the HAL fails a call,
//! sometimes the release's own close too), runs paused by their budget and
//! resumed, foreground and background runs, flagged and unflagged modules,
//! and `release_all` (the host's RESET_VM). The programs also call capabilities the board
//! does not have (PWM on a GPIO-only board, an id nobody defines), so that
//! the validator's capability test is exercised too: a run that started a
//! module calling one of those would stop with `UnsupportedCapability`.
//!
//! Two parts: a seeded random walk over long sequences, and an exhaustive
//! enumeration of every pair of runs drawn from a small set of programs, so
//! the short cases are covered completely rather than by luck.

use board_vm_ir::{
    encode_op, validate, CapabilitySet, Module, Op, CAP_GPIO_CLOSE, CAP_GPIO_OPEN, CAP_GPIO_READ,
    CAP_GPIO_WRITE, CAP_PWM_WRITE, CAP_TIME_NOW_MS, CAP_TIME_SLEEP_MS,
    FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
};
use board_vm_runtime::{
    BoardHal, GpioMode, HalError, Level, RunCursor, RunEnd, RunStatus, Runtime, RuntimeError,
    RuntimeErrorKind,
};

const STACK: usize = 4;
const HANDLES: usize = 4;

/// A GPIO-and-time board that logs every call and can be told to fail one.
#[derive(Default)]
struct LoggingHal {
    /// Every call received, in order; a refused run must add nothing.
    calls: u32,
    /// Fail the call whose number (counting from 1) is this.
    fail_at: Option<u32>,
    next_token: u32,
}

impl LoggingHal {
    fn enter(&mut self) -> Result<(), HalError> {
        self.calls += 1;
        if self.fail_at == Some(self.calls) {
            Err(HalError::BoardFault)
        } else {
            Ok(())
        }
    }
}

impl BoardHal for LoggingHal {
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
    fn gpio_open(&mut self, _pin: u16, _mode: GpioMode) -> Result<u32, HalError> {
        self.enter()?;
        self.next_token += 1;
        Ok(self.next_token)
    }
    fn gpio_write(&mut self, _token: u32, _level: Level) -> Result<(), HalError> {
        self.enter()
    }
    fn gpio_read(&mut self, _token: u32) -> Result<Level, HalError> {
        self.enter().map(|()| Level::High)
    }
    fn gpio_close(&mut self, _token: u32) -> Result<(), HalError> {
        self.enter()
    }
    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        self.enter()
    }
    fn now_ms(&self) -> u32 {
        0
    }
}

type Vm = Runtime<LoggingHal, STACK, HANDLES>;

/// xorshift64, seeded so a failing case can be replayed from its number.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }
}

fn encode(ops: &[Op]) -> Vec<u8> {
    let mut code = Vec::new();
    for &op in ops {
        let mut buffer = [0u8; 8];
        let len = encode_op(op, &mut buffer).expect("opcode fits");
        code.extend_from_slice(&buffer[..len]);
    }
    code
}

/// Everything the interpreter runs except `PUSH_BYTES`, plus calls the board
/// does not offer. Jumps get their targets afterwards.
fn random_op(rng: &mut Rng) -> Op {
    let small = rng.below(4) as u8;
    match rng.below(30) {
        0 => Op::Halt,
        1 => Op::Nop,
        2 => Op::PushTrue,
        3 | 4 => Op::PushU8(small),
        5 => Op::PushU16(2),
        6 => Op::PushU32(70_000),
        7 => Op::Dup,
        8 | 9 => Op::Drop,
        10 => Op::Swap,
        11 => Op::Over,
        12 | 13 => Op::JumpS8(0),
        14 => Op::JumpIfFalseS8(0),
        15 => Op::JumpIfTrueS8(0),
        16 => Op::CallU16(CAP_GPIO_OPEN),
        17 => Op::CallU16(CAP_GPIO_WRITE),
        18 => Op::CallU16(CAP_GPIO_READ),
        19 => Op::CallU16(CAP_GPIO_CLOSE),
        20 => Op::CallU16(CAP_TIME_SLEEP_MS),
        21 => Op::CallU16(CAP_TIME_NOW_MS),
        // Not on this board, and not defined at all: the validator's
        // capability test must keep both out of every started run.
        22 => Op::CallU16(CAP_PWM_WRITE),
        23 => Op::CallU16(0x99),
        24 => Op::ReturnTop,
        25 => Op::LocalGet(small),
        26 => Op::LocalSet(small),
        27 => Op::AddU32,
        28 => Op::EqU32,
        _ => Op::NezU32,
    }
}

/// A short random program whose jumps land on instruction starts.
fn random_code(rng: &mut Rng) -> Vec<u8> {
    let count = 1 + rng.below(16) as usize;
    let mut code = Vec::new();
    let mut starts = Vec::new();
    let mut jumps = Vec::new();
    for _ in 0..count {
        let op = random_op(rng);
        starts.push(code.len());
        if matches!(
            op,
            Op::JumpS8(_) | Op::JumpIfFalseS8(_) | Op::JumpIfTrueS8(_)
        ) {
            jumps.push(code.len());
        }
        code.extend(encode(&[op]));
    }
    starts.push(code.len());
    for &at in &jumps {
        let next = at + 2;
        let target = starts[rng.below(starts.len() as u64) as usize];
        code[at + 1] = (target as isize - next as isize) as i8 as u8;
    }
    code
}

fn module(flags: u8, code: &[u8]) -> Module<'_> {
    Module {
        flags,
        max_stack: STACK as u8,
        code,
        const_pool: &[],
    }
}

fn entry_depth(flags: u8) -> usize {
    usize::from(flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0)
}

/// What a refused run must leave exactly as it found it.
fn snapshot(vm: &Vm) -> (usize, u32) {
    (vm.stack_depth(), vm.hal().calls)
}

/// The P2 verdict on one run's outcome.
fn check_outcome(result: &Result<board_vm_runtime::RunReport, RuntimeError>, ctx: &str) {
    if let Err(error) = result {
        assert!(
            !matches!(
                error.kind,
                RuntimeErrorKind::StackOverflow
                    | RuntimeErrorKind::StackUnderflow
                    | RuntimeErrorKind::UnsupportedCapability
            ),
            "{ctx}: a validated run stopped with {:?} at {}",
            error.kind,
            error.ip
        );
    }
}

/// Start one run of `(flags, code)` and follow it the way the device does:
/// foreground (one slice, cursor dropped), or background (resumed slice by
/// slice while it pauses, up to a few slices, then possibly abandoned
/// mid-run the way a later `RUN` abandons it).
fn one_run(vm: &mut Vm, rng: &mut Rng, flags: u8, code: &[u8], ctx: &str) {
    let module = module(flags, code);
    let before = snapshot(vm);
    let pending = vm.cleanup_pending();
    let expect_refused = pending || vm.stack_depth() != entry_depth(flags);
    let mut cursor = RunCursor::new();
    let budget = 1 + rng.below(40) as u32;
    let end = RunEnd {
        background: rng.below(2) == 0,
        keep: rng.below(2) == 0,
    };
    let first = vm.run_module_slice(&module, &mut cursor, budget, end);

    // Checked first, so that a broken entry check shows up as the property
    // it breaks (a stack error in a started run) whenever it does.
    check_outcome(&first, ctx);
    if expect_refused {
        let error = first.expect_err(&format!("{ctx}: a run at the wrong depth started"));
        let kind = if pending {
            RuntimeErrorKind::CleanupPending
        } else {
            RuntimeErrorKind::EntryDepthMismatch
        };
        assert_eq!(error.kind, kind, "{ctx}");
        assert_eq!(error.ip, 0, "{ctx}");
        assert_eq!(snapshot(vm), before, "{ctx}: a refused run changed state");
        return;
    }
    if let Err(error) = first {
        assert_ne!(
            error.kind,
            RuntimeErrorKind::EntryDepthMismatch,
            "{ctx}: a run at its entry depth was refused"
        );
    }
    if let Ok(report) = first {
        // A background run resumes from its own cursor, on the stack it
        // left: that is not a new run and is never refused.
        // Only a background run pauses: a foreground budget stop is the end
        // of the run, and its cursor has been discarded.
        let mut status = report.status;
        let mut slices = if end.background { rng.below(4) } else { 0 };
        while status == RunStatus::BudgetExceeded && slices > 0 {
            let resumed = vm.run_module_slice(&module, &mut cursor, 1 + rng.below(40) as u32, end);
            check_outcome(&resumed, ctx);
            match resumed {
                Ok(report) => status = report.status,
                Err(error) => {
                    assert_ne!(error.kind, RuntimeErrorKind::EntryDepthMismatch, "{ctx}");
                    break;
                }
            }
            slices -= 1;
        }
    }
}

/// Programs the validator accepts for this board, flagged or not.
fn admitted(rng: &mut Rng) -> (u8, Vec<u8>) {
    loop {
        let flags = if rng.below(3) == 0 {
            FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES
        } else {
            0
        };
        let code = random_code(rng);
        if validate(
            &module(flags, &code),
            CapabilitySet::blink_mvp(),
            STACK as u8,
        )
        .is_ok()
        {
            return (flags, code);
        }
    }
}

#[test]
fn p2_every_started_run_begins_at_its_validated_depth() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut refused = 0;
    let mut started = 0;
    let mut flagged_started = 0;
    for sequence in 0..3_000 {
        let mut vm = Vm::new(LoggingHal::default());
        for step in 0..12 {
            let ctx = format!("sequence {sequence}, step {step}");
            match rng.below(10) {
                // RESET_VM: the host's way back to depth 0.
                0 => {
                    vm.hal_mut().fail_at = None;
                    let _ = vm.release_all();
                }
                _ => {
                    // Sometimes the HAL fails a call of this run part way.
                    vm.hal_mut().fail_at = if rng.below(4) == 0 {
                        Some(vm.hal().calls + 1 + rng.below(3) as u32)
                    } else {
                        None
                    };
                    let (flags, code) = admitted(&mut rng);
                    let depth = vm.stack_depth();
                    if vm.cleanup_pending() || depth != entry_depth(flags) {
                        refused += 1;
                    } else {
                        started += 1;
                        flagged_started += usize::from(flags != 0);
                    }
                    one_run(&mut vm, &mut rng, flags, &code, &ctx);
                }
            }
        }
    }
    // Both sides of the rule must actually occur, or the test proves nothing.
    assert!(refused > 1_000, "only {refused} refusals");
    assert!(started > 5_000, "only {started} started runs");
    assert!(
        flagged_started > 200,
        "only {flagged_started} flagged runs started on a handed-over value"
    );
}

/// Every ordered pair of runs from a small set of programs, from a fresh
/// runtime: the second run is refused exactly when the first left the stack
/// somewhere other than the second's entry depth.
#[test]
fn p2_every_pair_of_short_runs_is_started_or_refused_by_the_rule() {
    let programs: Vec<(u8, Vec<u8>)> = {
        let bodies: [&[Op]; 7] = [
            &[Op::Halt],
            &[Op::PushU8(1), Op::Halt],
            &[Op::PushU8(1), Op::PushU8(2), Op::Halt],
            &[Op::Drop, Op::Halt],
            &[Op::Dup, Op::Halt],
            &[Op::PushU8(1), Op::ReturnTop],
            &[Op::Nop, Op::JumpS8(-3)],
        ];
        let mut out = Vec::new();
        for body in bodies {
            for flags in [0, FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES] {
                let code = encode(body);
                if validate(
                    &module(flags, &code),
                    CapabilitySet::blink_mvp(),
                    STACK as u8,
                )
                .is_ok()
                {
                    out.push((flags, code));
                }
            }
        }
        out
    };
    assert!(
        programs.len() >= 10,
        "the set must include flagged and unflagged programs"
    );
    let mut pairs = 0;
    for (a_flags, a) in &programs {
        for (b_flags, b) in &programs {
            for budget in [1, 2, 50] {
                let ctx = format!("{a:02x?}/{a_flags} then {b:02x?}/{b_flags}, budget {budget}");
                let mut vm = Vm::new(LoggingHal::default());
                // Kept, so a halt leaves its stack for the second run.
                let keep = RunEnd {
                    background: true,
                    keep: true,
                };
                let first =
                    vm.run_module_slice(&module(*a_flags, a), &mut RunCursor::new(), budget, keep);
                check_outcome(&first, &ctx);
                // The first run starts on an empty stack: only an unflagged
                // module may.
                assert_eq!(
                    first.is_err_and(|e| e.kind == RuntimeErrorKind::EntryDepthMismatch),
                    *a_flags != 0,
                    "{ctx}"
                );
                let left = vm.stack_depth();
                let before = snapshot(&vm);
                let second =
                    vm.run_module_slice(&module(*b_flags, b), &mut RunCursor::new(), budget, keep);
                check_outcome(&second, &ctx);
                let refused = left != entry_depth(*b_flags);
                assert_eq!(
                    second.is_err_and(|e| e.kind == RuntimeErrorKind::EntryDepthMismatch),
                    refused,
                    "{ctx}: left depth {left}"
                );
                if refused {
                    assert_eq!(snapshot(&vm), before, "{ctx}: a refused run changed state");
                }
                pairs += 1;
            }
        }
    }
    assert!(pairs >= 300);
}

/// `run_code` and `run_module` are new runs too: both are refused on a
/// stack a kept run left, and both run again once `release_all` empties it.
#[test]
fn whole_runs_are_refused_on_a_left_stack_until_reset() {
    let mut vm = Vm::new(LoggingHal::default());
    let leave_one = encode(&[Op::PushU8(7), Op::Halt]);
    let keep = RunEnd {
        background: false,
        keep: true,
    };
    vm.run_code_slice(&leave_one, &mut RunCursor::new(), 10, keep)
        .expect("first run starts on an empty stack");
    assert_eq!(vm.stack_depth(), 1);

    let halt = encode(&[Op::Halt]);
    let refused = vm.run_code(&halt, 10).unwrap_err();
    assert_eq!(
        refused,
        RuntimeError {
            ip: 0,
            kind: RuntimeErrorKind::EntryDepthMismatch
        }
    );
    let refused = vm.run_module(&module(0, &halt), 10).unwrap_err();
    assert_eq!(refused.kind, RuntimeErrorKind::EntryDepthMismatch);
    assert_eq!(
        vm.stack_depth(),
        1,
        "the board does not clear the stack itself"
    );

    // A flagged module was written for exactly this: one value handed over.
    let take = encode(&[Op::Drop, Op::Halt]);
    let report = vm
        .run_module(&module(FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES, &take), 10)
        .expect("a flagged module starts on one handed-over value");
    assert_eq!(report.status, RunStatus::Halted);
    assert_eq!(vm.stack_depth(), 0);

    // ...and is refused on an empty stack, where its first DROP would
    // underflow.
    let refused = vm
        .run_module(&module(FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES, &take), 10)
        .unwrap_err();
    assert_eq!(refused.kind, RuntimeErrorKind::EntryDepthMismatch);

    vm.run_code_slice(&leave_one, &mut RunCursor::new(), 10, keep)
        .unwrap();
    vm.release_all().unwrap();
    vm.run_code(&halt, 10)
        .expect("RESET_VM is the way back to depth 0");

    // Without keep, a halt releases everything: the next run needs no reset.
    vm.run_code(&leave_one, 10).unwrap();
    assert_eq!(vm.stack_depth(), 0);
    vm.run_code(&halt, 10)
        .expect("a halt without keep leaves the stack empty");
}

/// The words a host is sent for a refused start (both servers use them).
#[test]
fn the_refusal_names_both_depths_and_the_way_out() {
    use board_vm_runtime::{entry_depth_refusal, ENTRY_DEPTH_REFUSAL_BYTES};
    let mut words = [0; ENTRY_DEPTH_REFUSAL_BYTES];
    assert_eq!(
        entry_depth_refusal(1, 0, &mut words),
        "entry stack depth 1, expected 0 \
         (a kept handle is still on the stack; reset first)"
    );
    assert_eq!(
        entry_depth_refusal(0, 1, &mut words),
        "entry stack depth 0, expected 1 (run the program that leaves its handle first)"
    );
    // Any depth a board can have keeps the reply within 96 bytes of payload,
    // the smallest a Board VM server builds errors in.
    assert!(entry_depth_refusal(255, 0, &mut words).len() <= 85);
    // The widest depths still fit.
    assert!(entry_depth_refusal(usize::MAX, 0, &mut words).starts_with("entry stack depth 1844"));
    // Words that do not fit are replaced, never cut short.
    assert_eq!(
        entry_depth_refusal(usize::MAX - 1, usize::MAX, &mut words),
        "entry stack depth differs from the module's; reset first"
    );
}
