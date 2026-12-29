//! # Faults from below: the runtime on a HAL that fails on demand
//!
//! The runtime only ever touches hardware through `BoardHal`, so a fake HAL is
//! a complete stand-in for a board, including a broken one.  [`FaultyHal`] can
//! be told "fail the Nth call of method M with error E".  For every such triple
//! over a handful of programs we require:
//!
//! - the run reports an error (never success with a short trace),
//! - the effects before the fault are a prefix of the fault-free trace,
//! - the fault itself releases every handle the HAL still holds open, with
//!   no help from the host (BVM22, "Run-time faults and release"),
//! - a following fault-free run reproduces the fault-free trace exactly.
//!
//! Most runs here set the keep flag ([`KEPT`]), so a halt or a budget stop
//! leaves its handles open and `release_all` (the host's RESET_VM) does the
//! closing, where a fault injected into a close can be observed. A fault
//! ends the run and releases whatever keep says.
//!
//! A call that fails records nothing: it had no effect.  The seeded fuzzers at
//! the bottom print their seed and case so a failure can be replayed.

use std::collections::{BTreeMap, BTreeSet};

use board_vm_ir::{encode_op, CapabilitySet, Module, Op, *};
use board_vm_runtime::{
    BoardHal, ByteBuffer, GpioMode, HalError, Level, RunCursor, RunEnd, RunReport, RunStatus,
    Runtime, RuntimeError, RuntimeErrorKind,
};

const BUDGET: u32 = 10_000;

/// A background slice with the keep flag: a halt or a budget stop releases
/// nothing, so the closes are left to `release_all`.
const KEPT: RunEnd = RunEnd {
    background: true,
    keep: true,
};

/// A whole run of `code` that keeps what it holds when it stops.
fn run_kept(vm: &mut Vm, code: &[u8], budget: u32) -> Result<RunReport, RuntimeError> {
    vm.run_code_slice(code, &mut RunCursor::new(), budget, KEPT)
}

fn is_close(effect: &Effect) -> bool {
    matches!(
        effect.0,
        Method::GpioClose | Method::TcpClose | Method::UdpClose
    )
}
const ERRORS: [(HalError, RuntimeErrorKind); 4] = [
    (HalError::InvalidPin, RuntimeErrorKind::InvalidPin),
    (HalError::UnsupportedMode, RuntimeErrorKind::UnsupportedMode),
    (HalError::ResourceBusy, RuntimeErrorKind::ResourceBusy),
    (HalError::BoardFault, RuntimeErrorKind::BoardFault),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Method {
    GpioOpen,
    GpioWrite,
    GpioRead,
    GpioClose,
    Sleep,
    TcpOpen,
    TcpWrite,
    TcpClose,
    UdpOpen,
    UdpWrite,
    UdpRead,
    UdpClose,
}

const METHODS: [Method; 12] = [
    Method::GpioOpen,
    Method::GpioWrite,
    Method::GpioRead,
    Method::GpioClose,
    Method::Sleep,
    Method::TcpOpen,
    Method::TcpWrite,
    Method::TcpClose,
    Method::UdpOpen,
    Method::UdpWrite,
    Method::UdpRead,
    Method::UdpClose,
];

/// One effect: which method succeeded, on which pin/port, with what argument.
/// Raw tokens are deliberately left out so traces compare across runs.
type Effect = (Method, u16, u16);

#[derive(Default)]
struct FaultyHal {
    /// `(method, nth call counted from 1, error)`.
    fault: Option<(Method, u32, HalError)>,
    calls: BTreeMap<Method, u32>,
    trace: Vec<Effect>,
    /// Token -> the pin or port it names, for every resource still open.
    open: BTreeMap<u32, u16>,
    next_token: u32,
    /// Set if the runtime ever used or closed a token it does not own.
    misuse: BTreeSet<u32>,
}

impl FaultyHal {
    fn enter(&mut self, method: Method) -> Result<(), HalError> {
        let count = self.calls.entry(method).or_insert(0);
        *count += 1;
        match self.fault {
            Some((m, nth, error)) if m == method && nth == *count => Err(error),
            _ => Ok(()),
        }
    }

    fn do_open(&mut self, method: Method, name: u16, arg: u16) -> Result<u32, HalError> {
        self.enter(method)?;
        self.next_token += 1;
        self.open.insert(self.next_token, name);
        self.trace.push((method, name, arg));
        Ok(self.next_token)
    }

    fn do_use(&mut self, method: Method, token: u32, arg: u16) -> Result<u16, HalError> {
        self.enter(method)?;
        let name = *self.open.get(&token).unwrap_or_else(|| {
            self.misuse.insert(token);
            &0
        });
        self.trace.push((method, name, arg));
        Ok(name)
    }

    fn do_close(&mut self, method: Method, token: u32) -> Result<(), HalError> {
        self.do_use(method, token, 0)?;
        self.open.remove(&token);
        Ok(())
    }

    /// Forget history but keep the object, as a board that stayed powered.
    fn recover(&mut self) {
        self.fault = None;
        self.calls.clear();
        self.trace.clear();
        self.next_token = 0;
    }
}

impl BoardHal for FaultyHal {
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
            .with_network_tcp()
            .with_network_udp()
            .with_network_dns()
    }
    fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
        self.do_open(Method::GpioOpen, pin, mode as u16)
    }
    fn gpio_write(&mut self, token: u32, level: Level) -> Result<(), HalError> {
        self.do_use(Method::GpioWrite, token, (level == Level::High) as u16)
            .map(|_| ())
    }
    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError> {
        self.do_use(Method::GpioRead, token, 0).map(|pin| {
            if pin % 2 == 0 {
                Level::High
            } else {
                Level::Low
            }
        })
    }
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        self.do_close(Method::GpioClose, token)
    }
    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.enter(Method::Sleep)?;
        self.trace.push((Method::Sleep, 0, duration_ms));
        Ok(())
    }
    fn now_ms(&self) -> u32 {
        0
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
    }
    fn network_tcp_open(&mut self, _i: u16, _ip: u32, port: u16) -> Result<u32, HalError> {
        self.do_open(Method::TcpOpen, port, 0)
    }
    fn network_tcp_write(&mut self, token: u32, byte: u8) -> Result<(), HalError> {
        self.do_use(Method::TcpWrite, token, byte.into())
            .map(|_| ())
    }
    fn network_tcp_close(&mut self, token: u32) -> Result<(), HalError> {
        self.do_close(Method::TcpClose, token)
    }
    fn network_udp_open(&mut self, _i: u16, _ip: u32, port: u16) -> Result<u32, HalError> {
        self.do_open(Method::UdpOpen, port, 0)
    }
    fn network_udp_write_bytes(&mut self, token: u32, bytes: &[u8]) -> Result<(), HalError> {
        self.do_use(Method::UdpWrite, token, bytes.len() as u16)
            .map(|_| ())
    }
    fn network_udp_read_bytes(&mut self, token: u32, len: u8) -> Result<ByteBuffer, HalError> {
        self.do_use(Method::UdpRead, token, len.into())?;
        Ok(ByteBuffer::empty())
    }
    fn network_udp_close(&mut self, token: u32) -> Result<(), HalError> {
        self.do_close(Method::UdpClose, token)
    }
}

type Vm = Runtime<FaultyHal, 16, 4>;

fn assemble(ops: &[Op]) -> Vec<u8> {
    let mut code = Vec::new();
    for &op in ops {
        let mut buffer = [0u8; 8];
        let len = encode_op(op, &mut buffer).expect("opcode fits");
        code.extend_from_slice(&buffer[..len]);
    }
    code
}

fn call(id: u16) -> Op {
    Op::CallU16(id)
}

/// `gpio.open(pin, output)`, leaving the handle on the stack.
fn open(pin: u16) -> [Op; 3] {
    [Op::PushU16(pin), Op::PushU8(1), call(CAP_GPIO_OPEN)]
}

/// Blink: open, then twice (high, sleep, low, sleep), then close.
fn blink() -> Vec<Op> {
    let mut ops = open(2).to_vec();
    for _ in 0..2 {
        for level in [Op::PushTrue, Op::PushFalse] {
            ops.extend([Op::Dup, level, call(CAP_GPIO_WRITE)]);
            ops.extend([Op::PushU16(5), call(CAP_TIME_SLEEP_MS)]);
        }
    }
    ops.extend([call(CAP_GPIO_CLOSE), Op::Halt]);
    ops
}

/// Blink as a counted loop: open, then `LAPS` times (high, sleep, low,
/// sleep), then close. An instruction budget can stop a run at three places
/// in a lap: when each of its two sleeps returns, and after the backward
/// jump that ends every lap but the last.
fn looped_blink() -> Vec<Op> {
    let mut body = Vec::new();
    for level in [Op::PushTrue, Op::PushFalse] {
        body.extend([Op::Dup, level, call(CAP_GPIO_WRITE)]);
        body.extend([Op::PushU16(5), call(CAP_TIME_SLEEP_MS)]);
    }
    // local 0 -= 1; loop while it is not zero.
    body.extend([Op::LocalGet(0), Op::PushU8(1), Op::SubU32]);
    body.extend([Op::Dup, Op::LocalSet(0), Op::NezU32]);
    // The jump is two bytes and its offset counts from its own end.
    let back = -((assemble(&body).len() + 2) as i8);
    body.push(Op::JumpIfTrueS8(back));

    let mut ops = open(2).to_vec();
    ops.extend([Op::PushU8(LAPS as u8), Op::LocalSet(0)]);
    ops.extend(body);
    ops.extend([call(CAP_GPIO_CLOSE), Op::Halt]);
    ops
}

/// How [`looped_blink`] is laid out, in instructions.
const LAPS: u32 = 3;
const LAP_INSTRUCTIONS: u32 = 17;
/// A lap's two sleeps return after this many of its instructions: each half
/// is `DUP, level, write, PUSH, sleep`.
const SLEEP_RETURNS: [u32; 2] = [5, 10];

/// Two pins held in locals: copy one input level to the other output.
fn copy_pin() -> Vec<Op> {
    let mut ops = open(4).to_vec();
    ops.push(Op::LocalSet(0));
    ops.extend(open(5));
    ops.push(Op::LocalSet(1));
    ops.extend([Op::LocalGet(1), Op::LocalGet(0), call(CAP_GPIO_READ)]);
    ops.push(call(CAP_GPIO_WRITE));
    ops.extend([Op::LocalGet(0), call(CAP_GPIO_CLOSE)]);
    ops.extend([Op::LocalGet(1), call(CAP_GPIO_CLOSE), Op::Halt]);
    ops
}

/// A program that never closes what it opens: only `reset_vm` can.
fn leaky() -> Vec<Op> {
    let mut ops = open(2).to_vec();
    ops.extend(open(3));
    ops.extend([Op::PushTrue, call(CAP_GPIO_WRITE), Op::Halt]);
    ops
}

/// TCP and UDP resources, whose closes share the retry path with GPIO.
fn network() -> Vec<Op> {
    let endpoint = |port| [Op::PushU16(0), Op::PushU32(0x0A00_0001), Op::PushU16(port)];
    let mut ops = endpoint(80).to_vec();
    ops.push(call(CAP_NETWORK_TCP_OPEN));
    ops.extend([Op::Dup, Op::PushU8(7), call(CAP_NETWORK_TCP_WRITE)]);
    ops.extend(endpoint(53));
    ops.push(call(CAP_NETWORK_UDP_OPEN));
    ops.extend([
        call(CAP_NETWORK_UDP_CLOSE),
        call(CAP_NETWORK_TCP_CLOSE),
        Op::Halt,
    ]);
    ops
}

fn assert_quiescent(vm: &Vm, ctx: &str) {
    assert!(
        vm.hal().open.is_empty(),
        "{ctx}: leaked {:?}",
        vm.hal().open
    );
    assert!(
        vm.hal().misuse.is_empty(),
        "{ctx}: foreign token {:?}",
        vm.hal().misuse
    );
}

/// Reset until clean.  A single injected fault can fail at most one reset.
fn reset(vm: &mut Vm, ctx: &str) {
    if let Err(first) = vm.release_all() {
        // Quarantine: nothing may execute while a close is pending.
        assert_eq!(
            vm.run_code(&assemble(&[Op::Halt]), BUDGET),
            Err(RuntimeError {
                ip: 0,
                kind: RuntimeErrorKind::CleanupPending
            }),
            "{ctx}: ran while quarantined after {first:?}"
        );
        vm.release_all()
            .unwrap_or_else(|e| panic!("{ctx}: retry of reset failed: {e:?}"));
    }
    assert_quiescent(vm, ctx);
}

/// Run a program and clean up, returning everything the board saw.
fn run_and_reset(
    vm: &mut Vm,
    code: &[u8],
    ctx: &str,
) -> (Result<RunReport, RuntimeError>, Vec<Effect>) {
    let result = run_kept(vm, code, BUDGET);
    reset(vm, ctx);
    (result, vm.hal().trace.clone())
}

#[test]
fn every_method_every_call_every_error_fails_closed_and_recovers() {
    for (name, program) in [
        ("blink", blink()),
        ("copy_pin", copy_pin()),
        ("leaky", leaky()),
        ("network", network()),
    ] {
        let code = assemble(&program);
        let mut vm = Vm::new(FaultyHal::default());

        // The fault-free reference: the run alone, then run plus cleanup.
        let report = run_kept(&mut vm, &code, BUDGET).expect(name);
        assert_eq!(report.status, RunStatus::Halted, "{name}");
        let run_calls = vm.hal().calls.clone();
        let run_effects = vm.hal().trace.len();
        reset(&mut vm, name);
        let golden = vm.hal().trace.clone();
        let all_calls = vm.hal().calls.clone();
        vm.hal_mut().recover();

        let mut injected = 0;
        for method in METHODS {
            let total = all_calls.get(&method).copied().unwrap_or(0);
            let in_run = run_calls.get(&method).copied().unwrap_or(0);
            for nth in 1..=total + 1 {
                for (error, kind) in ERRORS {
                    let ctx = format!("{name}: {method:?} call {nth} {error:?}");
                    vm.hal_mut().recover();
                    vm.hal_mut().fault = Some((method, nth, error));

                    let result = run_kept(&mut vm, &code, BUDGET);
                    let ran = vm.hal().trace.clone();
                    if nth <= in_run {
                        injected += 1;
                        let fault = result.expect_err(&format!("{ctx}: success after a fault"));
                        assert_eq!(fault.kind, kind, "{ctx}");
                        assert!(fault.ip < code.len(), "{ctx}");
                        // The fault released everything itself, keep or no
                        // keep: nothing is left for the host to close.
                        assert_quiescent(&vm, &ctx);
                        // What ran is a strict prefix of the fault-free
                        // run, followed only by the release's closes.
                        let split = (0..=ran.len()).rev().find(|&k| {
                            k < run_effects
                                && golden.starts_with(&ran[..k])
                                && ran[k..].iter().all(is_close)
                        });
                        assert!(split.is_some(), "{ctx}: {ran:?}");
                    } else {
                        // The fault is out of reach of the program (it either
                        // never happens or hits during cleanup).
                        assert_eq!(result, Ok(report), "{ctx}");
                        assert!(golden.starts_with(&ran), "{ctx}");
                    }
                    reset(&mut vm, &ctx);

                    // Recovery: same VM, healthy board, identical behaviour.
                    vm.hal_mut().recover();
                    let (again, trace) = run_and_reset(&mut vm, &code, &ctx);
                    assert_eq!(again, Ok(report), "{ctx}: recovery");
                    assert_eq!(trace, golden, "{ctx}: recovery trace");
                }
            }
        }
        assert!(injected > 0, "{name}: sweep injected nothing");
    }
}

/// DNS exchange retries are *allowed* to succeed after a fault, so the claim
/// here is narrower: the temporary UDP socket is never lost.
#[test]
fn dns_exchange_never_leaks_its_temporary_socket() {
    let exchange = assemble(&[
        Op::PushU16(0),
        Op::PushU32(0x0808_0808),
        Op::PushU16(0x1234),
        Op::PushBytes { offset: 0, len: 3 },
        Op::PushU8(16),
        Op::PushU8(3),
        Op::PushU16(1),
        call(CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY),
        Op::Halt,
    ]);
    let module = Module {
        flags: 0,
        max_stack: 16,
        code: &exchange,
        const_pool: b"a.b",
    };
    for method in [
        Method::UdpOpen,
        Method::UdpWrite,
        Method::UdpRead,
        Method::UdpClose,
        Method::Sleep,
    ] {
        for nth in 1..=4 {
            for (error, _) in ERRORS {
                let ctx = format!("dns {method:?} call {nth} {error:?}");
                let mut vm = Vm::new(FaultyHal::default());
                vm.hal_mut().fault = Some((method, nth, error));
                let _ = vm.run_module(&module, BUDGET);
                reset(&mut vm, &ctx);
                vm.hal_mut().recover();
                let report = vm
                    .run_module(&module, BUDGET)
                    .unwrap_or_else(|e| panic!("{ctx}: {e:?}"));
                assert_eq!(report.status, RunStatus::Halted, "{ctx}");
                // The healthy run really did use a socket.
                assert!(vm.hal().calls[&Method::UdpOpen] >= 1, "{ctx}");
                reset(&mut vm, &ctx);
            }
        }
    }
}

/// A close that keeps failing must keep the VM quarantined and keep custody of
/// the token until it finally succeeds.
#[test]
fn repeatedly_failing_close_stays_quarantined_until_it_succeeds() {
    let mut vm = Vm::new(FaultyHal::default());
    run_kept(&mut vm, &assemble(&leaky()), BUDGET).expect("leaky runs");
    for attempt in 1..=5 {
        let next = vm.hal().calls.get(&Method::GpioClose).copied().unwrap_or(0) + 1;
        vm.hal_mut().fault = Some((Method::GpioClose, next, HalError::ResourceBusy));
        assert_eq!(
            vm.release_all().map_err(|e| e.kind),
            Err(RuntimeErrorKind::ResourceBusy),
            "attempt {attempt}"
        );
        assert!(!vm.hal().open.is_empty(), "attempt {attempt}");
        assert!(vm.run_code(&[0x00], BUDGET).is_err(), "attempt {attempt}");
    }
    vm.hal_mut().fault = None;
    vm.release_all().expect("healthy close");
    assert_quiescent(&vm, "after retries");
}

#[test]
fn every_instruction_budget_stops_cleanly_with_a_trace_prefix() {
    let code = assemble(&looped_blink());
    let mut vm = Vm::new(FaultyHal::default());
    let total = run_kept(&mut vm, &code, BUDGET)
        .unwrap()
        .instructions_executed;
    let golden = vm.hal().trace.clone();
    reset(&mut vm, "golden");

    // Where a budget can stop this program, worked out from its layout and
    // not from the runtime: when a sleep returns (a call that may wait), and
    // after the backward jump that ends each lap but the last (the last
    // lap's jump is not taken).
    let setup = open(2).len() as u32 + 2;
    assert_eq!(total, setup + LAPS * LAP_INSTRUCTIONS + 2);
    let mut check_points: Vec<u32> = Vec::new();
    for lap in 0..LAPS {
        let lap_start = setup + lap * LAP_INSTRUCTIONS;
        check_points.extend(SLEEP_RETURNS.map(|at| lap_start + at));
        if lap + 1 < LAPS {
            check_points.push(lap_start + LAP_INSTRUCTIONS);
        }
    }

    for budget in 0..=total + 2 {
        vm.hal_mut().recover();
        let report = run_kept(&mut vm, &code, budget).unwrap();
        // A zero budget runs nothing. Otherwise the run stops at the first
        // check point at which it has executed at least its budget, and if
        // there is none it runs to its end.
        let (status, executed) = if budget == 0 {
            (RunStatus::BudgetExceeded, 0)
        } else {
            match check_points.iter().find(|&&end| end >= budget) {
                Some(&end) => (RunStatus::BudgetExceeded, end),
                None => (RunStatus::Halted, total),
            }
        };
        assert_eq!(report.status, status, "budget {budget}");
        assert_eq!(report.instructions_executed, executed, "budget {budget}");
        assert!(golden.starts_with(&vm.hal().trace), "budget {budget}");
        // A stopped run still holds its pin; reset must give it back.
        reset(&mut vm, "budget");
    }

    // The unrolled blink has no backward jump, but it sleeps four times,
    // and a budget stops it when a sleep returns: every five instructions
    // after the three of setup. Past the last sleep nothing can stop it.
    let straight = assemble(&blink());
    let whole = run_kept(&mut vm, &straight, BUDGET)
        .unwrap()
        .instructions_executed;
    reset(&mut vm, "straight golden");
    let sleeps = [3 + 5, 3 + 10, 3 + 15, 3 + 20];
    assert_eq!(whole, 3 + 20 + 2);
    for budget in 1..whole {
        vm.hal_mut().recover();
        let report = run_kept(&mut vm, &straight, budget).unwrap();
        let (status, executed) = match sleeps.iter().find(|&&at| at >= budget) {
            Some(&at) => (RunStatus::BudgetExceeded, at),
            None => (RunStatus::Halted, whole),
        };
        assert_eq!(report.status, status, "straight {budget}");
        assert_eq!(report.instructions_executed, executed, "straight {budget}");
        reset(&mut vm, "straight");
    }

    // A loop that never ends ends at the budget.
    let spin = assemble(&[Op::JumpS8(-2)]);
    let report = vm.run_code(&spin, 1_000).unwrap();
    assert_eq!(report.status, RunStatus::BudgetExceeded);
    assert_eq!(report.instructions_executed, 1_000);

    // Slicing the same program into any step size gives the same effects.
    for step in 1..8 {
        vm.hal_mut().recover();
        let mut cursor = RunCursor::new();
        while vm
            .run_code_slice(&code, &mut cursor, step, KEPT)
            .unwrap()
            .status
            == RunStatus::BudgetExceeded
        {}
        assert_eq!(vm.hal().trace, golden, "slice {step}");
        reset(&mut vm, "slice");
    }
}

/// A board fault inside a loop is the same fault, at the same instruction,
/// however the run is cut into slices: the budget's check points move where a
/// run pauses, never what it does. And the VM recovers from it the same way.
#[test]
fn a_fault_inside_a_loop_is_the_same_fault_however_the_run_is_sliced() {
    let code = assemble(&looped_blink());
    // The fourth pin write is the low half of the second lap.
    let fault = (Method::GpioWrite, 4, HalError::BoardFault);

    let mut vm = Vm::new(FaultyHal::default());
    vm.hal_mut().fault = Some(fault);
    let mut whole = RunCursor::new();
    let error = vm
        .run_code_slice(&code, &mut whole, BUDGET, RunEnd::BACKGROUND)
        .expect_err("the fourth write fails");
    assert_eq!(error.kind, RuntimeErrorKind::BoardFault);
    let golden = vm.hal().trace.clone();
    vm.hal_mut().recover();
    reset(&mut vm, "whole");

    for step in 0..=(2 * LAP_INSTRUCTIONS + 8) {
        vm.hal_mut().recover();
        vm.hal_mut().fault = Some(fault);
        let mut cursor = RunCursor::new();
        // A zero budget never advances, so give such a run one real slice.
        let mut budgets = core::iter::once(step).chain(core::iter::repeat(step.max(1)));
        let mut slices = 0;
        let sliced = loop {
            match vm.run_code_slice(
                &code,
                &mut cursor,
                budgets.next().unwrap(),
                RunEnd::BACKGROUND,
            ) {
                Ok(report) => {
                    assert_eq!(report.status, RunStatus::BudgetExceeded, "step {step}");
                    // The fault has not happened yet. A slice that ran at
                    // all paused inside the loop, holding the pin.
                    let held = u8::from(report.instructions_executed > 0);
                    assert_eq!(report.open_handles, held, "step {step}");
                }
                Err(error) => break error,
            }
            slices += 1;
            // Four check points come before the failing write (two sleeps
            // and the end of lap one, then lap two's first sleep), and a
            // zero budget adds one slice that runs nothing.
            assert!(slices <= 5, "step {step}: the fault never arrived");
        };
        assert_eq!(sliced, error, "step {step}");
        assert_eq!(cursor, whole, "step {step}");
        assert_eq!(vm.hal().trace, golden, "step {step}");

        // Recovery: the board heals, reset closes the pin, and the same
        // program then runs to its end.
        vm.hal_mut().recover();
        reset(&mut vm, "after the fault");
        let report = vm.run_code(&code, BUDGET).expect("healthy run");
        assert_eq!(report.status, RunStatus::Halted, "step {step}");
        reset(&mut vm, "healthy");
    }
}

#[test]
fn stack_overflow_underflow_and_handle_exhaustion_are_reported() {
    let mut vm = Vm::new(FaultyHal::default());
    let kind = |vm: &mut Vm, ops: &[Op]| {
        let result = vm.run_code(&assemble(ops), BUDGET);
        reset(vm, &format!("{ops:?}"));
        result.map_err(|e| e.kind).map(|r| r.status)
    };

    // Seventeen pushes into a sixteen-slot stack.
    let overflow = vec![Op::PushTrue; 17];
    assert_eq!(
        kind(&mut vm, &overflow),
        Err(RuntimeErrorKind::StackOverflow)
    );
    assert_eq!(kind(&mut vm, &overflow[..16]), Ok(RunStatus::Halted));
    for op in [
        Op::Drop,
        Op::Dup,
        Op::Swap,
        Op::Over,
        Op::AddU32,
        Op::NezU32,
        Op::ReturnTop,
    ] {
        assert_eq!(
            kind(&mut vm, &[op]),
            Err(RuntimeErrorKind::StackUnderflow),
            "{op:?}"
        );
    }

    // A fifth open with four slots is refused before reaching the board.
    let mut ops = Vec::new();
    for pin in 0..5 {
        ops.extend(open(pin));
    }
    vm.hal_mut().recover();
    assert_eq!(kind(&mut vm, &ops), Err(RuntimeErrorKind::ResourceBusy));
    assert_eq!(vm.hal().calls[&Method::GpioOpen], 4);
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

/// Random programs, both as raw bytes and as plausible opcode sequences, on a
/// randomly faulting board.  `run_code` skips validation, so this is the
/// interpreter's own bounds checking on trial.
#[test]
fn fuzz_unvalidated_bytecode_with_random_faults_never_panics_or_leaks() {
    const SEED: u64 = 0x0BAD_C0DE_0000_0001;
    let mut rng = Rng(SEED);
    let calls: Vec<u16> = (0..=0x55).collect();
    let pool = [0x61u8; 32];
    for case in 0..20_000 {
        let ctx = format!("seed {SEED:#x} case {case}");
        let code = if case % 2 == 0 {
            (0..rng.below(64)).map(|_| rng.below(256) as u8).collect()
        } else {
            let mut ops = Vec::new();
            if case % 4 == 1 {
                ops.extend(open(rng.below(4) as u16));
            }
            for _ in 0..rng.below(32) {
                ops.push(match rng.below(14) {
                    0 => Op::PushU8(rng.below(40) as u8),
                    1 => Op::PushU16(rng.below(100) as u16),
                    2 => Op::PushU32(rng.below(u64::MAX) as u32),
                    3 => Op::PushTrue,
                    4 => Op::Dup,
                    5 => Op::Swap,
                    6 => Op::Over,
                    7 => Op::Drop,
                    8 => Op::PushBytes {
                        offset: rng.below(40) as u16,
                        len: rng.below(40) as u8,
                    },
                    9 => Op::JumpIfTrueS8(rng.below(256) as u8 as i8),
                    10 => Op::LocalSet(rng.below(10) as u8),
                    11 => Op::LocalGet(rng.below(10) as u8),
                    _ => call(calls[rng.below(calls.len() as u64) as usize]),
                });
            }
            assemble(&ops)
        };
        let mut vm = Vm::new(FaultyHal::default());
        let method = METHODS[rng.below(METHODS.len() as u64) as usize];
        let error = ERRORS[rng.below(4) as usize].0;
        vm.hal_mut().fault = Some((method, 1 + rng.below(3) as u32, error));
        let module = Module {
            flags: 0,
            max_stack: 16,
            code: &code,
            const_pool: &pool,
        };
        let _ = vm.run_module(&module, 200);
        let _ = vm.run_code(&code, 200);
        reset(&mut vm, &ctx);
    }
}
