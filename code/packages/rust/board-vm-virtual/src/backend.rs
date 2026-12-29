//! The bottom layer: what a firmware does with registers, done to a
//! [`FakeBus`](board_vm_fake_peripherals::FakeBus).
//!
//! One type serves the three ports' backend traits. The Uno R4 WiFi's first
//! asks [`wifi_firmware`] what that firmware admits; the ESP32 and Pico have
//! no hardware backend to copy, so theirs only do what their HAL adapters
//! have already checked.
//!
//! ## When the board is not there
//!
//! | What happened | From then on |
//! | --- | --- |
//! | an I²C transaction never finished (`NoResponse`, with no `wifi_firmware::I2C_BOUND_MS`) | the board is **hung** inside the driver: nothing it does reaches the hardware, releases included, and it sends no reply |
//! | the board restarted during a call | the rest of that call touches nothing; the board layer builds a fresh device |
//!
//! Every operation asks [`Backend::alive`] first, so both rules hold even
//! while the interpreter is still unwinding.

use board_vm_fake_peripherals::{
    BusConfig, BusError, FakeBus, Level as BusLevel, PeripheralBus, PinDrive, Pull, ReleaseReason,
    Timebase, PINS,
};
use board_vm_ir::MAX_BYTE_BUFFER_LEN;
use board_vm_runtime::{ByteBuffer, GpioMode, HalError, Level};
use board_vm_uno_r4::{wifi_firmware, UnoR4Backend};

use crate::{Bus, SharedClock};

/// Whether a restart gets a lost clock back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockLoss {
    /// A counter that stopped: a restart after the instant starts it again.
    UntilReset,
    /// A board with no running counter: every restart after the instant
    /// loses the clock again at once.
    Permanent,
}

/// One thing a program did to a GPIO pin, or a sleep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    GpioOpen { pin: u16, mode: GpioMode },
    GpioWrite { pin: u16, high: bool },
    GpioRead { pin: u16, high: bool },
    GpioClose { pin: u16 },
    SleepMs(u16),
}

pub(crate) struct World {
    pub(crate) bus: Bus,
    pub(crate) clock: SharedClock,
    /// `bus.boots()` when the running device was built.
    pub(crate) epoch: u32,
    /// The instant the board's clock stops being counted and how long that
    /// lasts, if a fault says so
    /// ([`VirtualBoard::schedule_clock_loss`](crate::VirtualBoard)).
    pub(crate) clock_loss: Option<(u64, ClockLoss)>,
    pub(crate) hung: bool,
    /// The mode of each pin open as GPIO.
    pub(crate) modes: [Option<GpioMode>; PINS],
    pub(crate) events: Vec<Event>,
    pub(crate) max_events: usize,
    pub(crate) dropped: u64,
}

/// The firmware's register layer, over fake hardware.
pub struct Backend {
    /// Boxed: the bus is large, and a restart moves it to a new device.
    pub(crate) world: Box<World>,
}

impl Backend {
    pub(crate) fn new(clock: SharedClock, config: BusConfig, max_events: usize) -> Self {
        let mut bus = FakeBus::with_clock(clock.clone(), config);
        let epoch = bus.boots();
        Self {
            world: Box::new(World {
                bus,
                clock,
                epoch,
                clock_loss: None,
                hung: false,
                modes: [None; PINS],
                events: Vec::new(),
                max_events,
                dropped: 0,
            }),
        }
    }

    /// The hardware, for wiring parts to and for looking at.
    pub fn bus(&mut self) -> &mut Bus {
        &mut self.world.bus
    }

    /// May the board still act?
    fn alive(&mut self) -> Result<(), HalError> {
        let world = &mut *self.world;
        if world.hung || world.bus.boots() != world.epoch {
            Err(HalError::BoardFault)
        } else {
            Ok(())
        }
    }

    fn record(&mut self, event: Event) {
        let world = &mut *self.world;
        if world.events.len() < world.max_events {
            world.events.push(event);
        } else {
            world.dropped = world.dropped.saturating_add(1);
        }
    }

    /// A pin operation as the program sees it. Registers answer, and the
    /// bridge's ADC poll is bounded, so a pin that does not is an ordinary
    /// failure.
    fn pin_answered<T>(&mut self, result: Result<T, BusError>) -> Result<T, HalError> {
        result.or_else(|_| {
            wifi_firmware::wire_result(false)?;
            Err(HalError::UnsupportedMode)
        })
    }

    /// An I²C transaction as the program sees it.
    fn wire_answered<T>(&mut self, result: Result<T, BusError>) -> Result<T, HalError> {
        if matches!(result, Err(BusError::NoResponse)) {
            self.stuck(wifi_firmware::I2C_BOUND_MS);
        }
        self.pin_answered(result)
    }

    /// A transaction that will never finish: the firmware waits `bound_ms`
    /// and reports a failure, or with no bound never returns.
    fn stuck(&mut self, bound_ms: Option<u32>) {
        match bound_ms {
            Some(ms) => self.world.clock.elapse_us(u64::from(ms) * 1000),
            None => self.world.hung = true,
        }
    }

    fn open_pin(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError> {
        self.alive()?;
        let slot = self
            .world
            .modes
            .get_mut(usize::from(pin))
            .ok_or(HalError::InvalidPin)?;
        *slot = Some(mode);
        self.record(Event::GpioOpen {
            pin: pin.into(),
            mode,
        });
        Ok(())
    }

    fn drive_pin(&mut self, pin: u8, level: Level) -> Result<(), HalError> {
        self.alive()?;
        let high = level == Level::High;
        let to = if high { BusLevel::High } else { BusLevel::Low };
        let result = self.world.bus.gpio_write(pin.into(), to);
        self.pin_answered(result)?;
        self.record(Event::GpioWrite {
            pin: pin.into(),
            high,
        });
        Ok(())
    }

    fn sample_pin(&mut self, pin: u8) -> Result<Level, HalError> {
        self.alive()?;
        let pull = match self.world.modes.get(usize::from(pin)).copied().flatten() {
            Some(GpioMode::InputPullup) => Pull::Up,
            Some(GpioMode::InputPulldown) => Pull::Down,
            _ => Pull::None,
        };
        let result = self.world.bus.gpio_read(pin.into(), pull);
        let level = self.pin_answered(result)?;
        Ok(match level {
            BusLevel::High => Level::High,
            BusLevel::Low => Level::Low,
        })
    }

    fn read_event(&mut self, pin: u8, level: Level) -> Level {
        self.record(Event::GpioRead {
            pin: pin.into(),
            high: level == Level::High,
        });
        level
    }

    /// Stop driving `pin`, if anything is.
    fn let_go(&mut self, pin: u8) -> Result<(), HalError> {
        self.alive()?;
        if self.world.bus.drive(pin.into()) != PinDrive::Undriven {
            let result = self.world.bus.release(pin.into(), ReleaseReason::Close);
            self.pin_answered(result)?;
        }
        Ok(())
    }

    /// Release a GPIO pin. A pin not open as GPIO is left alone, as the
    /// fault-stop hook asks for every pin there is.
    fn close_pin(&mut self, pin: u8) -> Result<(), HalError> {
        self.alive()?;
        let open = self
            .world
            .modes
            .get_mut(usize::from(pin))
            .and_then(Option::take);
        if open.is_some() {
            self.let_go(pin)?;
            self.record(Event::GpioClose { pin: pin.into() });
        }
        Ok(())
    }

    /// The wait always ends. If it reached the instant the clock was lost,
    /// the program is told its length is unknown, as the Uno R4 firmware's
    /// `cycle_clock::hal_sleep` does.
    fn sleep(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.alive()?;
        self.world.clock.elapse_us(u64::from(duration_ms) * 1000);
        self.record(Event::SleepMs(duration_ms));
        match self.clock_lost() {
            None => Ok(()),
            Some(_) => Err(HalError::BoardFault),
        }
    }

    /// The last instant the running board's clock counted, if it has lost
    /// it. A board that started after the loss has a good clock again, unless
    /// the loss is permanent, and then it has counted nothing since it
    /// started.
    fn clock_lost(&self) -> Option<u64> {
        let now = self.world.clock.now_us();
        let booted = self.world.bus.boot_us();
        let (lost, kind) = self.world.clock_loss?;
        let applies = booted <= lost || kind == ClockLoss::Permanent;
        (applies && lost <= now).then_some(lost.max(booted))
    }

    /// Milliseconds since the board started, wrapping as a firmware's do. A
    /// lost clock stands at the last counted instant.
    fn since_boot_ms(&self) -> u32 {
        let counted = self
            .clock_lost()
            .unwrap_or_else(|| self.world.clock.now_us());
        ((counted - self.world.bus.boot_us()) / 1000) as u32
    }

    /// A program's `time.now_ms`.
    fn read_clock(&self) -> Result<u32, HalError> {
        match self.clock_lost() {
            None => Ok(self.since_boot_ms()),
            Some(_) => Err(HalError::BoardFault),
        }
    }

    fn transfer(
        &mut self,
        bus: u8,
        address: u16,
        write: &[u8],
        read_len: u8,
    ) -> Result<ByteBuffer, HalError> {
        self.alive()?;
        let address = u8::try_from(address).map_err(|_| HalError::UnsupportedMode)?;
        let mut bytes = [0; MAX_BYTE_BUFFER_LEN];
        let into = bytes
            .get_mut(..usize::from(read_len))
            .ok_or(HalError::UnsupportedMode)?;
        let result = match (write.is_empty(), into.is_empty()) {
            (_, true) => self.world.bus.i2c_write(bus, address, write),
            (true, false) => self.world.bus.i2c_read(bus, address, into),
            (false, false) => self.world.bus.i2c_write_read(bus, address, write, into),
        };
        self.wire_answered(result)?;
        ByteBuffer::from_slice(into).map_err(|_| HalError::UnsupportedMode)
    }
}

/// The Uno R4 WiFi: what `UnoR4WifiPwmBackend` admits, less what has no fake
/// (DAC, SPI, UART, the LED matrix).
impl UnoR4Backend for Backend {
    fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError> {
        wifi_firmware::gpio_configure(pin, mode)?;
        self.open_pin(pin, mode)
    }

    fn write_gpio(&mut self, pin: u8, level: Level) -> Result<(), HalError> {
        self.alive()?;
        let mode = self.world.modes.get(usize::from(pin)).copied().flatten();
        wifi_firmware::gpio_write(pin, mode == Some(GpioMode::Output))?;
        self.drive_pin(pin, level)
    }

    fn read_gpio(&mut self, pin: u8) -> Result<Level, HalError> {
        self.alive()?;
        let level = wifi_firmware::gpio_read(pin, || self.sample_pin(pin))?;
        Ok(self.read_event(pin, level))
    }

    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.sleep(duration_ms)
    }

    fn now_ms(&self) -> u32 {
        self.since_boot_ms()
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        self.read_clock()
    }

    fn release_gpio(&mut self, pin: u8) -> Result<(), HalError> {
        self.close_pin(pin)
    }

    fn release_pwm(&mut self, pin: u8) -> Result<(), HalError> {
        self.alive()?;
        match self.world.bus.drive(pin.into()) {
            PinDrive::Pwm(_) => self.let_go(pin),
            _ => Ok(()),
        }
    }

    fn release_dac(&mut self, _pin: u8) -> Result<(), HalError> {
        Ok(())
    }

    fn release_led_matrix(&mut self) -> Result<(), HalError> {
        Ok(())
    }

    fn close_i2c(&mut self, _bus: u8) -> Result<(), HalError> {
        self.alive()
    }

    fn close_spi(&mut self, _bus: u8) -> Result<(), HalError> {
        Ok(())
    }

    fn close_uart(&mut self, _bus: u8) -> Result<(), HalError> {
        Ok(())
    }

    fn close_can(&mut self, _bus: u8) -> Result<(), HalError> {
        Ok(())
    }

    fn supports_pwm(&self) -> bool {
        true
    }

    fn supports_adc(&self) -> bool {
        true
    }

    fn supports_i2c(&self) -> bool {
        true
    }

    fn supports_led_matrix(&self) -> bool {
        false
    }

    fn write_pwm(&mut self, pin: u8, duty: u16) -> Result<(), HalError> {
        self.alive()?;
        let result = self.world.bus.pwm_write(pin.into(), duty);
        self.pin_answered(result)
    }

    fn read_adc(&mut self, pin: u8) -> Result<u16, HalError> {
        self.alive()?;
        let result = self.world.bus.adc_sample(pin.into());
        let sample = self.pin_answered(result)?;
        // The firmware's bridge releases the pin after each conversion.
        self.let_go(pin)?;
        Ok(sample)
    }

    fn open_i2c(&mut self, bus: u8) -> Result<(), HalError> {
        self.alive()?;
        wifi_firmware::i2c_open(bus)
    }

    fn write_i2c_u8(&mut self, bus: u8, address: u16, byte: u8) -> Result<(), HalError> {
        self.transfer(bus, address, &[byte], 0).map(drop)
    }

    fn write_i2c(&mut self, bus: u8, address: u16, bytes: &[u8]) -> Result<(), HalError> {
        self.transfer(bus, address, bytes, 0).map(drop)
    }

    fn read_i2c_u8(&mut self, bus: u8, address: u16) -> Result<u8, HalError> {
        let bytes = self.transfer(bus, address, &[], 1)?;
        bytes
            .as_slice()
            .first()
            .copied()
            .ok_or(HalError::UnsupportedMode)
    }

    fn read_i2c(&mut self, bus: u8, address: u16, len: u8) -> Result<ByteBuffer, HalError> {
        // The bridge asks the part for nothing when nothing is wanted.
        if len == 0 {
            self.alive()?;
            return ByteBuffer::from_slice(&[]).map_err(|_| HalError::UnsupportedMode);
        }
        self.transfer(bus, address, &[], len)
    }

    fn transfer_i2c(
        &mut self,
        bus: u8,
        address: u16,
        write_bytes: &[u8],
        read_len: u8,
    ) -> Result<ByteBuffer, HalError> {
        self.transfer(bus, address, write_bytes, read_len)
    }
}

/// The ESP32 and Pico adapters check the pin and the mode themselves.
macro_rules! gpio_port {
    ($port:path) => {
        impl $port for Backend {
            fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError> {
                self.open_pin(pin, mode)
            }

            fn write_gpio(&mut self, pin: u8, level: Level) -> Result<(), HalError> {
                self.drive_pin(pin, level)
            }

            fn read_gpio(&mut self, pin: u8) -> Result<Level, HalError> {
                let level = self.sample_pin(pin)?;
                Ok(self.read_event(pin, level))
            }

            fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
                self.sleep(duration_ms)
            }

            fn now_ms(&self) -> u32 {
                self.since_boot_ms()
            }

            fn read_clock_ms(&self) -> Result<u32, HalError> {
                self.read_clock()
            }

            fn release_gpio(&mut self, pin: u8) -> Result<(), HalError> {
                self.close_pin(pin)
            }
        }
    };
}

gpio_port!(board_vm_esp32::Esp32Backend);
gpio_port!(board_vm_pico::PicoBackend);

#[cfg(test)]
mod tests {
    //! The backend calls no built-in module reaches.
    use super::*;
    use board_vm_fake_peripherals::{FaultKind, FaultPlan, FaultRule, Input, Selector};
    use board_vm_runtime::BoardHal;

    fn backend() -> Backend {
        Backend::new(SharedClock::default(), BusConfig::default(), 16)
    }

    #[test]
    fn the_uno_samples_its_pins_and_writes_only_outputs() {
        let mut uno = backend();
        UnoR4Backend::configure_gpio(&mut uno, 13, GpioMode::Output).unwrap();
        // Open, and not driven until the first write (BVM26).
        assert_eq!(uno.bus().drive(13), PinDrive::Undriven);
        UnoR4Backend::write_gpio(&mut uno, 13, Level::High).unwrap();
        assert_eq!(uno.bus().drive(13), PinDrive::High);
        assert_eq!(UnoR4Backend::read_gpio(&mut uno, 13), Ok(Level::High));
        UnoR4Backend::configure_gpio(&mut uno, 2, GpioMode::InputPullup).unwrap();
        assert_eq!(UnoR4Backend::read_gpio(&mut uno, 2), Ok(Level::High));
        assert_eq!(
            UnoR4Backend::write_gpio(&mut uno, 2, Level::Low),
            Err(HalError::UnsupportedMode)
        );
        assert_eq!(uno.bus().drive(2), PinDrive::Undriven);
        assert_eq!(
            UnoR4Backend::read_gpio(&mut uno, 20),
            Err(HalError::InvalidPin)
        );
    }

    /// A release asked for one function leaves a pin serving another.
    #[test]
    fn pwm_release_leaves_a_gpio_output_driven() {
        let mut uno = backend();
        UnoR4Backend::configure_gpio(&mut uno, 13, GpioMode::Output).unwrap();
        UnoR4Backend::write_gpio(&mut uno, 13, Level::High).unwrap();
        uno.release_pwm(13).unwrap();
        assert_eq!(uno.bus().drive(13), PinDrive::High);
    }

    #[test]
    fn a_pull_down_reads_low_and_a_port_sleep_moves_time() {
        let mut esp = backend();
        board_vm_esp32::Esp32Backend::configure_gpio(&mut esp, 4, GpioMode::InputPulldown).unwrap();
        assert_eq!(
            board_vm_esp32::Esp32Backend::read_gpio(&mut esp, 4),
            Ok(Level::Low)
        );
        board_vm_pico::PicoBackend::sleep_ms(&mut esp, 7).unwrap();
        assert_eq!(board_vm_pico::PicoBackend::now_ms(&esp), 7);
    }

    #[test]
    fn single_byte_and_empty_i2c_reads() {
        let mut uno = backend();
        // Nothing wanted: the part is not asked, so none is needed.
        assert_eq!(uno.read_i2c(0, 0x40, 0).unwrap().as_slice(), [0u8; 0]);
        assert_eq!(uno.read_i2c_u8(0, 0x40), Err(HalError::UnsupportedMode));
        // An address that is not one, and more than a buffer holds.
        assert_eq!(uno.read_i2c(0, 0x140, 1), Err(HalError::UnsupportedMode));
        assert_eq!(uno.read_i2c(0, 0x40, 33), Err(HalError::UnsupportedMode));
    }

    #[test]
    fn a_stuck_pin_is_a_failed_read_not_a_hang() {
        let mut uno = backend();
        let stuck = FaultPlan::new().with(FaultRule::forever(
            Selector::Any,
            0,
            FaultKind::StuckBus {
                release_after_pulses: None,
            },
        ));
        uno.bus()
            .connect(14, Input::Level(BusLevel::High), stuck)
            .unwrap();
        assert_eq!(uno.read_adc(14), Err(HalError::UnsupportedMode));
        assert_eq!(uno.alive(), Ok(()));
    }

    #[test]
    fn a_stuck_bus_waits_out_the_bound_or_hangs() {
        let mut uno = backend();
        uno.stuck(Some(25));
        assert_eq!(uno.alive(), Ok(()));
        assert_eq!(uno.world.clock.now_us(), 25_000);
        uno.stuck(None);
        assert_eq!(uno.alive(), Err(HalError::BoardFault));
        assert_eq!(
            UnoR4Backend::write_gpio(&mut uno, 13, Level::High),
            Err(HalError::BoardFault)
        );
    }

    #[test]
    fn after_a_restart_the_old_run_touches_nothing_and_time_is_from_boot() {
        let mut uno = backend();
        uno.world.clock.elapse_us(9_000);
        assert_eq!(UnoR4Backend::now_ms(&uno), 9);
        uno.bus().reset_board();
        assert_eq!(UnoR4Backend::now_ms(&uno), 0);
        assert_eq!(uno.alive(), Err(HalError::BoardFault));
        assert_eq!(
            UnoR4Backend::write_gpio(&mut uno, 13, Level::High),
            Err(HalError::BoardFault)
        );
        assert_eq!(uno.bus().drive(13), PinDrive::Undriven);
    }

    #[test]
    fn an_adc_read_lets_go_of_the_pin() {
        let mut uno = backend();
        uno.write_pwm(3, 100).unwrap();
        uno.read_adc(3).unwrap();
        assert_eq!(uno.bus().drive(3), PinDrive::Undriven);
    }

    /// An input with no pull is noise; a pull is not.
    #[test]
    fn a_pull_holds_an_open_input() {
        let mut esp = backend();
        for (mode, level) in [
            (GpioMode::InputPullup, Level::High),
            (GpioMode::InputPulldown, Level::Low),
        ] {
            board_vm_esp32::Esp32Backend::configure_gpio(&mut esp, 4, mode).unwrap();
            for _ in 0..16 {
                assert_eq!(
                    board_vm_esp32::Esp32Backend::read_gpio(&mut esp, 4),
                    Ok(level)
                );
            }
        }
    }

    #[test]
    fn the_uno_offers_no_led_matrix() {
        let board = board_vm_uno_r4::UnoR4Board::wifi(backend());
        assert!(!board.capabilities().led_matrix);
    }

    /// Inject a lost clock: the runtime's time stands at the last counted
    /// instant, the program's reads and sleeps fault, and a restart recovers.
    #[test]
    fn a_lost_clock_stands_still_and_faults_until_a_restart() {
        let mut uno = backend();
        uno.world.clock_loss = Some((10_000, ClockLoss::UntilReset));

        // Short of the instant, nothing is different.
        assert_eq!(UnoR4Backend::sleep_ms(&mut uno, 9), Ok(()));
        assert_eq!(UnoR4Backend::read_clock_ms(&uno), Ok(9));

        // A sleep that crosses it still takes its time, then faults.
        assert_eq!(
            UnoR4Backend::sleep_ms(&mut uno, 20),
            Err(HalError::BoardFault)
        );
        assert_eq!(uno.world.clock.now_us(), 29_000);
        assert_eq!(UnoR4Backend::now_ms(&uno), 10);
        assert_eq!(UnoR4Backend::read_clock_ms(&uno), Err(HalError::BoardFault));
        assert_eq!(
            UnoR4Backend::sleep_ms(&mut uno, 0),
            Err(HalError::BoardFault)
        );
        uno.world.clock.elapse_us(1_000_000);
        assert_eq!(UnoR4Backend::now_ms(&uno), 10);

        // The unqualified profiles' adapters share it.
        assert_eq!(
            board_vm_esp32::Esp32Backend::read_clock_ms(&uno),
            Err(HalError::BoardFault)
        );

        uno.bus().reset_board();
        uno.world.epoch = uno.world.bus.boots();
        assert_eq!(UnoR4Backend::read_clock_ms(&uno), Ok(0));
        assert_eq!(UnoR4Backend::sleep_ms(&mut uno, 5), Ok(()));
        assert_eq!(UnoR4Backend::read_clock_ms(&uno), Ok(5));
    }

    /// Inject a permanent loss: a restart clears the latch and the board
    /// loses its clock again at once, having counted nothing.
    #[test]
    fn a_permanently_lost_clock_is_lost_again_after_every_restart() {
        let mut uno = backend();
        uno.world.clock_loss = Some((10_000, ClockLoss::Permanent));
        // Before the instant the clock is good.
        assert_eq!(UnoR4Backend::sleep_ms(&mut uno, 9), Ok(()));

        for _ in 0..3 {
            uno.world.clock.elapse_us(5_000);
            uno.bus().reset_board();
            uno.world.epoch = uno.world.bus.boots();
            assert_eq!(UnoR4Backend::now_ms(&uno), 0);
            assert_eq!(UnoR4Backend::read_clock_ms(&uno), Err(HalError::BoardFault));
            assert_eq!(
                UnoR4Backend::sleep_ms(&mut uno, 5),
                Err(HalError::BoardFault)
            );
            assert_eq!(UnoR4Backend::now_ms(&uno), 0);
        }
    }
}
