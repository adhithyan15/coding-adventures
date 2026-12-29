//! The firmware's one clock: the RA4M1's DWT cycle counter, read into
//! [`board_vm_uno_r4::cycle_clock`], which does the arithmetic and is tested
//! on the host. Sleeps, `now_ms` and, in the linked USB image, the C++ core's
//! `micros()` and `millis()` all come from here.
//!
//! `now_ms` is exact while something reads the clock at least every 89 s. A
//! sleep does, so does the serial-USB server's idle loop, and the plain UART
//! server, which blocks in its receive, reads it from that wait
//! ([`idle_read`]).

use core::cell::UnsafeCell;
use core::ptr::{read_volatile, write_volatile};

use board_vm_uno_r4::cycle_clock::{self, CycleClock, Reading, SleepLength};

use crate::uno_r4_wifi_irq;

const DEMCR: *mut u32 = 0xE000_EDFC as *mut u32;
const DEMCR_TRCENA: u32 = 1 << 24;
const DWT_CTRL: *mut u32 = 0xE000_1000 as *mut u32;
const DWT_CTRL_CYCCNTENA: u32 = 1 << 0;
const DWT_CYCCNT: *const u32 = 0xE000_1004 as *const u32;

/// The running total, touched only with interrupts masked.
struct Total(UnsafeCell<CycleClock>);

// SAFETY: one core, and `read` is the only access, inside `irq::free`.
unsafe impl Sync for Total {}

static CLOCK: Total = Total(UnsafeCell::new(CycleClock::new()));

/// Start the counter if it is stopped, and take its value into the total.
/// Interrupts are masked: the total is read, added to and written back.
pub fn read() -> Reading {
    uno_r4_wifi_irq::free(|| {
        let count = cycle_count();
        // SAFETY: interrupts are masked, so this is the only reference.
        unsafe { (*CLOCK.0.get()).advance(count) }
    })
}

/// The counter itself, started if it is stopped. It does not touch the
/// running total, so the boot clock check can use it before the clock's zero.
pub fn cycle_count() -> u32 {
    unsafe {
        if read_volatile(DWT_CTRL) & DWT_CTRL_CYCCNTENA == 0 {
            write_volatile(DEMCR, read_volatile(DEMCR) | DEMCR_TRCENA);
            write_volatile(DWT_CTRL, read_volatile(DWT_CTRL) | DWT_CTRL_CYCCNTENA);
        }
        read_volatile(DWT_CYCCNT)
    }
}

/// Keep the running total whole while something else waits: a read with
/// nowhere to report. A dead counter still latches as lost, so the next
/// program sleep or `time.now_ms` faults.
pub fn idle_read() {
    let _ = read();
}

/// Wait `ms` milliseconds where there is nobody to tell (blinks, probes).
/// [`SleepLength::Unknown`] on a core whose counter does not run: the wait
/// ends, but its length means nothing. A program's sleep is
/// [`cycle_clock::hal_sleep`] over [`read`], which faults instead.
pub fn sleep_ms(ms: u32) -> SleepLength {
    cycle_clock::sleep_ms(read, ms)
}

/// `Wire` times a transaction out against this. (`unsigned long` is 32 bits.)
#[cfg(board_vm_uno_r4_arduino_usb_link)]
#[no_mangle]
pub extern "C" fn micros() -> u32 {
    read().micros()
}

/// `SPI` times its SCI-mode transfers out against this.
#[cfg(board_vm_uno_r4_arduino_usb_link)]
#[no_mangle]
pub extern "C" fn millis() -> u32 {
    read().millis()
}
