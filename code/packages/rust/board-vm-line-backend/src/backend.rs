//! # `LineBackend`: the decisions
//!
//! Its methods are what a board's backend traits ask for. They are inherent
//! methods, generic over the slot markers, and each board's crate writes the
//! thin trait implementations (the traits are the board's, and so are the
//! markers).

use core::marker::PhantomData;

use crate::{
    i2c_error, recover_bus, AdcLine, BoardPolicy, CallGuard, Clock, GpioLines, I2cBus, I2cFault,
    I2cLine, I2cPins, LineFault, LinkPoll, Pull, PwmLines, Watchdog,
};
use board_vm_runtime::{ByteBuffer, GpioMode, HalError, Level};

/// A backend over the lines `L`, for the board `P`, with one slot marker per
/// optional feature. The markers carry no data: they decide which backend
/// traits the board's crate implements for this type.
pub struct LineBackend<L, P, I2c, Adc, Pwm> {
    lines: L,
    /// The pin each PWM channel drives.
    pwm: [Option<u8>; 16],
    board: PhantomData<(P, I2c, Adc, Pwm)>,
}

const ADC_PAUSE_US: u32 = 10;

fn board_fault(_: LineFault) -> HalError {
    HalError::BoardFault
}

impl<L, P: BoardPolicy, I, A, W> LineBackend<L, P, I, A, W> {
    pub const MAX_PWM_CHANNELS: u8 = 16;

    /// A policy that cannot be honoured does not compile.
    const POLICY_HOLDS: () = assert!(
        P::PWM_CHANNELS <= Self::MAX_PWM_CHANNELS
            && P::ADC_BITS >= 8
            && P::ADC_BITS <= 16
            && P::I2C_MAX_WRITE <= 32
            && P::I2C_MAX_READ <= 32
    );

    pub fn new(lines: L) -> Self {
        #[allow(clippy::let_unit_value)]
        let () = Self::POLICY_HOLDS;
        Self {
            lines,
            pwm: [None; 16],
            board: PhantomData,
        }
    }

    pub fn lines(&self) -> &L {
        &self.lines
    }

    pub fn lines_mut(&mut self) -> &mut L {
        &mut self.lines
    }

    fn bus(bus: u8) -> Result<I2cBus, HalError> {
        P::I2C_BUSES
            .iter()
            .copied()
            .find(|candidate| candidate.bus == bus)
            .ok_or(HalError::InvalidPin)
    }

    fn channel_of(&self, pin: u8) -> Option<u8> {
        (0..P::PWM_CHANNELS).find(|&channel| self.pwm[usize::from(channel)] == Some(pin))
    }
}

/// GPIO and the clock. A pin a PWM channel holds is not GPIO's: it cannot be
/// configured, and a GPIO release leaves it to [`Self::release_pwm`]. The
/// runtime gives a pin one owner, so this only guards a caller that does not.
impl<L: GpioLines + Clock + Watchdog + LinkPoll, P: BoardPolicy, I, A, W>
    LineBackend<L, P, I, A, W>
{
    /// Prepare `pin`. An output drives nothing until its first write.
    pub fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError> {
        if self.channel_of(pin).is_some() {
            return Err(HalError::ResourceBusy);
        }
        let result = match mode {
            GpioMode::Output => self.lines.disconnect(pin),
            GpioMode::Input => self.lines.configure_input(pin, Pull::None),
            GpioMode::InputPullup => self.lines.configure_input(pin, Pull::Up),
            GpioMode::InputPulldown => self.lines.configure_input(pin, Pull::Down),
        };
        result.map_err(board_fault)
    }

    /// The latch first, then the output: an active-low load never flashes on.
    pub fn write_gpio(&mut self, pin: u8, level: Level) -> Result<(), HalError> {
        self.lines
            .set_latch(pin, level == Level::High)
            .map_err(board_fault)?;
        self.lines.enable_output(pin).map_err(board_fault)
    }

    pub fn read_gpio(&mut self, pin: u8) -> Result<Level, HalError> {
        let high = self.lines.read_level(pin).map_err(board_fault)?;
        Ok(if high { Level::High } else { Level::Low })
    }

    /// Return `pin` to the safe state. A pin under PWM is left alone: after a
    /// refused open the HAL releases the pin, and that must not cut the PWM's
    /// output while its channel stays taken. A fault stop releases PWM too.
    pub fn release_gpio(&mut self, pin: u8) -> Result<(), HalError> {
        if self.channel_of(pin).is_some() {
            return Ok(());
        }
        self.lines.disconnect(pin).map_err(board_fault)
    }

    /// Sleep, feeding the watchdog about once a millisecond. The loop is
    /// bounded by count as well as by the clock, so a clock that stops cannot
    /// keep the watchdog fed for ever.
    pub fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        let started = self.lines.now_us();
        let wanted = u64::from(duration_ms) * 1_000;
        for _ in 0..=u32::from(duration_ms) * 2 + 1 {
            self.lines.feed().map_err(board_fault)?;
            self.lines.poll_link();
            let elapsed = self.lines.now_us().saturating_sub(started);
            if elapsed >= wanted {
                return Ok(());
            }
            self.lines.pause_us((wanted - elapsed).min(1_000) as u32);
        }
        Err(HalError::BoardFault)
    }

    pub fn now_ms(&self) -> u32 {
        (self.lines.now_us() / 1_000) as u32
    }
}

impl<L: PwmLines + GpioLines, P: BoardPolicy, I, A, W> LineBackend<L, P, I, A, W> {
    /// Drive `pin` at `duty` (65535 is fully on). The duty is set before the
    /// channel is attached. A pin with no free channel is `ResourceBusy`.
    pub fn write_pwm(&mut self, pin: u8, duty: u16) -> Result<(), HalError> {
        let held = self.channel_of(pin);
        let channel = match (held, P::pwm_channel(pin)) {
            (Some(channel), _) => channel,
            (None, Some(fixed)) => {
                if fixed >= P::PWM_CHANNELS {
                    return Err(HalError::UnsupportedMode);
                }
                if self.pwm[usize::from(fixed)].is_some() {
                    return Err(HalError::ResourceBusy);
                }
                fixed
            }
            (None, None) => (0..P::PWM_CHANNELS)
                .find(|&channel| self.pwm[usize::from(channel)].is_none())
                .ok_or(HalError::ResourceBusy)?,
        };
        let counts = if duty == u16::MAX {
            65_536
        } else {
            u32::from(duty)
        };
        self.lines.set_duty(channel, counts).map_err(board_fault)?;
        if held.is_none() {
            // Recorded before the attach: a failed attach may have taken
            // effect, and then the channel must stay ours until it is undone.
            self.pwm[usize::from(channel)] = Some(pin);
            if self.lines.attach_channel(channel, pin).is_err() {
                let _ = self.release_pwm(pin);
                return Err(HalError::BoardFault);
            }
        }
        Ok(())
    }

    /// Stop the pin's PWM, free its channel and undrive the pin. A channel
    /// that would not detach stays recorded, so a later release tries again.
    pub fn release_pwm(&mut self, pin: u8) -> Result<(), HalError> {
        let channel = match self.channel_of(pin) {
            None => Ok(()),
            Some(channel) => self.lines.detach_channel(channel, pin).map(|()| {
                self.pwm[usize::from(channel)] = None;
            }),
        };
        let pad = self.lines.disconnect(pin);
        channel.and(pad).map_err(board_fault)
    }
}

impl<L: AdcLine + Clock + LinkPoll, P: BoardPolicy, I, A, W> LineBackend<L, P, I, A, W> {
    /// One conversion, scaled to 16 bits by repeating the top bits into the
    /// bottom, so that 0 stays 0 and full scale becomes 65535.
    pub fn read_adc(&mut self, pin: u8) -> Result<u16, HalError> {
        self.lines.start(pin).map_err(board_fault)?;
        let started = self.lines.now_us();
        // Bounded by count too, in case the clock stops.
        for _ in 0..=P::ADC_BOUND_US / ADC_PAUSE_US {
            self.lines.poll_link();
            if let Some(raw) = self.lines.poll().map_err(board_fault)? {
                return scale::<P>(raw);
            }
            if self.lines.now_us().saturating_sub(started) > u64::from(P::ADC_BOUND_US) {
                break;
            }
            self.lines.pause_us(ADC_PAUSE_US);
        }
        Err(HalError::BoardFault)
    }
}

fn scale<P: BoardPolicy>(raw: u16) -> Result<u16, HalError> {
    let bits = u32::from(P::ADC_BITS);
    let raw = u32::from(raw);
    if raw >> bits != 0 {
        return Err(HalError::BoardFault);
    }
    Ok(((raw << (16 - bits)) | (raw >> (2 * bits - 16))) as u16)
}

/// I2C. Every transfer is checked before anything is touched, guarded while it
/// runs, and followed by recovery when the bus may have been left mid-byte.
impl<L: I2cLine + I2cPins + GpioLines + CallGuard + Clock + LinkPoll, P: BoardPolicy, I, A, W>
    LineBackend<L, P, I, A, W>
{
    pub fn open_i2c(&mut self, bus: u8) -> Result<(), HalError> {
        let bus = Self::bus(bus)?;
        self.lines
            .enable(bus.bus, bus.sda, bus.scl)
            .map_err(board_fault)
    }

    /// Stop the peripheral and undrive both pins. A stuck bus does not stop a
    /// close; harmless on a bus never opened.
    pub fn close_i2c(&mut self, bus: u8) -> Result<(), HalError> {
        let bus = Self::bus(bus)?;
        let peripheral = self.lines.disable(bus.bus);
        let sda = self.lines.disconnect(bus.sda);
        let scl = self.lines.disconnect(bus.scl);
        peripheral.and(sda).and(scl).map_err(board_fault)
    }

    pub fn write_i2c_u8(&mut self, bus: u8, address: u16, byte: u8) -> Result<(), HalError> {
        self.write_i2c(bus, address, &[byte])
    }

    pub fn write_i2c(&mut self, bus: u8, address: u16, bytes: &[u8]) -> Result<(), HalError> {
        let (bus, address) = Self::target(bus, address, bytes.len(), 0)?;
        self.transfer(bus, |lines| {
            lines.write(bus, address, bytes, P::I2C_BOUND_US)
        })
    }

    pub fn read_i2c_u8(&mut self, bus: u8, address: u16) -> Result<u8, HalError> {
        let (bus, address) = Self::target(bus, address, 0, 1)?;
        let mut byte = [0];
        self.transfer(bus, |lines| {
            lines.read(bus, address, &mut byte, P::I2C_BOUND_US)
        })?;
        Ok(byte[0])
    }

    pub fn read_i2c(&mut self, bus: u8, address: u16, len: u8) -> Result<ByteBuffer, HalError> {
        let length = usize::from(len);
        let (bus, address) = Self::target(bus, address, 0, length)?;
        let mut bytes = [0; 32];
        self.transfer(bus, |lines| {
            lines.read(bus, address, &mut bytes[..length], P::I2C_BOUND_US)
        })?;
        ByteBuffer::from_slice(&bytes[..length]).map_err(|_| HalError::BoardFault)
    }

    pub fn transfer_i2c(
        &mut self,
        bus: u8,
        address: u16,
        write_bytes: &[u8],
        read_len: u8,
    ) -> Result<ByteBuffer, HalError> {
        let length = usize::from(read_len);
        let (bus, address) = Self::target(bus, address, write_bytes.len(), length)?;
        let mut bytes = [0; 32];
        self.transfer(bus, |lines| {
            lines.write_read(
                bus,
                address,
                write_bytes,
                &mut bytes[..length],
                P::I2C_BOUND_US,
            )
        })?;
        ByteBuffer::from_slice(&bytes[..length]).map_err(|_| HalError::BoardFault)
    }

    fn target(bus: u8, address: u16, write: usize, read: usize) -> Result<(u8, u8), HalError> {
        let bus = Self::bus(bus)?.bus;
        if address > 0x7f || write > P::I2C_MAX_WRITE || read > P::I2C_MAX_READ {
            return Err(HalError::UnsupportedMode);
        }
        Ok((bus, address as u8))
    }

    fn transfer(
        &mut self,
        bus: u8,
        call: impl FnOnce(&mut L) -> Result<(), I2cFault>,
    ) -> Result<(), HalError> {
        self.lines.poll_link();
        // No guard, no transfer.
        self.lines.arm(P::I2C_GUARD_MS).map_err(board_fault)?;
        let result = call(&mut self.lines);
        let disarmed = self.lines.disarm();
        self.lines.poll_link();
        let outcome = result.map_err(|fault| {
            let recovery = (fault != I2cFault::Nack)
                .then(|| recover_bus(&mut self.lines, bus, P::I2C_RECOVERY_BOUND_US));
            i2c_error(fault, recovery)
        });
        disarmed.map_err(board_fault)?;
        outcome
    }
}
