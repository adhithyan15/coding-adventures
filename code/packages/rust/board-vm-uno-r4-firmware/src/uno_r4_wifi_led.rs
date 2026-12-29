use core::ptr::{read_volatile, write_volatile};

use board_vm_uno_r4::wifi_gpio::{PfsRegisters, PFS_PDR};

use crate::uno_r4_wifi_gpio::UnoR4WifiPfs;

pub const UNO_R4_WIFI_LED_PIN: u8 = 13;

const LED_MASK: u16 = 1 << 2;

const PORT1_PCNTR1: *mut u32 = 0x4004_0020 as *mut u32;
const PORT1_PORR: *mut u16 = 0x4004_0028 as *mut u16;
const PORT1_POSR: *mut u16 = 0x4004_002A as *mut u16;

pub struct UnoR4WifiLed;

impl UnoR4WifiLed {
    pub fn configure_output() -> Self {
        // Uno R4 WiFi bootloader leaves D13/P102 in a PWM peripheral state.
        // Reset PFS to GPIO output with a low initial value.
        UnoR4WifiPfs.write_pfs(1, 2, PFS_PDR);

        unsafe {
            let mut pcntr1 = read_volatile(PORT1_PCNTR1);
            pcntr1 |= LED_MASK as u32;
            pcntr1 &= !((LED_MASK as u32) << 16);
            write_volatile(PORT1_PCNTR1, pcntr1);
        }
        Self
    }

    pub fn set_high(&mut self) {
        unsafe {
            write_volatile(PORT1_PORR, LED_MASK);
        }
    }

    pub fn set_low(&mut self) {
        unsafe {
            write_volatile(PORT1_POSR, LED_MASK);
        }
    }
}
