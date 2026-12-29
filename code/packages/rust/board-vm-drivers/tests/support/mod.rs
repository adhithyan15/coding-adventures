//! A board made of the **real runtime** over the F1 fake bus.
//!
//! The drivers' modules are executed by `board-vm-runtime`, the interpreter the
//! firmware runs, so a test sees the bytecode do what it would do on a board.
//! Only two thin things are written here: a HAL that turns runtime calls into
//! fake-bus transactions, and a [`BoardLink`] that answers as the device does.
//!
//! This is test support, not the virtual board (BVM26 item F2).

#![allow(dead_code)]

use board_vm_drivers::plan::{BoardProfile, I2cRoute, PinCaps};
use board_vm_drivers::session::{
    BoardLink, Clock, LinkFailure, RunMode, RunReply, RunStatus, Value,
};
use board_vm_drivers::transaction::Bytes;
use board_vm_drivers::{emit::UploadCap, ResourcePlan, Session};
use board_vm_fake_peripherals::{
    BusError, FakeBus, Level as PinLevel, PeripheralBus, Pull, ReleaseReason, Timebase,
    VirtualClock,
};
use board_vm_ir::features::{Feature, FeatureSet};
use board_vm_ir::{parse_module, CapabilitySet};
use board_vm_runtime::{
    BoardHal, BusKind, BusLines, ByteBuffer, GpioMode, HalError, Level, RunCursor, RunEnd, Runtime,
    RuntimeErrorKind,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

pub const SEED: u64 = 0x5EED_D101;

/// A small seeded generator (xorshift64*), so failures repeat.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    pub fn byte(&mut self) -> u8 {
        (self.next() >> 56) as u8
    }
}

pub type Bus = Rc<RefCell<FakeBus<'static>>>;

/// A clock that lives as long as the test process, so the bus can borrow it.
pub fn leak_clock() -> &'static VirtualClock {
    Box::leak(Box::new(VirtualClock::new()))
}

pub struct SharedClock(pub &'static VirtualClock);

impl Clock for SharedClock {
    fn now_ms(&mut self) -> i64 {
        (self.0.now_us() / 1000) as i64
    }

    fn sleep_ms(&mut self, ms: u32) {
        self.0.elapse_us(u64::from(ms) * 1000);
    }
}

pub struct Hal {
    bus: Bus,
    clock: &'static VirtualClock,
    /// A stuck bus: the real board would never answer.
    silent: bool,
    /// The claimed GPIO pins: `(pin, mode)`.
    open: Vec<(u16, GpioMode)>,
}

impl Hal {
    fn answer<T>(&mut self, result: Result<T, BusError>) -> Result<T, HalError> {
        result.map_err(|error| {
            if error == BusError::NoResponse {
                self.silent = true;
            }
            // Under the Uno R4 profile every Wire failure is this.
            HalError::UnsupportedMode
        })
    }
}

impl BoardHal for Hal {
    const PIN_COUNT: u16 = 48;

    // The one place this crate's tests touch `CapabilitySet`: the runtime's
    // HAL trait still returns it (BVM22 step 3 replaces it).
    fn capabilities(&self) -> CapabilitySet {
        let mut set = CapabilitySet::empty().with_i2c();
        set.time = true;
        set.gpio_digital = true;
        set.pwm = true;
        set.adc = true;
        set
    }

    // A port that latches before direction: claiming a pin drives nothing,
    // and the first write sets the level.
    fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
        self.open.retain(|(held, _)| *held != pin);
        self.open.push((pin, mode));
        Ok(u32::from(pin))
    }
    fn gpio_write(&mut self, token: u32, level: Level) -> Result<(), HalError> {
        let level = match level {
            Level::Low => PinLevel::Low,
            Level::High => PinLevel::High,
        };
        let result = self.bus.borrow_mut().gpio_write(token as u16, level);
        self.answer(result)
    }
    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError> {
        let pin = token as u16;
        let pull = match self.open.iter().find(|(held, _)| *held == pin) {
            Some((_, GpioMode::InputPullup)) => Pull::Up,
            Some((_, GpioMode::InputPulldown)) => Pull::Down,
            _ => Pull::None,
        };
        let result = self.bus.borrow_mut().gpio_read(pin, pull);
        self.answer(result).map(|level| match level {
            PinLevel::Low => Level::Low,
            PinLevel::High => Level::High,
        })
    }
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        let result = self
            .bus
            .borrow_mut()
            .release(token as u16, ReleaseReason::Close);
        self.answer(result)
    }
    fn pwm_write(&mut self, pin: u16, duty: u16) -> Result<(), HalError> {
        let result = self.bus.borrow_mut().pwm_write(pin, duty);
        self.answer(result)
    }
    fn pwm_release(&mut self, pin: u16) -> Result<(), HalError> {
        let result = self.bus.borrow_mut().release(pin, ReleaseReason::Close);
        self.answer(result)
    }
    fn adc_read(&mut self, pin: u16) -> Result<u16, HalError> {
        let result = self.bus.borrow_mut().adc_sample(pin);
        self.answer(result)
    }
    fn dac_release(&mut self, _: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn led_matrix_release(&mut self) -> Result<(), HalError> {
        Ok(())
    }
    fn i2c_close(&mut self, _: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn spi_close(&mut self, _: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn uart_close(&mut self, _: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn can_close(&mut self, _: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn bus_lines(&self, _: BusKind, _: u16) -> BusLines {
        BusLines::NONE
    }
    fn fault_stop(&mut self) -> bool {
        true
    }

    fn sleep_ms(&mut self, ms: u16) -> Result<(), HalError> {
        self.clock.elapse_us(u64::from(ms) * 1000);
        Ok(())
    }

    fn now_ms(&self) -> u32 {
        (self.clock.now_us() / 1000) as u32
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
    }

    fn i2c_open(&mut self, bus: u16) -> Result<u32, HalError> {
        Ok(u32::from(bus))
    }

    fn i2c_write_u8(&mut self, bus: u32, address: u16, byte: u8) -> Result<(), HalError> {
        let result = self
            .bus
            .borrow_mut()
            .i2c_write(bus as u8, address as u8, &[byte]);
        self.answer(result)
    }

    fn i2c_write(&mut self, bus: u32, address: u16, bytes: &[u8]) -> Result<(), HalError> {
        let result = self
            .bus
            .borrow_mut()
            .i2c_write(bus as u8, address as u8, bytes);
        self.answer(result)
    }

    fn i2c_read_u8(&mut self, bus: u32, address: u16) -> Result<u8, HalError> {
        let mut byte = [0];
        let result = self
            .bus
            .borrow_mut()
            .i2c_read(bus as u8, address as u8, &mut byte);
        self.answer(result).map(|()| byte[0])
    }

    fn i2c_read(&mut self, bus: u32, address: u16, len: u8) -> Result<ByteBuffer, HalError> {
        let mut into = vec![0; usize::from(len)];
        let result = self
            .bus
            .borrow_mut()
            .i2c_read(bus as u8, address as u8, &mut into);
        self.answer(result)?;
        ByteBuffer::from_slice(&into).map_err(|_| HalError::UnsupportedMode)
    }

    fn i2c_transfer(
        &mut self,
        bus: u32,
        address: u16,
        write: &[u8],
        len: u8,
    ) -> Result<ByteBuffer, HalError> {
        let mut into = vec![0; usize::from(len)];
        let result =
            self.bus
                .borrow_mut()
                .i2c_write_read(bus as u8, address as u8, write, &mut into);
        self.answer(result)?;
        ByteBuffer::from_slice(&into).map_err(|_| HalError::UnsupportedMode)
    }
}

/// Which request a scripted failure or change applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call {
    Upload,
    Run,
    Reset,
    SetTimeout,
}

/// What the link saw.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub uploads: u32,
    pub runs: u32,
    pub resets: u32,
    pub sets_of_timeout: u32,
}

pub type Rewrite = Box<dyn FnMut(RunReply) -> RunReply>;

/// The device's side of the protocol, over the real runtime.
pub struct Link {
    runtime: Runtime<Hal, 8, 4>,
    bus: Bus,
    boots: u32,
    program: Vec<u8>,
    pub counts: Counts,
    pub modules: Vec<Vec<u8>>,
    pub modes: Vec<RunMode>,
    pub timeout: u32,
    pub timeouts_seen: Vec<u32>,
    /// Failures handed out by the next matching calls, in order.
    pub fail: VecDeque<(Call, LinkFailure)>,
    /// Applied to the next run replies, in order.
    pub rewrite: VecDeque<Rewrite>,
    /// Rewrites every run reply.
    pub always: Option<Rewrite>,
    /// Failures and odd answers injected without [`Session::link_mut`], which
    /// would forget the module the board holds: these reach cached runs.
    pub injected: Rc<RefCell<Injected>>,
}

#[derive(Default)]
pub struct Injected {
    pub fail: VecDeque<(Call, LinkFailure)>,
    /// The next run answers with a value of the wrong type.
    pub wrong_value: bool,
    /// The next run spends its budget: the board releases everything and
    /// reports it.
    pub budget_exceeded: bool,
}

impl Link {
    pub fn new(bus: Bus, clock: &'static VirtualClock) -> Self {
        let boots = bus.borrow_mut().boots();
        Self {
            runtime: Runtime::new(Hal {
                bus: bus.clone(),
                clock,
                silent: false,
                open: Vec::new(),
            }),
            bus,
            boots,
            program: Vec::new(),
            counts: Counts::default(),
            modules: Vec::new(),
            modes: Vec::new(),
            timeout: 5_000,
            timeouts_seen: Vec::new(),
            fail: VecDeque::new(),
            rewrite: VecDeque::new(),
            always: None,
            injected: Default::default(),
        }
    }

    fn scripted(&mut self, call: Call) -> Result<(), LinkFailure> {
        if self.fail.front().is_some_and(|(at, _)| *at == call) {
            return Err(self.fail.pop_front().expect("just seen").1);
        }
        let mut injected = self.injected.borrow_mut();
        if injected.fail.front().is_some_and(|(at, _)| *at == call) {
            return Err(injected.fail.pop_front().expect("just seen").1);
        }
        Ok(())
    }

    fn board(code: u16) -> LinkFailure {
        LinkFailure::Board { code, offset: None }
    }

    /// A board that reset since `HELLO` answers `NoSession`.
    fn session_alive(&mut self) -> Result<(), LinkFailure> {
        if self.bus.borrow_mut().boots() != self.boots {
            return Err(Self::board(0x0007));
        }
        Ok(())
    }
}

impl BoardLink for Link {
    fn upload(&mut self, module: &[u8]) -> Result<(), LinkFailure> {
        self.counts.uploads += 1;
        self.scripted(Call::Upload)?;
        self.session_alive()?;
        if module.len() > 256 {
            return Err(Self::board(0x0210));
        }
        parse_module(module).map_err(|_| Self::board(0x0200))?;
        // `PROGRAM_BEGIN` releases everything (BVM22 step 1).
        self.runtime
            .release_all()
            .map_err(|_| Self::board(0x0400))?;
        self.program = module.to_vec();
        self.modules.push(module.to_vec());
        Ok(())
    }

    fn run(&mut self, budget: u32, mode: RunMode) -> Result<RunReply, LinkFailure> {
        self.counts.runs += 1;
        self.timeouts_seen.push(self.timeout);
        self.scripted(Call::Run)?;
        self.session_alive()?;
        let module = parse_module(&self.program).map_err(|_| Self::board(0x0200))?;
        self.runtime
            .release_all()
            .map_err(|_| Self::board(0x0400))?;
        self.modes.push(mode);
        let end = RunEnd {
            background: false,
            keep: mode == RunMode::Keep,
        };
        let outcome = self
            .runtime
            .run_module_slice(&module, &mut RunCursor::new(), budget, end);
        if std::mem::take(&mut self.runtime.hal_mut().silent) {
            return Err(LinkFailure::Transport);
        }
        self.session_alive()?;
        let report = outcome.map_err(|error| {
            // The device's own mapping (board-vm-device, `FaultKind::code`).
            let code = match error.kind {
                RuntimeErrorKind::InvalidBytecode | RuntimeErrorKind::ValidationFailed => 0x0201,
                RuntimeErrorKind::BoardFault | RuntimeErrorKind::CleanupFailed => 0x0400,
                _ => 0x0200,
            };
            LinkFailure::Board {
                code,
                offset: Some(error.ip as u32),
            }
        })?;
        let value = match report.return_value {
            board_vm_runtime::Value::Unit => Value::Unit,
            board_vm_runtime::Value::Bool(level) => Value::Bool(level),
            board_vm_runtime::Value::U16(code) => Value::U16(code),
            board_vm_runtime::Value::U8(byte) => Value::U8(byte),
            board_vm_runtime::Value::Bytes(bytes) => {
                Value::Bytes(Bytes::new(bytes.as_slice()).expect("32 at most"))
            }
            _ => Value::Other,
        };
        let status = match report.status {
            board_vm_runtime::RunStatus::Halted => RunStatus::Halted,
            board_vm_runtime::RunStatus::BudgetExceeded => RunStatus::BudgetExceeded,
            board_vm_runtime::RunStatus::Faulted => RunStatus::Faulted,
        };
        let mut reply = RunReply { status, value };
        let mut injected = self.injected.borrow_mut();
        if std::mem::take(&mut injected.wrong_value) {
            reply.value = Value::Other;
        }
        if std::mem::take(&mut injected.budget_exceeded) {
            self.runtime
                .release_all()
                .map_err(|_| Self::board(0x0400))?;
            reply.status = RunStatus::BudgetExceeded;
        }
        drop(injected);
        if let Some(rewrite) = self.always.as_mut() {
            reply = rewrite(reply);
        }
        if let Some(mut rewrite) = self.rewrite.pop_front() {
            reply = rewrite(reply);
        }
        Ok(reply)
    }

    fn reset_vm(&mut self) -> Result<(), LinkFailure> {
        self.counts.resets += 1;
        self.scripted(Call::Reset)?;
        self.runtime.release_all().map_err(|_| Self::board(0x0400))
    }

    fn timeout_ms(&self) -> u32 {
        self.timeout
    }

    fn set_timeout_ms(&mut self, ms: u32) -> Result<(), LinkFailure> {
        self.counts.sets_of_timeout += 1;
        self.scripted(Call::SetTimeout)?;
        self.timeout = ms;
        Ok(())
    }
}

// ---------------------------------------------------------------- the board

const fn gpio(number: u8, label: &'static str, adc: bool) -> PinCaps<'static> {
    PinCaps {
        number,
        label,
        input: true,
        output: true,
        pullup: true,
        pulldown: false,
        adc,
        pwm: false,
        reserved: false,
    }
}

const fn pwm(number: u8, label: &'static str) -> PinCaps<'static> {
    let mut caps = gpio(number, label, false);
    caps.pwm = true;
    caps.pulldown = true;
    caps
}

pub static PINS: [PinCaps<'static>; 7] = [
    gpio(14, "A0", true),
    pwm(3, "D3"),
    PinCaps {
        reserved: true,
        ..gpio(0, "RX", false)
    },
    gpio(2, "D2", false),
    gpio(13, "D13", false),
    gpio(18, "A4", true),
    gpio(19, "A5", true),
];
pub static ROUTES: [I2cRoute; 2] = [
    I2cRoute {
        bus: 0,
        sda: 18,
        scl: 19,
    },
    I2cRoute {
        bus: 1,
        sda: 27,
        scl: 26,
    },
];

pub fn profile() -> BoardProfile<'static> {
    BoardProfile {
        pins: &PINS,
        i2c: &ROUTES,
        pwm_bits: 8,
        latch_before_direction: true,
        adc_reference_mv: None,
    }
}

pub fn features() -> FeatureSet {
    FeatureSet::EMPTY
        .with(Feature::LiveVm)
        .with(Feature::I2c)
        .with(Feature::Time)
        .with(Feature::Gpio)
        .with(Feature::Adc)
        .with(Feature::Pwm)
}

/// Today's ports: 256-byte programs and frames.
pub fn cap() -> UploadCap {
    UploadCap::from_board(256, 256)
}

pub type TestSession = Session<Link, SharedClock>;

pub fn session(bus: &Bus, clock: &'static VirtualClock) -> TestSession {
    Session::new(
        Link::new(bus.clone(), clock),
        SharedClock(clock),
        ResourcePlan::new(profile(), features()),
        cap(),
    )
}
