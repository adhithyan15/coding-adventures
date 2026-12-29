//! The HAL and the entry point shared by the four P8 images.
//!
//! Each image is a bare-metal program with no startup code: `_start` builds
//! a runtime and calls its dispatch for ever. It is never run. It exists to
//! be **linked**, because P8 is a statement about a linked image: the
//! linker keeps a function only if something reaches it.
//!
//! The "hardware" is a set of functions that are never inlined and whose
//! work the optimiser cannot see through (`black_box`), standing in for
//! register writes. Their names all start with `hw_`, so the symbol table of
//! an image says at a glance which peripherals it can touch.
//!
//! The HAL implements **every** feature trait, PWM and stored programs
//! included, in all four images. Whether PWM code is in an image is then
//! decided only by the image's feature list.

#![allow(dead_code)]

use board_vm_bvm22_image_poc::{BoardHal, GpioHal, HalError, PwmHal, StoredProgramsHal, TimeHal};
use board_vm_ir::features::PortFacts;
use core::hint::black_box;

#[inline(never)]
fn hw_gpio_configure(pin: u16, mode: u16) -> bool {
    black_box(black_box(pin) < 30 && black_box(mode) < 4)
}

#[inline(never)]
fn hw_gpio_set(token: u32, high: bool) -> bool {
    black_box(black_box(token) < 30 || black_box(high))
}

#[inline(never)]
fn hw_gpio_get(token: u32) -> u32 {
    black_box(black_box(token) & 1)
}

#[inline(never)]
fn hw_gpio_release(token: u32) -> bool {
    black_box(black_box(token) < 30)
}

#[inline(never)]
fn hw_timer_wait(duration_ms: u16) -> bool {
    black_box(black_box(duration_ms) != u16::MAX)
}

#[inline(never)]
fn hw_timer_now() -> u32 {
    black_box(0)
}

#[inline(never)]
fn hw_pwm_set_duty(pin: u16, duty: u16) -> bool {
    black_box(black_box(pin) < 30 && black_box(duty) <= 1000)
}

#[inline(never)]
fn hw_pwm_stop(pin: u16) -> bool {
    black_box(black_box(pin) < 30)
}

#[inline(never)]
fn hw_flash_program(program_id: u16) -> bool {
    black_box(black_box(program_id) != 0)
}

fn done(ok: bool) -> Result<(), HalError> {
    if ok {
        Ok(())
    } else {
        Err(HalError::BoardFault)
    }
}

pub struct BenchHal;

impl BoardHal for BenchHal {
    const PORT_FACTS: PortFacts = PortFacts {
        watchdog_latch: false,
        boot_autorun: false,
        image_watchdog_shares_program_timer: false,
    };

    fn now_ms(&self) -> u32 {
        hw_timer_now()
    }

    fn fault_stop(&mut self) -> bool {
        let mut all_released = true;
        for pin in 0..30 {
            all_released &= hw_gpio_release(pin);
        }
        all_released
    }
}

impl GpioHal for BenchHal {
    fn gpio_open(&mut self, pin: u16, mode: u16) -> Result<u32, HalError> {
        if hw_gpio_configure(pin, mode) {
            Ok(u32::from(pin))
        } else {
            Err(HalError::InvalidPin)
        }
    }

    fn gpio_write(&mut self, token: u32, high: bool) -> Result<(), HalError> {
        done(hw_gpio_set(token, high))
    }

    fn gpio_read(&mut self, token: u32) -> Result<bool, HalError> {
        Ok(hw_gpio_get(token) != 0)
    }

    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        done(hw_gpio_release(token))
    }
}

impl TimeHal for BenchHal {
    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        done(hw_timer_wait(duration_ms))
    }
}

impl PwmHal for BenchHal {
    fn pwm_write(&mut self, pin: u16, duty: u16) -> Result<(), HalError> {
        done(hw_pwm_set_duty(pin, duty))
    }

    fn pwm_release(&mut self, pin: u16) -> Result<(), HalError> {
        done(hw_pwm_stop(pin))
    }
}

impl StoredProgramsHal for BenchHal {
    fn store_program(&mut self, program_id: u16) -> Result<(), HalError> {
        done(hw_flash_program(program_id))
    }
}

/// The body of every image's `_start`: feed the dispatch a call id the
/// optimiser cannot know, for ever, releasing after each call. Written as a
/// macro so that each image names its own runtime type and nothing else
/// differs between them.
macro_rules! p8_image {
    ($runtime:ty) => {
        #[panic_handler]
        fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
            loop {}
        }

        #[no_mangle]
        pub extern "C" fn _start() -> ! {
            let mut runtime = <$runtime>::new(p8_hal::BenchHal);
            loop {
                let _ = runtime.push(core::hint::black_box(2), 0);
                let _ = runtime.push(core::hint::black_box(1), 0);
                let id = core::hint::black_box(0u16);
                let ip = core::hint::black_box(0usize);
                let called = runtime.call(id, ip);
                let released = runtime.release_all();
                core::hint::black_box((called.is_ok(), released.is_ok()));
            }
        }
    };
}
