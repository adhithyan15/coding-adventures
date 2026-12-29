//! A register-level LSM6DSOX (accelerometer, gyroscope, die temperature).
//!
//! Addresses, defaults, sensitivities and data rates follow the ST data sheet
//! DS12814 revision 4: Tables 2 and 4 (sensitivities), 21 (register map),
//! 49–57 (control registers) and 85 (status).
//!
//! ## Block data update
//!
//! Each axis is a 16-bit number read as two bytes. If a new sample lands
//! between them, the driver glues the low half of one number to the high half
//! of another. With `BDU` set, reading the low byte *holds* that word until
//! its high byte has been read. With `BDU` clear this fake updates between
//! bytes, exactly when the data rate says so.
//!
//! ```text
//!   bytes:    L(x)        H(x)
//!   samples:  --- n ---|--- n+1 ---
//!   BDU=0     low(n)   + high(n+1)   torn
//!   BDU=1     low(n)   + high(n)     whole
//! ```
//!
//! Not modelled: FIFO, filters, interrupts (registers 0x1A–0x1D read 0), the
//! machine-learning core and the low-power modes.

use crate::fault::{Extreme, FaultKind};
use crate::signal::Signal;
use crate::target::{Effects, I2cTarget, Override};

const CHIP_ID: u8 = 0x6C;

/// What the part is doing in the physical world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Motion {
    /// Thousandths of g, x y z. Flat on a table is `z = 1000`.
    pub accel_mg: [Signal; 3],
    /// Thousandths of a degree per second, x y z.
    pub gyro_mdps: [Signal; 3],
    /// Hundredths of a degree Celsius.
    pub temperature_centi_c: Signal,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            accel_mg: [
                Signal::constant(0),
                Signal::constant(0),
                Signal::constant(1000),
            ],
            gyro_mdps: [Signal::constant(0); 3],
            temperature_centi_c: Signal::constant(2500),
        }
    }
}

/// Sample periods in microseconds by the `ODR` field (Tables 51 and 55, with
/// the default high-performance mode). 0 is power-down or "not allowed".
const PERIOD_US: [u64; 16] = [
    0, 80_000, 38_462, 19_231, 9_615, 4_808, 2_404, 1_200, 602, 300, 150, 80_000, 0, 0, 0, 0,
];
/// Gyroscope turn-on time (Table 3, typical).
const GYRO_TURN_ON_US: u64 = 35_000;
/// Die temperature data rate is 52 Hz (Table 4).
const TEMPERATURE_PERIOD_US: u64 = 19_231;
/// Time the self-clearing reset and boot bits stay set. A modelling choice.
const RESET_US: u64 = 50;

/// Word numbers, in register order from `OUT_TEMP_L` (0x20).
const TEMP: usize = 0;
const GYRO: usize = 1;
const ACCEL: usize = 4;

/// What the output registers are stuck at while a part never gets ready.
#[derive(Debug, Clone, Copy)]
struct Frozen {
    at_us: u64,
    words: [i16; 7],
}

/// Division rounding half away from zero.
fn round_div(value: i64, by: i64) -> i64 {
    (value + value.signum() * (by / 2)) / by
}

/// The fake part.
#[derive(Debug, Clone)]
pub struct Lsm6dsox {
    motion: Motion,
    seed: u64,
    pointer: u8,
    addressed: bool,
    ctrl1: u8,
    ctrl2: u8,
    ctrl3: u8,
    /// Every other writable register simply stores its value.
    other: [u8; 0x1A],
    accel_since: u64,
    gyro_since: u64,
    resetting_until: u64,
    /// The high byte held by block data update, per output word.
    held: [Option<u8>; 7],
    /// The newest sample number already read: temperature, gyro, accel.
    seen: [u64; 3],
    /// Set for as long as the part is stuck.
    frozen: Option<Frozen>,
    fault: Override,
    effects: Effects,
}

impl Lsm6dsox {
    /// A powered part, in power-down, in `motion`.
    pub fn new(motion: Motion) -> Self {
        let mut other = [0; 0x1A];
        // PIN_CTRL and CTRL9_XL do not reset to zero (Table 21).
        other[0x02] = 0x3F;
        other[0x18] = 0xE0;
        Self {
            motion,
            seed: 0,
            pointer: 0,
            addressed: false,
            ctrl1: 0,
            ctrl2: 0,
            ctrl3: 0x04, // IF_INC
            other,
            accel_since: 0,
            gyro_since: 0,
            resetting_until: 0,
            held: [None; 7],
            seen: [0; 3],
            frozen: None,
            fault: Override::default(),
            effects: Effects::default(),
        }
    }

    /// Choose the seed of the noise.
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self
    }

    /// Micro-g per count by `FS_XL` (Table 2).
    fn accel_ug_per_count(&self) -> i64 {
        [61, 488, 122, 244][usize::from((self.ctrl1 >> 2) & 3)]
    }

    /// Micro-dps per count by `FS_G` and `FS_125` (Table 2).
    fn gyro_udps_per_count(&self) -> i64 {
        if self.ctrl2 & 2 != 0 {
            4_375
        } else {
            [8_750, 17_500, 35_000, 70_000][usize::from((self.ctrl2 >> 2) & 3)]
        }
    }

    fn accel_period(&self) -> u64 {
        PERIOD_US[usize::from(self.ctrl1 >> 4)]
    }

    fn gyro_period(&self) -> u64 {
        // Code 11 is "not available" for the gyroscope.
        if self.ctrl2 >> 4 == 11 {
            0
        } else {
            PERIOD_US[usize::from(self.ctrl2 >> 4)]
        }
    }

    /// The group of an output word: temperature 0, gyroscope 1, accel 2.
    fn group(word: usize) -> usize {
        match word {
            TEMP => 0,
            GYRO..=3 => 1,
            _ => 2,
        }
    }

    /// The number of the latest sample of a group (0 = none yet) and the time
    /// it was taken.
    fn latest(&self, group: usize, now: u64) -> (u64, u64) {
        let (since, period) = match group {
            1 => (
                self.gyro_since.saturating_add(GYRO_TURN_ON_US),
                self.gyro_period(),
            ),
            2 => (self.accel_since, self.accel_period()),
            // Temperature runs whenever either sensor does.
            _ => match (self.accel_period(), self.gyro_period()) {
                (0, 0) => (0, 0),
                (0, _) => (self.gyro_since, TEMPERATURE_PERIOD_US),
                _ => (self.accel_since, TEMPERATURE_PERIOD_US),
            },
        };
        if period == 0 || now < since {
            return (0, since);
        }
        let n = (now - since) / period;
        (n, since + n * period)
    }

    /// What output word `word` reads at time `now`, faults included.
    fn word(&self, word: usize, now: u64) -> i16 {
        let sampled = self.latest(Self::group(word), now).0 > 0;
        match self.fault.data {
            Some(Extreme::Low) if sampled => i16::MIN,
            Some(Extreme::High) if sampled => i16::MAX,
            // This part has no "no measurement" code, so it does not
            // support that fault.
            _ if self.fault.never_ready => self.frozen.map_or(0, |frozen| frozen.words[word]),
            _ => self.sample(word, now),
        }
    }

    /// The converter's latest result for output word `word` (0 before the
    /// first one).
    fn sample(&self, word: usize, now: u64) -> i16 {
        let group = Self::group(word);
        let (n, at) = self.latest(group, now);
        if n == 0 {
            return 0;
        }
        let stream = word as u64;
        let value = |signal: Signal| i64::from(signal.at(at, self.seed, stream, n));
        let raw = match group {
            0 => (value(self.motion.temperature_centi_c) - 2500) * 256 / 100,
            1 => round_div(
                value(self.motion.gyro_mdps[word - GYRO]) * 1000,
                self.gyro_udps_per_count(),
            ),
            _ => round_div(
                value(self.motion.accel_mg[word - ACCEL]) * 1000,
                self.accel_ug_per_count(),
            ),
        };
        // The converter saturates; it does not wrap.
        raw.clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16
    }

    fn status(&mut self, now: u64) -> u8 {
        let fresh = |group: usize| self.latest(group, now).0 > self.seen[group];
        let ready = u8::from(fresh(2)) | (u8::from(fresh(1)) << 1) | (u8::from(fresh(0)) << 2);
        if self.fault.never_ready {
            // Only hiding data that was there changes anything.
            self.effects.never_ready |= ready != 0;
            return 0;
        }
        ready
    }

    fn output(&mut self, now: u64, reg: u8) -> u8 {
        let at = usize::from(reg - 0x20);
        let (word, high) = (at / 2, at & 1 == 1);
        let bytes = self.word(word, now).to_le_bytes();
        self.effects.data |= self.fault.data.is_some() && self.latest(Self::group(word), now).0 > 0;
        let group = Self::group(word);
        let (n, taken_at) = self.latest(group, now);
        // Stale data counts once a newer sample should have replaced it.
        self.effects.never_ready |= self.fault.never_ready
            && self.fault.data.is_none()
            && n > 0
            && self.frozen.is_some_and(|frozen| taken_at > frozen.at_us);
        if !high {
            if self.ctrl3 & 0x40 != 0 {
                self.held[word] = Some(bytes[1]);
            }
            return bytes[0];
        }
        // A stuck part delivers nothing, so nothing new has been collected.
        if !self.fault.never_ready {
            self.seen[group] = n;
        }
        self.held[word].take().unwrap_or(bytes[1])
    }

    fn register(&mut self, now: u64, reg: u8) -> u8 {
        match reg {
            0x0F => {
                self.effects.chip_id |= self.fault.chip_id.is_some();
                self.fault.chip_id.unwrap_or(CHIP_ID)
            }
            0x10 => self.ctrl1,
            0x11 => self.ctrl2,
            0x12 => self.ctrl3 | u8::from(now < self.resetting_until),
            0x1E => self.status(now),
            0x20..=0x2D => self.output(now, reg),
            _ => self.other.get(usize::from(reg)).copied().unwrap_or(0),
        }
    }

    fn write_register(&mut self, now: u64, reg: u8, value: u8) {
        match reg {
            0x10 => {
                if self.ctrl1 >> 4 != value >> 4 {
                    self.accel_since = now;
                    self.seen = [0; 3];
                }
                self.ctrl1 = value;
            }
            0x11 => {
                if self.ctrl2 >> 4 != value >> 4 {
                    self.gyro_since = now;
                    self.seen = [0; 3];
                }
                self.ctrl2 = value;
            }
            // SW_RESET and BOOT clear themselves.
            0x12 if value & 0x81 != 0 => {
                self.power_cycle(now);
                self.resetting_until = now.saturating_add(RESET_US);
            }
            0x12 => self.ctrl3 = value,
            // Read-only: WHO_AM_I, sources, status and outputs.
            0x0F | 0x1A..=0x1F => {}
            _ => {
                if let Some(slot) = self.other.get_mut(usize::from(reg)) {
                    *slot = value;
                }
            }
        }
    }

    fn step_pointer(&mut self) {
        if self.ctrl3 & 0x04 != 0 {
            self.pointer = self.pointer.wrapping_add(1);
        }
    }
}

impl I2cTarget for Lsm6dsox {
    fn start(&mut self, now_us: u64) {
        self.addressed = false;
        // The registers stop at what they held when the part got stuck.
        self.frozen = match (self.fault.never_ready, self.frozen) {
            (false, _) => None,
            (true, Some(frozen)) => Some(frozen),
            (true, None) => Some(Frozen {
                at_us: now_us,
                words: core::array::from_fn(|word| self.sample(word, now_us)),
            }),
        };
    }

    /// The first byte is the register; the rest are data, stepping through
    /// registers when `IF_INC` is set.
    fn write_byte(&mut self, now_us: u64, byte: u8) -> bool {
        if self.addressed {
            let reg = self.pointer;
            self.write_register(now_us, reg, byte);
            self.step_pointer();
        } else {
            self.pointer = byte;
            self.addressed = true;
        }
        true
    }

    fn read_byte(&mut self, now_us: u64) -> u8 {
        let value = self.register(now_us, self.pointer);
        self.step_pointer();
        value
    }

    fn power_cycle(&mut self, now_us: u64) {
        let (fault, effects) = (self.fault, self.effects);
        // A part that loses power while stuck is stuck at the reset values.
        let frozen = self.frozen.map(|_| Frozen {
            at_us: now_us,
            words: [0; 7],
        });
        *self = Self::new(self.motion).with_seed(self.seed);
        self.fault = fault;
        self.effects = effects;
        self.frozen = frozen;
        self.accel_since = now_us;
        self.gyro_since = now_us;
    }

    fn register_pointer(&self) -> Option<u8> {
        Some(self.pointer)
    }

    fn chip_id(&self) -> Option<u8> {
        Some(CHIP_ID)
    }

    fn supports(&self, fault: FaultKind) -> bool {
        matches!(
            fault,
            FaultKind::WrongChipId(_)
                | FaultKind::OutOfRange(Extreme::Low | Extreme::High)
                | FaultKind::NeverReady
                | FaultKind::PowerCycle
        )
    }

    fn inject(&mut self, fault: Override) {
        self.fault = fault;
    }

    fn take_effects(&mut self) -> Effects {
        core::mem::take(&mut self.effects)
    }
}
