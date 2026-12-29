//! A constructor the linker must keep, place in flash, and `main` must run
//! (#24278). The package `BUILD` checks the linked image; on a board the LED
//! blinks slowly if the constructor ran and fast if it did not.

#![cfg_attr(target_arch = "arm", no_std)]
#![cfg_attr(target_arch = "arm", no_main)]

#[cfg(target_arch = "arm")]
mod firmware {
    use core::sync::atomic::{AtomicBool, Ordering};

    use board_vm_uno_r4_firmware::constructors::{board_vm_run_constructors, Constructor};
    use board_vm_uno_r4_firmware::uno_r4_wifi_clock as clock;
    use board_vm_uno_r4_firmware::uno_r4_wifi_led::UnoR4WifiLed;
    use panic_halt as _;

    static CONSTRUCTED: AtomicBool = AtomicBool::new(false);

    unsafe extern "C" fn mark() {
        CONSTRUCTED.store(true, Ordering::Relaxed);
    }

    #[used]
    #[link_section = ".init_array"]
    static MARK: Constructor = mark;

    #[cortex_m_rt::entry]
    fn main() -> ! {
        // SAFETY: first thing in main, once.
        unsafe { board_vm_run_constructors() };
        let mut led = UnoR4WifiLed::configure_output();
        let half_period_ms = if CONSTRUCTED.load(Ordering::Relaxed) {
            500
        } else {
            100
        };
        loop {
            led.set_high();
            let _ = clock::sleep_ms(half_period_ms);
            led.set_low();
            let _ = clock::sleep_ms(half_period_ms);
        }
    }
}

#[cfg(not(target_arch = "arm"))]
fn main() {}
