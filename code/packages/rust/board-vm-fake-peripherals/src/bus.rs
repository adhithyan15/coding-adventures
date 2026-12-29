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
//! ## A part that goes away in the middle
//!
//! A controller only learns that a part is gone when it waits for the part to
//! acknowledge. While it *reads*, the acknowledging is its own, so it keeps
//! clocking and the pulled-up data line reads as ones:
//!
//! ```text
//!  gone during ...     the controller sees
//!  an address byte     AddressNack
//!  a written byte      DataNack { index }
//!  a byte being read   success; this byte and the rest are 0xFF
//! ```
//!
//! A write followed by a read has two address bytes, the second after the
//! repeated start. Because the last row is **not an error**, a driver has to
//! check what it read (see the README).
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
use crate::fault::{Count, Extreme, FaultKind, FaultPlan, Fired, Selector, TimedFault, MAX_RULES};
use crate::lsm6dsox::Lsm6dsox;
use crate::script::{RegisterMap, Script, ScriptedPart};
use crate::signal::noise;
use crate::target::{Effects, I2cTarget, Override};

/// I2C buses are numbered `0..BUSES`.
pub const BUSES: usize = 4;
/// The most parts on all buses together.
pub const MAX_PARTS: usize = 8;
/// Pins are numbered `0..PINS`.
pub const PINS: usize = 48;
/// The most pin events remembered; older ones are dropped and counted.
pub const PIN_LOG: usize = 128;
/// A plan's unplug and its power blink each happen once, so this many places
/// hold every I2C event there can be.
const I2C_LOG: usize = 2 * MAX_PARTS;

/// Why an operation failed.
///
/// When an I2C transaction fails, the whole read buffer is filled with 0xFF:
/// bytes received before the failure are not to be used. The reverse does not
/// hold: a successful read may still be all ones, or partly, if the part went
/// away while it was being read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusError {
    /// No part acknowledged the address.
    AddressNack,
    /// A written byte was not acknowledged; `index` counts from 0.
    DataNack {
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

/// Why a part, input or fault plan was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachError {
    NoSuchBus,
    /// Not a 7-bit address.
    BadAddress,
    AddressInUse,
    /// The bus already holds [`MAX_PARTS`] parts.
    Full,
    NoSuchPin,
    /// The plan asks for a fault this part or pin cannot act out.
    UnsupportedFault(FaultKind),
    /// A timed power cycle on a pin, or a timed power cycle or unplug on a
    /// part that keeps no state.
    UnsupportedPowerCycle,
    /// A pin has no registers to select by.
    UnsupportedSelector,
    /// The rule could never change anything a test can see.
    EmptyRule,
    /// The pin already has a fault plan, which [`FakeBus::connect`] will not
    /// overwrite.
    PinHasFaults,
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

/// Where in a transaction something happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// An address byte, either the first or the one after a repeated start.
    Address,
    /// The written byte with this index.
    Write(usize),
    /// The read byte with this index.
    Read(usize),
}

/// A part that stopped taking part in a transaction, because it was unplugged
/// or its power blinked. This is the test's view: in a [`Phase::Read`] the
/// board is told nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct I2cEvent {
    pub at_us: u64,
    pub bus: u8,
    pub address: u8,
    pub cause: TimedFault,
    pub phase: Phase,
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
    /// Any other model, owned by the caller. It must be `Send`, so that a
    /// bus holding it can sit behind a host's lock.
    Custom(&'p mut (dyn I2cTarget + Send)),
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
    /// A level the test sets and leaves: connect again to change it. While
    /// the board itself drives the pin, the board's level is what is read.
    Level(Level),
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

/// What the fault rules of one I2C transaction add up to. The `*_rule` fields
/// remember which rule to credit if the fault turns out to matter.
#[derive(Default)]
struct Plan {
    data: Override,
    chip_id_rule: Option<usize>,
    data_rule: Option<usize>,
    calibration_rule: Option<usize>,
    never_ready_rule: Option<usize>,
    stretch_us: u32,
    stretch_rules: [bool; MAX_RULES],
    /// `(byte index, rule)`.
    nack: Option<(usize, usize)>,
    power_cycle_rule: Option<usize>,
}

impl Plan {
    fn record_stretch(&self, faults: &mut FaultPlan) {
        for (rule, &stretched) in self.stretch_rules.iter().enumerate() {
            if stretched {
                faults.record(rule);
            }
        }
    }

    fn record_effects(&self, effects: Effects, faults: &mut FaultPlan) {
        for (happened, rule) in [
            (effects.chip_id, self.chip_id_rule),
            (effects.data, self.data_rule),
            (effects.calibration_fill, self.calibration_rule),
            (effects.never_ready, self.never_ready_rule),
        ] {
            if let (true, Some(rule)) = (happened, rule) {
                faults.record(rule);
            }
        }
    }
}

/// Is every rule of a pin's plan something a pin can do? Out-of-range values
/// need a converter reading an analog source.
fn check_pin_plan(faults: &FaultPlan, analog: bool) -> Result<(), AttachError> {
    for rule in faults.rules() {
        if rule.select != Selector::Any {
            return Err(AttachError::UnsupportedSelector);
        }
        if rule.count == Count::Times(0) {
            return Err(AttachError::EmptyRule);
        }
        let supported = match rule.kind {
            FaultKind::AddressNack
            | FaultKind::DataNack { .. }
            | FaultKind::ArbitrationLost
            | FaultKind::StuckBus { .. }
            | FaultKind::BoardReset => true,
            FaultKind::OutOfRange(Extreme::Low | Extreme::High) => analog,
            _ => false,
        };
        if !supported {
            return Err(AttachError::UnsupportedFault(rule.kind));
        }
    }
    if faults.has_timed_power_cycle() {
        return Err(AttachError::UnsupportedPowerCycle);
    }
    Ok(())
}

/// Is every rule of a part's plan something that part can do? Bus and board
/// faults happen to any part.
fn check_part_plan(faults: &FaultPlan, part: &dyn I2cTarget) -> Result<(), AttachError> {
    for rule in faults.rules() {
        if rule.count == Count::Times(0) {
            return Err(AttachError::EmptyRule);
        }
        let inside_the_part = matches!(
            rule.kind,
            FaultKind::WrongChipId(_)
                | FaultKind::OutOfRange(_)
                | FaultKind::BlankCalibration(_)
                | FaultKind::NeverReady
                | FaultKind::PowerCycle
        );
        if inside_the_part && !part.supports(rule.kind) {
            return Err(AttachError::UnsupportedFault(rule.kind));
        }
        // Faults that leave everything as it was.
        let changes_nothing = match rule.kind {
            FaultKind::ClockStretch { us_per_byte } => us_per_byte == 0,
            FaultKind::WrongChipId(id) => part.chip_id() == Some(id),
            _ => false,
        };
        if changes_nothing {
            return Err(AttachError::EmptyRule);
        }
    }
    // Plugging a part back in powers it afresh, so an unplug needs the same.
    let loses_power = faults.has_timed_power_cycle() || faults.has_unplug();
    if loses_power && !part.supports(FaultKind::PowerCycle) {
        return Err(AttachError::UnsupportedPowerCycle);
    }
    Ok(())
}

/// The buses, parts and pins of one virtual board.
/// `C` is the clock: by default a borrowed [`Timebase`] (see
/// [`FakeBus::new`]), or any clock the bus is to own
/// ([`FakeBus::with_clock`]).
pub struct FakeBus<'p, C: Timebase = &'p dyn Timebase> {
    clock: C,
    config: BusConfig,
    slots: [Option<Slot<'p>>; MAX_PARTS],
    pins: [Pin<'p>; PINS],
    /// `Some(pulses still needed)` while a bus is stuck.
    stuck: [Option<Option<u8>>; BUSES],
    log: [Option<PinEvent>; PIN_LOG],
    logged: usize,
    i2c_log: [Option<I2cEvent>; I2C_LOG],
    boot_us: u64,
    reset_due_us: Option<u64>,
    boots: u32,
}

impl<'p> FakeBus<'p> {
    /// A bus on a borrowed clock, shared with whoever else holds it.
    pub fn new(clock: &'p dyn Timebase, config: BusConfig) -> Self {
        Self::with_clock(clock, config)
    }
}

impl<'p, C: Timebase> FakeBus<'p, C> {
    /// A bus that owns its clock (which may itself be a shared handle).
    pub fn with_clock(clock: C, config: BusConfig) -> Self {
        let boot_us = clock.now_us();
        Self {
            clock,
            config,
            slots: core::array::from_fn(|_| None),
            pins: core::array::from_fn(|_| Pin::default()),
            stuck: [None; BUSES],
            log: [None; PIN_LOG],
            logged: 0,
            i2c_log: [None; I2C_LOG],
            boot_us,
            reset_due_us: None,
            boots: 0,
        }
    }

    /// Put a part on `bus` at `address`. A refused part is dropped. A plan
    /// with a fault the part cannot act out is refused.
    pub fn attach(
        &mut self,
        bus: u8,
        address: u8,
        mut part: Part<'p>,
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
        check_part_plan(&faults, part.target())?;
        let free = self.slots.iter_mut().find(|slot| slot.is_none());
        *free.ok_or(AttachError::Full)? = Some(Slot {
            bus,
            address,
            part,
            faults,
        });
        Ok(())
    }

    // Parts are reached by their concrete type. There is deliberately no
    // accessor for the [`Part`] itself: swapping one kind for another would
    // slip past the check [`FakeBus::attach`] made on its fault plan.

    /// The BME280 at an address, to inspect or change it.
    pub fn bme280_mut(&mut self, bus: u8, address: u8) -> Option<&mut Bme280> {
        match self.part_at(bus, address)? {
            Part::Bme280(part) => Some(part),
            _ => None,
        }
    }

    /// The LSM6DSOX at an address.
    pub fn lsm6dsox_mut(&mut self, bus: u8, address: u8) -> Option<&mut Lsm6dsox> {
        match self.part_at(bus, address)? {
            Part::Lsm6dsox(part) => Some(part),
            _ => None,
        }
    }

    /// The register map at an address.
    pub fn registers_mut(&mut self, bus: u8, address: u8) -> Option<&mut RegisterMap> {
        match self.part_at(bus, address)? {
            Part::Scripted(ScriptedPart::Registers(part)) => Some(part),
            _ => None,
        }
    }

    /// The script at an address.
    pub fn script_mut(&mut self, bus: u8, address: u8) -> Option<&mut Script<'p>> {
        match self.part_at(bus, address)? {
            Part::Scripted(ScriptedPart::Script(part)) => Some(part),
            _ => None,
        }
    }

    /// The caller's own model at an address. (A `dyn` value can be used but
    /// not replaced through this reference.)
    pub fn custom_mut(&mut self, bus: u8, address: u8) -> Option<&mut (dyn I2cTarget + 'p)> {
        match self.part_at(bus, address)? {
            Part::Custom(part) => Some(&mut **part),
            _ => None,
        }
    }

    fn part_at(&mut self, bus: u8, address: u8) -> Option<&mut Part<'p>> {
        let at = self.slot(bus, address)?;
        self.slots[at].as_mut().map(|slot| &mut slot.part)
    }

    /// Connect a button or analog source to a pin.
    ///
    /// A plan the pin already has is never overwritten here. With an **empty**
    /// `faults` that plan is **kept** (if the new input can act it out); with
    /// a non-empty one the call fails with [`AttachError::PinHasFaults`]. To
    /// replace or clear a plan, use [`FakeBus::set_pin_faults`].
    pub fn connect(
        &mut self,
        pin: u16,
        input: Input<'p>,
        faults: FaultPlan,
    ) -> Result<(), AttachError> {
        let analog = matches!(input, Input::Analog(_));
        check_pin_plan(&faults, analog)?;
        let slot = self.pin_mut(pin).map_err(|_| AttachError::NoSuchPin)?;
        if slot.faults.is_empty() {
            slot.faults = faults;
        } else if faults.is_empty() {
            check_pin_plan(&slot.faults, analog)?;
        } else {
            return Err(AttachError::PinHasFaults);
        }
        slot.input = Some(input);
        Ok(())
    }

    /// Give a pin a fault plan, keeping whatever is connected to it.
    pub fn set_pin_faults(&mut self, pin: u16, faults: FaultPlan) -> Result<(), AttachError> {
        let slot = self.pin_mut(pin).map_err(|_| AttachError::NoSuchPin)?;
        check_pin_plan(&faults, matches!(slot.input, Some(Input::Analog(_))))?;
        slot.faults = faults;
        Ok(())
    }

    /// How many times rule number `rule` (counted from 0 in the order it was
    /// added) of the part at `address` changed what happened.
    pub fn took_effect(&self, bus: u8, address: u8, rule: usize) -> u32 {
        self.slot(bus, address)
            .and_then(|at| self.slots[at].as_ref())
            .map_or(0, |slot| slot.faults.effects_of(rule))
    }

    /// How many times the unplug or power blink in a part's plan changed
    /// something: a transaction to an absent part, one the part left in the
    /// middle, or the first one after it had lost its configuration.
    pub fn timed_took_effect(&self, bus: u8, address: u8, cause: TimedFault) -> u32 {
        self.slot(bus, address)
            .and_then(|at| self.slots[at].as_ref())
            .map_or(0, |slot| slot.faults.timed_effects_of(cause))
    }

    /// Every part that left in the middle of a transaction, oldest first.
    /// None are ever dropped.
    pub fn i2c_events(&self) -> impl Iterator<Item = I2cEvent> + '_ {
        self.i2c_log.iter().flatten().copied()
    }

    /// [`FakeBus::took_effect`] for a pin's plan.
    pub fn pin_took_effect(&self, pin: u16, rule: usize) -> u32 {
        self.pins
            .get(usize::from(pin))
            .map_or(0, |pin| pin.faults.effects_of(rule))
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

    /// The time of the last restart, on the bus's clock.
    pub fn boot_us(&self) -> u64 {
        self.boot_us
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

    /// One transaction. However it fails, the read buffer is left as 0xFF.
    fn transact(
        &mut self,
        bus: u8,
        address: u8,
        write: &[u8],
        read: &mut [u8],
    ) -> Result<(), BusError> {
        let result = self.exchange(bus, address, write, read);
        if result.is_err() {
            read.fill(0xFF);
        }
        result
    }

    fn exchange(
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
            slot.faults.record_timed(TimedFault::Unplug);
            return Err(self.fail_after_a_byte(BusError::AddressNack));
        }
        let started = now;
        let register = write
            .first()
            .copied()
            .or_else(|| slot.part.target().register_pointer());
        let fired = slot.faults.fire(register, |kind| match kind {
            FaultKind::DataNack { after } => write.len() > usize::from(after),
            _ => true,
        });
        let plan = self.plan(slot.bus, &fired, &mut slot.faults)?;
        if let Some(limit) = self
            .config
            .stretch_limit_us
            .filter(|&limit| plan.stretch_us > limit)
        {
            plan.record_stretch(&mut slot.faults);
            self.clock.elapse_us(u64::from(limit));
            return Err(self.reset_or(BusError::Timeout));
        }

        let stretch = plan.stretch_us;
        let mut now = self.byte_time(stretch); // the address byte
        self.acknowledged(slot, started, now, Phase::Address, BusError::AddressNack)?;
        plan.record_stretch(&mut slot.faults);
        if let Some(rule) = plan.power_cycle_rule {
            slot.part.target().power_cycle(now);
            slot.faults.record(rule);
        }
        slot.part.target().inject(plan.data);
        slot.part.target().start(now);
        // Time passes before each byte moves, and anything can happen in it.
        let mut result = Ok(());
        for (index, &byte) in write.iter().enumerate() {
            now = self.byte_time(stretch);
            let error = BusError::DataNack { index };
            result = self.acknowledged(slot, started, now, Phase::Write(index), error);
            if result.is_ok() {
                match plan.nack {
                    Some((at, rule)) if at == index => {
                        slot.faults.record(rule);
                        result = Err(error);
                    }
                    _ if !slot.part.target().write_byte(now, byte) => result = Err(error),
                    _ => {}
                }
            }
            if result.is_err() {
                break;
            }
        }
        // The address again, after the repeated start.
        if result.is_ok() && !write.is_empty() && !read.is_empty() {
            now = self.byte_time(stretch);
            result = self.acknowledged(slot, started, now, Phase::Address, BusError::AddressNack);
        }
        if result.is_ok() {
            let mut gone = false;
            for (index, byte) in read.iter_mut().enumerate() {
                // A part that has gone cannot stretch the clock.
                now = self.byte_time(if gone { 0 } else { stretch });
                result = self.board_still_up();
                if result.is_err() {
                    break;
                }
                if !gone {
                    if let Some(cause) = slot.faults.interrupted(started, now) {
                        self.note_vanished(slot, now, cause, Phase::Read(index));
                        gone = true;
                    }
                }
                // Nothing drives SDA: the pull-up reads as ones.
                *byte = if gone {
                    0xFF
                } else {
                    slot.part.target().read_byte(now)
                };
            }
        }
        let target = slot.part.target();
        target.stop(now);
        target.inject(Override::default());
        plan.record_effects(target.take_effects(), &mut slot.faults);
        result
    }

    /// Fail with [`BusError::BoardReset`] if a scheduled reset has come due.
    fn board_still_up(&mut self) -> Result<(), BusError> {
        let boots = self.boots;
        self.run_due_reset();
        if self.boots != boots {
            Err(BusError::BoardReset)
        } else {
            Ok(())
        }
    }

    /// The controller waits for the part to acknowledge a byte: `error` if the
    /// part has gone since the transaction began.
    fn acknowledged(
        &mut self,
        slot: &mut Slot<'p>,
        started_us: u64,
        now_us: u64,
        phase: Phase,
        error: BusError,
    ) -> Result<(), BusError> {
        self.board_still_up()?;
        match slot.faults.interrupted(started_us, now_us) {
            Some(cause) => {
                self.note_vanished(slot, now_us, cause, phase);
                Err(error)
            }
            None => Ok(()),
        }
    }

    fn note_vanished(&mut self, slot: &mut Slot<'p>, at_us: u64, cause: TimedFault, phase: Phase) {
        slot.faults.record_timed(cause);
        if let Some(free) = self.i2c_log.iter_mut().find(|event| event.is_none()) {
            *free = Some(I2cEvent {
                at_us,
                bus: slot.bus,
                address: slot.address,
                cause,
                phase,
            });
        }
    }

    /// `error`, unless the board reset in the meantime.
    fn reset_or(&mut self, error: BusError) -> BusError {
        self.board_still_up().err().unwrap_or(error)
    }

    /// A transaction that dies at its first byte.
    fn fail_after_a_byte(&mut self, error: BusError) -> BusError {
        self.byte_time(0);
        self.reset_or(error)
    }

    /// Faults that change the board or the bus happen first, whatever else
    /// fired; then those that stop the transaction before the part hears
    /// anything; the rest are collected for [`FakeBus::converse`].
    fn plan(&mut self, bus: u8, fired: &Fired, faults: &mut FaultPlan) -> Result<Plan, BusError> {
        self.board_and_bus(Some(bus), fired, faults)?;
        for (error, wanted) in [
            (BusError::ArbitrationLost, FaultKind::ArbitrationLost),
            (BusError::AddressNack, FaultKind::AddressNack),
        ] {
            if let Some((rule, _)) = fired.iter().find(|&(_, kind)| kind == wanted) {
                faults.record(rule);
                return Err(self.fail_after_a_byte(error));
            }
        }
        let mut plan = Plan::default();
        for (rule, kind) in fired.iter() {
            match kind {
                FaultKind::DataNack { after } => {
                    let at = usize::from(after);
                    if plan.nack.is_none_or(|(earlier, _)| at < earlier) {
                        plan.nack = Some((at, rule));
                    }
                }
                FaultKind::ClockStretch { us_per_byte } => {
                    plan.stretch_us = plan.stretch_us.saturating_add(us_per_byte);
                    plan.stretch_rules[rule] = true;
                }
                FaultKind::WrongChipId(id) => {
                    plan.data.chip_id = Some(id);
                    plan.chip_id_rule = Some(rule);
                }
                FaultKind::OutOfRange(extreme) => {
                    plan.data.data = Some(extreme);
                    plan.data_rule = Some(rule);
                }
                FaultKind::BlankCalibration(fill) => {
                    plan.data.calibration_fill = Some(fill);
                    plan.calibration_rule = Some(rule);
                }
                FaultKind::NeverReady => {
                    plan.data.never_ready = true;
                    plan.never_ready_rule = Some(rule);
                }
                FaultKind::PowerCycle => plan.power_cycle_rule = Some(rule),
                // Handled above.
                FaultKind::AddressNack
                | FaultKind::ArbitrationLost
                | FaultKind::StuckBus { .. }
                | FaultKind::BoardReset => {}
            }
        }
        Ok(plan)
    }

    /// Apply a stuck bus and a board reset. Both happen even when the other,
    /// or a NACK rule, fired on the same operation. A pin has no `bus` to
    /// leave stuck: that one operation just gets no response.
    fn board_and_bus(
        &mut self,
        bus: Option<u8>,
        fired: &Fired,
        faults: &mut FaultPlan,
    ) -> Result<(), BusError> {
        let stuck = fired.iter().find_map(|(rule, kind)| match kind {
            FaultKind::StuckBus {
                release_after_pulses,
            } => Some((rule, release_after_pulses)),
            _ => None,
        });
        let reset = fired
            .iter()
            .find(|&(_, kind)| kind == FaultKind::BoardReset);
        if let Some((rule, release_after_pulses)) = stuck {
            if let Some(bus) = bus {
                self.stuck[usize::from(bus)] = Some(release_after_pulses);
            }
            // On a pin the silence is hidden behind a reset.
            if bus.is_some() || reset.is_none() {
                faults.record(rule);
            }
        }
        if let Some((rule, _)) = reset {
            faults.record(rule);
            self.reset_board();
            return Err(BusError::BoardReset);
        }
        if stuck.is_some() {
            return Err(BusError::NoResponse);
        }
        Ok(())
    }

    /// Count one pin operation against the pin's plan. `converting` is true
    /// for an ADC sample, the only operation that can be out of range; the
    /// rule and extreme come back for the caller to apply.
    fn pin_fault(
        &mut self,
        pin: u16,
        converting: bool,
    ) -> Result<Option<(usize, Extreme)>, BusError> {
        self.run_due_reset();
        let mut faults = core::mem::take(&mut self.pin_mut(pin)?.faults);
        let fired = faults.fire(None, |kind| {
            converting || !matches!(kind, FaultKind::OutOfRange(_))
        });
        let result = self
            .board_and_bus(None, &fired, &mut faults)
            .and_then(|()| {
                let failed = fired.iter().find(|&(_, kind)| {
                    matches!(
                        kind,
                        FaultKind::AddressNack
                            | FaultKind::DataNack { .. }
                            | FaultKind::ArbitrationLost
                    )
                });
                if let Some((rule, _)) = failed {
                    faults.record(rule);
                    return Err(BusError::PinFault);
                }
                Ok(fired.iter().find_map(|(rule, kind)| match kind {
                    FaultKind::OutOfRange(extreme) => Some((rule, extreme)),
                    _ => None,
                }))
            });
        self.pin_mut(pin)?.faults = faults;
        result
    }

    fn set_drive(&mut self, pin: u16, drive: PinDrive) -> Result<(), BusError> {
        self.pin_fault(pin, false)?;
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

impl<C: Timebase> PeripheralBus for FakeBus<'_, C> {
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
        self.pin_fault(pin, false)?;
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
        match slot.input {
            Some(Input::Button(button))
                if slot.faults.present(now) && button.contacts_closed(now) =>
            {
                return Ok(level(!button.to_ground));
            }
            Some(Input::Level(set)) if slot.faults.present(now) => return Ok(set),
            _ => {}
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
        if let Some((rule, extreme)) = self.pin_fault(pin, true)? {
            self.pin_mut(pin)?.faults.record(rule);
            return Ok(match extreme {
                Extreme::High => u16::MAX,
                Extreme::Low | Extreme::NoMeasurement => 0,
            });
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
