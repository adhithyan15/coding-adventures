//! Shared by the fast-form tests and the 32-bit runner: a HAL that records
//! everything, two ways to run one module, and a generator of programs.

#![allow(dead_code)]

use std::cell::Cell;
use std::collections::BTreeSet;

use board_vm_asm::Assembler;
use board_vm_ir::{Module, Op, *};
use board_vm_runtime::fast::{op, ImageInfo, ImageKey, NoImage, Port, Request, Workspace};
use board_vm_runtime::fast::{
    FastForm, FastRunError, ImageInfo as Info, ImageKey as Key, ProgramId,
};
use board_vm_runtime::{
    BusKind, BusLines, ByteBuffer, GpioMode, HalError, Level, RunCursor, RunEnd, RunReport,
    Runtime, RuntimeError, Value,
};

use board_vm_runtime as hal_runtime;
#[path = "../support/fake_hal.rs"]
mod fake_hal;
pub use fake_hal::FakeHal;
use fake_hal::{HalModel, FROM_MODEL};

pub use crate::MAX_STACK;
pub type Vm<const BITS: u64 = FROM_MODEL> = Runtime<FakeHal<Rec, BITS>, MAX_STACK, 4>;
pub const WORDS: usize = 2048;

pub fn port() -> Port {
    Port::for_max_stack(MAX_STACK as u8, Rec::PIN_COUNT)
}

pub const fn caps() -> FeatureSet {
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

// ---------------------------------------------------------------------------
// The recording HAL
// ---------------------------------------------------------------------------

pub type Event = (&'static str, u32, u32);

/// Records every call. The `fail_at`-th fallible call returns `error` and is
/// recorded too, so both runs must fail at the same place with the same
/// arguments. A second failure can be injected into a later (release) call.
#[derive(Default)]
pub struct Rec {
    pub events: Vec<Event>,
    pub calls: u32,
    pub fail_at: Option<(u32, HalError)>,
    pub fail_close: bool,
    pub now: Cell<u32>,
    /// How far one reading of the clock moves it; `None` is 7.
    pub tick: Option<u32>,
    /// The clock stands still after this many readings.
    pub stops_after: Option<u32>,
    pub clock_reads: Cell<u32>,
    /// Whether a sleep moves the clock by what it asked for.
    pub sleep_moves: bool,
    pub reads: u32,
    /// The tokens that are open, each with the kind that opened it.
    pub live: Vec<(&'static str, u32)>,
    /// Calls made with a token that was not open, or was of another kind.
    pub bad_tokens: Vec<Event>,
}

impl Rec {
    fn call(&mut self, name: &'static str, a: u32, b: u32) -> Result<(), HalError> {
        self.events.push((name, a, b));
        let index = self.calls;
        self.calls += 1;
        let result = match self.fail_at {
            Some((at, error)) if at == index => Err(error),
            _ if self.fail_close && name.ends_with("close") => Err(HalError::ResourceBusy),
            _ => Ok(()),
        };
        // An open's token is chosen by its caller below, from these numbers.
        let token = match name {
            "open" => 1000 + a,
            "i2c.open" => 2000 + a,
            "uart.open" => 4000 + a,
            "can.open" => 5000 + a,
            "tcp.open" => 6000 + (b & 0xFFFF),
            "udp.open" => 7000 + (b & 0xFFFF),
            _ => a,
        };
        self.track(name, token, result);
        result
    }

    /// Note a token opened, or a use of one.
    fn track(&mut self, name: &'static str, token: u32, result: Result<(), HalError>) {
        let Some((kind, verb)) = name.split_once('.').or(Some(("gpio", name))) else {
            return;
        };
        let kind: &'static str = match kind {
            "gpio" => "gpio",
            "i2c" => "i2c",
            "uart" => "uart",
            "can" => "can",
            "tcp" => "tcp",
            "udp" => "udp",
            _ => return,
        };
        let uses = match kind {
            "gpio" => matches!(verb, "write" | "read" | "close"),
            _ => verb != "open",
        };
        if verb == "open" {
            if result.is_ok() {
                self.live.push((kind, token));
            }
        } else if uses {
            let found = self.live.iter().position(|&open| open == (kind, token));
            match found {
                None => self.bad_tokens.push((name, token, 0)),
                Some(at) if verb == "close" && result.is_ok() => {
                    self.live.remove(at);
                }
                Some(_) => {}
            }
        }
    }

    fn read_byte(&mut self) -> u8 {
        self.reads = self.reads.wrapping_add(1);
        (self.reads.wrapping_mul(2_654_435_761) >> 27) as u8
    }
}

impl HalModel for Rec {
    const PIN_COUNT: u16 = 64;
    const FEATURES: FeatureSet = caps();

    fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
        self.call("open", pin.into(), mode as u32)?;
        Ok(1000 + u32::from(pin))
    }
    fn gpio_write(&mut self, token: u32, level: Level) -> Result<(), HalError> {
        self.call("write", token, (level == Level::High).into())
    }
    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError> {
        let high = self.read_byte() & 1 == 1;
        self.call("read", token, high.into())?;
        Ok(if high { Level::High } else { Level::Low })
    }
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        self.call("close", token, 0)
    }
    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.call("sleep", duration_ms.into(), 0)?;
        if self.sleep_moves {
            self.now
                .set(self.now.get().wrapping_add(duration_ms.into()));
        }
        Ok(())
    }
    fn now_ms(&self) -> u32 {
        let read = self.clock_reads.get();
        self.clock_reads.set(read.wrapping_add(1));
        let stopped = self.stops_after.is_some_and(|reads| read >= reads);
        let tick = if stopped { 0 } else { self.tick.unwrap_or(7) };
        let now = self.now.get().wrapping_add(tick);
        self.now.set(now);
        now
    }
    fn pwm_write(&mut self, pin: u16, duty: u16) -> Result<(), HalError> {
        self.call("pwm", pin.into(), duty.into())
    }
    fn adc_read(&mut self, pin: u16) -> Result<u16, HalError> {
        self.call("adc", pin.into(), 0)?;
        Ok(u16::from(self.read_byte()))
    }
    fn dac_write_u12(&mut self, pin: u16, sample: u16) -> Result<(), HalError> {
        self.call("dac", pin.into(), sample.into())
    }
    fn i2c_open(&mut self, bus: u16) -> Result<u32, HalError> {
        self.call("i2c.open", bus.into(), 0)?;
        Ok(2000 + u32::from(bus))
    }
    fn i2c_write_u8(&mut self, token: u32, address: u16, byte: u8) -> Result<(), HalError> {
        self.call(
            "i2c.write_u8",
            token,
            u32::from(address) << 8 | u32::from(byte),
        )
    }
    fn i2c_read_u8(&mut self, token: u32, address: u16) -> Result<u8, HalError> {
        self.call("i2c.read_u8", token, address.into())?;
        Ok(self.read_byte())
    }
    fn i2c_write(&mut self, token: u32, address: u16, bytes: &[u8]) -> Result<(), HalError> {
        self.call(
            "i2c.write",
            token,
            u32::from(address) << 8 | checksum(bytes),
        )
    }
    fn i2c_read(&mut self, _: u32, _: u16, _: u8) -> Result<ByteBuffer, HalError> {
        Ok(ByteBuffer::empty())
    }
    fn spi_open(&mut self, bus: u16) -> Result<u32, HalError> {
        self.call("spi.open", bus.into(), 0)?;
        Ok(3000 + u32::from(bus))
    }
    fn uart_open(&mut self, bus: u16) -> Result<u32, HalError> {
        self.call("uart.open", bus.into(), 0)?;
        Ok(4000 + u32::from(bus))
    }
    fn uart_write(&mut self, token: u32, byte: u8) -> Result<(), HalError> {
        self.call("uart.write", token, byte.into())
    }
    fn uart_read(&mut self, token: u32) -> Result<u8, HalError> {
        self.call("uart.read", token, 0)?;
        Ok(self.read_byte())
    }
    fn can_open(&mut self, bus: u16) -> Result<u32, HalError> {
        self.call("can.open", bus.into(), 0)?;
        Ok(5000 + u32::from(bus))
    }
    fn can_write(&mut self, token: u32, byte: u8) -> Result<(), HalError> {
        self.call("can.write", token, byte.into())
    }
    fn can_read(&mut self, token: u32) -> Result<u8, HalError> {
        self.call("can.read", token, 0)?;
        Ok(self.read_byte())
    }
    fn led_matrix_frame(&mut self, frame: [u32; 3]) -> Result<(), HalError> {
        self.call("matrix", frame[0] ^ frame[1].rotate_left(7), frame[2])
    }
    fn rtc_now(&mut self) -> Result<u32, HalError> {
        self.call("rtc.now", 0, 0)?;
        Ok(1_700_000_000)
    }
    fn rtc_set(&mut self, epoch: u32) -> Result<(), HalError> {
        self.call("rtc.set", epoch, 0)
    }
    fn watchdog_configure(&mut self, timeout: u32) -> Result<(), HalError> {
        self.call("wd.configure", timeout, 0)
    }
    fn watchdog_kick(&mut self) -> Result<(), HalError> {
        self.call("wd.kick", 0, 0)
    }
    fn storage_size(&mut self, region: u16) -> Result<u32, HalError> {
        self.call("storage.size", region.into(), 0)?;
        Ok(4096)
    }
    fn network_tcp_open(&mut self, i: u16, ip: u32, port: u16) -> Result<u32, HalError> {
        self.call("tcp.open", ip, u32::from(i) << 16 | u32::from(port))?;
        Ok(6000 + u32::from(port))
    }
    fn network_tcp_write(&mut self, token: u32, byte: u8) -> Result<(), HalError> {
        self.call("tcp.write", token, byte.into())
    }
    fn network_tcp_read(&mut self, token: u32) -> Result<u8, HalError> {
        self.call("tcp.read", token, 0)?;
        Ok(self.read_byte())
    }
    fn network_tcp_connected(&mut self, token: u32) -> Result<bool, HalError> {
        self.call("tcp.connected", token, 0)?;
        Ok(self.read_byte() & 1 == 1)
    }
    fn network_tcp_close(&mut self, token: u32) -> Result<(), HalError> {
        self.call("tcp.close", token, 0)
    }
    fn network_udp_open(&mut self, i: u16, ip: u32, port: u16) -> Result<u32, HalError> {
        self.call("udp.open", ip, u32::from(i) << 16 | u32::from(port))?;
        Ok(7000 + u32::from(port))
    }
    fn network_udp_write(&mut self, token: u32, byte: u8) -> Result<(), HalError> {
        self.call("udp.write", token, byte.into())
    }
    fn network_udp_write_bytes(&mut self, token: u32, bytes: &[u8]) -> Result<(), HalError> {
        self.call("udp.write_bytes", token, checksum(bytes))
    }
    fn network_udp_read(&mut self, token: u32) -> Result<u8, HalError> {
        self.call("udp.read", token, 0)?;
        Ok(self.read_byte())
    }
    fn network_udp_close(&mut self, token: u32) -> Result<(), HalError> {
        self.call("udp.close", token, 0)
    }
    fn network_wifi_status(&mut self, interface: u16) -> Result<u8, HalError> {
        self.call("wifi.status", interface.into(), 0)?;
        Ok(3)
    }
    fn network_dns_resolve(&mut self, i: u16, host: &[u8]) -> Result<u32, HalError> {
        self.call("dns.resolve", i.into(), checksum(host))?;
        Ok(0x0A00_0001)
    }

    fn pwm_release(&mut self, pin: u16) -> Result<(), HalError> {
        self.call("pwm.release", pin.into(), 0)
    }
    fn dac_release(&mut self, pin: u16) -> Result<(), HalError> {
        self.call("dac.release", pin.into(), 0)
    }
    fn led_matrix_release(&mut self) -> Result<(), HalError> {
        self.call("matrix.release", 0, 0)
    }
    fn i2c_close(&mut self, token: u32) -> Result<(), HalError> {
        self.call("i2c.close", token, 0)
    }
    fn spi_close(&mut self, token: u32) -> Result<(), HalError> {
        self.call("spi.close", token, 0)
    }
    fn uart_close(&mut self, token: u32) -> Result<(), HalError> {
        self.call("uart.close", token, 0)
    }
    fn can_close(&mut self, token: u32) -> Result<(), HalError> {
        self.call("can.close", token, 0)
    }
    fn fault_stop(&mut self) -> bool {
        true
    }
    fn bus_lines(&self, _: BusKind, _: u16) -> BusLines {
        BusLines::NONE
    }
}

fn checksum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(bytes.len() as u32, |sum, &b| {
        sum.wrapping_mul(31).wrapping_add(b.into())
    })
}

// ---------------------------------------------------------------------------
// Running one module both ways
// ---------------------------------------------------------------------------

/// How one run is made.
#[derive(Debug, Clone, Copy)]
pub struct Plan {
    /// Instructions per slice.
    pub slice: u32,
    /// Resume after every pause until the run ends, at most this often.
    pub max_slices: usize,
    pub end: RunEnd,
    pub fail_at: Option<(u32, HalError)>,
    pub fail_close: bool,
    /// Changes what the HAL's reads and clock return, so that one program
    /// can be taken down different paths.
    pub salt: u32,
}

impl Plan {
    pub fn budget(slice: u32) -> Self {
        Self {
            slice,
            max_slices: 1,
            end: RunEnd::FOREGROUND,
            fail_at: None,
            fail_close: false,
            salt: 0,
        }
    }
    pub fn kept(slice: u32) -> Self {
        Self {
            end: RunEnd {
                background: false,
                keep: true,
            },
            ..Self::budget(slice)
        }
    }
    pub fn sliced(slice: u32, max_slices: usize) -> Self {
        Self {
            max_slices,
            end: RunEnd::BACKGROUND,
            ..Self::budget(slice)
        }
    }
}

/// Everything a host or a later run could see.
#[derive(Debug, PartialEq, Eq)]
pub struct Observed {
    pub reports: Vec<Result<RunReport, RuntimeError>>,
    pub events: Vec<Event>,
    pub stack: Vec<Value>,
    /// What releasing afterwards does: the handles still open.
    pub released: Vec<Event>,
}

pub fn parse(bytes: &[u8]) -> Module<'_> {
    parse_module(bytes).expect("a module")
}

fn observe(mut vm: Vm, reports: Vec<Result<RunReport, RuntimeError>>) -> Observed {
    // While a run is paused the stack interpreter holds its live stack and
    // the fast form holds a frame; neither is observable by a host.
    let paused = matches!(
        reports.last(),
        Some(Ok(r)) if r.status == board_vm_runtime::RunStatus::BudgetExceeded
    );
    let stack = if paused {
        Vec::new()
    } else {
        (0..vm.stack_depth())
            .filter_map(|i| vm.kept_value(i))
            .collect()
    };
    let events = std::mem::take(&mut vm.hal_mut().events);
    assert_eq!(vm.hal().bad_tokens, [], "{events:?}");
    vm.hal_mut().fail_at = None;
    vm.hal_mut().fail_close = false;
    let _ = vm.release_all();
    let released = std::mem::take(&mut vm.hal_mut().events);
    Observed {
        reports,
        events,
        stack,
        released,
    }
}

/// A fresh runtime for one run, its entry handle already on the stack if the
/// module asks for one. Failures are armed only after that setup.
fn new_vm(module: &Module<'_>, plan: Plan) -> Vm {
    let mut vm = Runtime::new(FakeHal::default());
    if module.flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0 {
        leave_a_handle(&mut vm);
    }
    vm.hal_mut().reads = plan.salt.wrapping_mul(977);
    vm.hal_mut().now.set(plan.salt.wrapping_mul(0x0101_0101));
    vm.hal_mut().fail_at = plan.fail_at;
    vm.hal_mut().fail_close = plan.fail_close;
    vm
}

/// A module that leaves one GPIO handle on the stack, for a flagged module.
pub fn leave_a_handle(vm: &mut Vm) {
    let mut asm = Assembler::new();
    asm.op(Op::PushU8(9))
        .op(Op::PushU8(1))
        .op(call(CAP_GPIO_OPEN));
    let code = asm.assemble_code().expect("three instructions");
    vm.run_code_slice(
        &code,
        &mut RunCursor::new(),
        100,
        RunEnd {
            background: false,
            keep: true,
        },
    )
    .expect("open pin 9");
    vm.hal_mut().events.clear();
    vm.hal_mut().calls = 0;
}

pub fn run_stack(module: &Module<'_>, plan: Plan) -> Observed {
    let mut vm = new_vm(module, plan);
    let mut cursor = RunCursor::new();
    let mut reports = Vec::new();
    for _ in 0..plan.max_slices {
        let report = vm.run_module_slice(module, &mut cursor, plan.slice, plan.end);
        let paused = matches!(
            report,
            Ok(r) if r.status == board_vm_runtime::RunStatus::BudgetExceeded
        ) && plan.end.background;
        reports.push(report);
        if !paused {
            break;
        }
    }
    observe(vm, reports)
}

/// Why a run was not the fast form's, or did not finish as a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NoImage,
    StaleImage,
    NotKeepable,
    SliceLimitTooLarge,
    EntryStack,
    CursorInvalidated,
    /// The slice reached the test's step bound.
    DidNotEnd,
}

impl From<board_vm_runtime::fast::Refusal> for Refusal {
    fn from(refusal: board_vm_runtime::fast::Refusal) -> Self {
        use board_vm_runtime::fast::Refusal as R;
        match refusal {
            R::NoImage => Self::NoImage,
            R::StaleImage => Self::StaleImage,
            R::NotKeepable => Self::NotKeepable,
            R::SliceLimitTooLarge => Self::SliceLimitTooLarge,
            R::EntryStack => Self::EntryStack,
        }
    }
}

pub type Outcome = Result<Result<board_vm_runtime::RunReport, RuntimeError>, Refusal>;

/// What a board holds for the fast form: its memory and its run record's
/// cursor.
pub struct FastBoard<'a> {
    pub form: FastForm<'a>,
    pub cursor: RunCursor,
    /// The program the board says it is running.
    pub program: ProgramId,
}

impl<'a> FastBoard<'a> {
    pub fn new(words: &'a mut [u32]) -> Self {
        Self {
            form: FastForm::new(words),
            cursor: RunCursor::new(),
            program: ProgramId {
                slot: 0,
                generation: 1,
            },
        }
    }

    pub fn translate(
        &mut self,
        request: Request<'_>,
        workspace: &mut Workspace,
    ) -> Result<Info, NoImage> {
        self.form.translate(request, workspace)
    }

    pub fn load_unchecked(&mut self, words: &[u32], key: Key, info: Info) {
        self.form.load_unchecked(words, key, info);
    }

    /// Start a new run, which must be the fast form's.
    pub fn run<const BITS: u64>(
        &mut self,
        vm: &mut Vm<BITS>,
        module: &Module<'_>,
        workspace: &mut Workspace,
        limit: u32,
        end: RunEnd,
    ) -> Outcome {
        if let Some(refusal) = vm.fast_refusal(&self.form, self.program, module, limit, end) {
            return Err(refusal.into());
        }
        self.cursor = RunCursor::new();
        self.resume(vm, module, workspace, limit, end)
    }

    /// Go on with the run the cursor names.
    pub fn resume<const BITS: u64>(
        &mut self,
        vm: &mut Vm<BITS>,
        module: &Module<'_>,
        workspace: &mut Workspace,
        limit: u32,
        end: RunEnd,
    ) -> Outcome {
        self.form.did_not_end = false;
        let outcome = vm.run_module_fast_slice(
            &mut self.form,
            self.program,
            module,
            workspace,
            &mut self.cursor,
            limit,
            end,
        );
        if self.form.did_not_end {
            return Err(Refusal::DidNotEnd);
        }
        match outcome {
            Ok(report) => Ok(Ok(report)),
            Err(FastRunError::Run(error)) => Ok(Err(error)),
            Err(FastRunError::CursorInvalidated) => Err(Refusal::CursorInvalidated),
        }
    }
}

/// The fast form's run, on a board whose cache already holds the image.
pub fn run_fast(
    board: &mut FastBoard<'_>,
    workspace: &mut Workspace,
    module: &Module<'_>,
    plan: Plan,
) -> Result<Observed, Refusal> {
    let mut vm = new_vm(module, plan);
    let mut reports = Vec::new();
    for index in 0..plan.max_slices {
        let report = if index == 0 {
            board.run(&mut vm, module, workspace, plan.slice, plan.end)?
        } else {
            board.resume(&mut vm, module, workspace, plan.slice, plan.end)?
        };
        let paused = matches!(
            report,
            Ok(r) if r.status == board_vm_runtime::RunStatus::BudgetExceeded
        ) && plan.end.background;
        reports.push(report);
        if !paused {
            break;
        }
    }
    Ok(observe(vm, reports))
}

pub fn request<'a>(module: &'a Module<'a>) -> Request<'a> {
    Request {
        slot: 0,
        generation: 1,
        module,
        capabilities: caps(),
        port: port(),
    }
}

/// A board with `module` translated, or the reason it has no image.
pub struct Bench {
    pub words: Vec<u32>,
    pub workspace: Box<Workspace>,
}

impl Bench {
    pub fn new() -> Self {
        Self {
            words: vec![0; WORDS],
            workspace: Box::new(Workspace::new()),
        }
    }

    pub fn translate(&mut self, module: &Module<'_>) -> Result<(ImageInfo, Vec<u32>), NoImage> {
        let mut board = FastBoard::new(&mut self.words);
        let info = board.translate(request(module), &mut self.workspace)?;
        Ok((info, board.form.image().words().to_vec()))
    }

    /// Run `module` under `plan` both ways and require equality. `Ok(false)`
    /// if the module has no image or the run is not the fast form's.
    pub fn compare(&mut self, bytes: &[u8], plan: Plan) -> Result<bool, NoImage> {
        let module = parse(bytes);
        let mut board = FastBoard::new(&mut self.words);
        board.translate(request(&module), &mut self.workspace)?;
        let fast = match run_fast(&mut board, &mut self.workspace, &module, plan) {
            Ok(observed) => observed,
            Err(Refusal::NotKeepable) => return Ok(false),
            Err(refusal) => panic!("refused {refusal:?}: {bytes:02X?}"),
        };
        let stack = run_stack(&module, plan);
        assert_eq!(
            fast,
            stack,
            "left: fast, right: stack; plan {plan:?}\nmodule {bytes:02X?}\nimage {}",
            listing(board.form.image().words())
        );
        Ok(true)
    }
}

/// The operations of an image, in order, with their literal words skipped.
pub fn operations(words: &[u32]) -> Vec<(usize, [u8; 4])> {
    let mut out = Vec::new();
    let mut index = 0;
    while index < words.len() {
        let fields = words[index].to_le_bytes();
        let [code, a, b, _] = fields;
        out.push((index, fields));
        if code == op::HALT && a == 0 {
            break;
        }
        index += match code {
            op::LOADK32 | op::GPIO_OPEN | op::GPIO_CLOSE | op::RETURN => 2,
            c if (op::BINARY_LITERAL..op::NEZ).contains(&c) => 2,
            op::BRIDGE => {
                let header = words[index + 1];
                let closes = usize::from(b & op::BRIDGE_CLOSES != 0);
                2 + (header >> 16) as usize + 2 * closes
            }
            _ => 1,
        };
    }
    out
}

pub fn listing(words: &[u32]) -> String {
    operations(words)
        .iter()
        .map(|(i, f)| format!("\n  {i:4}: {} {} {} {}", f[0], f[1], f[2], f[3]))
        .collect()
}

pub fn op_codes(words: &[u32]) -> BTreeSet<u8> {
    operations(words).iter().map(|(_, f)| f[0]).collect()
}

pub const ERRORS: [HalError; 4] = [
    HalError::InvalidPin,
    HalError::UnsupportedMode,
    HalError::ResourceBusy,
    HalError::BoardFault,
];

/// Every dimension of verification 1 for a run `length` instructions long
/// that makes `calls` HAL calls.
pub fn sweep_plans(length: u32, calls: u32) -> Vec<Plan> {
    let mut plans = Vec::new();
    // Every instruction budget from 0 to the run's length, ordinary and
    // background (the two spend the budget differently).
    for budget in 0..=length.min(400) {
        plans.push(Plan::budget(budget));
        plans.push(Plan::sliced(budget, 1));
    }
    // Slicing independence: every quantum, to the end.
    for quantum in 1..=length.min(60) {
        plans.push(Plan::sliced(quantum, 500));
    }
    // Every HAL error at every call index.
    for at in 0..calls.min(40) {
        for error in ERRORS {
            let mut plan = Plan::budget(100_000);
            plan.fail_at = Some((at, error));
            plans.push(plan);
            plan.fail_close = true;
            plans.push(plan);
            let mut kept = Plan::kept(100_000);
            kept.fail_at = Some((at, error));
            plans.push(kept);
        }
    }
    let mut plan = Plan::budget(100_000);
    plan.fail_close = true;
    plans.push(plan);
    plans
}

/// The capabilities one of which a module must call for the board to make the
/// HAL call `event`. **Total**: an event this table does not know fails the
/// test, so a new HAL method cannot slip past containment.
pub fn allowed_ids(event: &str) -> &'static [u16] {
    match event {
        "open" => &[CAP_GPIO_OPEN],
        "write" => &[CAP_GPIO_WRITE],
        "read" => &[CAP_GPIO_READ],
        // Releasing what a run holds closes what it opened.
        "close" => &[CAP_GPIO_CLOSE, CAP_GPIO_OPEN],
        "sleep" => &[CAP_TIME_SLEEP_MS],
        "pwm" | "pwm.release" => &[CAP_PWM_WRITE],
        "adc" => &[CAP_ADC_READ],
        "dac" | "dac.release" => &[CAP_DAC_WRITE_U12],
        "i2c.open" | "i2c.close" => &[CAP_I2C_OPEN],
        "i2c.write_u8" => &[CAP_I2C_WRITE_U8],
        "i2c.read_u8" => &[CAP_I2C_READ_U8],
        "i2c.write" => &[CAP_I2C_WRITE],
        "spi.open" | "spi.close" => &[CAP_SPI_OPEN],
        "uart.open" | "uart.close" => &[CAP_UART_OPEN],
        "uart.write" => &[CAP_UART_WRITE],
        "uart.read" => &[CAP_UART_READ],
        "can.open" | "can.close" => &[CAP_CAN_OPEN],
        "can.write" => &[CAP_CAN_WRITE],
        "can.read" => &[CAP_CAN_READ],
        "matrix" | "matrix.release" => &[CAP_LED_MATRIX_FRAME],
        "rtc.now" => &[CAP_RTC_NOW],
        "rtc.set" => &[CAP_RTC_SET],
        "wd.configure" => &[CAP_WATCHDOG_CONFIGURE],
        "wd.kick" => &[CAP_WATCHDOG_KICK],
        "storage.size" => &[CAP_STORAGE_SIZE],
        "wifi.status" => &[CAP_NETWORK_WIFI_STATUS],
        "dns.resolve" => &[CAP_NETWORK_DNS_RESOLVE],
        "tcp.open" => &[CAP_NETWORK_TCP_OPEN],
        "tcp.write" => &[CAP_NETWORK_TCP_WRITE],
        "tcp.read" => &[CAP_NETWORK_TCP_READ],
        "tcp.connected" => &[CAP_NETWORK_TCP_CONNECTED],
        "tcp.close" => &[CAP_NETWORK_TCP_CLOSE, CAP_NETWORK_TCP_OPEN],
        "udp.open" => &[CAP_NETWORK_UDP_OPEN],
        "udp.write" => &[CAP_NETWORK_UDP_WRITE],
        "udp.write_bytes" => &[CAP_NETWORK_UDP_WRITE_BYTES],
        "udp.read" => &[CAP_NETWORK_UDP_READ],
        "udp.close" => &[CAP_NETWORK_UDP_CLOSE, CAP_NETWORK_UDP_OPEN],
        other => panic!("no capability recorded for the HAL event {other:?}"),
    }
}

/// Require an image, and agreement in every dimension. Returns the stack
/// interpreter's unlimited run.
pub fn must_agree(bytes: &[u8]) -> Observed {
    let mut bench = Bench::new();
    let module = parse(bytes);
    let full = Plan::budget(100_000);
    let reference = run_stack(&module, full);
    let length = reference.reports[0].map_or(200, |report| report.instructions_executed);
    let mut plans = vec![full, Plan::kept(100_000)];
    plans.extend(sweep_plans(length, reference.events.len() as u32));
    let mut ran = 0;
    for plan in plans {
        let fast = bench
            .compare(bytes, plan)
            .unwrap_or_else(|reason| panic!("no image ({reason:?}): {bytes:02X?}"));
        ran += u32::from(fast);
    }
    assert!(ran > 0);
    reference
}

// ---------------------------------------------------------------------------
// Words the check never saw
// ---------------------------------------------------------------------------

pub fn an_info() -> ImageInfo {
    let bytes = module_of(0, |asm| {
        let top = asm.label();
        asm.bind(top).jump(top);
    });
    Bench::new().translate(&parse(&bytes)).expect("an image").0
}

pub fn a_key() -> ImageKey {
    ImageKey {
        slot: 0,
        generation: 1,
        capabilities: caps(),
        port: port(),
        epoch: 1,
    }
}

/// Run words the check never saw. Returns the outcome and the HAL's record.
pub fn run_unchecked(
    words: &[u32],
    module: &Module<'_>,
    end: RunEnd,
) -> (
    Result<Result<board_vm_runtime::RunReport, RuntimeError>, Refusal>,
    Vec<Event>,
) {
    let mut cache = vec![0; words.len()];
    let mut board = FastBoard::new(&mut cache);
    board.load_unchecked(words, a_key(), an_info());
    board.form.step_bound = Some(20_000);
    let mut vm: Vm = Runtime::new(FakeHal::default());
    let mut workspace = Box::new(Workspace::new());
    let outcome = board.run(&mut vm, module, &mut workspace, 5_000, end);
    let events = std::mem::take(&mut vm.hal_mut().events);
    (outcome, events)
}

// ---------------------------------------------------------------------------
// The generator
// ---------------------------------------------------------------------------

/// xorshift64, so every run of a test file is identical.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

pub fn call(id: u16) -> Op {
    Op::CallU8(id as u8)
}

/// Programs that respect the language's types, mostly. Local slots:
///
/// | locals | hold |
/// |--------|------|
/// | 0..=2  | integers |
/// | 3      | a bool |
/// | 4, 5   | loop counters |
/// | 6, 7   | GPIO handles (pins 2 and 4) |
pub struct Gen {
    pub rng: Rng,
    pub asm: Assembler,
    open: [bool; 2],
    loops: u8,
    assigned: u8,
    /// A few programs read locals nothing has stored, so that the type pass
    /// has something to refuse.
    hostile: bool,
}

const PINS: [u8; 2] = [2, 4];

impl Gen {
    pub fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let hostile = rng.chance(5);
        Self {
            rng,
            hostile,
            asm: Assembler::new(),
            open: [false; 2],
            loops: 0,
            assigned: 0,
        }
    }

    fn op(&mut self, op: Op) {
        self.asm.op(op);
    }

    fn literal(&mut self) {
        const EDGES: [u32; 12] = [
            0,
            1,
            31,
            32,
            33,
            255,
            256,
            65535,
            65536,
            0x7FFF_FFFF,
            0x8000_0000,
            u32::MAX,
        ];
        let v = if self.rng.chance(70) {
            EDGES[self.rng.below(12) as usize]
        } else {
            self.rng.next() as u32
        };
        match self.rng.below(3) {
            0 => self.op(Op::PushU8(v as u8)),
            1 => self.op(Op::PushU16(v as u16)),
            _ => self.op(Op::PushU32(v)),
        }
    }

    fn binary(&mut self) {
        const OPS: [Op; 8] = [
            Op::AddU32,
            Op::SubU32,
            Op::MulU32,
            Op::AndU32,
            Op::OrU32,
            Op::XorU32,
            Op::ShlU32,
            Op::ShrU32,
        ];
        let op = OPS[self.rng.below(8) as usize];
        self.op(op);
    }

    fn int_local(&mut self) {
        let local = self.rng.below(3) as u8;
        if self.assigned & (1 << local) != 0 || (self.hostile && self.rng.chance(5)) {
            self.op(Op::LocalGet(local));
        } else {
            self.literal();
        }
    }

    /// Leaves one integer.
    pub fn int(&mut self, depth: u8) {
        let choice = if depth >= 3 {
            self.rng.below(3)
        } else {
            self.rng.below(10)
        };
        match choice {
            0 => self.literal(),
            1 => self.int_local(),
            2 => {
                if self.rng.chance(30) {
                    self.op(call(CAP_TIME_NOW_MS));
                } else {
                    self.literal();
                }
            }
            3 => {
                self.int(depth + 1);
                self.int(depth + 1);
                self.binary();
            }
            4 => {
                self.int_local();
                self.literal();
                self.binary();
            }
            5 => {
                self.int(depth + 1);
                self.op(Op::Dup);
                self.binary();
            }
            6 => {
                self.int(depth + 1);
                self.int(depth + 1);
                self.op(Op::Over);
                self.binary();
                self.binary();
            }
            7 => {
                self.int(depth + 1);
                self.int(depth + 1);
                self.op(Op::Swap);
                self.binary();
            }
            8 => {
                self.boolean(depth + 1);
                self.op(Op::BoolToU32);
            }
            _ => {
                self.int(depth + 1);
                self.int(depth + 1);
                self.op(Op::Drop);
                self.op(Op::Nop);
            }
        }
    }

    /// Leaves one bool.
    pub fn boolean(&mut self, depth: u8) {
        match self.rng.below(if depth >= 3 { 1 } else { 7 }) {
            0 => {
                let v = if self.rng.chance(50) {
                    Op::PushTrue
                } else {
                    Op::PushFalse
                };
                self.op(v);
            }
            1 | 2 => {
                self.int(depth + 1);
                self.int(depth + 1);
                let cmp = if self.rng.chance(50) {
                    Op::EqU32
                } else {
                    Op::LtU32
                };
                self.op(cmp);
            }
            3 => {
                self.int(depth + 1);
                self.op(Op::NezU32);
            }
            4 => {
                if self.assigned & 8 != 0 {
                    self.op(Op::LocalGet(3));
                } else {
                    self.op(Op::PushTrue);
                }
            }
            _ => match self.pick(true) {
                Some(i) => {
                    self.op(Op::LocalGet(6 + i as u8));
                    self.op(call(CAP_GPIO_READ));
                }
                None => self.op(Op::PushFalse),
            },
        }
    }

    fn pick(&mut self, want_open: bool) -> Option<usize> {
        let matching: Vec<usize> = (0..2).filter(|&i| self.open[i] == want_open).collect();
        if matching.is_empty() {
            None
        } else {
            Some(matching[self.rng.below(matching.len() as u64) as usize])
        }
    }

    fn open_call(&mut self, i: usize) {
        self.op(Op::PushU8(PINS[i]));
        if self.rng.chance(10) {
            // A mode the translator cannot see, so it is tested at run time;
            // sometimes one that does not exist.
            let mode = if self.rng.chance(40) {
                4 + self.rng.below(3) as u8
            } else {
                self.rng.below(4) as u8
            };
            self.op(Op::PushU8(mode));
            self.op(Op::LocalSet(2));
            self.assigned |= 4;
            self.op(Op::LocalGet(2));
        } else {
            let mode = self.rng.below(4) as u8;
            self.op(Op::PushU8(mode));
        }
        self.op(call(CAP_GPIO_OPEN));
    }

    /// A free pin opened with the handle only on the stack, shuffled, closed.
    fn stack_handle(&mut self, i: usize) {
        let target = self.rng.below(3) as u8;
        let shape = self.rng.below(5);
        match shape {
            0 => {
                self.open_call(i);
                self.op(Op::Dup);
                self.boolean(1);
                self.op(call(CAP_GPIO_WRITE));
                self.op(Op::Dup);
                self.op(call(CAP_GPIO_READ));
                self.op(Op::BoolToU32);
                self.op(Op::LocalSet(target));
                self.op(call(CAP_GPIO_CLOSE));
            }
            1 => {
                self.open_call(i);
                self.int(2);
                self.op(Op::Swap);
                self.op(call(CAP_GPIO_CLOSE));
                self.op(Op::LocalSet(target));
            }
            2 => {
                self.int(2);
                self.open_call(i);
                self.op(Op::Swap);
                self.op(Op::LocalSet(target));
                self.op(call(CAP_GPIO_CLOSE));
            }
            3 => {
                // A stale copy stays on the stack across the close.
                self.open_call(i);
                self.op(Op::Dup);
                self.op(call(CAP_GPIO_CLOSE));
                // Nothing is stored in `target` on this shape.
                if self.rng.chance(20) {
                    self.boolean(2);
                    self.op(call(CAP_GPIO_WRITE));
                } else {
                    self.op(Op::Drop);
                }
            }
            _ => {
                self.open_call(i);
                self.int(2);
                self.op(Op::Over);
                self.op(call(CAP_GPIO_CLOSE));
                self.op(Op::LocalSet(target));
                self.op(Op::Drop);
            }
        }
        if shape != 3 {
            self.assigned |= 1 << target;
        }
    }

    fn close_local(&mut self, i: usize) {
        self.op(Op::LocalGet(6 + i as u8));
        self.op(call(CAP_GPIO_CLOSE));
    }

    fn short(&mut self, v: u16) {
        if v <= 255 && self.rng.chance(50) {
            self.op(Op::PushU8(v as u8));
        } else {
            self.op(Op::PushU16(v));
        }
    }

    fn keep_or_drop(&mut self) {
        if self.rng.chance(60) {
            let local = self.rng.below(3) as u8;
            self.op(Op::LocalSet(local));
            self.assigned |= 1 << local;
        } else {
            self.op(Op::Drop);
        }
    }

    /// One bridged capability, with whatever it opens closed again where a
    /// close exists.
    fn bridged(&mut self) {
        match self.rng.below(12) {
            0 => {
                self.short(3);
                self.int_u16();
                self.op(call(CAP_PWM_WRITE));
            }
            1 => {
                self.short(5);
                self.op(call(CAP_ADC_READ));
                self.keep_or_drop();
            }
            2 => {
                self.short(6);
                self.int_u16();
                self.op(call(CAP_DAC_WRITE_U12));
            }
            3 => {
                for _ in 0..3 {
                    self.int(2);
                }
                self.op(call(CAP_LED_MATRIX_FRAME));
            }
            4 => {
                self.op(call(CAP_RTC_NOW));
                self.keep_or_drop();
                self.int(2);
                self.op(call(CAP_RTC_SET));
            }
            5 => {
                self.int(2);
                self.op(call(CAP_WATCHDOG_CONFIGURE));
                self.op(call(CAP_WATCHDOG_KICK));
            }
            6 => {
                // I2C has no close; once per bus.
                self.short(0);
                self.op(call(CAP_I2C_OPEN));
                self.op(Op::Dup);
                self.short(0x40);
                self.op(Op::PushU8(7));
                self.op(call(CAP_I2C_WRITE_U8));
                self.short(0x40);
                self.op(call(CAP_I2C_READ_U8));
                self.keep_or_drop();
            }
            7 => {
                let (open, write, read) = match self.rng.below(2) {
                    0 => (CAP_UART_OPEN, CAP_UART_WRITE, CAP_UART_READ),
                    _ => (CAP_CAN_OPEN, CAP_CAN_WRITE, CAP_CAN_READ),
                };
                self.short(1);
                self.op(call(open));
                self.op(Op::Dup);
                self.op(Op::PushU8(65));
                self.op(call(write));
                self.op(call(read));
                self.keep_or_drop();
            }
            8 | 9 => {
                let tcp = self.rng.chance(50);
                self.short(0);
                self.int(2);
                self.short(80);
                self.op(call(if tcp {
                    CAP_NETWORK_TCP_OPEN
                } else {
                    CAP_NETWORK_UDP_OPEN
                }));
                self.op(Op::Dup);
                self.op(Op::PushU8(1));
                self.op(call(if tcp {
                    CAP_NETWORK_TCP_WRITE
                } else {
                    CAP_NETWORK_UDP_WRITE
                }));
                if tcp {
                    self.op(Op::Dup);
                    self.op(call(CAP_NETWORK_TCP_CONNECTED));
                    self.op(Op::BoolToU32);
                    self.keep_or_drop();
                } else {
                    self.op(Op::Dup);
                    self.op(Op::PushBytes { offset: 0, len: 4 });
                    self.op(call(CAP_NETWORK_UDP_WRITE_BYTES));
                }
                self.op(call(if tcp {
                    CAP_NETWORK_TCP_CLOSE
                } else {
                    CAP_NETWORK_UDP_CLOSE
                }));
            }
            10 => {
                self.short(0);
                self.op(Op::PushBytes { offset: 0, len: 4 });
                self.op(call(CAP_NETWORK_DNS_RESOLVE));
                self.keep_or_drop();
            }
            _ => {
                self.short(1);
                self.op(call(CAP_STORAGE_SIZE));
                self.keep_or_drop();
                self.short(0);
                self.op(call(CAP_NETWORK_WIFI_STATUS));
                self.keep_or_drop();
                self.short(0);
                self.op(call(CAP_NETWORK_WIFI_DISCONNECT));
            }
        }
    }

    fn int_u16(&mut self) {
        if self.rng.chance(50) {
            self.short(100);
        } else {
            let v = self.rng.below(200) as u8;
            self.op(Op::PushU8(v));
        }
    }

    fn statement(&mut self, nesting: u8) {
        match self.rng.below(if nesting >= 2 { 6 } else { 12 }) {
            0 => {
                let local = self.rng.below(3) as u8;
                self.int(0);
                self.op(Op::LocalSet(local));
                self.assigned |= 1 << local;
            }
            1 => {
                if self.rng.chance(30) {
                    self.boolean(0);
                    self.op(Op::LocalSet(3));
                    self.assigned |= 8;
                } else if let Some(i) = self.pick(true) {
                    self.op(Op::LocalGet(6 + i as u8));
                    self.boolean(0);
                    self.op(call(CAP_GPIO_WRITE));
                } else if let Some(i) = self.pick(false) {
                    self.stack_handle(i);
                }
            }
            2 => {
                let v = self.rng.below(300) as u16;
                self.short(v);
                self.op(call(CAP_TIME_SLEEP_MS));
            }
            3 => self.bridged(),
            4 => {
                if let Some(i) = self.pick(false) {
                    self.stack_handle(i);
                }
            }
            5 => {
                // A retargeted result that reads its own destination.
                let local = self.rng.below(3) as u8;
                if self.assigned & (1 << local) == 0 {
                    self.literal();
                    self.op(Op::LocalSet(local));
                    self.assigned |= 1 << local;
                }
                self.int_local();
                self.op(Op::LocalGet(local));
                self.literal();
                self.binary();
                self.op(Op::LocalSet(local));
                self.assigned |= 1 << local;
                self.keep_or_drop();
            }
            6 => {
                let otherwise = self.asm.label();
                let end = self.asm.label();
                let before = self.assigned;
                self.boolean(0);
                self.asm.jump_if_false(otherwise);
                self.block(1, nesting);
                let first = self.assigned;
                self.assigned = before;
                self.asm.jump(end);
                self.asm.bind(otherwise);
                self.block(1, nesting);
                self.assigned &= first;
                self.asm.bind(end);
            }
            7 | 8 => self.counted_loop(nesting),
            9 => {
                if nesting == 0 {
                    if let Some(i) = self.pick(false) {
                        self.open_call(i);
                        self.op(Op::LocalSet(6 + i as u8));
                        self.open[i] = true;
                    } else if let Some(i) = self.pick(true) {
                        self.close_local(i);
                        self.open[i] = false;
                    }
                }
            }
            10 => {
                // A value and a literal held across a branch.
                let skip = self.asm.label();
                self.int_local();
                self.literal();
                self.boolean(1);
                self.asm.jump_if_true(skip);
                self.op(Op::Nop);
                self.asm.bind(skip);
                self.binary();
                self.keep_or_drop();
            }
            _ => {
                let skip = self.asm.label();
                self.boolean(0);
                self.asm.jump_if_true(skip);
                if self.rng.chance(50) {
                    self.int(1);
                    self.op(Op::ReturnTop);
                } else {
                    self.op(Op::Halt);
                }
                self.asm.bind(skip);
            }
        }
    }

    fn block(&mut self, count: u64, nesting: u8) {
        for _ in 0..count {
            self.statement(nesting + 1);
        }
    }

    /// A loop of 1..=3 turns, tested at the top, at the bottom, or entered at
    /// a bottom test.
    fn counted_loop(&mut self, nesting: u8) {
        if self.loops >= 2 {
            return;
        }
        let counter = 4 + self.loops;
        self.loops += 1;
        let turns = 1 + self.rng.below(3) as u8;
        self.op(Op::PushU8(turns));
        self.op(Op::LocalSet(counter));
        let top = self.asm.label();
        let test = self.asm.label();
        let exit = self.asm.label();
        let shape = self.rng.below(3);
        if shape == 2 {
            self.asm.jump(test);
        }
        self.asm.bind(top);
        if shape == 0 {
            self.op(Op::LocalGet(counter));
            self.op(Op::NezU32);
            self.asm.jump_if_false(exit);
        }
        let before = self.assigned;
        let n = 1 + self.rng.below(2);
        self.block(n, nesting);
        // The body of a top-tested loop may not run at all.
        if shape != 1 {
            self.assigned = before;
        }
        self.op(Op::LocalGet(counter));
        self.op(Op::PushU8(1));
        self.op(Op::SubU32);
        self.op(Op::LocalSet(counter));
        match shape {
            0 => {
                self.asm.jump(top);
            }
            1 => {
                self.op(Op::LocalGet(counter));
                self.op(Op::NezU32);
                self.asm.jump_if_true(top);
            }
            _ => {
                self.asm.bind(test);
                self.op(Op::LocalGet(counter));
                self.op(Op::NezU32);
                self.asm.jump_if_true(top);
            }
        }
        self.asm.bind(exit);
    }
}

/// One generated module, or `None` if it does not validate (a jump that does
/// not reach, a stack too deep).
pub fn generate(seed: u64) -> Option<Vec<u8>> {
    let mut g = Gen::new(seed);
    let flagged = g.rng.chance(8);
    if flagged {
        // The entry handle: use it, and leave one behind.
        g.asm.op(Op::Dup).op(Op::PushTrue).op(call(CAP_GPIO_WRITE));
    }
    let count = 2 + g.rng.below(6);
    let force_loop = g.rng.chance(85);
    for i in 0..count {
        if force_loop && i == count / 2 {
            g.counted_loop(0);
        }
        g.statement(0);
    }
    for i in 0..2 {
        if g.open[i] && g.rng.chance(70) {
            g.close_local(i);
        }
    }
    match g.rng.below(3) {
        0 => {
            g.int(1);
            g.asm.op(Op::ReturnTop);
        }
        1 => {
            // Values left for a kept run.
            g.int_local();
            g.literal();
        }
        _ => {}
    }
    let flags = if flagged {
        FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES
    } else {
        0
    };
    let code = g.asm.assemble_code().ok()?;
    checked(wrap(MAX_STACK as u8, flags, &code, POOL))
}

/// The constant pool every generated module carries.
pub const POOL: &[u8] = b"host";

/// A BVM1 module around `code` and `pool`. The assembler writes an empty
/// pool, so the harness wraps its code itself.
pub fn wrap(max_stack: u8, flags: u8, code: &[u8], pool: &[u8]) -> Vec<u8> {
    let mut module = Vec::with_capacity(code.len() + pool.len() + 16);
    module.extend_from_slice(&MODULE_MAGIC);
    module.extend_from_slice(&[MODULE_VERSION, flags, max_stack, 0]);
    uleb(&mut module, code.len() as u32);
    module.extend_from_slice(code);
    uleb(&mut module, pool.len() as u32);
    module.extend_from_slice(pool);
    module
}

fn uleb(out: &mut Vec<u8>, mut value: u32) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// The module, if the board would accept it.
pub fn checked(bytes: Vec<u8>) -> Option<Vec<u8>> {
    let module = parse_module(&bytes).ok()?;
    validate(&module, caps(), MAX_STACK as u8).ok()?;
    Some(bytes)
}

/// Assemble a module from a closure over the assembler.
pub fn module_of(flags: u8, build: impl FnOnce(&mut Assembler)) -> Vec<u8> {
    let mut asm = Assembler::new();
    build(&mut asm);
    let code = asm.assemble_code().expect("every label is bound");
    checked(wrap(MAX_STACK as u8, flags, &code, POOL)).expect("a valid module")
}
