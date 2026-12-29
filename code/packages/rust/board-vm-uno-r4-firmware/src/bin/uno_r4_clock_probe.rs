//! # What clock did the bootloader leave? (#24266, BVM26 board check 11)
//!
//! An image with no VM, for a board the boot clock check refuses, or before
//! trusting the check at all. It reads `SCKSCR`, `SCKDIVCR`, `OFS1`, `HOCOCR2`,
//! `HOCOUTCR` and `LOCOUTCR`,
//! changes none of them, and for ever:
//!
//! 1. sends them as two lines at 115200 8N1 on SCI9, the port the ESP32-S3
//!    bridge carries over the USB cable, and
//! 2. blinks the same digits on the LED
//!    ([`board_vm_uno_r4::clock_report`] says how to read them).
//!
//! The blinks need no correct clock. The lines do: the baud rate comes from
//! PCLKA, so a wrong selection can garble them. The delays are counted loops,
//! so their lengths scale with the CPU clock and only compare with each other.
//! Like the other probes it does not run the clock check.

#![cfg_attr(target_arch = "arm", no_std)]
#![cfg_attr(target_arch = "arm", no_main)]

#[cfg(target_arch = "arm")]
mod firmware {
    use board_vm_uart::BlockingUart;
    use board_vm_uno_r4::clock_report::{blink_report, report_lines, REPORT_BYTES};
    use board_vm_uno_r4::wifi_gpio::PfsRegisters;
    use board_vm_uno_r4_firmware::constructors::board_vm_run_constructors;
    use board_vm_uno_r4_firmware::uno_r4_wifi_boot_clock as boot_clock;
    use board_vm_uno_r4_firmware::uno_r4_wifi_gpio::UnoR4WifiPfs;
    use board_vm_uno_r4_firmware::uno_r4_wifi_led::UnoR4WifiLed;
    use board_vm_uno_r4_uart::UnoR4WifiSerialUart;
    use panic_halt as _;

    /// Roughly a millisecond at 48 MHz, without any timer.
    fn delay(ms: u32) {
        for _ in 0..ms.saturating_mul(12_000) {
            // SAFETY: does nothing.
            unsafe { core::arch::asm!("nop") };
        }
    }

    #[cortex_m_rt::entry]
    fn main() -> ! {
        // SAFETY: first thing in main, once (#24278).
        unsafe { board_vm_run_constructors() };
        let mut led = UnoR4WifiLed::configure_output();
        let mut uart = UnoR4WifiSerialUart::new(
            |port, bit, value| UnoR4WifiPfs.write_pfs(port, bit, value),
            || {},
        )
        .ok();
        let registers = boot_clock::registers();
        let mut line = [0; REPORT_BYTES];
        let length = report_lines(registers, &mut line);

        loop {
            // Every write is bounded, so a port that will not send does not
            // stop the blinks.
            if let Some(uart) = uart.as_mut() {
                let _ = uart.write_all(&line[..length]);
            }
            blink_report(registers, |lit, ms| {
                if lit {
                    led.set_high();
                } else {
                    led.set_low();
                }
                delay(ms);
            });
        }
    }
}

#[cfg(not(target_arch = "arm"))]
fn main() {}
