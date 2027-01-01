//! BMP388 forced-mode subset used by the sensor_loop fixture.
//! The injected time and raw counts are deterministic. This model does not
//! simulate oversampling filters, FIFO, interrupts or continuous sampling.
//! See Bosch BST-BMP388-DS001-07 sections 3.3, 4 and 5.2.
use crate::{Effects, FaultKind, I2cTarget, Override};

/// Synthetic little-endian T1..T3 and P1..P11. These are fixture data,
/// never a substitute for a physical part's own factory calibration.
pub const BMP388_TRIM: [u8; 21] = [
    0x78, 0x69, 0x44, 0x48, 0xfd, 0x6c, 0xee, 0xf8, 0x2a, 3, 0xf8, 0, 0x7d, 0xfc, 0x53, 0xfc, 0xfb,
    0xb0, 0x1d, 4, 0xfe,
];

pub struct Bmp388 {
    trim: [u8; 21],
    sample: [u8; 6],
    data: [u8; 6],
    address: u8,
    pending: Option<u8>,
    control: u8,
    ready: u8,
    due: Option<u64>,
    fault: Override,
    effects: Effects,
}

impl Default for Bmp388 {
    fn default() -> Self {
        Self::new(BMP388_TRIM, 8_200_000, 8_350_000)
    }
}

impl Bmp388 {
    /// Counts are unsigned 24-bit ADC words, pressure first.
    pub fn new(trim: [u8; 21], pressure: u32, temperature: u32) -> Self {
        assert!(pressure < 1 << 24 && temperature < 1 << 24);
        let mut sample = [0; 6];
        sample[..3].copy_from_slice(&pressure.to_le_bytes()[..3]);
        sample[3..].copy_from_slice(&temperature.to_le_bytes()[..3]);
        Self {
            trim,
            sample,
            data: [0; 6],
            address: 0,
            pending: None,
            control: 0,
            ready: 0,
            due: None,
            fault: Override::default(),
            effects: Effects::default(),
        }
    }
    fn advance(&mut self, now: u64) {
        if self.due.is_some_and(|deadline| now >= deadline) {
            self.data = self.sample;
            self.ready = 0x60;
            self.control = 3;
            self.due = None;
        }
    }
}

impl I2cTarget for Bmp388 {
    fn start(&mut self, now: u64) {
        self.pending = None;
        self.advance(now);
    }
    fn write_byte(&mut self, now: u64, b: u8) -> bool {
        let Some(reg) = self.pending.take() else {
            self.address = b;
            self.pending = Some(b);
            return true;
        };
        match (reg, b) {
            (0x7e, 0xb6) => self.power_cycle(now),
            (0x1b, 0 | 3) => {
                self.control = b;
                self.due = None;
                self.ready = 0;
            }
            (0x1c, 0) => {}
            (0x1b, 0x13) => {
                self.control = b;
                self.ready = 0;
                // Fixed virtual conversion period for pressure + temperature at 1x.
                self.due = Some(now.saturating_add(5000));
            }
            _ => return false,
        }
        true
    }
    fn read_byte(&mut self, _now: u64) -> u8 {
        let reg = self.address;
        self.address = self.address.wrapping_add(1);
        match reg {
            0 => {
                self.effects.chip_id |= self.fault.chip_id.is_some();
                self.fault.chip_id.unwrap_or(0x50)
            }
            3 => {
                if self.fault.never_ready && self.ready != 0 {
                    self.effects.never_ready = true;
                    0x10
                } else {
                    0x10 | self.ready
                }
            }
            4..=9 => {
                self.ready &= if reg < 7 { !0x20 } else { !0x40 };
                self.data[(reg - 4) as usize]
            }
            0x1b => self.control,
            0x31..=0x45 => {
                self.effects.calibration_fill |= self.fault.calibration_fill.is_some();
                self.fault
                    .calibration_fill
                    .unwrap_or(self.trim[(reg - 0x31) as usize])
            }
            _ => 0,
        }
    }
    fn power_cycle(&mut self, _now: u64) {
        *self = Self {
            sample: self.sample,
            ..Self::new(self.trim, 0, 0)
        };
    }
    fn register_pointer(&self) -> Option<u8> {
        Some(self.address)
    }
    fn supports(&self, fault: FaultKind) -> bool {
        matches!(
            fault,
            FaultKind::WrongChipId(_)
                | FaultKind::PowerCycle
                | FaultKind::NeverReady
                | FaultKind::BlankCalibration(_)
        )
    }
    fn chip_id(&self) -> Option<u8> {
        Some(0x50)
    }
    fn inject(&mut self, fault: Override) {
        self.fault = fault;
    }
    fn take_effects(&mut self) -> Effects {
        core::mem::take(&mut self.effects)
    }
}
