//! A board shaped like the Uno R4 port: one HAL type over a variant and a
//! backend, where the backend decides which peripherals work.
//!
//! # What the real port does today
//!
//! ```text
//!   UnoR4Board<B> { variant: UnoR4Variant, backend: B }
//!   fn capabilities(&self)    variant facts  AND  backend.supports_pwm() ...
//! ```
//!
//! Fourteen `supports_*` methods answer at run time, and the variant is a
//! field. A feature set fixed at build time needs both as **types**.
//!
//! # The shape here
//!
//! | today (run time)                         | here (types)                          |
//! |------------------------------------------|---------------------------------------|
//! | `variant: UnoR4Variant`                  | `V: UnoVariant` (`Minima`, `Wifi`)    |
//! | `backend.supports_pwm()`                 | `B: UnoPwmBackend`                    |
//! | `write_pwm` defaulting to an error       | no default; the trait is the answer   |
//!
//! The port implements each feature's HAL trait once, for every backend that
//! has that feature's backend trait. It does **not** say which features an
//! image has. That is said where the image is linked:
//!
//! ```text
//!   firmware crate:   struct ArduinoBackend;  impl UnoBackend + UnoPwmBackend
//!                     features!(image WifiLive for UnoBoard<Wifi, ArduinoBackend>:
//!                               live_vm, gpio, time, pwm);
//! ```
//!
//! # Why the image is a type of its own
//!
//! Rust lets a crate implement a trait only if the trait or the type is its
//! own (the "orphan rule"). `UnoBoard<Wifi, ArduinoBackend>` is the port's
//! type even though `ArduinoBackend` is the firmware's, so the firmware
//! crate could never implement a runtime trait for it:
//!
//! ```compile_fail,E0117
//! use board_vm_bvm22_image_poc::uno_shape::*;
//! use board_vm_bvm22_image_poc::*;
//!
//! struct ArduinoBackend;
//! // A trait of the runtime's, for a type of the port's: refused.
//! impl Image for UnoBoard<Wifi, ArduinoBackend> {}
//! ```
//!
//! `features!` instead declares a new type in the crate that invokes it
//! (`WifiLive`), and implements [`Image`](crate::Image) for that. The HAL
//! stays the port's; the image is the linker's. `tests/images.rs` does this
//! from a separate crate.

use crate::{BoardHal, GpioHal, HalError, PortFacts, PwmHal, TimeHal};
use core::marker::PhantomData;

/// What differs between the boards of the family, as constants of a type.
pub trait UnoVariant {
    /// The board id `HELLO_ACK` carries.
    const BOARD_ID: &'static str;
    /// The pins with a PWM timer.
    const PWM_PINS: &'static [u16];
}

/// The Uno R4 Minima.
pub struct Minima;

/// The Uno R4 WiFi.
pub struct Wifi;

impl UnoVariant for Minima {
    const BOARD_ID: &'static str = "arduino-uno-r4-minima";
    const PWM_PINS: &'static [u16] = &[3, 5, 6, 9, 10, 11];
}

impl UnoVariant for Wifi {
    const BOARD_ID: &'static str = "arduino-uno-r4-wifi";
    const PWM_PINS: &'static [u16] = &[3, 5, 6, 9, 10, 11];
}

/// What every backend does: GPIO, the clock, and the releases.
pub trait UnoBackend {
    fn configure_gpio(&mut self, pin: u8, mode: u16) -> Result<(), HalError>;
    fn write_gpio(&mut self, pin: u8, high: bool) -> Result<(), HalError>;
    fn read_gpio(&mut self, pin: u8) -> Result<bool, HalError>;
    fn release_gpio(&mut self, pin: u8) -> Result<(), HalError>;
    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError>;
    fn now_ms(&self) -> u32;
}

/// A backend that can drive PWM. Replaces `supports_pwm()` and the
/// error-returning `write_pwm` default: a backend without PWM simply does
/// not implement this.
pub trait UnoPwmBackend: UnoBackend {
    fn write_pwm(&mut self, pin: u8, duty: u16) -> Result<(), HalError>;
    fn release_pwm(&mut self, pin: u8) -> Result<(), HalError>;
}

/// The port's HAL: variant `V` over backend `B`.
pub struct UnoBoard<V, B> {
    backend: B,
    variant: PhantomData<V>,
}

impl<V: UnoVariant, B: UnoBackend> UnoBoard<V, B> {
    pub const fn new(backend: B) -> Self {
        Self {
            backend,
            variant: PhantomData,
        }
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    /// The header pin a token names, or `InvalidPin`. A token is narrowed
    /// with a checked conversion, never truncated.
    fn header_pin(token: u32) -> Result<u8, HalError> {
        match u8::try_from(token) {
            Ok(pin) if pin < 20 => Ok(pin),
            _ => Err(HalError::InvalidPin),
        }
    }
}

impl<V: UnoVariant, B: UnoBackend> BoardHal for UnoBoard<V, B> {
    // That the Uno R4's image feeds the IWDT, the timer a program's
    // watchdog would need, is a fact of each image (`ImageFacts`), not of
    // the port. An Uno image simply never lists `own_watchdog_timer`.
    const PORT_FACTS: PortFacts = PortFacts {
        watchdog_latch: false,
    };

    fn now_ms(&self) -> u32 {
        self.backend.now_ms()
    }

    fn fault_stop(&mut self) -> bool {
        let mut all_released = true;
        for pin in 0..20 {
            all_released &= self.backend.release_gpio(pin).is_ok();
        }
        all_released
    }
}

impl<V: UnoVariant, B: UnoBackend> GpioHal for UnoBoard<V, B> {
    fn gpio_open(&mut self, pin: u16, mode: u16) -> Result<u32, HalError> {
        let pin = Self::header_pin(u32::from(pin))?;
        self.backend.configure_gpio(pin, mode)?;
        Ok(u32::from(pin))
    }

    fn gpio_write(&mut self, token: u32, high: bool) -> Result<(), HalError> {
        self.backend.write_gpio(Self::header_pin(token)?, high)
    }

    fn gpio_read(&mut self, token: u32) -> Result<bool, HalError> {
        self.backend.read_gpio(Self::header_pin(token)?)
    }

    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        self.backend.release_gpio(Self::header_pin(token)?)
    }
}

impl<V: UnoVariant, B: UnoBackend> TimeHal for UnoBoard<V, B> {
    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.backend.sleep_ms(duration_ms)
    }
}

/// PWM exists only over a backend that has it.
impl<V: UnoVariant, B: UnoPwmBackend> PwmHal for UnoBoard<V, B> {
    fn pwm_write(&mut self, pin: u16, duty: u16) -> Result<(), HalError> {
        if !V::PWM_PINS.contains(&pin) {
            return Err(HalError::UnsupportedMode);
        }
        self.backend.write_pwm(pin as u8, duty)
    }

    fn pwm_release(&mut self, pin: u16) -> Result<(), HalError> {
        // Releasing a pin that was never driven is `Ok` (the release
        // contract): a pin with no PWM timer cannot be driving.
        if !V::PWM_PINS.contains(&pin) {
            return Ok(());
        }
        self.backend.release_pwm(pin as u8)
    }
}
