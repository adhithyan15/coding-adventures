//! # Telling the vendor code how fast the CPU is
//!
//! The Arduino core and the FSP library under it keep the CPU clock in one
//! variable, `SystemCoreClock`, and work every other clock out from it and the
//! divider register:
//!
//! ```text
//!   peripheral clock = (SystemCoreClock << ICLK divider) >> its divider
//! ```
//!
//! The vendor's `SystemInit` fills it. These images do not link `SystemInit`
//! (they start at cortex-m-rt's reset handler), so it sat in `.bss` as 0, and
//! with it every derived clock: the ADC's stabilisation delay returned at
//! once, and PWM periods and SPI bit rates were computed from 0 (#24262).
//!
//! The value is the clock configuration's, the same one the cycle counter
//! arithmetic uses: the high-speed on-chip oscillator at 48 MHz, undivided.
//! It is assumed, not set or measured here; the C++ bridge refuses to compile
//! if the core's `bsp_clock_cfg.h` says otherwise, and BVM26's hardware check
//! measures the board. `SystemCoreClockUpdate` cannot be used instead: it
//! looks the value up in a table that only `SystemInit` fills.

use board_vm_uno_r4::UNO_R4_WIFI;

/// Write the configured core clock, in hertz, where the vendor code reads it.
pub fn set_core_clock(system_core_clock: &mut u32) {
    *system_core_clock = UNO_R4_WIFI.clock_hz;
}

/// [`set_core_clock`] on the FSP's own variable. It must run before the first
/// call into the Arduino core or the FSP: the first statement of `main`.
#[cfg(all(target_arch = "arm", board_vm_uno_r4_arduino_usb_link))]
pub fn set_vendor_core_clock() {
    extern "C" {
        static mut SystemCoreClock: u32;
    }
    // SAFETY: one core, nothing else running yet, and no other reference.
    unsafe { set_core_clock(&mut *core::ptr::addr_of_mut!(SystemCoreClock)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From the zero `.bss` leaves, to 48 MHz.
    #[test]
    fn a_zeroed_core_clock_is_set_to_the_configured_one() {
        let mut system_core_clock = 0;
        set_core_clock(&mut system_core_clock);
        assert_eq!(system_core_clock, 48_000_000);
    }

    /// The linked image's `main` is target-only code, so this reads its
    /// source: the clock is set before anything else runs.
    #[test]
    fn the_linked_server_sets_it_first() {
        let source = include_str!("bin/uno_r4_wifi_serialusb_server.rs");
        let (_, body) = source.split_once("fn main() -> ! {\n").unwrap();
        let first = body
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty() && !line.starts_with("//") && !line.starts_with("#["))
            .unwrap();
        assert_eq!(first, "set_vendor_core_clock();");
    }
}
