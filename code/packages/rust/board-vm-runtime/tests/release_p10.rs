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
//! reach the budget) or a fault the VM itself detects. The menu covers
//! several GPIO pins (2, 7 and 8, across a byte of the bitmap), PWM and DAC
//! outputs on either side of a byte boundary (15 and 16), two PWM duties on
//! one pin (20; PWM and DAC on one pin are two owners and refused, see
//! `a_second_owner_of_a_pin_is_refused_and_the_first_is_still_released`),
//! every bus, TCP and UDP sockets, and a DNS exchange (whose socket
//! is the runtime's own, not a handle). A failure message carries the seed
//! and the case.
//!
//! Besides each `HalError`, the HAL injects one more failure: an open whose
//! own undoing fails too. By the failing-open contract the port then runs
//! its fault-stop hook and answers `BoardFault`; the tokens it handed out
//! are stopped, and closing one is `Ok` (releasing what is no longer driven
//! is `Ok`, BVM22's release contract).
//!
//! Each case also checks the run's cursor and offsets: a fault or a
//! foreground budget stop discards the cursor, a background pause keeps
//! it, and a `CleanupFailed` reports the offset where the run stopped.

use std::collections::{BTreeMap, BTreeSet};

use board_vm_ir::{encode_op, CapabilitySet, Op, *};
use board_vm_runtime::{
    BoardHal, ByteBuffer, GpioMode, HalError, Level, RunCursor, RunEnd, RunReport, RunStatus,
    Runtime, RuntimeError, RuntimeErrorKind,
};

/// What the injected call does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    /// The call answers this error (an output it drives is on first).
    Error(HalError),
    /// An open whose undoing fails as well: the port runs its fault-stop
    /// hook and answers `BoardFault`. On any other call, `BoardFault`.
    OpenAndUndo,
}

const FAILURES: [Failure; 5] = [
    Failure::Error(HalError::InvalidPin),
    Failure::Error(HalError::UnsupportedMode),
    Failure::Error(HalError::ResourceBusy),
    Failure::Error(HalError::BoardFault),
    Failure::OpenAndUndo,
];

/// The electrical state of one pin that is not in the safe state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Socket {
    Tcp,
    Udp,
    /// A UDP socket to port 53: the DNS exchange's own.
    Dns,
}

/// A board whose every pin and controller state is observable.
#[derive(Default)]
struct PinHal {
    /// (pin, how it is driven) for every pin output not in the safe state.
    /// One pin can carry a PWM and a DAC output at once.
    pins: BTreeSet<(u16, Pin)>,
    /// GPIO token -> pin.
    gpio: BTreeMap<u32, u16>,
    /// Bus token -> the controller it attached.
    buses: BTreeMap<u32, Bus>,
    /// Socket token -> what it is.
    sockets: BTreeMap<u32, Socket>,
    /// Tokens whose pins or controller the port's own fault-stop hook
    /// undrove: closing one is `Ok` and touches nothing.
    stopped: BTreeSet<u32>,
    matrix: bool,
    next_token: u32,
    /// Every call, counted from 0; the call with index `fail_at` fails.
    calls: u32,
    fail_at: Option<(u32, Failure)>,
    /// A failing `pwm.write`, `dac.write_u12` or `led_matrix.frame` fails
    /// before it drives anything (default: after).
    fail_before_drive: bool,
    /// A release of something not driven answers `BoardFault`: a HAL that
    /// breaks BVM22's release contract, for the control test only.
    strict_release: bool,
    /// How many times the runtime called the fault-stop hook.
    fault_stops: u32,
    /// The fault-stop hook's own releases fail: it changes nothing and
    /// answers `false`.
    stop_fails: bool,
    /// Release and close calls made (program closes included).
    releases: u32,
    /// Calls the HAL could not attribute to anything it handed out.
    misuse: BTreeSet<u32>,
    /// What `capabilities()` answers instead of the full set, if set.
    capabilities: Option<CapabilitySet>,
}

impl PinHal {
    /// The injected failure, if this call is the failing one.
    fn failure(&mut self) -> Option<Failure> {
        let index = self.calls;
        self.calls += 1;
        match self.fail_at {
            Some((at, failure)) if at == index => Some(failure),
            _ => None,
        }
    }

    fn enter(&mut self) -> Result<(), HalError> {
        match self.failure() {
            None => Ok(()),
            Some(Failure::Error(error)) => Err(error),
            Some(Failure::OpenAndUndo) => Err(HalError::BoardFault),
        }
    }

    /// Enter an open. An `OpenAndUndo` failure is the double failure of
    /// the failing-open contract: the port's fault-stop hook runs.
    fn enter_open(&mut self) -> Result<(), HalError> {
        match self.failure() {
            None => Ok(()),
            Some(Failure::Error(error)) => Err(error),
            Some(Failure::OpenAndUndo) => {
                self.stop_everything();
                Err(HalError::BoardFault)
            }
        }
    }

    /// The port's own fault-stop hook: every pin and controller undriven,
    /// every token it handed out for them stopped. Sockets are not pins.
    fn stop_everything(&mut self) {
        self.pins.clear();
        self.stopped.extend(self.gpio.keys().copied());
        self.stopped.extend(self.buses.keys().copied());
        self.gpio.clear();
        self.buses.clear();
        self.matrix = false;
    }

    fn token(&mut self) -> u32 {
        self.next_token += 1;
        self.next_token
    }

    fn open_bus(&mut self, bus: Bus) -> Result<u32, HalError> {
        self.enter_open()?;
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
        if self.stopped.remove(&token) {
            return Ok(());
        }
        if self.buses.remove(&token) != Some(bus) {
            self.misuse.insert(token);
        }
        Ok(())
    }

    /// Drive `pin` as `state`, then report the injected error if this call
    /// is the failing one: the output is on either way, unless the HAL
    /// fails before driving.
    fn drive(&mut self, pin: u16, state: Pin) -> Result<(), HalError> {
        if !self.fail_before_drive {
            self.pins.insert((pin, state));
        }
        self.enter()?;
        self.pins.insert((pin, state));
        Ok(())
    }

    /// Release one output. Releasing one that is not driven is `Ok`
    /// (BVM22's release contract), unless the HAL is the strict control.
    fn release_pin(&mut self, pin: u16, state: Pin) -> Result<(), HalError> {
        self.releases += 1;
        self.enter()?;
        if !self.pins.remove(&(pin, state)) && self.strict_release {
            return Err(HalError::BoardFault);
        }
        Ok(())
    }

    fn open_socket(&mut self, socket: Socket) -> Result<u32, HalError> {
        self.enter()?;
        let token = self.token();
        self.sockets.insert(token, socket);
        Ok(token)
    }

    fn use_socket(&mut self, token: u32) -> Result<(), HalError> {
        self.enter()?;
        if !self.sockets.contains_key(&token) {
            self.misuse.insert(token);
        }
        Ok(())
    }

    fn close_socket(&mut self, token: u32) -> Result<(), HalError> {
        // The DNS exchange closes its own socket inside the call, as part
        // of the program: that close is not a release.
        if self.sockets.get(&token) != Some(&Socket::Dns) {
            self.releases += 1;
        }
        self.enter()?;
        if self.sockets.remove(&token).is_none() {
            self.misuse.insert(token);
        }
        Ok(())
    }

    /// How many resources are still out: GPIO handles, bus handles,
    /// sockets, PWM and DAC outputs, and the matrix.
    fn outstanding(&self) -> usize {
        let outputs = self
            .pins
            .iter()
            .filter(|(_, pin)| *pin != Pin::Gpio)
            .count();
        self.gpio.len() + self.buses.len() + self.sockets.len() + outputs + usize::from(self.matrix)
    }

    fn is_safe(&self) -> bool {
        self.pins.is_empty()
            && self.gpio.is_empty()
            && self.buses.is_empty()
            && self.sockets.is_empty()
            && self.stopped.is_empty()
            && !self.matrix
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
            .with_network_tcp()
            .with_network_udp()
            .with_network_dns()
    }

    fn gpio_open(&mut self, pin: u16, _mode: GpioMode) -> Result<u32, HalError> {
        // A port's failing open attaches nothing (its own contract test),
        // or, if its undoing failed too, has run its fault-stop hook.
        self.enter_open()?;
        let token = self.token();
        self.gpio.insert(token, pin);
        self.pins.insert((pin, Pin::Gpio));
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
        if self.stopped.remove(&token) {
            return Ok(());
        }
        match self.gpio.remove(&token) {
            Some(pin) => {
                self.pins.remove(&(pin, Pin::Gpio));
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

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
    }

    fn pwm_write(&mut self, pin: u16, _duty: u16) -> Result<(), HalError> {
        self.drive(pin, Pin::Pwm)
    }
    fn dac_write_u12(&mut self, pin: u16, _sample: u16) -> Result<(), HalError> {
        self.drive(pin, Pin::Dac)
    }
    fn led_matrix_frame(&mut self, _frame: [u32; 3]) -> Result<(), HalError> {
        if !self.fail_before_drive {
            self.matrix = true;
        }
        self.enter()?;
        self.matrix = true;
        Ok(())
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
        if !self.matrix && self.strict_release {
            return Err(HalError::BoardFault);
        }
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

    fn network_tcp_open(&mut self, _interface: u16, _ip: u32, _port: u16) -> Result<u32, HalError> {
        self.open_socket(Socket::Tcp)
    }
    fn network_tcp_write(&mut self, token: u32, _byte: u8) -> Result<(), HalError> {
        self.use_socket(token)
    }
    fn network_tcp_close(&mut self, token: u32) -> Result<(), HalError> {
        self.close_socket(token)
    }
    fn network_udp_open(&mut self, _interface: u16, _ip: u32, port: u16) -> Result<u32, HalError> {
        self.open_socket(if port == 53 { Socket::Dns } else { Socket::Udp })
    }
    fn network_udp_write(&mut self, token: u32, _byte: u8) -> Result<(), HalError> {
        self.use_socket(token)
    }
    fn network_udp_write_bytes(&mut self, token: u32, _bytes: &[u8]) -> Result<(), HalError> {
        self.use_socket(token)
    }
    fn network_udp_read_bytes(&mut self, token: u32, len: u8) -> Result<ByteBuffer, HalError> {
        self.use_socket(token)?;
        Ok(ByteBuffer::from_slice(&vec![0; usize::from(len)]).expect("fits"))
    }
    fn network_udp_close(&mut self, token: u32) -> Result<(), HalError> {
        self.close_socket(token)
    }
    /// The runtime calls the hook only from `fault_stop_and_abandon`; the
    /// release paths never do (an image with no host does, after a failed
    /// release, tested with each port). With `stop_fails` set its releases
    /// fail and everything stays as it was.
    fn fault_stop(&mut self) -> bool {
        self.fault_stops += 1;
        if self.stop_fails {
            return false;
        }
        self.stop_everything();
        true
    }

    /// No buses: nothing for a bus to hold.
    fn bus_lines(&self, _kind: board_vm_runtime::BusKind, _bus: u16) -> board_vm_runtime::BusLines {
        board_vm_runtime::BusLines::NONE
    }
}

/// Twelve handle slots: the full menu holds ten at once.
type Vm = Runtime<PinHal, 16, 12>;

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

/// Run `code` with the generated programs' constant pool, admitted for the
/// HAL's own feature set (validation is the validator's business; these
/// programs include one the VM itself must catch).
fn run(
    vm: &mut Vm,
    code: &[u8],
    cursor: &mut RunCursor,
    budget: u32,
    end: RunEnd,
) -> Result<RunReport, RuntimeError> {
    let module = Module {
        flags: 0,
        max_stack: 16,
        code,
        const_pool: POOL,
    };
    let admitted = vm.hal().capabilities();
    vm.run_admitted_module_slice(&module, admitted, cursor, budget, end)
}

/// Where a run of `code` stops with nothing injected: the offset of the
/// halt, of the budget stop or of the fault. The program's path does not
/// depend on how it is asked to end, so a background run with keep, which
/// keeps its cursor, shows it.
fn stop_offset(code: &[u8], budget: u32) -> usize {
    let mut vm = Vm::new(PinHal::default());
    let mut cursor = RunCursor::new();
    let keep_all = RunEnd {
        background: true,
        keep: true,
    };
    match run(&mut vm, code, &mut cursor, budget, keep_all) {
        Ok(_) => cursor.ip,
        Err(error) => error.ip,
    }
}

/// One step of a generated program. Each leaves the stack as it found it;
/// a handle goes into its own local, so the steps combine in any order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Gpio,
    /// GPIO 7 and 8, either side of a byte of the bitmap.
    GpioPair,
    Pwm,
    Dac,
    /// PWM on 15 and DAC on 16, either side of a byte boundary.
    OutputsAcrossBytes,
    /// Two PWM duties on one pin (20): one owner, one bit, one release.
    PwmTwiceOnOnePin,
    Matrix,
    I2c,
    Spi,
    Uart,
    Can,
    Tcp,
    Udp,
    /// A DNS exchange: its UDP socket is the runtime's, not a handle.
    Dns,
    Sleep,
}

const STEPS: [Step; 15] = [
    Step::Gpio,
    Step::GpioPair,
    Step::Pwm,
    Step::Dac,
    Step::OutputsAcrossBytes,
    Step::PwmTwiceOnOnePin,
    Step::Matrix,
    Step::I2c,
    Step::Spi,
    Step::Uart,
    Step::Can,
    Step::Tcp,
    Step::Udp,
    Step::Dns,
    Step::Sleep,
];

/// The constant pool every generated program runs with: the DNS hostname.
const POOL: &[u8] = b"example.com";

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
        Step::GpioPair => vec![
            Op::PushU16(7),
            Op::PushU8(1),
            call(CAP_GPIO_OPEN),
            Op::LocalSet(7),
            // The second handle is dropped from the stack: the program has
            // no way left to close it, and the release must still find it.
            Op::PushU16(8),
            Op::PushU8(0),
            call(CAP_GPIO_OPEN),
            Op::Drop,
        ],
        Step::Pwm => vec![Op::PushU16(3), Op::PushU16(512), call(CAP_PWM_WRITE)],
        Step::Dac => vec![Op::PushU16(4), Op::PushU16(2048), call(CAP_DAC_WRITE_U12)],
        Step::OutputsAcrossBytes => vec![
            Op::PushU16(15),
            Op::PushU16(100),
            call(CAP_PWM_WRITE),
            Op::PushU16(16),
            Op::PushU16(200),
            call(CAP_DAC_WRITE_U12),
        ],
        Step::PwmTwiceOnOnePin => vec![
            Op::PushU16(20),
            Op::PushU16(300),
            call(CAP_PWM_WRITE),
            Op::PushU16(20),
            Op::PushU16(400),
            call(CAP_PWM_WRITE),
        ],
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
        Step::Tcp => vec![
            Op::PushU16(0),
            Op::PushU32(0x0A00_0001),
            Op::PushU16(80),
            call(CAP_NETWORK_TCP_OPEN),
            Op::Dup,
            Op::PushU8(1),
            call(CAP_NETWORK_TCP_WRITE),
            Op::LocalSet(5),
        ],
        Step::Udp => vec![
            Op::PushU16(0),
            Op::PushU32(0x0A00_0002),
            Op::PushU16(9),
            call(CAP_NETWORK_UDP_OPEN),
            Op::Dup,
            Op::PushU8(2),
            call(CAP_NETWORK_UDP_WRITE),
            Op::LocalSet(6),
        ],
        Step::Dns => vec![
            Op::PushU16(0),
            Op::PushU32(0x0A00_0035),
            Op::PushU16(0x1234),
            Op::PushBytes {
                offset: 0,
                len: POOL.len() as u8,
            },
            Op::PushU8(16),
            call(CAP_NETWORK_DNS_EXCHANGE_UDP),
            Op::Drop,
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
    let mut cursor = RunCursor::new();
    let result = run(vm, code, &mut cursor, budget, end);
    // The cursor: a run that is over (a fault, a foreground budget stop)
    // cannot be resumed; a background pause can.
    match &result {
        Err(error) if error.kind != RuntimeErrorKind::CleanupFailed => {
            assert_eq!(cursor, RunCursor::new(), "{ctx}: a fault kept its cursor")
        }
        Ok(report) if report.status == RunStatus::BudgetExceeded => assert_eq!(
            cursor == RunCursor::new(),
            !end.background,
            "{ctx}: a budget stop's cursor (background {})",
            end.background
        ),
        _ => {}
    }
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
        // The release failed after the program stopped, so the error
        // carries the offset where it stopped, not 0.
        assert_eq!(
            result.as_ref().unwrap_err().ip,
            stop_offset(code, budget),
            "{ctx}: CleanupFailed's offset"
        );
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
    sweep_on(code, label, PinHal::default)
}

/// [`sweep`] on boards made by `board`.
fn sweep_on(code: &[u8], label: &str, board: fn() -> PinHal) -> usize {
    let mut cases = 0;
    for end in ENDS {
        for budget in [3, 10_000] {
            // How many calls the fault-free run and its release make.
            let mut vm = Vm::new(board());
            check(
                &mut vm,
                code,
                budget,
                end,
                &format!("{label} {end:?} {budget}"),
            );
            let calls = vm.hal().calls;
            for at in 0..calls {
                for failure in FAILURES {
                    let ctx = format!("{label} {end:?} budget {budget} call {at} {failure:?}");
                    let mut vm = Vm::new(PinHal {
                        fail_at: Some((at, failure)),
                        ..board()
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

/// BVM22's release contract: releasing something never driven is `Ok`.
/// The runtime records an output *before* the call that drives it, so a
/// write that fails before driving anything leaves a recorded output that
/// was never on; its release must succeed and the board must not stay
/// release-pending. Every case of the full program, on a board whose
/// failing writes fail first.
#[test]
fn a_write_that_fails_before_it_drives_is_released_with_ok() {
    fn board() -> PinHal {
        PinHal {
            fail_before_drive: true,
            ..PinHal::default()
        }
    }
    for tail in [Tail::Halt, Tail::Spin, Tail::TypeFault] {
        let code = program(&STEPS, tail);
        assert!(sweep_on(&code, &format!("fail before drive {tail:?}"), board) > 0);
    }
}

/// The control for the contract above: a HAL that answers an error for
/// releasing what it never drove holds the board release-pending for good.
/// No retry can complete the release, and every run is refused. This is
/// what the contract rules out, not something the runtime can repair.
#[test]
fn a_hal_that_refuses_to_release_what_it_never_drove_locks_the_board() {
    let mut vm = Vm::new(PinHal {
        fail_before_drive: true,
        strict_release: true,
        fail_at: Some((0, Failure::Error(HalError::BoardFault))),
        ..PinHal::default()
    });
    let code = assemble(&[
        Op::PushU16(3),
        Op::PushU16(1),
        call(CAP_PWM_WRITE),
        Op::Halt,
    ]);
    let error = run(
        &mut vm,
        &code,
        &mut RunCursor::new(),
        10,
        RunEnd::FOREGROUND,
    )
    .unwrap_err();
    assert_eq!(error.kind, RuntimeErrorKind::CleanupFailed);
    assert!(vm.hal().is_safe(), "nothing was ever driven");
    for _ in 0..3 {
        assert!(vm.release_all().is_err(), "a retry completed");
        assert!(vm.cleanup_pending());
    }
    let refused = run(
        &mut vm,
        &code,
        &mut RunCursor::new(),
        10,
        RunEnd::FOREGROUND,
    )
    .unwrap_err();
    assert_eq!(refused.kind, RuntimeErrorKind::CleanupPending);
    // The host's RESET_VM is the way out: the hook undrives everything (here
    // nothing was ever on), the runtime forgets the record, and the report
    // is empty because nothing is left driven.
    let abandoned = vm.fault_stop_and_abandon();
    assert!(abandoned.is_empty(), "{abandoned:?}");
    assert_eq!(vm.hal().fault_stops, 1);
    vm.hal_mut().fail_at = None;
    vm.hal_mut().strict_release = false;
    let report = run(
        &mut vm,
        &code,
        &mut RunCursor::new(),
        10,
        RunEnd::FOREGROUND,
    )
    .unwrap();
    assert_eq!(report.status, RunStatus::Halted);
}

/// Security round 2, item 1: `RESET_VM` must not report a clean reset when
/// the fault-stop hook could not undrive a pin. A halt with keep leaves PWM
/// on pin 3 driven; its release fails, and so do the hook's own releases.
/// The runtime still forgets everything (the board must not lock), and its
/// report says a pin may still be driven, which the model confirms.
#[test]
fn a_fault_stop_that_fails_is_reported_as_pins_still_driven() {
    let keep = RunEnd {
        background: false,
        keep: true,
    };
    let code = assemble(&[
        Op::PushU16(3),
        Op::PushU16(1),
        call(CAP_PWM_WRITE),
        Op::Halt,
    ]);
    for stop_fails in [false, true] {
        let mut vm = Vm::new(PinHal {
            strict_release: true,
            // Call 0 is the write; call 1, the release, fails.
            fail_at: Some((1, Failure::Error(HalError::BoardFault))),
            stop_fails,
            ..PinHal::default()
        });
        run(&mut vm, &code, &mut RunCursor::new(), 10, keep).unwrap();
        assert!(vm.release_all().is_err());
        assert!(vm.cleanup_pending());
        let abandoned = vm.fault_stop_and_abandon();
        assert_eq!(abandoned.pins_still_driven, stop_fails, "{abandoned:?}");
        assert_eq!(abandoned.is_empty(), !stop_fails, "{abandoned:?}");
        assert_eq!(vm.hal().is_safe(), !stop_fails, "stop fails {stop_fails}");
        // Either way the VM was reset and runs again.
        assert!(!vm.cleanup_pending() && !vm.holds_resources());
        let halt = assemble(&[Op::Halt]);
        let report = run(
            &mut vm,
            &halt,
            &mut RunCursor::new(),
            10,
            RunEnd::FOREGROUND,
        )
        .unwrap();
        assert_eq!(report.status, RunStatus::Halted);
    }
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
    let report = run(&mut vm, &code, &mut RunCursor::new(), 10_000, keep).unwrap();
    assert_eq!(report.status, RunStatus::Halted);
    // GPIO 2, 7 and 8, four buses, a TCP and a UDP socket. The DNS
    // exchange's socket was closed inside its call.
    assert_eq!(report.open_handles, 9);
    let hal = vm.hal();
    assert_eq!(hal.releases, 0);
    assert_eq!(hal.gpio.len(), 3);
    assert_eq!(hal.buses.len(), 4);
    assert_eq!(hal.sockets.len(), 2);
    assert!(hal.matrix);
    let outputs: Vec<(u16, Pin)> = hal
        .pins
        .iter()
        .copied()
        .filter(|(_, pin)| *pin != Pin::Gpio)
        .collect();
    assert_eq!(
        outputs,
        [
            (3, Pin::Pwm),
            (4, Pin::Dac),
            (15, Pin::Pwm),
            (16, Pin::Dac),
            (20, Pin::Pwm),
        ]
    );
    assert!(vm.holds_resources());
    // The host's STOP or RESET_VM: one pass releases all of it: nine
    // handles, five outputs and the matrix.
    vm.release_all().unwrap();
    assert_released(&vm, "after release_all");
    assert_eq!(vm.hal().releases, 15);
}

/// BVM22, "One owner per pin": a second owner of a driven pin is refused
/// with `ResourceBusy` before the HAL is called, and the fault's release
/// still undrives the first owner. PWM then DAC, DAC then PWM, a GPIO
/// handle then each output, and each output then a GPIO open.
#[test]
fn a_second_owner_of_a_pin_is_refused_and_the_first_is_still_released() {
    let pwm = |pin| vec![Op::PushU16(pin), Op::PushU16(1), call(CAP_PWM_WRITE)];
    let dac = |pin| vec![Op::PushU16(pin), Op::PushU16(1), call(CAP_DAC_WRITE_U12)];
    let gpio = |pin| {
        vec![
            Op::PushU16(pin),
            Op::PushU8(1),
            call(CAP_GPIO_OPEN),
            Op::Drop,
        ]
    };
    let cases: [(&str, Vec<Op>, Vec<Op>); 6] = [
        ("pwm then dac", pwm(5), dac(5)),
        ("dac then pwm", dac(5), pwm(5)),
        ("gpio then pwm", gpio(5), pwm(5)),
        ("gpio then dac", gpio(5), dac(5)),
        ("pwm then gpio", pwm(5), gpio(5)),
        ("dac then gpio", dac(5), gpio(5)),
    ];
    for (name, first, second) in cases {
        let mut ops = first.clone();
        ops.extend(second.iter().copied());
        ops.push(Op::Halt);
        let code = assemble(&ops);
        let mut vm = Vm::new(PinHal::default());
        let refused = run(
            &mut vm,
            &code,
            &mut RunCursor::new(),
            100,
            RunEnd::FOREGROUND,
        )
        .unwrap_err();
        assert_eq!(refused.kind, RuntimeErrorKind::ResourceBusy, "{name}");
        // The first owner's one call, then its one release: the second
        // owner never reached the HAL.
        assert_eq!(vm.hal().calls, 2, "{name}");
        assert_released(&vm, name);
        // The same output twice on another pin is one owner, and runs.
        let mut ops = first.clone();
        ops.extend(first.iter().copied());
        ops.push(Op::Halt);
        if name.starts_with("gpio") {
            continue;
        }
        let mut vm = Vm::new(PinHal::default());
        let report = run(
            &mut vm,
            &assemble(&ops),
            &mut RunCursor::new(),
            100,
            RunEnd::FOREGROUND,
        )
        .unwrap();
        assert_eq!(report.status, RunStatus::Halted, "{name}: same owner twice");
        assert_released(&vm, name);
    }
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
