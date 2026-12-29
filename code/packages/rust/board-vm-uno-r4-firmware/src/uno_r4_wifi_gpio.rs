//! The RA4M1's pin function select registers, as
//! [`board_vm_uno_r4::wifi_gpio`] wants them. Everything that decides
//! anything is there, where the host tests it; this file is only the
//! addresses (RA4M1 hardware manual, `PmnPFS` and `PWPR`).

use core::ptr::{read_volatile, write_volatile};

use board_vm_uno_r4::wifi_gpio::PfsRegisters;

use crate::uno_r4_wifi_irq;

const PFS_BASE: usize = 0x4004_0800;
const PMISC_PWPR: *mut u8 = 0x4004_0D03 as *mut u8;
const PWPR_B0WI: u8 = 1 << 7;
const PWPR_PFSWE: u8 = 1 << 6;

pub struct UnoR4WifiPfs;

fn pfs(port: u8, bit: u8) -> *mut u32 {
    (PFS_BASE + usize::from(port) * 0x40 + usize::from(bit) * 4) as *mut u32
}

impl PfsRegisters for UnoR4WifiPfs {
    fn read_pfs(&mut self, port: u8, bit: u8) -> u32 {
        unsafe { read_volatile(pfs(port, bit)) }
    }

    fn write_pfs(&mut self, port: u8, bit: u8, value: u32) {
        // PFSWE can be set only while B0WI is clear; both are restored
        // after the one write. Interrupts are masked so that no handler
        // finds the registers unlocked, or locks them in between.
        uno_r4_wifi_irq::free(|| unsafe {
            write_volatile(PMISC_PWPR, 0);
            write_volatile(PMISC_PWPR, PWPR_PFSWE);
            write_volatile(pfs(port, bit), value);
            write_volatile(PMISC_PWPR, 0);
            write_volatile(PMISC_PWPR, PWPR_B0WI);
        });
    }
}
