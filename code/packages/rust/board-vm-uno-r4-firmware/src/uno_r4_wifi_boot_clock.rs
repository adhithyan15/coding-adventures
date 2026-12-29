//! The registers behind [`board_vm_uno_r4::boot_clock`], which decides and is
//! tested on the host (#24266). The clock selection is only read. The
//! reference is AGT0 counting LOCO: LOCO is started if the bootloader left it
//! stopped, and stays running. AGT0 is borrowed for the window: stopped if it
//! was running, then given back its mode registers, counter and running
//! state, and its module stop bit. Its reload value cannot be read, so it is
//! left at the counter value found.

use core::ptr::{read_volatile, write_volatile};

use board_vm_uno_r4::boot_clock::{self, BootClockFault, BootClockProbe, ClockRegisters};

use crate::uno_r4_wifi_clock as clock;
use crate::uno_r4_wifi_led::UnoR4WifiLed;

// RA4M1 registers (offsets as in the core's R7FA4M1AB.h).
const SCKDIVCR: *const u32 = 0x4001_E020 as *const u32;
const SCKSCR: *const u8 = 0x4001_E026 as *const u8;
/// Option-function select register 1, in flash.
const OFS1: *const u32 = 0x0000_0404 as *const u32;
const MSTPCRD: *mut u32 = 0x4004_7008 as *mut u32;
/// Module stop bit of AGT0.
const MSTPD_AGT0: u32 = 1 << 3;
const AGT0_COUNTER: *mut u16 = 0x4008_4000 as *mut u16;
const AGT0_CR: *mut u8 = 0x4008_4008 as *mut u8;
const AGT0_MR1: *mut u8 = 0x4008_4009 as *mut u8;
const AGT0_MR2: *mut u8 = 0x4008_400A as *mut u8;
const AGTCR_TSTART: u8 = 1 << 0;
const AGTCR_TCSTF: u8 = 1 << 1;
const AGTCR_TSTOP: u8 = 1 << 2;
/// Timer mode, count source LOCO.
const AGTMR1_TIMER_LOCO: u8 = 0b100 << 4;

const PRCR: *mut u16 = 0x4001_E3FE as *mut u16;
const LOCOCR: *mut u8 = 0x4001_E490 as *mut u8;
/// The key a `PRCR` write needs, and the bit that opens the clock registers.
const PRCR_KEY: u16 = 0xA500;
const PRCR_PRC0: u16 = 1 << 0;
const LOCOCR_LCSTP: u8 = 1 << 0;

/// AGT0 as it was found.
#[derive(Clone, Copy)]
struct Borrowed {
    module_stop: u32,
    running: bool,
    mode1: u8,
    mode2: u8,
    counter: u16,
}

#[derive(Default)]
struct Registers {
    /// Set once AGT0 has been taken.
    borrowed: Option<Borrowed>,
}

/// Force AGT0 to stop, and wait for its status to say so: the mode registers
/// may not be written before. Bounded, because with its count source stopped
/// it never does.
unsafe fn stop_timer() {
    unsafe {
        write_volatile(AGT0_CR, AGTCR_TSTOP);
        for _ in 0..boot_clock::POLL_LIMIT {
            if read_volatile(AGT0_CR) & AGTCR_TCSTF == 0 {
                break;
            }
        }
    }
}

impl BootClockProbe for Registers {
    fn registers(&mut self) -> ClockRegisters {
        unsafe {
            ClockRegisters {
                sckscr: read_volatile(SCKSCR),
                sckdivcr: read_volatile(SCKDIVCR),
                ofs1: read_volatile(OFS1),
            }
        }
    }

    fn oscillator_running(&mut self) -> bool {
        unsafe { read_volatile(LOCOCR) & LOCOCR_LCSTP == 0 }
    }

    /// Open the clock registers, clear the stop bit, close them as they were.
    /// Interrupts are not yet enabled this early.
    fn start_oscillator(&mut self) {
        unsafe {
            let protection = read_volatile(PRCR) & 0x00FF;
            write_volatile(PRCR, PRCR_KEY | protection | PRCR_PRC0);
            write_volatile(LOCOCR, 0);
            write_volatile(PRCR, PRCR_KEY | protection);
        }
    }

    fn start_timer(&mut self) {
        unsafe {
            let module_stop = read_volatile(MSTPCRD);
            write_volatile(MSTPCRD, module_stop & !MSTPD_AGT0);
            let running = read_volatile(AGT0_CR) & (AGTCR_TSTART | AGTCR_TCSTF) != 0;
            if running {
                stop_timer();
            }
            self.borrowed = Some(Borrowed {
                module_stop,
                running,
                mode1: read_volatile(AGT0_MR1),
                mode2: read_volatile(AGT0_MR2),
                counter: read_volatile(AGT0_COUNTER),
            });
            write_volatile(AGT0_MR1, AGTMR1_TIMER_LOCO);
            write_volatile(AGT0_MR2, 0);
            write_volatile(AGT0_COUNTER, 0xFFFF);
            write_volatile(AGT0_CR, AGTCR_TSTART);
        }
    }

    fn cpu_cycles(&mut self) -> u32 {
        clock::cycle_count()
    }

    /// AGT counts down from 0xFFFF; turn that into ticks counted.
    fn reference_ticks(&mut self) -> u16 {
        0xFFFF - unsafe { read_volatile(AGT0_COUNTER) }
    }
}

/// Run the check. Call it first thing: before the clock is read and before
/// any peripheral is configured. `Ok` carries the measured CPU frequency.
pub fn check() -> Result<u32, BootClockFault> {
    let mut registers = Registers::default();
    let result = boot_clock::check(&mut registers);
    if let Some(found) = registers.borrowed {
        unsafe {
            stop_timer();
            write_volatile(AGT0_MR1, found.mode1);
            write_volatile(AGT0_MR2, found.mode2);
            write_volatile(AGT0_COUNTER, found.counter);
            if found.running {
                write_volatile(AGT0_CR, AGTCR_TSTART);
            }
            write_volatile(MSTPCRD, found.module_stop);
        }
    }
    result
}

/// Set the LED as the fault blink has it now. A server that refuses runs calls
/// this wherever it idles; it has the shape of the UART's idle hook.
pub fn fault_led_step() {
    let mut led = UnoR4WifiLed;
    if boot_clock::fault_led_lit(clock::read().millis()) {
        led.set_high();
    } else {
        led.set_low();
    }
}

/// For an image with no host to tell: blink the fault for ever.
pub fn show_fault() -> ! {
    let _configured = UnoR4WifiLed::configure_output();
    loop {
        fault_led_step();
    }
}
