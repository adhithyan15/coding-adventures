//! The registers behind [`board_vm_uno_r4::boot_clock`], which decides, and
//! [`board_vm_uno_r4::boot_timer`], which borrows the timer; both are tested
//! on the host (#24266). The clock selection is only read. The reference is
//! AGT0 counting LOCO: LOCO is started if the bootloader left it stopped, and
//! stays running. `boot_timer` cites the manual for how AGT0 is driven, and
//! says what is given back: **AGT0 is never restarted**, so a timer the
//! bootloader left running stays stopped.

use core::ptr::{read_volatile, write_volatile};

use board_vm_uno_r4::boot_clock::{self, BootClockFault, BootClockProbe, ClockRegisters};
use board_vm_uno_r4::boot_timer::{self, AgtRegisters};

use crate::uno_r4_wifi_clock as clock;
use crate::uno_r4_wifi_led::UnoR4WifiLed;

// RA4M1 registers (offsets as in the core's R7FA4M1AB.h).
const SCKDIVCR: *const u32 = 0x4001_E020 as *const u32;
const SCKSCR: *const u8 = 0x4001_E026 as *const u8;
/// Option-function select register 1, in flash.
const OFS1: *const u32 = 0x0000_0404 as *const u32;
const MSTPCRD: *mut u32 = 0x4004_7008 as *mut u32;
const AGT0_COUNTER: *mut u16 = 0x4008_4000 as *mut u16;
const AGT0_CR: *mut u8 = 0x4008_4008 as *mut u8;
const AGT0_MR1: *mut u8 = 0x4008_4009 as *mut u8;
const AGT0_MR2: *mut u8 = 0x4008_400A as *mut u8;
const AGT0_IOC: *mut u8 = 0x4008_400C as *mut u8;
const AGT0_ISR: *mut u8 = 0x4008_400D as *mut u8;
const AGT0_CMSR: *mut u8 = 0x4008_400E as *mut u8;
const AGT0_CMA: *mut u16 = 0x4008_4002 as *mut u16;
const AGT0_CMB: *mut u16 = 0x4008_4004 as *mut u16;
/// Loop turns that outlast a count-source cycle: each takes at least one CPU
/// cycle, so 4000 is over 60 us even at 64 MHz, and LOCO's longest cycle is
/// 36 us. No clock or counter is assumed, since they are what is in doubt.
const SOURCE_CYCLE_TURNS: u32 = 4_000;

/// HOCO control register 2: the HOCO frequency in force.
const HOCOCR2: *const u8 = 0x4001_E000 as *const u8;
/// HOCO user trimming control.
const HOCOUTCR: *const u8 = 0x4001_E062 as *const u8;
/// LOCO user trimming control.
const LOCOUTCR: *const u8 = 0x4001_E492 as *const u8;
const PRCR: *mut u16 = 0x4001_E3FE as *mut u16;
const LOCOCR: *mut u8 = 0x4001_E490 as *mut u8;
/// The key a `PRCR` write needs, and the bit that opens the clock registers.
const PRCR_KEY: u16 = 0xA500;
const PRCR_PRC0: u16 = 1 << 0;
const LOCOCR_LCSTP: u8 = 1 << 0;

/// The clock selection as it is now. Reads only.
pub fn registers() -> ClockRegisters {
    unsafe {
        ClockRegisters {
            sckscr: read_volatile(SCKSCR),
            sckdivcr: read_volatile(SCKDIVCR),
            ofs1: read_volatile(OFS1),
            hococr2: read_volatile(HOCOCR2),
            hocoutcr: read_volatile(HOCOUTCR),
            locoutcr: read_volatile(LOCOUTCR),
        }
    }
}

struct Agt0;

impl AgtRegisters for Agt0 {
    fn module_stop(&mut self) -> u32 {
        unsafe { read_volatile(MSTPCRD) }
    }
    fn set_module_stop(&mut self, value: u32) {
        unsafe { write_volatile(MSTPCRD, value) }
    }
    fn control(&mut self) -> u8 {
        unsafe { read_volatile(AGT0_CR) }
    }
    fn set_control(&mut self, value: u8) {
        unsafe { write_volatile(AGT0_CR, value) }
    }
    fn mode1(&mut self) -> u8 {
        unsafe { read_volatile(AGT0_MR1) }
    }
    fn set_mode1(&mut self, value: u8) {
        unsafe { write_volatile(AGT0_MR1, value) }
    }
    fn mode2(&mut self) -> u8 {
        unsafe { read_volatile(AGT0_MR2) }
    }
    fn set_mode2(&mut self, value: u8) {
        unsafe { write_volatile(AGT0_MR2, value) }
    }
    fn io_control(&mut self) -> u8 {
        unsafe { read_volatile(AGT0_IOC) }
    }
    fn set_io_control(&mut self, value: u8) {
        unsafe { write_volatile(AGT0_IOC, value) }
    }
    fn event_select(&mut self) -> u8 {
        unsafe { read_volatile(AGT0_ISR) }
    }
    fn set_event_select(&mut self, value: u8) {
        unsafe { write_volatile(AGT0_ISR, value) }
    }
    fn compare_select(&mut self) -> u8 {
        unsafe { read_volatile(AGT0_CMSR) }
    }
    fn set_compare_select(&mut self, value: u8) {
        unsafe { write_volatile(AGT0_CMSR, value) }
    }
    fn compare_a(&mut self) -> u16 {
        unsafe { read_volatile(AGT0_CMA) }
    }
    fn set_compare_a(&mut self, value: u16) {
        unsafe { write_volatile(AGT0_CMA, value) }
    }
    fn compare_b(&mut self) -> u16 {
        unsafe { read_volatile(AGT0_CMB) }
    }
    fn set_compare_b(&mut self, value: u16) {
        unsafe { write_volatile(AGT0_CMB, value) }
    }
    fn counter(&mut self) -> u16 {
        unsafe { read_volatile(AGT0_COUNTER) }
    }
    fn set_counter(&mut self, value: u16) {
        unsafe { write_volatile(AGT0_COUNTER, value) }
    }
    fn wait_source_cycle(&mut self) {
        for _ in 0..SOURCE_CYCLE_TURNS {
            // SAFETY: does nothing.
            unsafe { core::arch::asm!("nop") };
        }
    }
}

#[derive(Default)]
struct Registers {
    /// Set once AGT0 has been taken.
    taken: Option<boot_timer::Taken>,
}

impl BootClockProbe for Registers {
    fn registers(&mut self) -> ClockRegisters {
        registers()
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

    fn start_timer(&mut self) -> bool {
        self.taken = boot_timer::take(&mut Agt0);
        self.taken.is_some()
    }

    fn cpu_cycles(&mut self) -> u32 {
        clock::cycle_count()
    }

    /// AGT counts down from 0xFFFF; turn that into ticks counted.
    fn reference_ticks(&mut self) -> u16 {
        0xFFFF - boot_timer::read_counter(&mut Agt0)
    }
}

/// Run the check. Call it first thing: before the clock is read and before
/// any peripheral is configured. `Ok` carries the measured CPU frequency.
pub fn check() -> Result<u32, BootClockFault> {
    let mut registers = Registers::default();
    let result = boot_clock::check(&mut registers);
    if let Some(taken) = registers.taken {
        boot_timer::give_back(&mut Agt0, taken);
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
