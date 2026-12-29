//! The fake wires: I2C buses and pins.
//!
//! [`PeripheralBus`] is the narrow interface a virtual board uses. It names no
//! type from the runtime's HAL; an adapter for each board port lives with that
//! port (BVM26 §6).
//!
//! ## What one I2C transaction goes through
//!
//! ```text
//!  due timed events (board reset, replug)
//!    -> bus stuck?           -> no response
//!    -> anyone at address?   -> address NACK
//!    -> FaultPlan            -> reset / stuck / arbitration / NACK / stretch
//!    -> start, bytes (time passes per byte), stop
//! ```
//!
//! ## Pins have three states
//!
//! A pin is driven **high** (or with a PWM duty), driven **low**, or
//! **undriven** (nothing holds it). Releasing a pin is not the same as writing
//! low, and every release is recorded, so a test can tell whether a board let
//! go of an output, and when.

use crate::analog::AnalogSource;
use crate::bme280::Bme280;
use crate::button::Button;
use crate::clock::Timebase;
use crate::fault::{Extreme, FaultKind, FaultPlan, Fired};
use crate::lsm6dsox::Lsm6dsox;
use crate::script::ScriptedPart;
use crate::signal::noise;
use crate::target::{I2cTarget, Override};

/// I2C buses are numbered `0..BUSES`.
pub const BUSES: usize = 4;
/// The most parts on all buses together.
pub const MAX_PARTS: usize = 8;
/// Pins are numbered `0..PINS`.
pub const PINS: usize = 48;
/// The most pin events remembered; older ones are dropped and counted.
pub const PIN_LOG: usize = 128;

/// Why an operation failed.
///
/// When an I2C transaction fails, the whole read buffer is filled with 0xFF:
/// bytes received before the failure are not to be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusError {
    /// No part acknowledged the address.
    AddressNack,
    /// A written byte was not acknowledged; `index` counts from 0.
    DataNack {
        index: usize,
    },
    /// The part dropped off the bus (unplugged, or its power blinked) before
    /// read byte `index`. A real controller may not notice this and read ones
    /// with no error; the fake reports it so that a test cannot miss it.
    ReadNack {
        index: usize,
    },
    ArbitrationLost,
    /// The bus is stuck and **nothing will ever answer**. This is not a
    /// timeout the board can report: an adapter must send no reply at all,
    /// as a board whose `Wire` library has no timeout would.
    NoResponse,
    /// A clock stretch outlasted the configured port timeout.
    Timeout,
    /// The board restarted during the operation.
    BoardReset,
    /// A pin or converter operation failed.
    PinFault,
    NoSuchBus,
    NoSuchPin,
}

/// Why a part could not be attached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachError {
    NoSuchBus,
    /// Not a 7-bit address.
    BadAddress,
    AddressInUse,
    /// The bus already holds [`MAX_PARTS`] parts.
    Full,
}

/// Both error types print their variant; callers own any wording shown to a
/// person.
macro_rules! typed_error {
    ($name:ident) => {
        impl core::fmt::Display for $name {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                core::fmt::Debug::fmt(self, f)
            }
        }

        impl core::error::Error for $name {}
    };
}
typed_error!(BusError);
typed_error!(AttachError);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Low,
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pull {
    None,
    Up,
    Down,
}

/// What is holding a pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PinDrive {
    #[default]
    Undriven,
    Low,
    High,
    /// Switching with this duty cycle (0 to 65535).
    Pwm(u16),
}

/// Why a pin was let go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseReason {
    /// `gpio.close`, or a PWM release.
    Close,
    /// The program ended or the VM was reset.
    ProgramEnd,
    /// `STOP`, or a new session.
    Stop,
    /// A fault.
    Fault,
    /// The board restarted.
    BoardReset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinChange {
    Drive(PinDrive),
    Release(ReleaseReason),
}

/// One entry of the pin history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinEvent {
    pub at_us: u64,
    pub pin: u16,
    pub change: PinChange,
}

/// The narrow interface a virtual board drives.
pub trait PeripheralBus {
    fn i2c_write(&mut self, bus: u8, address: u8, bytes: &[u8]) -> Result<(), BusError>;
    fn i2c_read(&mut self, bus: u8, address: u8, into: &mut [u8]) -> Result<(), BusError>;
    /// Write, repeated start, read: one transaction.
    fn i2c_write_read(
        &mut self,
        bus: u8,
        address: u8,
        bytes: &[u8],
        into: &mut [u8],
    ) -> Result<(), BusError>;
    fn gpio_write(&mut self, pin: u16, level: Level) -> Result<(), BusError>;
    fn gpio_read(&mut self, pin: u16, pull: Pull) -> Result<Level, BusError>;
    fn pwm_write(&mut self, pin: u16, duty: u16) -> Result<(), BusError>;
    fn adc_sample(&mut self, pin: u16) -> Result<u16, BusError>;
    /// Stop driving a pin, GPIO or PWM.
    fn release(&mut self, pin: u16, reason: ReleaseReason) -> Result<(), BusError>;
}

/// The parts that can sit on an I2C bus.
///
/// The variants differ in size. Boxing the large ones would need a heap,
/// which this crate does not have, and a bus holds only [`MAX_PARTS`].
#[allow(clippy::large_enum_variant)]
pub enum Part<'p> {
    Bme280(Bme280),
    Lsm6dsox(Lsm6dsox),
    Scripted(ScriptedPart<'p>),
    /// Any other model, owned by the caller.
    Custom(&'p mut dyn I2cTarget),
}

impl Part<'_> {
    fn target(&mut self) -> &mut dyn I2cTarget {
        match self {
            Self::Bme280(part) => part,
            Self::Lsm6dsox(part) => part,
            Self::Scripted(part) => part,
            Self::Custom(part) => &mut **part,
        }
    }
}

/// Something that sets the level of an input pin. (Unboxed for the same
/// reason as [`Part`].)
#[derive(Debug, Clone, Copy)]
#[allow(clippy::large_enum_variant)]
pub enum Input<'p> {
    Button(Button),
    Analog(AnalogSource<'p>),
}

/// Electrical settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BusConfig {
    /// The I2C clock. A byte takes nine clocks.
    pub i2c_hz: u32,
    /// The longest clock stretch per byte the controller accepts. `None`
    /// models a controller with no timeout.
    pub stretch_limit_us: Option<u32>,
    /// The seed of everything that floats.
    pub seed: u64,
}

impl Default for BusConfig {
    fn default() -> Self {
        Self {
            i2c_hz: 100_000,
            stretch_limit_us: None,
            seed: 0,
        }
    }
}

struct Slot<'p> {
    bus: u8,
    address: u8,
    part: Part<'p>,
    faults: FaultPlan,
}

#[derive(Default)]
struct Pin<'p> {
    drive: PinDrive,
    input: Option<Input<'p>>,
    faults: FaultPlan,
    /// Counts floating reads so that they differ.
    floats: u64,
}

/// What the fault rules of one I2C transaction add up to.
#[derive(Default)]
struct Plan {
    data: Override,
    stretch_us: u32,
    nack_at: Option<usize>,
    power_cycle: bool,
}

/// The buses, parts and pins of one virtual board.
pub struct FakeBus<'p> {
    clock: &'p dyn Timebase,
    config: BusConfig,
    slots: [Option<Slot<'p>>; MAX_PARTS],
    pins: [Pin<'p>; PINS],
    /// `Some(pulses still needed)` while a bus is stuck.
    stuck: [Option<Option<u8>>; BUSES],
    log: [Option<PinEvent>; PIN_LOG],
    logged: usize,
    boot_us: u64,
    reset_due_us: Option<u64>,
    boots: u32,
}

impl<'p> FakeBus<'p> {
    pub fn new(clock: &'p dyn Timebase, config: BusConfig) -> Self {
        Self {
            clock,
            config,
            slots: core::array::from_fn(|_| None),
            pins: core::array::from_fn(|_| Pin::default()),
            stuck: [None; BUSES],
            log: [None; PIN_LOG],
            logged: 0,
            boot_us: clock.now_us(),
            reset_due_us: None,
            boots: 0,
        }
    }

    /// Put a part on `bus` at `address`. A refused part is dropped.
    pub fn attach(
        &mut self,
        bus: u8,
        address: u8,
        part: Part<'p>,
        faults: FaultPlan,
    ) -> Result<(), AttachError> {
        if usize::from(bus) >= BUSES {
            return Err(AttachError::NoSuchBus);
        }
        if address > 0x7F {
            return Err(AttachError::BadAddress);
        }
        if self.slot(bus, address).is_some() {
            return Err(AttachError::AddressInUse);
        }
        let free = self.slots.iter_mut().find(|slot| slot.is_none());
        *free.ok_or(AttachError::Full)? = Some(Slot {
            bus,
            address,
            part,
            faults,
        });
        Ok(())
    }

    /// The part at an address, to inspect or change it.
    pub fn part_mut(&mut self, bus: u8, address: u8) -> Option<&mut Part<'p>> {
        let at = self.slot(bus, address)?;
        self.slots[at].as_mut().map(|slot| &mut slot.part)
    }

    /// Connect a button or analog source to a pin.
    pub fn connect(
        &mut self,
        pin: u16,
        input: Input<'p>,
        faults: FaultPlan,
    ) -> Result<(), BusError> {
        let slot = self.pin_mut(pin)?;
        slot.input = Some(input);
        slot.faults = faults;
        Ok(())
    }

    /// Give a pin without an input (an LED, say) a fault plan.
    pub fn set_pin_faults(&mut self, pin: u16, faults: FaultPlan) -> Result<(), BusError> {
        self.pin_mut(pin)?.faults = faults;
        Ok(())
    }

    /// Microseconds since this board booted. Virtual time keeps running
    /// across a reset; board time starts again from zero.
    pub fn board_now_us(&mut self) -> u64 {
        self.run_due_reset();
        self.clock.now_us().saturating_sub(self.boot_us)
    }

    /// How many times the board has reset.
    pub fn boots(&mut self) -> u32 {
        self.run_due_reset();
        self.boots
    }

    /// Restart the board now: every output is released and board time starts
    /// again. Parts stay powered and keep their configuration.
    pub fn reset_board(&mut self) {
        self.reset_board_at(self.clock.now_us());
    }

    /// Restart the board when the clock reaches `at_us`.
    pub fn schedule_board_reset(&mut self, at_us: u64) {
        self.reset_due_us = Some(at_us);
    }

    fn reset_board_at(&mut self, at_us: u64) {
        for pin in 0..PINS as u16 {
            if self.pins[usize::from(pin)].drive != PinDrive::Undriven {
                self.pins[usize::from(pin)].drive = PinDrive::Undriven;
                self.record(at_us, pin, PinChange::Release(ReleaseReason::BoardReset));
            }
        }
        self.boot_us = at_us;
        self.boots = self.boots.saturating_add(1);
    }

    fn run_due_reset(&mut self) {
        if let Some(at) = self.reset_due_us.filter(|&at| self.clock.now_us() >= at) {
            self.reset_due_us = None;
            self.reset_board_at(at);
        }
    }

    /// Clock SCL `pulses` times, as bus recovery does. True if the bus is
    /// free afterwards.
    pub fn recover(&mut self, bus: u8, pulses: u8) -> bool {
        let Some(state) = self.stuck.get_mut(usize::from(bus)) else {
            return false;
        };
        if let Some(Some(needed)) = *state {
            *state = (pulses < needed).then(|| Some(needed - pulses));
        }
        state.is_none()
    }

    /// Free a stuck bus outright, as a person unplugging the culprit would.
    pub fn clear_stuck(&mut self, bus: u8) {
        if let Some(state) = self.stuck.get_mut(usize::from(bus)) {
            *state = None;
        }
    }

    /// What is holding a pin right now.
    pub fn drive(&mut self, pin: u16) -> PinDrive {
        self.run_due_reset();
        self.pins
            .get(usize::from(pin))
            .map_or(PinDrive::Undriven, |pin| pin.drive)
    }

    /// Is the thing on this pin connected?
    pub fn pin_present(&self, pin: u16) -> bool {
        self.pins
            .get(usize::from(pin))
            .is_some_and(|pin| pin.faults.present(self.clock.now_us()))
    }

    /// The remembered pin events, oldest first. A scheduled board reset that
    /// has come due happens first, so its releases are in the history.
    pub fn pin_events(&mut self) -> impl Iterator<Item = PinEvent> + '_ {
        self.run_due_reset();
        let start = self.logged.saturating_sub(PIN_LOG);
        // Borrow only the log, so the iterator does not borrow the parts.
        let (log, end) = (&self.log, self.logged);
        (start..end).filter_map(move |n| log[n % PIN_LOG])
    }

    /// Events lost because the log was full. A test that reads the history
    /// should assert this is zero.
    pub fn dropped_events(&mut self) -> usize {
        self.run_due_reset();
        self.logged.saturating_sub(PIN_LOG)
    }

    fn record(&mut self, at_us: u64, pin: u16, change: PinChange) {
        self.log[self.logged % PIN_LOG] = Some(PinEvent { at_us, pin, change });
        self.logged = self.logged.saturating_add(1);
    }

    fn slot(&self, bus: u8, address: u8) -> Option<usize> {
        self.slots.iter().position(|slot| {
            slot.as_ref()
                .is_some_and(|slot| slot.bus == bus && slot.address == address)
        })
    }

    fn pin_mut(&mut self, pin: u16) -> Result<&mut Pin<'p>, BusError> {
        self.pins
            .get_mut(usize::from(pin))
            .ok_or(BusError::NoSuchPin)
    }

    /// Let the time for one byte pass, plus any stretch.
    fn byte_time(&self, stretch_us: u32) -> u64 {
        let byte_us = 9_000_000 / u64::from(self.config.i2c_hz.max(1));
        self.clock.elapse_us(byte_us + u64::from(stretch_us));
        self.clock.now_us()
    }

    fn transact(
        &mut self,
        bus: u8,
        address: u8,
        write: &[u8],
        read: &mut [u8],
    ) -> Result<(), BusError> {
        self.run_due_reset();
        if usize::from(bus) >= BUSES {
            return Err(BusError::NoSuchBus);
        }
        if self.stuck[usize::from(bus)].is_some() {
            return Err(BusError::NoResponse);
        }
        // The slot is taken out while the part is being talked to, so that the
        // bus can still be borrowed to pass time and reset the board.
        let at = self.slot(bus, address);
        let Some((at, mut slot)) = at.and_then(|at| self.slots[at].take().map(|s| (at, s))) else {
            return Err(self.fail_after_a_byte(BusError::AddressNack));
        };
        let result = self.converse(&mut slot, write, read);
        self.slots[at] = Some(slot);
        if result.is_err() {
            read.fill(0xFF);
        }
        result
    }

    /// Apply the part's faults, then move the bytes.
    fn converse(
        &mut self,
        slot: &mut Slot<'p>,
        write: &[u8],
        read: &mut [u8],
    ) -> Result<(), BusError> {
        let now = self.clock.now_us();
        if let Some(powered_at) = slot.faults.due_power_on(now) {
            slot.part.target().power_cycle(powered_at);
        }
        if !slot.faults.present(now) {
            return Err(self.fail_after_a_byte(BusError::AddressNack));
        }
        let started = now;
        let register = write
            .first()
            .copied()
            .or_else(|| slot.part.target().register_pointer());
        let fired = slot.faults.fire(register);
        let plan = self.plan(slot.bus, &fired)?;
        if let Some(limit) = self
            .config
            .stretch_limit_us
            .filter(|&limit| plan.stretch_us > limit)
        {
            self.clock.elapse_us(u64::from(limit));
            return Err(self.reset_or(BusError::Timeout));
        }

        let mut now = self.byte_time(plan.stretch_us); // the address byte
        self.still_there(&slot.faults, started, now, BusError::AddressNack)?;
        let target = slot.part.target();
        if plan.power_cycle {
            target.power_cycle(now);
        }
        target.inject(plan.data);
        target.start(now);
        // Time passes before each byte moves, and anything can happen in it.
        let mut result = Ok(());
        for (index, &byte) in write.iter().enumerate() {
            now = self.byte_time(plan.stretch_us);
            let error = BusError::DataNack { index };
            result = self.still_there(&slot.faults, started, now, error);
            if result.is_ok() && (plan.nack_at == Some(index) || !target.write_byte(now, byte)) {
                result = Err(error);
            }
            if result.is_err() {
                break;
            }
        }
        if result.is_ok() {
            for (index, byte) in read.iter_mut().enumerate() {
                now = self.byte_time(plan.stretch_us);
                let error = BusError::ReadNack { index };
                result = self.still_there(&slot.faults, started, now, error);
                if result.is_err() {
                    break;
                }
                *byte = target.read_byte(now);
            }
        }
        target.stop(now);
        target.inject(Override::default());
        result
    }

    /// Fail with `error` if the part went away during a transaction, or with
    /// [`BusError::BoardReset`] if a scheduled reset came due.
    fn still_there(
        &mut self,
        faults: &FaultPlan,
        started_us: u64,
        now_us: u64,
        error: BusError,
    ) -> Result<(), BusError> {
        let boots = self.boots;
        self.run_due_reset();
        if self.boots != boots {
            Err(BusError::BoardReset)
        } else if faults.interrupted(started_us, now_us) {
            Err(error)
        } else {
            Ok(())
        }
    }

    /// `error`, unless the board reset in the meantime.
    fn reset_or(&mut self, error: BusError) -> BusError {
        let now = self.clock.now_us();
        match self.still_there(&FaultPlan::new(), now, now, error) {
            Err(reset) => reset,
            Ok(()) => error,
        }
    }

    /// A transaction that dies at its first byte.
    fn fail_after_a_byte(&mut self, error: BusError) -> BusError {
        self.byte_time(0);
        self.reset_or(error)
    }

    /// Faults that stop a transaction before the part hears anything are
    /// errors here; the rest are collected.
    fn plan(&mut self, bus: u8, fired: &Fired) -> Result<Plan, BusError> {
        let mut plan = Plan::default();
        for kind in fired.iter() {
            match kind {
                FaultKind::BoardReset => {
                    self.reset_board();
                    return Err(BusError::BoardReset);
                }
                FaultKind::StuckBus {
                    release_after_pulses,
                } => {
                    self.stuck[usize::from(bus)] = Some(release_after_pulses);
                    return Err(BusError::NoResponse);
                }
                FaultKind::ArbitrationLost => {
                    return Err(self.fail_after_a_byte(BusError::ArbitrationLost));
                }
                FaultKind::AddressNack => {
                    return Err(self.fail_after_a_byte(BusError::AddressNack));
                }
                FaultKind::DataNack { after } => plan.nack_at = Some(usize::from(after)),
                FaultKind::ClockStretch { us_per_byte } => {
                    plan.stretch_us = plan.stretch_us.saturating_add(us_per_byte);
                }
                FaultKind::WrongChipId(id) => plan.data.chip_id = Some(id),
                FaultKind::OutOfRange(extreme) => plan.data.data = Some(extreme),
                FaultKind::BlankCalibration(fill) => plan.data.calibration_fill = Some(fill),
                FaultKind::NeverReady => plan.data.never_ready = true,
                FaultKind::PowerCycle => plan.power_cycle = true,
            }
        }
        Ok(plan)
    }

    /// Count one pin operation against the pin's plan.
    fn pin_fault(&mut self, pin: u16) -> Result<Fired, BusError> {
        self.run_due_reset();
        let fired = self.pin_mut(pin)?.faults.fire(None);
        for kind in fired.iter() {
            match kind {
                FaultKind::AddressNack
                | FaultKind::DataNack { .. }
                | FaultKind::ArbitrationLost => return Err(BusError::PinFault),
                FaultKind::StuckBus { .. } => return Err(BusError::NoResponse),
                FaultKind::BoardReset => {
                    self.reset_board();
                    return Err(BusError::BoardReset);
                }
                _ => {}
            }
        }
        Ok(fired)
    }

    fn set_drive(&mut self, pin: u16, drive: PinDrive) -> Result<(), BusError> {
        self.pin_fault(pin)?;
        let now = self.clock.now_us();
        self.pin_mut(pin)?.drive = drive;
        self.record(now, pin, PinChange::Drive(drive));
        Ok(())
    }

    /// A level nobody is setting: seeded noise, different on every read.
    fn float(&mut self, pin: u16) -> u64 {
        let seed = self.config.seed;
        let slot = &mut self.pins[usize::from(pin)];
        slot.floats = slot.floats.wrapping_add(1);
        noise(seed, u64::from(pin), slot.floats)
    }
}

impl PeripheralBus for FakeBus<'_> {
    fn i2c_write(&mut self, bus: u8, address: u8, bytes: &[u8]) -> Result<(), BusError> {
        self.transact(bus, address, bytes, &mut [])
    }

    fn i2c_read(&mut self, bus: u8, address: u8, into: &mut [u8]) -> Result<(), BusError> {
        self.transact(bus, address, &[], into)
    }

    fn i2c_write_read(
        &mut self,
        bus: u8,
        address: u8,
        bytes: &[u8],
        into: &mut [u8],
    ) -> Result<(), BusError> {
        self.transact(bus, address, bytes, into)
    }

    fn gpio_write(&mut self, pin: u16, level: Level) -> Result<(), BusError> {
        let drive = match level {
            Level::Low => PinDrive::Low,
            Level::High => PinDrive::High,
        };
        self.set_drive(pin, drive)
    }

    fn gpio_read(&mut self, pin: u16, pull: Pull) -> Result<Level, BusError> {
        self.pin_fault(pin)?;
        let now = self.clock.now_us();
        let level = |high: bool| if high { Level::High } else { Level::Low };
        let slot = &self.pins[usize::from(pin)];
        match slot.drive {
            PinDrive::Low => return Ok(Level::Low),
            PinDrive::High => return Ok(Level::High),
            // The instant within a PWM cycle is unknown.
            PinDrive::Pwm(duty) => {
                let roll = self.float(pin) % u64::from(u16::MAX);
                return Ok(level(roll < u64::from(duty)));
            }
            PinDrive::Undriven => {}
        }
        if let Some(Input::Button(button)) = slot.input {
            if slot.faults.present(now) && button.contacts_closed(now) {
                return Ok(level(!button.to_ground));
            }
        }
        match pull {
            Pull::Up => Ok(Level::High),
            Pull::Down => Ok(Level::Low),
            Pull::None => Ok(level(self.float(pin) & 1 == 1)),
        }
    }

    fn pwm_write(&mut self, pin: u16, duty: u16) -> Result<(), BusError> {
        self.set_drive(pin, PinDrive::Pwm(duty))
    }

    fn adc_sample(&mut self, pin: u16) -> Result<u16, BusError> {
        let fired = self.pin_fault(pin)?;
        for kind in fired.iter() {
            if let FaultKind::OutOfRange(extreme) = kind {
                return Ok(match extreme {
                    Extreme::High => u16::MAX,
                    Extreme::Low | Extreme::NoMeasurement => 0,
                });
            }
        }
        let now = self.clock.now_us();
        let slot = &mut self.pins[usize::from(pin)];
        if slot.faults.present(now) {
            if let Some(Input::Analog(source)) = slot.input.as_mut() {
                return Ok(source.sample());
            }
        }
        Ok(self.float(pin) as u16)
    }

    fn release(&mut self, pin: u16, reason: ReleaseReason) -> Result<(), BusError> {
        self.run_due_reset();
        let now = self.clock.now_us();
        self.pin_mut(pin)?.drive = PinDrive::Undriven;
        self.record(now, pin, PinChange::Release(reason));
        Ok(())
    }
}
