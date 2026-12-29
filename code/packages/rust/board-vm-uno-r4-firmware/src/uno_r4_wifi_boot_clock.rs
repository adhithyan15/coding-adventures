//! The registers behind [`board_vm_uno_r4::boot_clock`], which decides and is
//! tested on the host (#24266). Nothing here touches the clock tree: the
//! selection is only read, and the reference is AGT0 counting LOCO, which is
//! started for the window and put back.
//!
//! A LOCO that the bootloader left stopped is reported as
//! [`BootClockFault::ReferenceStopped`], not started: starting it means
//! unlocking the clock registers.

use core::ptr::{read_volatile, write_volatile};

use board_vm_uno_r4::boot_clock::{self, BootClockFault, BootClockProbe, ClockRegisters};

use crate::uno_r4_wifi_clock as clock;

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

struct Registers;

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
    let module_stop = unsafe { read_volatile(MSTPCRD) };
    unsafe {
        write_volatile(MSTPCRD, module_stop & !MSTPD_AGT0);
        write_volatile(AGT0_CR, 0);
        write_volatile(AGT0_MR1, AGTMR1_TIMER_LOCO);
        write_volatile(AGT0_MR2, 0);
        write_volatile(AGT0_COUNTER, 0xFFFF);
        write_volatile(AGT0_CR, AGTCR_TSTART);
    }
    let result = boot_clock::check(&mut Registers);
    unsafe {
        write_volatile(AGT0_CR, AGTCR_TSTOP);
        // The stop takes a few reference ticks to take effect. Bounded: with
        // the reference stopped it never does.
        for _ in 0..boot_clock::POLL_LIMIT {
            if read_volatile(AGT0_CR) & AGTCR_TCSTF == 0 {
                break;
            }
        }
        write_volatile(MSTPCRD, module_stop);
    }
    result
}
