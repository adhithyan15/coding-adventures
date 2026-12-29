#![cfg_attr(target_arch = "arm", no_std)]
#![cfg_attr(target_arch = "arm", no_main)]

#[cfg(target_arch = "arm")]
mod firmware {
    use board_vm_uno_r4_firmware::constructors::board_vm_run_constructors;
    use board_vm_uno_r4_firmware::uno_r4_wifi_clock as clock;
    use board_vm_uno_r4_firmware::uno_r4_wifi_led::UnoR4WifiLed;
    use panic_halt as _;

    #[cortex_m_rt::entry]
    fn main() -> ! {
        // SAFETY: first thing in main, once (#24278).
        unsafe { board_vm_run_constructors() };
        let mut led = UnoR4WifiLed::configure_output();

        // A blink probe with no host: an unknown sleep length has nobody to
        // be told to, so it is dropped.
        loop {
            led.set_high();
            let _ = clock::sleep_ms(500);
            led.set_low();
            let _ = clock::sleep_ms(500);
        }
    }
}

#[cfg(not(target_arch = "arm"))]
fn main() {}
