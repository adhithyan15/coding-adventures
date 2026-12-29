//! # The interpreter against the signature table
//!
//! `board_vm_ir::signature` says, for every instruction and capability, what
//! is popped, what is pushed and how it fails. The stack interpreter is not
//! generated from that table (its dispatch loop is the hot path and is left
//! alone), so this module is what keeps the two the same: it drives **every
//! row** through the real dispatch loop with a real program.
//!
//! ## Why this is inside the crate
//!
//! A test of "how many operands are popped when this fault is raised" must
//! look at the stack *after* the fault. The public entry points release
//! everything on a fault (BVM22), which empties the stack, so from outside
//! the depth is always 0. These tests therefore call the loop itself,
//! [`Runtime::run_code_slice_with_const_pool`], which runs a program and does
//! not release, and then ask the public `run_module` for the same program's
//! error, to show the program is one `validate` admits.
//!
//! ## The shape of a test program
//!
//! ```text
//!   PUSH_U16 0xAAAA; PUSH_U16 0xBBBB    two sentinels nothing may touch
//!   <open the handles the case needs, each kept in a local>
//!   CALL time.now_ms; DROP              arms the fake board's failure
//!   <operands, last popped first>
//!   CALL <the row under test>
//!
//!   after a fault:  depth = 2 + operands - popped
//! ```

use super::*;
use crate::fake_hal::{FakeHal, HalModel};
use board_vm_ir::signature::{
    call_signature, CallResult, CallSignature, FaultCause, FaultKind, HandleKind,
    InstructionEffect, InstructionSignature, Output, TypeSet, CALLS, INSTRUCTIONS,
};
use board_vm_ir::{encode_op, stack_effect, Feature};
use core::cell::Cell;
use std::format;
use std::string::{String, ToString};
use std::vec;
use std::vec::Vec;

const STACK: usize = 16;
const HANDLES: usize = 4;
/// The local no program here assigns, so reading it gives `unit`.
const UNASSIGNED: u8 = 7;
/// Where a stale copy of a handle is kept. It is [`UNASSIGNED`]'s slot; no
/// case needs both.
const COPY: u8 = 7;
const SENTINELS: usize = 2;
const PIN: u16 = 5;

type TableHal = FakeHal<TableHalModel>;

/// A board that does nothing, records what it was asked, and fails one named
/// method on demand once a program has called `time.now_ms`.
#[derive(Default)]
struct TableHalModel {
    fail: Option<(String, HalError)>,
    armed: Cell<bool>,
    fired: bool,
    calls: Vec<(&'static str, Vec<u32>)>,
    tokens: u32,
}

impl TableHalModel {
    /// A failing close or release fails once, so that the release after the
    /// fault can succeed; anything else fails every time it is asked.
    fn enter(&mut self, method: &'static str, args: &[u32]) -> Result<(), HalError> {
        if !self.armed.get() {
            return Ok(());
        }
        self.calls.push((method, args.to_vec()));
        match &self.fail {
            Some((failing, error)) if failing == method => {
                if method.ends_with("_close") && self.fired {
                    return Ok(());
                }
                self.fired = true;
                Err(*error)
            }
            _ => Ok(()),
        }
    }

    fn open(&mut self, method: &'static str, args: &[u32]) -> Result<u32, HalError> {
        self.enter(method, args)?;
        self.tokens += 1;
        Ok(self.tokens)
    }
}

fn two_bytes() -> ByteBuffer {
    ByteBuffer::from_slice(&[1, 2]).unwrap()
}

/// Methods that take arguments and answer `Ok` with a fixed value.
macro_rules! methods {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $ret:ty = $value:expr;)*) => {$(
        fn $name(&mut self, $($arg: $ty),*) -> Result<$ret, HalError> {
            self.enter(stringify!($name), &[$(Arg32::arg32(&$arg)),*])?;
            Ok($value)
        }
    )*};
}

/// An argument as one number, so two traces can be compared.
trait Arg32 {
    fn arg32(&self) -> u32;
}
impl Arg32 for u8 {
    fn arg32(&self) -> u32 {
        u32::from(*self)
    }
}
impl Arg32 for u16 {
    fn arg32(&self) -> u32 {
        u32::from(*self)
    }
}
impl Arg32 for u32 {
    fn arg32(&self) -> u32 {
        *self
    }
}
impl Arg32 for &[u8] {
    fn arg32(&self) -> u32 {
        self.iter().fold(self.len() as u32, |sum, &b| {
            sum.wrapping_mul(31).wrapping_add(u32::from(b))
        })
    }
}

impl HalModel for TableHalModel {
    const PIN_COUNT: u16 = 64;
    const FEATURES: FeatureSet = all_capabilities();
    fn gpio_open(&mut self, pin: u16, _mode: GpioMode) -> Result<u32, HalError> {
        self.open("gpio_open", &[pin.into()])
    }
    fn gpio_write(&mut self, token: u32, level: Level) -> Result<(), HalError> {
        self.enter("gpio_write", &[token, u32::from(level == Level::High)])
    }
    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError> {
        self.enter("gpio_read", &[token])?;
        Ok(Level::High)
    }
    fn now_ms(&self) -> u32 {
        self.armed.set(true);
        42
    }
    fn i2c_open(&mut self, bus: u16) -> Result<u32, HalError> {
        self.open("i2c_open", &[bus.into()])
    }
    fn spi_open(&mut self, bus: u16) -> Result<u32, HalError> {
        self.open("spi_open", &[bus.into()])
    }
    fn uart_open(&mut self, bus: u16) -> Result<u32, HalError> {
        self.open("uart_open", &[bus.into()])
    }
    fn can_open(&mut self, bus: u16) -> Result<u32, HalError> {
        self.open("can_open", &[bus.into()])
    }
    fn network_tcp_open(&mut self, i: u16, ip: u32, port: u16) -> Result<u32, HalError> {
        self.open("network_tcp_open", &[i.into(), ip, port.into()])
    }
    fn network_udp_open(&mut self, i: u16, ip: u32, port: u16) -> Result<u32, HalError> {
        self.open("network_udp_open", &[i.into(), ip, port.into()])
    }
    methods! {
        gpio_close(token: u32) -> () = ();
        pwm_release(pin: u16) -> () = ();
        dac_release(pin: u16) -> () = ();
        i2c_close(token: u32) -> () = ();
        spi_close(token: u32) -> () = ();
        uart_close(token: u32) -> () = ();
        can_close(token: u32) -> () = ();
        sleep_ms(ms: u16) -> () = ();
        pwm_write(pin: u16, duty: u16) -> () = ();
        adc_read(pin: u16) -> u16 = 1;
        dac_write_u12(pin: u16, sample: u16) -> () = ();
        i2c_write_u8(token: u32, address: u16, byte: u8) -> () = ();
        i2c_write(token: u32, address: u16, bytes: &[u8]) -> () = ();
        i2c_read_u8(token: u32, address: u16) -> u8 = 1;
        i2c_read(token: u32, address: u16, len: u8) -> ByteBuffer = two_bytes();
        uart_write(token: u32, byte: u8) -> () = ();
        uart_read(token: u32) -> u8 = 1;
        can_write(token: u32, byte: u8) -> () = ();
        can_read(token: u32) -> u8 = 1;
        rtc_now() -> u32 = 1;
        rtc_set(epoch: u32) -> () = ();
        watchdog_configure(timeout: u32) -> () = ();
        watchdog_kick() -> () = ();
        storage_write(region: u16, offset: u16, bytes: &[u8]) -> () = ();
        storage_read(region: u16, offset: u16, len: u8) -> ByteBuffer = two_bytes();
        storage_size(region: u16) -> u32 = 1;
        network_tcp_write(token: u32, byte: u8) -> () = ();
        network_tcp_read(token: u32) -> u8 = 1;
        network_tcp_connected(token: u32) -> bool = true;
        network_tcp_available(token: u32) -> bool = true;
        network_tcp_close(token: u32) -> () = ();
        network_udp_write(token: u32, byte: u8) -> () = ();
        network_udp_read(token: u32) -> u8 = 1;
        network_udp_write_bytes(token: u32, bytes: &[u8]) -> () = ();
        network_udp_read_bytes(token: u32, len: u8) -> ByteBuffer = two_bytes();
        network_udp_available(token: u32) -> bool = true;
        network_udp_close(token: u32) -> () = ();
        network_wifi_disconnect(interface: u16) -> () = ();
        network_wifi_status(interface: u16) -> u8 = 1;
        network_dns_set_server(interface: u16, server: u32) -> () = ();
    }
    fn i2c_transfer(
        &mut self,
        token: u32,
        address: u16,
        bytes: &[u8],
        len: u8,
    ) -> Result<ByteBuffer, HalError> {
        let args = [token, address.into(), bytes.arg32(), len.into()];
        self.enter("i2c_transfer", &args)?;
        Ok(two_bytes())
    }
    fn spi_transfer(
        &mut self,
        token: u32,
        cs: u16,
        bytes: &[u8],
        len: u8,
    ) -> Result<ByteBuffer, HalError> {
        let args = [token, cs.into(), bytes.arg32(), len.into()];
        self.enter("spi_transfer", &args)?;
        Ok(two_bytes())
    }
    fn network_wifi_associate(&mut self, i: u16, s: &[u8], p: &[u8]) -> Result<u8, HalError> {
        self.enter("network_wifi_associate", &[i.into(), s.arg32(), p.arg32()])?;
        Ok(1)
    }
    fn network_dns_resolve(&mut self, i: u16, host: &[u8]) -> Result<u32, HalError> {
        self.enter("network_dns_resolve", &[i.into(), host.arg32()])?;
        Ok(1)
    }
    fn led_matrix_frame(&mut self, frame: [u32; 3]) -> Result<(), HalError> {
        self.enter("led_matrix_frame", &frame)
    }
    fn led_matrix_release(&mut self) -> Result<(), HalError> {
        self.enter("led_matrix_release", &[])
    }
}

type Vm = Runtime<TableHal, STACK, HANDLES>;

const fn all_capabilities() -> FeatureSet {
    FeatureSet::blink_mvp()
        .with(Feature::Pwm)
        .with(Feature::Adc)
        .with(Feature::Dac)
        .with(Feature::I2c)
        .with(Feature::Spi)
        .with(Feature::Uart)
        .with(Feature::LedMatrix)
        .with(Feature::Can)
        .with(Feature::Rtc)
        .with(Feature::Watchdog)
        .with(Feature::Storage)
        .with(Feature::Tcp)
        .with(Feature::Udp)
        .with(Feature::Wifi)
        .with(Feature::Dns)
}

// ---------------------------------------------------------------- programs

/// One operand, by what it takes to push it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Arg {
    Unit,
    Bool(bool),
    U8(u8),
    U16(u16),
    U32(u32),
    I16(i16),
    Bytes(Vec<u8>),
    /// The handle kept in this kind's local.
    Handle(HandleKind),
    Local(u8),
}

/// Something a case needs done before the operands are pushed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Setup {
    /// Open a handle of this kind on this pin or bus into the kind's local.
    Open(HandleKind, u16),
    /// Open one more handle of this kind into [`COPY`].
    OpenSecond(HandleKind, u16),
    /// Copy the kind's local to [`COPY`].
    Copy(HandleKind),
    /// Close the kind's handle.
    Close(HandleKind),
}

const KINDS: [HandleKind; 7] = [
    HandleKind::Gpio,
    HandleKind::I2c,
    HandleKind::Spi,
    HandleKind::Uart,
    HandleKind::Can,
    HandleKind::NetworkTcp,
    HandleKind::NetworkUdp,
];

fn local_of(kind: HandleKind) -> u8 {
    KINDS.iter().position(|&k| k == kind).unwrap() as u8
}

fn runtime_kind(kind: HandleKind) -> super::HandleKind {
    use super::HandleKind as R;
    match kind {
        HandleKind::Gpio => R::Gpio,
        HandleKind::I2c => R::I2c,
        HandleKind::Spi => R::Spi,
        HandleKind::Uart => R::Uart,
        HandleKind::Can => R::Can,
        HandleKind::NetworkTcp => R::NetworkTcp,
        HandleKind::NetworkUdp => R::NetworkUdp,
    }
}

/// The open and close rows of a kind, found in the table.
fn open_row(kind: HandleKind) -> &'static CallSignature {
    CALLS
        .iter()
        .find(|row| row.result == Some(CallResult::Handle(kind)))
        .unwrap()
}

fn close_row(kind: HandleKind) -> Option<&'static CallSignature> {
    CALLS
        .iter()
        .find(|row| row.closes_handle && row.handle == Some(kind))
}

#[derive(Default, Clone)]
struct Program {
    code: Vec<u8>,
    pool: Vec<u8>,
}

impl Program {
    fn with_sentinels() -> Self {
        let mut program = Self::default();
        program.op(Op::PushU16(0xAAAA));
        program.op(Op::PushU16(0xBBBB));
        program
    }

    fn op(&mut self, op: Op) -> usize {
        let at = self.code.len();
        let mut bytes = [0; 8];
        let len = encode_op(op, &mut bytes).unwrap();
        self.code.extend_from_slice(&bytes[..len]);
        at
    }

    fn call(&mut self, id: u16) -> usize {
        self.op(Op::CallU16(id))
    }

    fn push(&mut self, arg: &Arg) {
        match arg {
            Arg::Unit => self.op(Op::LocalGet(UNASSIGNED)),
            Arg::Bool(false) => self.op(Op::PushFalse),
            Arg::Bool(true) => self.op(Op::PushTrue),
            Arg::U8(v) => self.op(Op::PushU8(*v)),
            Arg::U16(v) => self.op(Op::PushU16(*v)),
            Arg::U32(v) => self.op(Op::PushU32(*v)),
            Arg::I16(v) => self.op(Op::PushI16(*v)),
            Arg::Bytes(bytes) => {
                let offset = self.pool.len() as u16;
                self.pool.extend_from_slice(bytes);
                self.op(Op::PushBytes {
                    offset,
                    len: bytes.len() as u8,
                })
            }
            Arg::Handle(kind) => self.op(Op::LocalGet(local_of(*kind))),
            Arg::Local(index) => self.op(Op::LocalGet(*index)),
        };
    }

    /// `args` are in pop order, so they are pushed back to front.
    fn push_all(&mut self, args: &[Arg]) {
        for arg in args.iter().rev() {
            self.push(arg);
        }
    }

    fn open(&mut self, kind: HandleKind, resource: u16, local: u8) {
        let row = open_row(kind);
        let mut args = good_args(row);
        // The operand that names the pin or bus: the deepest one. A socket's
        // deepest operand is its interface, which names no resource.
        *args.last_mut().unwrap() = Arg::U16(resource);
        self.push_all(&args);
        self.call(row.id);
        self.op(Op::LocalSet(local));
    }

    fn setup(&mut self, setup: &[Setup]) {
        for step in setup {
            match *step {
                Setup::Open(kind, resource) => self.open(kind, resource, local_of(kind)),
                Setup::OpenSecond(kind, resource) => self.open(kind, resource, COPY),
                Setup::Copy(kind) => {
                    self.op(Op::LocalGet(local_of(kind)));
                    self.op(Op::LocalSet(COPY));
                }
                Setup::Close(kind) => {
                    self.op(Op::LocalGet(local_of(kind)));
                    self.call(close_row(kind).unwrap().id);
                }
            }
        }
    }

    /// Arm the fake board's failure: everything after this may fail.
    fn arm(&mut self) {
        self.call(CAP_TIME_NOW_MS);
        self.op(Op::Drop);
    }
}

/// A DNS answer to transaction 5 carrying 1.2.3.4.
fn dns_answer() -> Vec<u8> {
    vec![
        0, 5, 0x81, 0x80, 0, 0, 0, 1, 0, 0, 0, 0, 0xC0, 0x0C, 0, 1, 0, 1, 0, 0, 0, 0, 0, 4, 1, 2,
        3, 4,
    ]
}

/// Operands, in pop order, that make the row succeed.
fn good_args(row: &CallSignature) -> Vec<Arg> {
    let mut args: Vec<Arg> = row
        .operands
        .iter()
        .map(|&set| match set {
            TypeSet::BOOL => Arg::Bool(true),
            TypeSet::U8 => Arg::U8(1),
            TypeSet::SHORT => Arg::U8(PIN as u8),
            TypeSet::INT => Arg::U32(7),
            TypeSet::BYTES => Arg::Bytes(b"a.b".to_vec()),
            TypeSet::HANDLE => Arg::Handle(row.handle.unwrap()),
            other => panic!("{}: no good value for {other:?}", row.name),
        })
        .collect();
    if row.id == CAP_NETWORK_DNS_RESPONSE_IPV4 {
        args[0] = Arg::Bytes(dns_answer());
    }
    args
}

// ------------------------------------------------------------------- cases

/// A change to the row's successful case.
#[derive(Debug, Clone, Default)]
struct Case {
    setup: Vec<Setup>,
    args: Vec<(usize, Arg)>,
    fail: Option<(String, HalError)>,
    /// Fill every free handle slot after the other setup.
    full: bool,
}

impl Case {
    /// Both changes at once, unless they contradict each other.
    fn merge(&self, other: &Case) -> Option<Case> {
        if self.fail.is_some() && other.fail.is_some() {
            return None;
        }
        let mut merged = self.clone();
        for (index, arg) in &other.args {
            match merged.args.iter().find(|(i, _)| i == index) {
                Some((_, mine)) if mine != arg => return None,
                Some(_) => {}
                None => merged.args.push((*index, arg.clone())),
            }
        }
        for step in &other.setup {
            if !merged.setup.contains(step) {
                merged.setup.push(*step);
            }
        }
        merged.full |= other.full;
        merged.fail = merged.fail.or_else(|| other.fail.clone());
        Some(merged)
    }
}

struct Built {
    program: Program,
    call_at: usize,
}

fn build(row: &CallSignature, case: &Case) -> Built {
    let mut program = Program::with_sentinels();
    let mut setup = Vec::new();
    // The handle a successful call needs, unless the case opens it itself.
    if let Some(kind) = row.handle {
        setup.push(Setup::Open(kind, 20));
    }
    for step in &case.setup {
        if !setup.contains(step) {
            setup.push(*step);
        }
    }
    program.setup(&setup);
    if case.full {
        let open = setup
            .iter()
            .filter(|s| matches!(s, Setup::Open(..) | Setup::OpenSecond(..)))
            .count();
        for index in open..HANDLES {
            program.open(HandleKind::Gpio, 30 + index as u16, UNASSIGNED);
        }
    }
    program.arm();
    let mut args = good_args(row);
    for (index, arg) in &case.args {
        args[*index] = arg.clone();
    }
    program.push_all(&args);
    let call_at = program.call(row.id);
    Built { program, call_at }
}

/// Run a program through the dispatch loop, keeping what it leaves.
fn run(
    program: &Program,
    fail: Option<(String, HalError)>,
) -> (Result<RunReport, RuntimeError>, Vm) {
    let mut vm = Vm::new(FakeHal::from_model(TableHalModel {
        fail,
        ..Default::default()
    }));
    let outcome = vm.run_code_slice_with_const_pool(
        &program.code,
        &program.pool,
        &mut RunCursor::new(),
        100_000,
    );
    (outcome, vm)
}

/// The same program through the public entry, which validates it first.
fn run_public(
    program: &Program,
    fail: Option<(String, HalError)>,
) -> Result<RunReport, RuntimeError> {
    let module = Module {
        flags: 0,
        max_stack: STACK as u8,
        code: &program.code,
        const_pool: &program.pool,
    };
    assert_eq!(validate(&module, all_capabilities(), STACK as u8), Ok(()));
    let mut vm = Vm::new(FakeHal::from_model(TableHalModel {
        fail,
        ..Default::default()
    }));
    vm.run_module(&module, 100_000)
}

fn assert_sentinels(vm: &Vm, what: &str) {
    assert_eq!(
        &vm.stack[..SENTINELS],
        &[Slot::U16(0xAAAA), Slot::U16(0xBBBB)],
        "{what}"
    );
}

/// Run a case that must fault, and check kind, place and operands popped.
fn assert_fault(row: &CallSignature, case: &Case, kind: RuntimeErrorKind, popped: u8) {
    let what = format!("{} {case:?}", row.name);
    let built = build(row, case);
    let (outcome, vm) = run(&built.program, case.fail.clone());
    let expected = RuntimeError {
        ip: built.call_at,
        kind,
    };
    assert_eq!(outcome, Err(expected), "{what}");
    assert_eq!(
        vm.stack_len,
        SENTINELS + row.operands.len() - usize::from(popped),
        "{what}: operands popped"
    );
    assert_sentinels(&vm, &what);
    // The public run releases after the fault. A failure armed for a close
    // that the call never reached would break that release instead, so it is
    // armed there only when the call itself is what fails.
    let fail = case
        .fail
        .clone()
        .filter(|(method, error)| !method.ends_with("_close") || kind == hal_error_kind(*error));
    assert_eq!(
        run_public(&built.program, fail),
        Err(expected),
        "{what}: public run"
    );
}

const HAL_ERRORS: [HalError; 4] = [
    HalError::InvalidPin,
    HalError::UnsupportedMode,
    HalError::ResourceBusy,
    HalError::BoardFault,
];

/// The HAL methods a capability calls, any of which may fail.
fn hal_methods(row: &CallSignature) -> Vec<String> {
    match row.id {
        CAP_TIME_SLEEP_MS => vec!["sleep_ms".to_string()],
        CAP_NETWORK_DNS_EXCHANGE_UDP
        | CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY
        | CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK => ["open", "write_bytes", "read_bytes", "close"]
            .iter()
            .map(|m| format!("network_udp_{m}"))
            .collect(),
        _ => vec![row.name.replace('.', "_")],
    }
}

fn error_kind(row: &CallSignature, cause: FaultCause, error: Option<HalError>) -> RuntimeErrorKind {
    match cause.kind() {
        FaultKind::TypeMismatch => RuntimeErrorKind::TypeMismatch,
        FaultKind::ResourceBusy => RuntimeErrorKind::ResourceBusy,
        FaultKind::HandleNotFound => RuntimeErrorKind::HandleNotFound,
        FaultKind::ByteBufferTooLarge => RuntimeErrorKind::ByteBufferTooLarge,
        FaultKind::InvalidPin => RuntimeErrorKind::InvalidPin,
        FaultKind::InvalidBytecode => RuntimeErrorKind::InvalidBytecode,
        FaultKind::Hal => hal_error_kind(error.unwrap_or_else(|| panic!("{}", row.name))),
    }
}

/// Every way the tests know to raise `cause` in `row`. A cause with no way is
/// a panic, never a skip.
fn triggers(row: &CallSignature, cause: FaultCause) -> Vec<Case> {
    let arg = |index: usize, value: Arg| Case {
        args: vec![(index, value)],
        ..Case::default()
    };
    let setup = |steps: &[Setup]| Case {
        setup: steps.to_vec(),
        ..Case::default()
    };
    // Which operand is the DNS hostname or response length.
    let hostname = match row.id {
        CAP_NETWORK_DNS_QUERY => 0,
        CAP_NETWORK_DNS_EXCHANGE_UDP => 1,
        _ => 3,
    };
    let response_len = if row.id == CAP_NETWORK_DNS_EXCHANGE_UDP {
        0
    } else {
        2
    };
    match cause {
        FaultCause::GpioModeOutOfRange => vec![arg(0, Arg::U8(4)), arg(0, Arg::U8(255))],
        FaultCause::LengthAboveBuffer => vec![arg(0, Arg::U8(33)), arg(0, Arg::U8(255))],
        FaultCause::ResourceUnavailable => {
            let mut cases = vec![Case {
                full: true,
                ..Case::default()
            }];
            // A second open of the same pin or bus. Sockets name none.
            if let Some(CallResult::Handle(kind)) = row.result {
                if !matches!(kind, HandleKind::NetworkTcp | HandleKind::NetworkUdp) {
                    cases.push(setup(&[Setup::Open(kind, PIN)]));
                }
            }
            cases
        }
        FaultCause::PinOwned => vec![setup(&[Setup::Open(HandleKind::Gpio, PIN)])],
        FaultCause::PinOutOfRange => vec![arg(1, Arg::U16(64)), arg(1, Arg::U16(200))],
        FaultCause::HandleNotLive => {
            let kind = row.handle.unwrap();
            let handle_at = row.operands.len() - 1;
            // Every other kind of handle.
            let mut cases: Vec<Case> = KINDS
                .iter()
                .filter(|&&other| other != kind)
                .map(|&other| Case {
                    setup: vec![Setup::Open(other, 21)],
                    args: vec![(handle_at, Arg::Handle(other))],
                    ..Case::default()
                })
                .collect();
            // A closed handle, used through a copy made before the close; and
            // the same after its table entry was opened again for a new
            // handle of the same kind.
            if close_row(kind).is_some() {
                let closed = vec![Setup::Open(kind, 20), Setup::Copy(kind), Setup::Close(kind)];
                cases.push(Case {
                    setup: closed.clone(),
                    args: vec![(handle_at, Arg::Local(COPY))],
                    ..Case::default()
                });
                let mut reopened = closed;
                reopened.push(Setup::OpenSecond(kind, 22));
                cases.push(Case {
                    setup: reopened,
                    args: vec![(handle_at, Arg::Handle(kind))],
                    ..Case::default()
                });
            }
            cases
        }
        FaultCause::ResponseLengthOutOfRange => vec![
            arg(response_len, Arg::U8(0)),
            arg(response_len, Arg::U8(33)),
        ],
        FaultCause::HostnameMalformed => vec![
            arg(hostname, Arg::Bytes(Vec::new())),
            arg(hostname, Arg::Bytes(b"a..b".to_vec())),
        ],
        FaultCause::QueryTooLong => vec![arg(hostname, Arg::Bytes(vec![b'a'; 20]))],
        FaultCause::ResponseRejected => vec![
            arg(0, Arg::Bytes(vec![0; 12])),
            arg(0, Arg::Bytes(Vec::new())),
            arg(1, Arg::U16(6)),
        ],
        // Operand 1 is the attempt count of both retrying exchanges.
        FaultCause::WaitUnbounded => vec![arg(1, Arg::U8(0)), arg(1, Arg::U8(200))],
        FaultCause::Hal => hal_methods(row)
            .into_iter()
            .flat_map(|method| {
                HAL_ERRORS.map(|error| Case {
                    fail: Some((method.clone(), error)),
                    ..Case::default()
                })
            })
            .collect(),
    }
}

// ------------------------------------------------------------------- tests

/// Each listed fault is raised, with exactly the listed operands popped.
#[test]
fn every_value_fault_row_is_raised_with_its_operands_popped() {
    let mut rows = 0;
    for row in CALLS {
        for fault in row.faults {
            rows += 1;
            let cases = triggers(row, fault.cause);
            assert!(!cases.is_empty(), "{}: {fault:?}", row.name);
            for case in cases {
                let error = case.fail.as_ref().map(|(_, error)| *error);
                assert_fault(
                    row,
                    &case,
                    error_kind(row, fault.cause, error),
                    fault.popped,
                );
            }
        }
    }
    // Pinned, so that a row cannot quietly lose a fault.
    assert_eq!(rows, 108);
}

/// A range fault is raised for exactly the values its predicate refuses.
#[test]
fn every_range_fault_is_raised_exactly_outside_its_predicate() {
    let mut ranges = 0;
    for row in CALLS {
        for fault in row.faults {
            let Some(operand) = fault.operand else {
                continue;
            };
            ranges += 1;
            let wide = row.operands[usize::from(operand)].contains(TypeSet::U16);
            let last = if wide { 300 } else { 255 };
            for value in 0..=last {
                let arg = if wide {
                    Arg::U16(value)
                } else {
                    Arg::U8(value as u8)
                };
                let case = Case {
                    args: vec![(usize::from(operand), arg)],
                    ..Case::default()
                };
                let built = build(row, &case);
                let (outcome, _) = run(&built.program, None);
                let raised = outcome.err().map(|error| error.kind);
                let admitted = fault
                    .cause
                    .admits(value.into(), TableHal::PIN_COUNT)
                    .unwrap();
                let expected = (!admitted).then(|| error_kind(row, fault.cause, None));
                assert_eq!(raised, expected, "{} value {value}", row.name);
            }
        }
    }
    assert_eq!(ranges, 11);
}

/// Where two faults apply at once, the one listed first is raised.
#[test]
fn value_faults_are_tested_in_the_order_the_rows_list_them() {
    let mut pairs = 0;
    for row in CALLS {
        for (first, earlier) in row.faults.iter().enumerate() {
            for later in &row.faults[first + 1..] {
                // One hostname cannot be both malformed and merely too long;
                // which the encoder meets first depends on where.
                let merged = triggers(row, earlier.cause)[0].merge(&triggers(row, later.cause)[0]);
                let Some(case) = merged else {
                    continue;
                };
                pairs += 1;
                let error = case.fail.as_ref().map(|(_, error)| *error);
                assert_fault(
                    row,
                    &case,
                    error_kind(row, earlier.cause, error),
                    earlier.popped,
                );
            }
        }
    }
    assert!(pairs > 40, "only {pairs} pairs were tried");
}

/// The other direction: push boundary values at every operand in several
/// states of the board, and require that whatever faults is listed.
#[test]
fn no_call_raises_a_fault_its_row_does_not_list() {
    let mut faults_seen = 0;
    for row in CALLS {
        let mut changes = vec![Case::default()];
        for (index, &set) in row.operands.iter().enumerate() {
            let mut values = Vec::new();
            if set.contains(TypeSet::BOOL) {
                values.extend([Arg::Bool(false), Arg::Bool(true)]);
            }
            if set.contains(TypeSet::U8) {
                values.extend([0, 1, 3, 4, 32, 33, 64, 255].map(Arg::U8));
            }
            if set.contains(TypeSet::U16) {
                values.extend([0, 63, 64, 65535].map(Arg::U16));
            }
            if set.contains(TypeSet::U32) {
                values.extend([0, u32::MAX].map(Arg::U32));
            }
            if set.contains(TypeSet::BYTES) {
                for bytes in [&b""[..], b".", b"a..b", &[0; 12], &[0xFF; 32]] {
                    values.push(Arg::Bytes(bytes.to_vec()));
                }
                values.push(Arg::Bytes(vec![b'a'; 20]));
            }
            changes.extend(values.into_iter().map(|value| Case {
                args: vec![(index, value)],
                ..Case::default()
            }));
        }
        if row.handle.is_some() {
            changes.extend(triggers(row, FaultCause::HandleNotLive));
        }
        let mut states = vec![
            Case::default(),
            Case {
                full: true,
                ..Case::default()
            },
            Case {
                setup: vec![Setup::Open(HandleKind::Gpio, PIN)],
                ..Case::default()
            },
        ];
        for method in hal_methods(row) {
            states.push(Case {
                fail: Some((method, HalError::UnsupportedMode)),
                ..Case::default()
            });
        }
        for state in &states {
            for change in &changes {
                let Some(case) = state.merge(change) else {
                    continue;
                };
                // A full table has no room for the extra handles some
                // changes open.
                let opens = case
                    .setup
                    .iter()
                    .filter(|s| matches!(s, Setup::Open(..) | Setup::OpenSecond(..)))
                    .count();
                if case.full && opens + usize::from(row.handle.is_some()) > HANDLES {
                    continue;
                }
                let built = build(row, &case);
                let (outcome, vm) = run(&built.program, case.fail.clone());
                let Err(error) = outcome else {
                    continue;
                };
                if error.ip != built.call_at {
                    continue;
                }
                faults_seen += 1;
                let popped = SENTINELS + row.operands.len() - vm.stack_len;
                let hal = case.fail.as_ref().map(|(_, e)| *e);
                let listed = row.faults.iter().any(|fault| {
                    usize::from(fault.popped) == popped
                        && match fault.cause.kind() {
                            FaultKind::Hal => hal.map(hal_error_kind) == Some(error.kind),
                            _ => error_kind(row, fault.cause, hal) == error.kind,
                        }
                });
                assert!(
                    listed,
                    "{} {case:?}: {:?} with {popped} popped is not in the table",
                    row.name, error.kind
                );
            }
        }
    }
    assert!(faults_seen > 300, "only {faults_seen} faults were provoked");
}

/// A value of each of the eight types.
fn one_of(set: TypeSet, number: u8) -> Arg {
    match set {
        TypeSet::UNIT => Arg::Unit,
        TypeSet::BOOL => Arg::Bool(true),
        TypeSet::U8 => Arg::U8(number),
        TypeSet::U16 => Arg::U16(number.into()),
        TypeSet::U32 => Arg::U32(number.into()),
        TypeSet::I16 => Arg::I16(number.into()),
        TypeSet::HANDLE => Arg::Handle(HandleKind::Gpio),
        TypeSet::BYTES => Arg::Bytes(b"a.b".to_vec()),
        other => panic!("not one type: {other:?}"),
    }
}

fn tag_of(slot: Slot) -> TypeSet {
    match slot {
        Slot::Unit => TypeSet::UNIT,
        Slot::Bool(_) => TypeSet::BOOL,
        Slot::U8(_) => TypeSet::U8,
        Slot::U16(_) => TypeSet::U16,
        Slot::U32(_) => TypeSet::U32,
        Slot::I16(_) => TypeSet::I16,
        Slot::Handle(_) => TypeSet::HANDLE,
        Slot::Bytes => TypeSet::BYTES,
    }
}

/// An operand outside its accepted set is a `TypeMismatch` with it and every
/// operand above it popped. This also pins each accepted set from outside.
#[test]
fn every_operand_refuses_every_type_outside_its_set() {
    for row in CALLS {
        for (index, &accepted) in row.operands.iter().enumerate() {
            for other in TypeSet::ANY.members() {
                if accepted.contains(other) {
                    continue;
                }
                let value = one_of(other, 1);
                // A gpio handle is a right type for a handle operand.
                let case = Case {
                    setup: if value == Arg::Handle(HandleKind::Gpio) {
                        vec![Setup::Open(HandleKind::Gpio, 20)]
                    } else {
                        Vec::new()
                    },
                    args: vec![(index, value)],
                    ..Case::default()
                };
                assert_fault(row, &case, RuntimeErrorKind::TypeMismatch, index as u8 + 1);
            }
        }
    }
}

/// What a successful run of a row looks like from outside.
#[derive(Debug, PartialEq)]
struct Success {
    depth: usize,
    top: Option<(TypeSet, Value)>,
    calls: Vec<(&'static str, Vec<u32>)>,
}

fn succeed(row: &CallSignature, case: &Case) -> (Success, Vm) {
    let built = build(row, case);
    let (outcome, vm) = run(&built.program, None);
    assert!(outcome.is_ok(), "{} {case:?}: {outcome:?}", row.name);
    assert_sentinels(&vm, row.name);
    let top = row.result.map(|_| {
        let index = vm.stack_len - 1;
        let slot = vm.stack[index];
        (tag_of(slot), slot.join(&vm.stack_bytes[index]))
    });
    let success = Success {
        depth: vm.stack_len,
        top,
        calls: vm.hal.calls.clone(),
    };
    (success, vm)
}

/// Each row succeeds, pushes what it says, and, for an operand with several
/// accepted types, behaves the same whichever one it is given.
#[test]
fn every_row_pushes_its_result_and_ignores_the_tag_within_a_set() {
    for row in CALLS {
        let (base, vm) = succeed(row, &Case::default());
        assert_eq!(
            base.depth,
            SENTINELS + usize::from(row.result.is_some()),
            "{}",
            row.name
        );
        match (row.result, base.top) {
            (None, None) => {}
            (Some(CallResult::Value(set)), Some((tag, _))) => assert_eq!(tag, set, "{}", row.name),
            (Some(CallResult::Handle(kind)), Some((TypeSet::HANDLE, Value::Handle(handle)))) => {
                let slot = vm.handles[usize::from(handle.index)];
                assert!(slot.open, "{}", row.name);
                assert_eq!(slot.kind, runtime_kind(kind), "{}", row.name);
                assert_eq!(slot.generation, handle.generation, "{}", row.name);
            }
            (result, top) => panic!("{}: {result:?} but {top:?}", row.name),
        }
        for (index, &accepted) in row.operands.iter().enumerate() {
            let number = match good_args(row)[index] {
                Arg::U8(v) => v,
                Arg::U32(v) => v as u8,
                _ => continue,
            };
            for member in accepted.members() {
                let case = Case {
                    args: vec![(index, one_of(member, number))],
                    ..Case::default()
                };
                let (got, _) = succeed(row, &case);
                assert_eq!(got, base, "{} operand {index} as {member:?}", row.name);
            }
        }
    }
}

/// A row with a handle operand takes only its kind, and closes exactly that
/// entry if and only if the row says so; a failed close changes nothing.
#[test]
fn only_the_rows_that_close_close_their_handle_and_only_when_they_succeed() {
    for row in CALLS.iter().filter(|row| row.handle.is_some()) {
        let kind = row.handle.unwrap();
        // Entry 0 is the operand, entry 1 a second handle of the same kind
        // (copy kept in local 7); the operand also has a copy on the stack.
        let case = Case {
            setup: vec![Setup::Open(kind, 20), Setup::OpenSecond(kind, 21)],
            ..Case::default()
        };
        let mut built = build(row, &case);
        let below = Program {
            code: {
                let mut copy = Program::default();
                copy.op(Op::LocalGet(local_of(kind)));
                copy.code
            },
            pool: Vec::new(),
        };
        // Splice the stack copy in just before the arming call.
        let mut armer = Program::default();
        armer.arm();
        let at = built
            .program
            .code
            .windows(armer.code.len())
            .position(|w| w == armer.code)
            .unwrap();
        built.program.code.splice(at..at, below.code);

        let fail = hal_methods(row).remove(0);
        for failing in [false, true] {
            let (outcome, vm) = run(
                &built.program,
                failing.then(|| (fail.clone(), HalError::BoardFault)),
            );
            assert_eq!(outcome.is_err(), failing, "{}: {outcome:?}", row.name);
            let closed = row.closes_handle && !failing;
            assert_eq!(vm.handles[0].open, !closed, "{} closes", row.name);
            assert!(vm.handles[1].open, "{}: another entry was closed", row.name);
            let generation = |slot: Slot| match slot {
                Slot::Handle(handle) => handle.generation,
                other => panic!("{}: {other:?}", row.name),
            };
            let expected = if closed { 0 } else { 1 };
            assert_eq!(generation(vm.stack[SENTINELS]), expected, "{}", row.name);
            assert_eq!(
                generation(vm.locals[usize::from(local_of(kind))]),
                expected,
                "{}",
                row.name
            );
            // The other handle's copy is never touched.
            assert_ne!(generation(vm.locals[usize::from(COPY)]), 0, "{}", row.name);
        }
    }
}

/// A call that returns at once is not a budget check point; any other is.
#[test]
fn each_row_is_a_check_point_exactly_when_it_may_wait() {
    for row in CALLS {
        let built = build(row, &Case::default());
        // Everything up to the call, left on the stack.
        let mut before = built.program.clone();
        before.code.truncate(built.call_at);
        let (outcome, mut vm) = run(&before, None);
        assert!(outcome.is_ok(), "{}: {outcome:?}", row.name);

        let mut after = Program::default();
        after.call(row.id);
        after.op(Op::Nop);
        let report = vm
            .run_code_slice_with_const_pool(&after.code, &[], &mut RunCursor::new(), 1)
            .unwrap();
        let expected = if row.returns_at_once {
            RunStatus::Halted
        } else {
            RunStatus::BudgetExceeded
        };
        assert_eq!(report.status, expected, "{}", row.name);
        assert_eq!(returns_at_once(row.id), row.returns_at_once, "{}", row.name);
    }
}

/// An id is dispatched by the interpreter exactly when the table has its row.
#[test]
fn the_interpreter_dispatches_exactly_the_ids_in_the_table() {
    for id in 0..=u16::MAX {
        // An empty stack: a known capability gets as far as popping (or
        // runs), an unknown one is refused.
        let mut vm = Vm::new(TableHal::default());
        let refused = matches!(
            vm.call(id, 0),
            Err(RuntimeError {
                kind: RuntimeErrorKind::UnsupportedCapability,
                ..
            })
        );
        assert_eq!(refused, call_signature(id).is_none(), "id {id:#x}");
    }
}

/// With one operand fewer than the row lists, a call underflows; with none
/// spare, it does not.
#[test]
fn every_call_needs_exactly_its_operands() {
    for row in CALLS.iter().filter(|row| !row.operands.is_empty()) {
        let mut program = Program::default();
        if let Some(kind) = row.handle {
            program.setup(&[Setup::Open(kind, 20)]);
        }
        // All but the deepest operand.
        let args = good_args(row);
        program.push_all(&args[..args.len() - 1]);
        let at = program.call(row.id);
        let (outcome, _) = run(&program, None);
        assert_eq!(
            outcome,
            Err(RuntimeError {
                ip: at,
                kind: RuntimeErrorKind::StackUnderflow
            }),
            "{}",
            row.name
        );
    }
}

// ------------------------------------------------------------ instructions

/// The instruction rows that have a stack effect of their own.
fn stack_rows() -> impl Iterator<
    Item = (
        &'static InstructionSignature,
        &'static [TypeSet],
        &'static [Output],
    ),
> {
    INSTRUCTIONS.iter().filter_map(|row| match row.effect {
        InstructionEffect::Stack { operands, results } => Some((row, operands, results)),
        InstructionEffect::Call => None,
    })
}

/// Every assignment of one accepted type to each operand.
fn combinations(operands: &[TypeSet]) -> Vec<Vec<TypeSet>> {
    operands.iter().fold(vec![Vec::new()], |prefixes, &set| {
        prefixes
            .iter()
            .flat_map(|prefix| {
                set.members().map(move |member| {
                    let mut next = prefix.clone();
                    next.push(member);
                    next
                })
            })
            .collect()
    })
}

/// Two distinct numbers, so `DUP`, `SWAP` and `OVER` can be told apart.
const NUMBERS: [u8; 2] = [6, 3];

fn operand_args(types: &[TypeSet]) -> Vec<Arg> {
    types
        .iter()
        .enumerate()
        .map(|(index, &set)| one_of(set, NUMBERS[index]))
        .collect()
}

/// The sentinels, a gpio handle in its local, a value in local 0 and the
/// operands.
fn instruction_prefix(args: &[Arg]) -> Program {
    let mut program = Program::with_sentinels();
    program.push(&Arg::U8(PIN as u8));
    program.push(&Arg::U8(1));
    // Mode 1 on top, pin below.
    program.call(CAP_GPIO_OPEN);
    program.op(Op::LocalSet(local_of(HandleKind::Gpio)));
    program.push_all(args);
    program
}

/// The example instruction, with the local it names filled in.
fn example(row: &InstructionSignature) -> Op {
    match row.example {
        Op::LocalGet(_) => Op::LocalGet(local_of(HandleKind::Gpio)),
        Op::LocalSet(_) => Op::LocalSet(1),
        other => other,
    }
}

/// Each instruction pops and pushes what its row says, for every accepted
/// type, and computes the same number whichever member of a set it is given.
#[test]
fn every_instruction_row_has_the_effect_it_states() {
    for (row, operands, results) in stack_rows() {
        let mut computed: Option<u32> = None;
        for types in combinations(operands) {
            let what = format!("{} {types:?}", row.name);
            let mut program = instruction_prefix(&operand_args(&types));
            let (outcome, before) = run(&program, None);
            assert!(outcome.is_ok(), "{what}: {outcome:?}");
            program.op(example(row));
            let (outcome, after) = run(&program, None);
            let report = outcome.unwrap_or_else(|error| panic!("{what}: {error:?}"));

            let base = before.stack_len - operands.len();
            assert_eq!(after.stack_len, base + results.len(), "{what}");
            assert_eq!(&after.stack[..base], &before.stack[..base], "{what}");
            // Operand `n` in pop order was `n` below the top.
            let operand = |n: u8| before.stack[before.stack_len - 1 - usize::from(n)];
            for (position, &output) in results.iter().enumerate() {
                let got = after.stack[base + position];
                match output {
                    Output::Of(set) => assert_eq!(tag_of(got), set, "{what}"),
                    Output::Operand(n) => assert_eq!(got, operand(n), "{what}"),
                    Output::Local => {
                        let local = after.locals[usize::from(local_of(HandleKind::Gpio))];
                        assert_eq!(got, local, "{what}");
                    }
                }
            }
            if row.example == Op::ReturnTop {
                let top = before.stack_len - 1;
                let value = before.stack[top].join(&before.stack_bytes[top]);
                assert_eq!(report.return_value, value, "{what}");
            }
            // The tag invariant: a computed value depends only on the
            // numbers, never on which member of the set carried them.
            if let [Output::Of(_)] = results {
                if !operands.is_empty() && operands[0] != TypeSet::ANY {
                    let number = match after.stack[base] {
                        Slot::Bool(b) => u32::from(b),
                        Slot::U32(v) => v,
                        other => panic!("{what}: {other:?}"),
                    };
                    assert_eq!(*computed.get_or_insert(number), number, "{what}");
                }
            }
        }
    }
}

/// An instruction refuses the types outside its operands' sets, with that
/// operand and those above it popped.
#[test]
fn every_instruction_operand_refuses_every_type_outside_its_set() {
    for (row, operands, _) in stack_rows() {
        for (index, &accepted) in operands.iter().enumerate() {
            for other in TypeSet::ANY.members() {
                if accepted.contains(other) {
                    continue;
                }
                let mut args: Vec<Arg> = operands
                    .iter()
                    .map(|set| one_of(set.members().next().unwrap(), 1))
                    .collect();
                args[index] = one_of(other, 1);
                let mut program = instruction_prefix(&args);
                let at = program.op(example(row));
                let (outcome, vm) = run(&program, None);
                let what = format!("{} operand {index} as {other:?}", row.name);
                assert_eq!(
                    outcome,
                    Err(RuntimeError {
                        ip: at,
                        kind: RuntimeErrorKind::TypeMismatch
                    }),
                    "{what}"
                );
                assert_eq!(
                    vm.stack_len,
                    SENTINELS + operands.len() - index - 1,
                    "{what}"
                );
            }
        }
    }
}

/// With one operand fewer than its row lists, an instruction underflows.
#[test]
fn every_instruction_needs_exactly_its_operands() {
    for (row, operands, results) in stack_rows() {
        assert_eq!(
            stack_effect(row.example),
            (operands.len() as i16, results.len() as i16)
        );
        for have in [operands.len(), operands.len().saturating_sub(1)] {
            let mut program = Program::default();
            for &set in &operands[..have] {
                // Any accepted type will do; `u8` where all are accepted.
                let member = if set == TypeSet::ANY {
                    TypeSet::U8
                } else {
                    set.members().next().unwrap()
                };
                program.push(&one_of(member, 1));
            }
            let at = program.op(row.example);
            let (outcome, _) = run(&program, None);
            if have == operands.len() {
                assert!(outcome.is_ok(), "{}: {outcome:?}", row.name);
            } else {
                assert_eq!(
                    outcome,
                    Err(RuntimeError {
                        ip: at,
                        kind: RuntimeErrorKind::StackUnderflow
                    }),
                    "{}",
                    row.name
                );
            }
        }
    }
}

/// `LOCAL_GET` of a local nobody assigned pushes `unit`: the other half of
/// the `Local` result.
#[test]
fn an_unassigned_local_reads_as_unit() {
    let mut program = Program::default();
    program.push(&Arg::Unit);
    let (outcome, vm) = run(&program, None);
    assert!(outcome.is_ok());
    assert_eq!(&vm.stack[..vm.stack_len], &[Slot::Unit]);
}

// ------------------------------------------------------------- regressions

/// `network.udp.read_bytes` handed any length to the board, unlike every
/// other bounded read. A length above the byte buffer is now refused with the
/// handle still on the stack, and the board is never asked for it.
#[test]
fn a_udp_read_longer_than_a_buffer_never_reaches_the_board() {
    let row = call_signature(CAP_NETWORK_UDP_READ_BYTES).unwrap();
    for len in [32, 33, 255] {
        let case = Case {
            args: vec![(0, Arg::U8(len))],
            ..Case::default()
        };
        let built = build(row, &case);
        let (outcome, vm) = run(&built.program, None);
        let asked: Vec<u32> = vm
            .hal
            .calls
            .iter()
            .filter(|(method, _)| *method == "network_udp_read_bytes")
            .map(|(_, args)| args[1])
            .collect();
        if usize::from(len) <= MAX_BYTE_BUFFER_LEN {
            assert!(outcome.is_ok(), "{len}: {outcome:?}");
            assert_eq!(asked, [u32::from(len)]);
        } else {
            assert_eq!(
                outcome,
                Err(RuntimeError {
                    ip: built.call_at,
                    kind: RuntimeErrorKind::ByteBufferTooLarge
                }),
                "{len}"
            );
            assert_eq!(asked, [0u32; 0], "{len}: the board was asked");
            assert_eq!(vm.stack_len, SENTINELS + 1, "{len}");
        }
    }
}

// -------------------------------------------------- BVM25's review probes

// The programs an adversarial review of BVM25 used against this interpreter
// (BVM25, "Reproducing"). Each pins a behaviour the typed fast form must
// reproduce. The `gpio.open` mode 4 probe is the `GpioModeOutOfRange` row,
// above.

/// Run `ops` through the public entry, validated first.
fn probe(ops: &[Op]) -> Result<RunReport, RuntimeError> {
    let mut program = Program::default();
    for &op in ops {
        program.op(op);
    }
    run_public(&program, None)
}

fn fault(ip: usize, kind: RuntimeErrorKind) -> Result<RunReport, RuntimeError> {
    Err(RuntimeError { ip, kind })
}

/// A local whose type depends on the path: an integer on the first lap, a
/// `bool` on the second.
#[test]
fn probe_a_local_that_changes_type_faults_on_the_second_lap() {
    let outcome = probe(&[
        Op::PushU8(1),
        Op::LocalSet(0),
        Op::LocalGet(0), // 4: the loop head
        Op::PushU8(1),
        Op::AddU32, // 8
        Op::Drop,
        Op::PushTrue,
        Op::LocalSet(0),
        Op::JumpS8(-11),
    ]);
    assert_eq!(outcome, fault(8, RuntimeErrorKind::TypeMismatch));
}

/// A copy of a handle kept in a local must not match the handle that reuses
/// its entry after the eight-bit generation has wrapped.
#[test]
fn probe_a_handle_copy_stays_stale_after_the_generation_wraps() {
    const OPEN: [Op; 3] = [
        Op::PushU8(5),
        Op::PushU8(1),
        Op::CallU8(CAP_GPIO_OPEN as u8),
    ];
    const CLOSE: Op = Op::CallU8(CAP_GPIO_CLOSE as u8);
    let mut ops = OPEN.to_vec();
    ops.extend([Op::LocalSet(0), Op::LocalGet(0), CLOSE]);
    for _ in 0..254 {
        ops.extend(OPEN);
        ops.push(CLOSE);
    }
    // The 256th handle of this entry has the first one's generation again.
    ops.extend(OPEN);
    ops.extend([Op::Drop, Op::LocalGet(0)]);
    let mut program = Program::default();
    for &op in &ops {
        program.op(op);
    }
    let at = program.op(Op::CallU8(CAP_GPIO_READ as u8));
    assert_eq!(
        run_public(&program, None),
        fault(at, RuntimeErrorKind::HandleNotFound)
    );
}

/// Thirty copies of a wide constant before a jump: few bytes, many values.
#[test]
fn probe_many_copies_of_a_constant_before_a_jump_run() {
    let mut ops = vec![Op::PushU32(0x0102_0304)];
    ops.extend([Op::Dup; 14]);
    ops.push(Op::JumpS8(0));
    assert_eq!(probe(&ops).map(|r| r.status), Ok(RunStatus::Halted));
}

/// A bottom-tested loop: its body is first reached by the backward jump.
#[test]
fn probe_a_bottom_tested_loop_counts_down() {
    let report = probe(&[
        Op::PushU8(3),
        Op::LocalSet(0),
        Op::JumpS8(7),   // to the condition
        Op::LocalGet(0), // 6: the body
        Op::PushU8(1),
        Op::SubU32,
        Op::LocalSet(0),
        Op::LocalGet(0), // 13: the condition
        Op::NezU32,
        Op::JumpIfTrueS8(-12),
        Op::LocalGet(0),
        Op::ReturnTop,
    ])
    .unwrap();
    assert_eq!(report.return_value, Value::U32(0));
}

/// A backward jump that arrives with a local unassigned, on the path that
/// skipped the assignment: the `ADD` at offset 11 finds `unit`.
#[test]
fn probe_a_backward_jump_with_an_unassigned_local_faults_at_the_add() {
    let program = |take_the_assignment: bool| {
        probe(&[
            if take_the_assignment {
                Op::PushTrue
            } else {
                Op::PushFalse
            },
            Op::JumpIfFalseS8(10), // over the assignment, to the last jump
            Op::PushU8(1),
            Op::LocalSet(0),
            Op::LocalGet(0), // 7: h
            Op::PushU8(1),
            Op::AddU32, // 11
            Op::Halt,
            Op::JumpS8(-8), // 13: back to h
        ])
    };
    assert_eq!(program(false), fault(11, RuntimeErrorKind::TypeMismatch));
    assert_eq!(program(true).map(|r| r.status), Ok(RunStatus::Halted));
}
