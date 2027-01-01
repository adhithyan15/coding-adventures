//! The dispatch written out by hand, twice, for the P8 comparison.
//!
//! BVM22 says `features!` "emits the dispatch arms" for the listed features.
//! BVM22a instead keeps one `match` in the runtime and lets the compiler
//! drop the arms of absent features. The claim to prove is that the two
//! produce the same machine code. These are what an emitting macro would
//! write:
//!
//! | type                     | arms                 | compared with                 |
//! |--------------------------|----------------------|-------------------------------|
//! | [`GpioTimeRuntime`]      | GPIO and time only   | `Runtime<image: gpio, time>`  |
//! | [`FullRuntime`]          | GPIO, time and PWM   | `Runtime<image: all three>`   |
//!
//! Each is [`Runtime`](crate::Runtime) with the witness lines removed and
//! ordinary trait bounds in their place. `p8.sh` builds an image around each
//! and compares the disassembly.

use crate::{hal_error, unsupported, Core, GpioHal, PwmHal, RuntimeError, TimeHal, RECORD_BITS};
use board_vm_ir::{
    CAP_GPIO_CLOSE, CAP_GPIO_OPEN, CAP_GPIO_READ, CAP_GPIO_WRITE, CAP_PWM_WRITE, CAP_TIME_NOW_MS,
    CAP_TIME_SLEEP_MS,
};

/// The dispatch for a board with GPIO and time, with no trace of any other
/// feature.
pub struct GpioTimeRuntime<H, const MAX_STACK: usize> {
    hal: H,
    core: Core<MAX_STACK>,
}

impl<H: GpioHal + TimeHal, const MAX_STACK: usize> GpioTimeRuntime<H, MAX_STACK> {
    pub const fn new(hal: H) -> Self {
        Self {
            hal,
            core: Core::new(),
        }
    }

    pub fn push(&mut self, value: u32, ip: usize) -> Result<(), RuntimeError> {
        self.core.push(value, ip)
    }

    #[inline(never)]
    pub fn call(&mut self, capability_id: u16, ip: usize) -> Result<(), RuntimeError> {
        match capability_id {
            CAP_GPIO_OPEN => {
                let mode = self.core.pop(ip)?;
                let pin = self.core.pop(ip)?;
                let token = self
                    .hal
                    .gpio_open(pin as u16, mode as u16)
                    .map_err(|error| hal_error(ip, error))?;
                self.core.record_gpio_open(token);
                self.core.push(token, ip)
            }
            CAP_GPIO_WRITE => {
                let high = self.core.pop(ip)? != 0;
                let token = self.core.pop(ip)?;
                self.hal
                    .gpio_write(token, high)
                    .map_err(|error| hal_error(ip, error))
            }
            CAP_GPIO_READ => {
                let token = self.core.pop(ip)?;
                let high = self
                    .hal
                    .gpio_read(token)
                    .map_err(|error| hal_error(ip, error))?;
                self.core.push(u32::from(high), ip)
            }
            CAP_GPIO_CLOSE => {
                let token = self.core.pop(ip)?;
                self.hal
                    .gpio_close(token)
                    .map_err(|error| hal_error(ip, error))?;
                self.core.record_gpio_closed(token);
                Ok(())
            }
            CAP_TIME_SLEEP_MS => {
                let duration_ms = self.core.pop(ip)?;
                self.hal
                    .sleep_ms(duration_ms as u16)
                    .map_err(|error| hal_error(ip, error))
            }
            CAP_TIME_NOW_MS => {
                let now = self.hal.now_ms();
                self.core.push(now, ip)
            }
            _ => self.call_extended(capability_id, ip),
        }
    }

    #[inline(never)]
    fn call_extended(&mut self, _capability_id: u16, ip: usize) -> Result<(), RuntimeError> {
        Err(unsupported(ip))
    }

    #[inline(never)]
    pub fn release_all(&mut self) -> Result<(), RuntimeError> {
        self.core.stack_len = 0;
        let mut first_error = None;
        for token in 0..u32::from(RECORD_BITS) {
            if !self.core.gpio_is_open(token) {
                continue;
            }
            match self.hal.gpio_close(token) {
                Ok(()) => self.core.record_gpio_closed(token),
                Err(error) => {
                    first_error.get_or_insert(hal_error(0, error));
                }
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

/// The dispatch for a board with GPIO, time and PWM, every arm unguarded.
pub struct FullRuntime<H, const MAX_STACK: usize> {
    hal: H,
    core: Core<MAX_STACK>,
}

impl<H: GpioHal + TimeHal + PwmHal, const MAX_STACK: usize> FullRuntime<H, MAX_STACK> {
    pub const fn new(hal: H) -> Self {
        Self {
            hal,
            core: Core::new(),
        }
    }

    pub fn push(&mut self, value: u32, ip: usize) -> Result<(), RuntimeError> {
        self.core.push(value, ip)
    }

    #[inline(never)]
    pub fn call(&mut self, capability_id: u16, ip: usize) -> Result<(), RuntimeError> {
        match capability_id {
            CAP_GPIO_OPEN => {
                let mode = self.core.pop(ip)?;
                let pin = self.core.pop(ip)?;
                let token = self
                    .hal
                    .gpio_open(pin as u16, mode as u16)
                    .map_err(|error| hal_error(ip, error))?;
                self.core.record_gpio_open(token);
                self.core.push(token, ip)
            }
            CAP_GPIO_WRITE => {
                let high = self.core.pop(ip)? != 0;
                let token = self.core.pop(ip)?;
                self.hal
                    .gpio_write(token, high)
                    .map_err(|error| hal_error(ip, error))
            }
            CAP_GPIO_READ => {
                let token = self.core.pop(ip)?;
                let high = self
                    .hal
                    .gpio_read(token)
                    .map_err(|error| hal_error(ip, error))?;
                self.core.push(u32::from(high), ip)
            }
            CAP_GPIO_CLOSE => {
                let token = self.core.pop(ip)?;
                self.hal
                    .gpio_close(token)
                    .map_err(|error| hal_error(ip, error))?;
                self.core.record_gpio_closed(token);
                Ok(())
            }
            CAP_TIME_SLEEP_MS => {
                let duration_ms = self.core.pop(ip)?;
                self.hal
                    .sleep_ms(duration_ms as u16)
                    .map_err(|error| hal_error(ip, error))
            }
            CAP_TIME_NOW_MS => {
                let now = self.hal.now_ms();
                self.core.push(now, ip)
            }
            _ => self.call_extended(capability_id, ip),
        }
    }

    #[inline(never)]
    fn call_extended(&mut self, capability_id: u16, ip: usize) -> Result<(), RuntimeError> {
        match capability_id {
            CAP_PWM_WRITE => {
                let duty = self.core.pop(ip)?;
                let pin = self.core.pop(ip)? as u16;
                self.core.record_pwm_driven(pin);
                self.hal
                    .pwm_write(pin, duty as u16)
                    .map_err(|error| hal_error(ip, error))
            }
            _ => Err(unsupported(ip)),
        }
    }

    #[inline(never)]
    pub fn release_all(&mut self) -> Result<(), RuntimeError> {
        self.core.stack_len = 0;
        let mut first_error = None;
        for token in 0..u32::from(RECORD_BITS) {
            if !self.core.gpio_is_open(token) {
                continue;
            }
            match self.hal.gpio_close(token) {
                Ok(()) => self.core.record_gpio_closed(token),
                Err(error) => {
                    first_error.get_or_insert(hal_error(0, error));
                }
            }
        }
        for pin in 0..RECORD_BITS {
            if !self.core.pwm_is_driven(pin) {
                continue;
            }
            match self.hal.pwm_release(pin) {
                Ok(()) => self.core.record_pwm_released(pin),
                Err(error) => {
                    first_error.get_or_insert(hal_error(0, error));
                }
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}
