//! # P10: every run that must release leaves the board in the safe state
//!
//! BVM22, "Run-time faults and release", gives one table for what a run's
//! end releases:
//!
//! | how the run ended                     | released                     |
//! |---------------------------------------|------------------------------|
//! | a fault (keep ignored)                | everything                   |
//! | `BudgetExceeded`, foreground          | everything                   |
//! | `BudgetExceeded`, background          | nothing (it is a pause)      |
//! | a halt without keep                   | everything                   |
//! | a halt with keep                      | nothing                      |
//!
//! "Everything" is every GPIO handle, every bus handle (I²C, SPI, UART,
//! CAN), every pin a `pwm.write` or `dac.write_u12` drove, and the LED
//! matrix if a `led_matrix.frame` drove it. This file checks that table
//! against a HAL that models the board's electrical state, not a list of
//! calls: [`PinHal`] knows, for every pin and controller, whether it is
//! driven or attached right now. "Released" means that model is empty, and
//! the runtime holds nothing and has an empty stack.
//!
//! The HAL injects each `HalError` at each call, including the release's
//! own calls. A failing `pwm.write`, `dac.write_u12` or `led_matrix.frame`
//! drives its output first and then reports the error, as a driver that
//! fails half way would: the runtime records the pin *before* the call, so
//! the release still undrives it. A failing release leaves its resource
//! recorded and every run refused until a retry (the host's `RESET_VM`)
//! completes it.
//!
//! Programs are drawn from a fixed menu of steps that open or drive every
//! resource kind, in seeded random orders, ending in a halt, a loop (to
//! reach the budget) or a fault the VM itself detects. A failure message
//! carries the seed and the case.

use std::collections::{BTreeMap, BTreeSet};

use board_vm_ir::{encode_op, CapabilitySet, Op, *};
use board_vm_runtime::{
    BoardHal, GpioMode, HalError, Level, RunCursor, RunEnd, RunReport, RunStatus, Runtime,
    RuntimeError, RuntimeErrorKind,
};

const ERRORS: [HalError; 4] = [
    HalError::InvalidPin,
    HalError::UnsupportedMode,
    HalError::ResourceBusy,
    HalError::BoardFault,
];

/// The electrical state of one pin that is not in the safe state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pin {
    Gpio,
    Pwm,
    Dac,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Bus {
    I2c,
    Spi,
    Uart,
    Can,
}

/// A board whose every pin and controller state is observable.
#[derive(Default)]
struct PinHal {
    /// Pins not in the safe state.
    pins: BTreeMap<u16, Pin>,
    /// GPIO token -> pin.
    gpio: BTreeMap<u32, u16>,
    /// Bus token -> the controller it attached.
    buses: BTreeMap<u32, Bus>,
    matrix: bool,
    next_token: u32,
    /// Every call, counted from 0; the call with index `fail_at` fails.
    calls: u32,
    fail_at: Option<(u32, HalError)>,
    /// Release and close calls made (program closes included).
    releases: u32,
    /// Calls the HAL could not attribute to anything it handed out.
    misuse: BTreeSet<u32>,
    /// What `capabilities()` answers instead of the full set, if set.
    capabilities: Option<CapabilitySet>,
}

impl PinHal {
    fn enter(&mut self) -> Result<(), HalError> {
        let index = self.calls;
        self.calls += 1;
        match self.fail_at {
            Some((at, error)) if at == index => Err(error),
            _ => Ok(()),
        }
    }

    fn token(&mut self) -> u32 {
        self.next_token += 1;
        self.next_token
    }

    fn open_bus(&mut self, bus: Bus) -> Result<u32, HalError> {
        self.enter()?;
        let token = self.token();
        self.buses.insert(token, bus);
        Ok(token)
    }

    fn use_bus(&mut self, token: u32, bus: Bus) -> Result<(), HalError> {
        self.enter()?;
        if self.buses.get(&token) != Some(&bus) {
            self.misuse.insert(token);
        }
        Ok(())
    }

    fn close_bus(&mut self, token: u32, bus: Bus) -> Result<(), HalError> {
        self.releases += 1;
        self.enter()?;
        if self.buses.remove(&token) != Some(bus) {
            self.misuse.insert(token);
        }
        Ok(())
    }

    /// Drive `pin` as `state`, then report the injected error if this call
    /// is the failing one: the output is on either way.
    fn drive(&mut self, pin: u16, state: Pin) -> Result<(), HalError> {
        self.pins.insert(pin, state);
        self.enter()
    }

    fn release_pin(&mut self, pin: u16, state: Pin) -> Result<(), HalError> {
        self.releases += 1;
        self.enter()?;
        if self.pins.get(&pin) == Some(&state) {
            self.pins.remove(&pin);
        }
        Ok(())
    }

    /// How many resources are still out: GPIO handles, bus handles, PWM
    /// and DAC pins, and the matrix.
    fn outstanding(&self) -> usize {
        let outputs = self.pins.values().filter(|pin| **pin != Pin::Gpio).count();
        self.gpio.len() + self.buses.len() + outputs + usize::from(self.matrix)
    }

    fn is_safe(&self) -> bool {
        self.pins.is_empty() && self.gpio.is_empty() && self.buses.is_empty() && !self.matrix
    }
}

impl BoardHal for PinHal {
    const PIN_COUNT: u16 = 40;

    fn capabilities(&self) -> CapabilitySet {
        if let Some(capabilities) = self.capabilities {
            return capabilities;
        }
        CapabilitySet::blink_mvp()
            .with_pwm()
            .with_dac()
            .with_led_matrix()
            .with_i2c()
            .with_spi()
            .with_uart()
            .with_can()
    }

    fn gpio_open(&mut self, pin: u16, _mode: GpioMode) -> Result<u32, HalError> {
        // A port's failing open attaches nothing (its own contract test).
        self.enter()?;
        let token = self.token();
        self.gpio.insert(token, pin);
        self.pins.insert(pin, Pin::Gpio);
        Ok(token)
    }
    fn gpio_write(&mut self, token: u32, _level: Level) -> Result<(), HalError> {
        self.enter()?;
        if !self.gpio.contains_key(&token) {
            self.misuse.insert(token);
        }
        Ok(())
    }
    fn gpio_read(&mut self, _token: u32) -> Result<Level, HalError> {
        self.enter()?;
        Ok(Level::Low)
    }
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        self.releases += 1;
        self.enter()?;
        match self.gpio.remove(&token) {
            Some(pin) => {
                self.pins.remove(&pin);
            }
            None => {
                self.misuse.insert(token);
            }
        }
        Ok(())
    }
    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        self.enter()
    }
    fn now_ms(&self) -> u32 {
        0
    }

    fn pwm_write(&mut self, pin: u16, _duty: u16) -> Result<(), HalError> {
        self.drive(pin, Pin::Pwm)
    }
    fn dac_write_u12(&mut self, pin: u16, _sample: u16) -> Result<(), HalError> {
        self.drive(pin, Pin::Dac)
    }
    fn led_matrix_frame(&mut self, _frame: [u32; 3]) -> Result<(), HalError> {
        self.matrix = true;
        self.enter()
    }
    fn i2c_open(&mut self, _bus: u16) -> Result<u32, HalError> {
        self.open_bus(Bus::I2c)
    }
    fn i2c_write_u8(&mut self, token: u32, _address: u16, _byte: u8) -> Result<(), HalError> {
        self.use_bus(token, Bus::I2c)
    }
    fn spi_open(&mut self, _bus: u16) -> Result<u32, HalError> {
        self.open_bus(Bus::Spi)
    }
    fn uart_open(&mut self, _bus: u16) -> Result<u32, HalError> {
        self.open_bus(Bus::Uart)
    }
    fn uart_write(&mut self, token: u32, _byte: u8) -> Result<(), HalError> {
        self.use_bus(token, Bus::Uart)
    }
    fn can_open(&mut self, _bus: u16) -> Result<u32, HalError> {
        self.open_bus(Bus::Can)
    }
    fn can_write(&mut self, token: u32, _byte: u8) -> Result<(), HalError> {
        self.use_bus(token, Bus::Can)
    }

    // The release operations under test.
    fn pwm_release(&mut self, pin: u16) -> Result<(), HalError> {
        self.release_pin(pin, Pin::Pwm)
    }
    fn dac_release(&mut self, pin: u16) -> Result<(), HalError> {
        self.release_pin(pin, Pin::Dac)
    }
    fn led_matrix_release(&mut self) -> Result<(), HalError> {
        self.releases += 1;
        self.enter()?;
        self.matrix = false;
        Ok(())
    }
    fn i2c_close(&mut self, token: u32) -> Result<(), HalError> {
        self.close_bus(token, Bus::I2c)
    }
    fn spi_close(&mut self, token: u32) -> Result<(), HalError> {
        self.close_bus(token, Bus::Spi)
    }
    fn uart_close(&mut self, token: u32) -> Result<(), HalError> {
        self.close_bus(token, Bus::Uart)
    }
    fn can_close(&mut self, token: u32) -> Result<(), HalError> {
        self.close_bus(token, Bus::Can)
    }
    /// The runtime never calls the hook itself: only an image with no host
    /// does, after a failed release (tested with each port).
    fn fault_stop(&mut self) {
        panic!("the runtime called the fault-stop hook");
    }
}

type Vm = Runtime<PinHal, 16, 8>;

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

/// One step of a generated program. Each leaves the stack as it found it;
/// a handle goes into its own local, so the steps combine in any order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Gpio,
    Pwm,
    Dac,
    Matrix,
    I2c,
    Spi,
    Uart,
    Can,
    Sleep,
}

const STEPS: [Step; 9] = [
    Step::Gpio,
    Step::Pwm,
    Step::Dac,
    Step::Matrix,
    Step::I2c,
    Step::Spi,
    Step::Uart,
    Step::Can,
    Step::Sleep,
];

/// How a generated program ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tail {
    Halt,
    /// A jump to itself: only the budget stops it.
    Spin,
    /// A `pwm.write` with a boolean pin: the VM's own `TypeMismatch`.
    TypeFault,
}

fn step_ops(step: Step) -> Vec<Op> {
    match step {
        Step::Gpio => vec![
            Op::PushU16(2),
            Op::PushU8(1),
            call(CAP_GPIO_OPEN),
            Op::Dup,
            Op::PushTrue,
            call(CAP_GPIO_WRITE),
            Op::LocalSet(0),
        ],
        Step::Pwm => vec![Op::PushU16(3), Op::PushU16(512), call(CAP_PWM_WRITE)],
        Step::Dac => vec![Op::PushU16(4), Op::PushU16(2048), call(CAP_DAC_WRITE_U12)],
        Step::Matrix => vec![
            Op::PushU32(1),
            Op::PushU32(2),
            Op::PushU32(3),
            call(CAP_LED_MATRIX_FRAME),
        ],
        Step::I2c => vec![
            Op::PushU16(0),
            call(CAP_I2C_OPEN),
            Op::Dup,
            Op::PushU16(0x40),
            Op::PushU8(7),
            call(CAP_I2C_WRITE_U8),
            Op::LocalSet(1),
        ],
        Step::Spi => vec![Op::PushU16(0), call(CAP_SPI_OPEN), Op::LocalSet(2)],
        Step::Uart => vec![
            Op::PushU16(0),
            call(CAP_UART_OPEN),
            Op::Dup,
            Op::PushU8(9),
            call(CAP_UART_WRITE),
            Op::LocalSet(3),
        ],
        Step::Can => vec![
            Op::PushU16(0),
            call(CAP_CAN_OPEN),
            Op::Dup,
            Op::PushU8(5),
            call(CAP_CAN_WRITE),
            Op::LocalSet(4),
        ],
        Step::Sleep => vec![Op::PushU16(1), call(CAP_TIME_SLEEP_MS)],
    }
}

fn program(steps: &[Step], tail: Tail) -> Vec<u8> {
    let mut ops: Vec<Op> = steps.iter().flat_map(|&step| step_ops(step)).collect();
    match tail {
        Tail::Halt => ops.push(Op::Halt),
        Tail::Spin => ops.push(Op::JumpS8(-2)),
        Tail::TypeFault => ops.extend([Op::PushTrue, Op::PushU16(1), call(CAP_PWM_WRITE)]),
    }
    assemble(&ops)
}

/// xorshift64, seeded: every run of this file is the same.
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

/// The four ways a run can be asked to end.
const ENDS: [RunEnd; 4] = [
    RunEnd {
        background: false,
        keep: false,
    },
    RunEnd {
        background: false,
        keep: true,
    },
    RunEnd {
        background: true,
        keep: false,
    },
    RunEnd {
        background: true,
        keep: true,
    },
];

/// Whether BVM22's table releases everything for this ending.
fn must_release(result: &Result<RunReport, RuntimeError>, end: RunEnd) -> bool {
    match result {
        Err(_) => true,
        Ok(report) => match report.status {
            RunStatus::Halted => !end.keep,
            RunStatus::BudgetExceeded => !end.background,
            RunStatus::Faulted => true,
        },
    }
}

fn assert_released(vm: &Vm, ctx: &str) {
    let hal = vm.hal();
    assert!(
        hal.is_safe(),
        "{ctx}: not in the safe state: pins {:?}, gpio {:?}, buses {:?}, matrix {}",
        hal.pins,
        hal.gpio,
        hal.buses,
        hal.matrix
    );
    assert!(!vm.holds_resources(), "{ctx}: the runtime still records");
    assert_eq!(vm.stack_depth(), 0, "{ctx}: the stack was not emptied");
    assert!(!vm.cleanup_pending(), "{ctx}: release still pending");
}

/// Run one case and check the release table; then leave the board clean
/// and check a valid module runs.
fn check(vm: &mut Vm, code: &[u8], budget: u32, end: RunEnd, ctx: &str) {
    let releases_before = vm.hal().releases;
    let result = vm.run_code_slice(code, &mut RunCursor::new(), budget, end);
    assert!(
        vm.hal().misuse.is_empty(),
        "{ctx}: misuse {:?}",
        vm.hal().misuse
    );
    let failed_release = matches!(
        result,
        Err(RuntimeError {
            kind: RuntimeErrorKind::CleanupFailed,
            ..
        })
    );
    if failed_release {
        // The resource whose release failed stays recorded and nothing
        // runs until a retry completes the release. Every other resource
        // was released in the same pass: one injected failure leaves
        // exactly one resource out.
        assert!(vm.cleanup_pending() && vm.holds_resources(), "{ctx}");
        assert_eq!(vm.hal().outstanding(), 1, "{ctx}: the pass stopped early");
        assert_eq!(
            vm.run_code_slice(&assemble(&[Op::Halt]), &mut RunCursor::new(), 1, end)
                .unwrap_err()
                .kind,
            RuntimeErrorKind::CleanupPending,
            "{ctx}: ran while the release was pending"
        );
        vm.release_all()
            .unwrap_or_else(|error| panic!("{ctx}: the retry failed: {error:?}"));
        assert_released(vm, ctx);
    } else if must_release(&result, end) {
        assert_released(vm, ctx);
    } else {
        // A pause or a halt with keep: no release call was made, and what
        // the program holds is still recorded.
        assert_eq!(
            vm.hal().releases,
            releases_before,
            "{ctx}: {result:?} released something"
        );
        if !vm.hal().is_safe() {
            assert!(vm.holds_resources(), "{ctx}: outputs on but not recorded");
        }
        // The host's STOP or RESET_VM. The injected fault may land in it:
        // then the release is pending and the retry completes it.
        if vm.release_all().is_err() {
            assert!(vm.cleanup_pending(), "{ctx}");
            vm.release_all()
                .unwrap_or_else(|error| panic!("{ctx}: the retry failed: {error:?}"));
        }
        assert_released(vm, ctx);
    }
    // Then a valid module runs, with no injected fault left to hit.
    vm.hal_mut().fail_at = None;
    let report = vm
        .run_code_slice(
            &assemble(&[Op::Halt]),
            &mut RunCursor::new(),
            10,
            RunEnd::FOREGROUND,
        )
        .unwrap_or_else(|error| panic!("{ctx}: the next run was refused: {error:?}"));
    assert_eq!(report.status, RunStatus::Halted, "{ctx}");
}

/// Every injected error at every call of `code`, for every ending.
fn sweep(code: &[u8], label: &str) -> usize {
    let mut cases = 0;
    for end in ENDS {
        for budget in [3, 10_000] {
            // How many calls the fault-free run and its release make.
            let mut vm = Vm::new(PinHal::default());
            check(
                &mut vm,
                code,
                budget,
                end,
                &format!("{label} {end:?} {budget}"),
            );
            let calls = vm.hal().calls;
            for at in 0..calls {
                for error in ERRORS {
                    let ctx = format!("{label} {end:?} budget {budget} call {at} {error:?}");
                    let mut vm = Vm::new(PinHal {
                        fail_at: Some((at, error)),
                        ..PinHal::default()
                    });
                    check(&mut vm, code, budget, end, &ctx);
                    cases += 1;
                }
            }
        }
    }
    cases
}

#[test]
fn a_program_using_every_resource_is_released_by_every_ending() {
    for tail in [Tail::Halt, Tail::Spin, Tail::TypeFault] {
        let code = program(&STEPS, tail);
        assert!(sweep(&code, &format!("{tail:?}")) > 0);
    }
}

#[test]
fn generated_programs_are_released_by_every_ending() {
    let mut rng = Rng(0x5EED_0010);
    let mut cases = 0;
    for case in 0..60 {
        let seed = rng.0;
        let len = 1 + rng.below(6) as usize;
        let steps: Vec<Step> = (0..len)
            .map(|_| STEPS[rng.below(STEPS.len() as u64) as usize])
            .collect();
        let tail = [Tail::Halt, Tail::Spin, Tail::TypeFault][rng.below(3) as usize];
        // A step repeated opens the same pin or bus again: the runtime
        // refuses that with ResourceBusy before the HAL hears of it, and the
        // fault releases the first open.
        let label = format!("case {case} seed {seed:#x} {steps:?} {tail:?}");
        cases += sweep(&program(&steps, tail), &label);
    }
    assert!(cases > 1_000, "{cases} cases");
}

#[test]
fn pwm_and_dac_beyond_pin_count_are_refused_before_the_hal() {
    for (id, name) in [(CAP_PWM_WRITE, "pwm"), (CAP_DAC_WRITE_U12, "dac")] {
        for pin in [PinHal::PIN_COUNT, PinHal::PIN_COUNT + 1, u16::MAX] {
            let mut vm = Vm::new(PinHal::default());
            let code = assemble(&[Op::PushU16(pin), Op::PushU16(1), call(id), Op::Halt]);
            let error = vm
                .run_code_slice(&code, &mut RunCursor::new(), 10, RunEnd::FOREGROUND)
                .unwrap_err();
            assert_eq!(error.kind, RuntimeErrorKind::InvalidPin, "{name} {pin}");
            assert_eq!(vm.hal().calls, 0, "{name} {pin}: the HAL was called");
        }
        // The last pin below the count is accepted, recorded and released.
        let mut vm = Vm::new(PinHal::default());
        let last = PinHal::PIN_COUNT - 1;
        let code = assemble(&[Op::PushU16(last), Op::PushU16(1), call(id), Op::Halt]);
        vm.run_code_slice(&code, &mut RunCursor::new(), 10, RunEnd::FOREGROUND)
            .unwrap();
        assert_released(&vm, name);
        assert_eq!(vm.hal().releases, 1, "{name}: one release of pin {last}");
    }
}

#[test]
fn a_halt_with_keep_keeps_everything_recorded_until_the_host_releases() {
    let mut vm = Vm::new(PinHal::default());
    let code = program(&STEPS, Tail::Halt);
    let keep = RunEnd {
        background: false,
        keep: true,
    };
    let report = vm
        .run_code_slice(&code, &mut RunCursor::new(), 10_000, keep)
        .unwrap();
    assert_eq!(report.status, RunStatus::Halted);
    assert_eq!(report.open_handles, 5);
    let hal = vm.hal();
    assert_eq!(hal.releases, 0);
    assert_eq!(hal.gpio.len(), 1);
    assert_eq!(hal.buses.len(), 4);
    assert!(hal.matrix);
    assert_eq!(hal.pins.get(&3), Some(&Pin::Pwm));
    assert_eq!(hal.pins.get(&4), Some(&Pin::Dac));
    assert!(vm.holds_resources());
    // The host's STOP or RESET_VM: one pass releases all of it.
    vm.release_all().unwrap();
    assert_released(&vm, "after release_all");
    assert_eq!(vm.hal().releases, 8);
}

/// BVM22, "A second open of a live pin or bus": refused with
/// `ResourceBusy` before the HAL is called, so a failing second open can
/// never release the first handle's pin. That holds across runs (a handle a
/// halt kept) as well as within one. Another pin or bus opens; the same one
/// opens again once the first is closed or released.
#[test]
fn a_second_open_of_a_live_pin_or_bus_is_refused_before_the_hal() {
    let opens: [(&str, Vec<Op>); 5] = [
        ("gpio", vec![Op::PushU8(1), call(CAP_GPIO_OPEN)]),
        ("i2c", vec![call(CAP_I2C_OPEN)]),
        ("spi", vec![call(CAP_SPI_OPEN)]),
        ("uart", vec![call(CAP_UART_OPEN)]),
        ("can", vec![call(CAP_CAN_OPEN)]),
    ];
    let keep = RunEnd {
        background: false,
        keep: true,
    };
    for (name, open) in opens {
        let open_on = |resource: u16| {
            let mut ops = vec![Op::PushU16(resource)];
            ops.extend(open.iter().copied());
            ops
        };
        let run = |vm: &mut Vm, ops: &[Op], end: RunEnd| {
            vm.run_code_slice(&assemble(ops), &mut RunCursor::new(), 100, end)
        };
        // The same resource twice in one run: the second open is refused at
        // its own offset, the HAL saw one open, and the fault released it.
        let mut ops = open_on(2);
        ops.push(Op::LocalSet(0));
        ops.extend(open_on(2));
        let call_at = assemble(&ops).len() - assemble(&ops[ops.len() - 1..]).len();
        ops.push(Op::Halt);
        let mut vm = Vm::new(PinHal::default());
        let error = run(&mut vm, &ops, RunEnd::FOREGROUND).unwrap_err();
        assert_eq!(error.kind, RuntimeErrorKind::ResourceBusy, "{name}");
        assert_eq!(error.ip, call_at, "{name}: the second open's offset");
        assert_eq!(vm.hal().calls, 2, "{name}: one open and its release");
        assert_released(&vm, name);

        // Across runs: a halt with keep holds it; the next run's open of the
        // same resource is refused without a HAL call, another one opens.
        let mut vm = Vm::new(PinHal::default());
        let mut first = open_on(2);
        first.extend([Op::LocalSet(0), Op::Halt]);
        run(&mut vm, &first, keep).unwrap();
        let calls = vm.hal().calls;
        let error = run(&mut vm, &first, keep).unwrap_err();
        assert_eq!(error.kind, RuntimeErrorKind::ResourceBusy, "{name}");
        assert_eq!(vm.hal().calls, calls + 1, "{name}: only the release");
        assert_released(&vm, name);
        let mut other = open_on(3);
        other.extend([Op::LocalSet(0), Op::Halt]);
        run(&mut vm, &first, keep).unwrap();
        assert_eq!(
            run(&mut vm, &other, keep).unwrap().status,
            RunStatus::Halted
        );
        // Released, the same resource opens again.
        vm.release_all().unwrap();
        assert_eq!(
            run(&mut vm, &first, keep).unwrap().status,
            RunStatus::Halted
        );
    }
    // A GPIO handle the program closed frees its pin within the run.
    let mut ops = vec![Op::PushU16(2), Op::PushU8(1), call(CAP_GPIO_OPEN)];
    ops.push(call(CAP_GPIO_CLOSE));
    ops.extend([Op::PushU16(2), Op::PushU8(1), call(CAP_GPIO_OPEN), Op::Halt]);
    let mut vm = Vm::new(PinHal::default());
    let report = vm
        .run_code_slice(
            &assemble(&ops),
            &mut RunCursor::new(),
            100,
            RunEnd::FOREGROUND,
        )
        .unwrap();
    assert_eq!(report.status, RunStatus::Halted);
}

/// A paused background run whose resume fails validation (the board's
/// capabilities changed under it) is over, so it is released like a fault
/// and its cursor reset; a new run that fails validation changes nothing.
#[test]
fn a_resume_refused_by_validation_releases_the_paused_run() {
    use board_vm_ir::{parse_module, MODULE_MAGIC, MODULE_VERSION};
    let code = program(&[Step::Gpio, Step::Pwm], Tail::Spin);
    let mut bytes = MODULE_MAGIC.to_vec();
    bytes.extend([MODULE_VERSION, 0, 8, 0, code.len() as u8]);
    bytes.extend_from_slice(&code);
    bytes.push(0);
    let module = parse_module(&bytes).unwrap();
    let background = RunEnd {
        background: true,
        keep: false,
    };
    let mut vm = Vm::new(PinHal::default());
    let mut cursor = RunCursor::new();
    let report = vm
        .run_module_slice(&module, &mut cursor, 40, background)
        .unwrap();
    assert_eq!(report.status, RunStatus::BudgetExceeded);
    assert!(vm.holds_resources() && !vm.hal().is_safe());
    // The board no longer offers GPIO: the resume is refused and released.
    vm.hal_mut().capabilities = Some(CapabilitySet::empty());
    let error = vm
        .run_module_slice(&module, &mut cursor, 40, background)
        .unwrap_err();
    assert_eq!(error.kind, RuntimeErrorKind::ValidationFailed);
    assert_eq!(cursor, RunCursor::new(), "the refused resume is over");
    assert_released(&vm, "refused resume");
    // A fresh run refused by validation leaves a kept state alone.
    vm.hal_mut().capabilities = None;
    let keep = RunEnd {
        background: false,
        keep: true,
    };
    let held = assemble(&[
        Op::PushU16(2),
        Op::PushU8(1),
        call(CAP_GPIO_OPEN),
        Op::LocalSet(0),
        Op::Halt,
    ]);
    vm.run_code_slice(&held, &mut RunCursor::new(), 10, keep)
        .unwrap();
    vm.hal_mut().capabilities = Some(CapabilitySet::empty());
    let releases = vm.hal().releases;
    let error = vm
        .run_module_slice(&module, &mut RunCursor::new(), 40, keep)
        .unwrap_err();
    assert_eq!(error.kind, RuntimeErrorKind::ValidationFailed);
    assert_eq!(vm.hal().releases, releases, "a refused new run released");
    assert!(vm.holds_resources());
}
