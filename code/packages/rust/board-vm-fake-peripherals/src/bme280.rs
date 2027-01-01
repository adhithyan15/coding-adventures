//! A register-level BME280 (temperature, pressure, humidity).
//!
//! Register addresses, reset states, the measurement-time formula, shadowing
//! and the I2C write protocol follow the Bosch BME280 data sheet,
//! BST-BME280-DS001-23 (revision 1.23): sections 3.3, 4.1, 4.2, 5 (Table 18),
//! 6.2 and 9.1.
//!
//! ## From degrees back to register values
//!
//! A real part measures the world and produces raw ADC counts; the *driver*
//! turns counts into degrees with the factory calibration. The fake has to run
//! that backwards: given "23.45 °C", which counts make the driver say 23.45?
//! The data sheet's 32-bit integer formulas are monotonic in the raw value, so
//! a binary search finds the answer.
//!
//! ```text
//!  scenario (°C, Pa, %RH) --invert--> adc_T, adc_P, adc_H --> data registers
//!                                                  driver: compensate --> °C
//! ```
//!
//! What a driver using the data sheet's integer formulas can expect back:
//! temperature within 0.01 °C, pressure within 4 Pa (at ×1 oversampling the
//! part delivers only 16 of the 20 bits) and humidity within 0.01 %RH. The
//! floating-point formulas differ from the integer ones by a little more: up
//! to about 7 Pa.
//!
//! ## Modelling choices the data sheet does not fix
//!
//! * The IIR filter is not modelled; a non-zero filter only widens the
//!   resolution to 20 bits.
//! * While `im_update` is set (2 ms after reset) calibration reads as zero.
//! * A forced measurement takes the data sheet's *maximum* time, not the
//!   typical one. A driver that sleeps the typical time and never checks
//!   `measuring` fails here, as it can on a real part.

use crate::fault::{Extreme, FaultKind};
use crate::signal::Signal;
use crate::target::{Effects, I2cTarget, Override};

const CHIP_ID: u8 = 0x60;

/// The physical world around the sensor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Environment {
    /// Hundredths of a degree Celsius.
    pub temperature_centi_c: Signal,
    /// Pascals.
    pub pressure_pa: Signal,
    /// Thousandths of a percent of relative humidity.
    pub humidity_milli_pct: Signal,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            temperature_centi_c: Signal::constant(2500),
            pressure_pa: Signal::constant(101_325),
            humidity_milli_pct: Signal::constant(45_000),
        }
    }
}

/// The factory trimming values, stored in the part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bme280Calibration {
    pub t1: u16,
    pub t2: i16,
    pub t3: i16,
    pub p1: u16,
    pub p2: i16,
    pub p3: i16,
    pub p4: i16,
    pub p5: i16,
    pub p6: i16,
    pub p7: i16,
    pub p8: i16,
    pub p9: i16,
    pub h1: u8,
    pub h2: i16,
    pub h3: u8,
    /// 12 bits, signed.
    pub h4: i16,
    /// 12 bits, signed.
    pub h5: i16,
    pub h6: i8,
}

impl Default for Bme280Calibration {
    /// Temperature and pressure values are the worked example of the BMP280
    /// data sheet (BST-BMP280-DS001-26, section 3.12), which shares these
    /// formulas. The BME280 data sheet gives **no** humidity example: the
    /// `h*` values here are a plausible choice made for this fake, not data
    /// from Bosch.
    fn default() -> Self {
        Self {
            t1: 27504,
            t2: 26435,
            t3: -1000,
            p1: 36477,
            p2: -10685,
            p3: 3024,
            p4: 2855,
            p5: 140,
            p6: -7,
            p7: 15500,
            p8: -14600,
            p9: 6000,
            h1: 75,
            h2: 362,
            h3: 0,
            h4: 312,
            h5: 50,
            h6: 30,
        }
    }
}

impl Bme280Calibration {
    /// The byte at register `reg` of the calibration block (Table 16).
    fn byte(&self, reg: u8) -> u8 {
        // Sixteen-bit words are little-endian from 0x88.
        let words = [
            self.t1,
            self.t2 as u16,
            self.t3 as u16,
            self.p1,
            self.p2 as u16,
            self.p3 as u16,
            self.p4 as u16,
            self.p5 as u16,
            self.p6 as u16,
            self.p7 as u16,
            self.p8 as u16,
            self.p9 as u16,
        ];
        let h2 = (self.h2 as u16).to_le_bytes();
        let (h4, h5) = (self.h4 as u16, self.h5 as u16);
        match reg {
            0x88..=0x9F => {
                let at = usize::from(reg - 0x88);
                words[at / 2].to_le_bytes()[at % 2]
            }
            0xA1 => self.h1,
            0xE1 => h2[0],
            0xE2 => h2[1],
            0xE3 => self.h3,
            // H4 and H5 are 12-bit values sharing the byte at 0xE5.
            0xE4 => (h4 >> 4) as u8,
            0xE5 => ((h4 & 0x0F) | ((h5 & 0x0F) << 4)) as u8,
            0xE6 => (h5 >> 4) as u8,
            0xE7 => self.h6 as u8,
            _ => 0,
        }
    }

    /// Temperature in 0.01 °C and `t_fine` (data sheet, 4.2.3).
    pub(crate) fn temperature(&self, adc_t: i32) -> (i32, i32) {
        let t1 = i32::from(self.t1);
        let var1 = ((adc_t >> 3).wrapping_sub(t1 << 1)).wrapping_mul(i32::from(self.t2)) >> 11;
        let d = (adc_t >> 4).wrapping_sub(t1);
        let var2 = (d.wrapping_mul(d) >> 12).wrapping_mul(i32::from(self.t3)) >> 14;
        let t_fine = var1.wrapping_add(var2);
        (t_fine.wrapping_mul(5).wrapping_add(128) >> 8, t_fine)
    }

    /// Pressure in Pa, the 32-bit form (data sheet, 8.2).
    pub(crate) fn pressure(&self, adc_p: i32, t_fine: i32) -> u32 {
        let mut var1 = (t_fine >> 1).wrapping_sub(64000);
        let square = (var1 >> 2).wrapping_mul(var1 >> 2);
        let mut var2 = (square >> 11).wrapping_mul(i32::from(self.p6));
        var2 = var2.wrapping_add(var1.wrapping_mul(i32::from(self.p5)) << 1);
        var2 = (var2 >> 2).wrapping_add(i32::from(self.p4) << 16);
        var1 = ((i32::from(self.p3).wrapping_mul(square >> 13) >> 3)
            .wrapping_add(i32::from(self.p2).wrapping_mul(var1) >> 1))
            >> 18;
        var1 = (32768i32.wrapping_add(var1)).wrapping_mul(i32::from(self.p1)) >> 15;
        if var1 == 0 {
            return 0;
        }
        let mut p = (1_048_576i32.wrapping_sub(adc_p) as u32)
            .wrapping_sub((var2 >> 12) as u32)
            .wrapping_mul(3125);
        p = if p < 0x8000_0000 {
            (p << 1) / var1 as u32
        } else {
            (p / var1 as u32).wrapping_mul(2)
        };
        let square = ((p >> 3).wrapping_mul(p >> 3) >> 13) as i32;
        var1 = i32::from(self.p9).wrapping_mul(square) >> 12;
        var2 = ((p >> 2) as i32).wrapping_mul(i32::from(self.p8)) >> 13;
        let correction = var1.wrapping_add(var2).wrapping_add(i32::from(self.p7)) >> 4;
        (p as i32).wrapping_add(correction) as u32
    }

    /// Humidity in 1/1024 %RH (data sheet, 4.2.3).
    pub(crate) fn humidity(&self, adc_h: i32, t_fine: i32) -> u32 {
        let v = t_fine.wrapping_sub(76800);
        let offset = (adc_h << 14)
            .wrapping_sub(i32::from(self.h4) << 20)
            .wrapping_sub(i32::from(self.h5).wrapping_mul(v))
            .wrapping_add(16384)
            >> 15;
        let a = v.wrapping_mul(i32::from(self.h6)) >> 10;
        let b = (v.wrapping_mul(i32::from(self.h3)) >> 11).wrapping_add(32768);
        let scale = ((a.wrapping_mul(b) >> 10).wrapping_add(2_097_152))
            .wrapping_mul(i32::from(self.h2))
            .wrapping_add(8192)
            >> 14;
        let mut v = offset.wrapping_mul(scale);
        let square = (v >> 15).wrapping_mul(v >> 15) >> 7;
        v = v.wrapping_sub(square.wrapping_mul(i32::from(self.h1)) >> 4);
        (v.clamp(0, 419_430_400) >> 12) as u32
    }
}

/// The multiple of `step` in `0..=max` whose `f` is closest to `target`.
/// `f` must be monotonic: rising if `rising`, otherwise falling.
fn invert(max: i32, step: i32, target: i64, rising: bool, f: impl Fn(i32) -> i64) -> i32 {
    let (mut low, mut high) = (0, max / step);
    while low < high {
        let mid = (low + high) / 2;
        let value = f(mid * step);
        let below = if rising {
            value < target
        } else {
            value > target
        };
        if below {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    let after = low * step;
    let before = (low - 1).max(0) * step;
    if (f(before) - target).abs() < (f(after) - target).abs() {
        before
    } else {
        after
    }
}

/// Microseconds of the power-on NVM copy.
const STARTUP_US: u64 = 2_000;
/// Standby times in normal mode, indexed by `t_sb` (Table 27).
const STANDBY_US: [u64; 8] = [
    500, 62_500, 125_000, 250_000, 500_000, 1_000_000, 10_000, 20_000,
];
/// Data registers after reset (Table 18).
const DATA_RESET: [u8; 8] = [0x80, 0, 0, 0x80, 0, 0, 0x80, 0];

/// The number of samples for an `osrs` field; 0 means "skipped".
fn samples(field: u8) -> u64 {
    match field & 7 {
        0 => 0,
        n @ 1..=4 => 1 << (n - 1),
        _ => 16,
    }
}

/// Pack raw values as the data registers 0xF7..=0xFE hold them.
fn encode(adc_p: i32, adc_t: i32, adc_h: i32) -> [u8; 8] {
    let twenty = |v: i32| [(v >> 12) as u8, (v >> 4) as u8, (v << 4) as u8];
    let [p0, p1, p2] = twenty(adc_p);
    let [t0, t1, t2] = twenty(adc_t);
    let [h0, h1] = (adc_h as u16).to_be_bytes();
    [p0, p1, p2, t0, t1, t2, h0, h1]
}

/// The fake part.
#[derive(Debug, Clone)]
pub struct Bme280 {
    environment: Environment,
    calibration: Bme280Calibration,
    seed: u64,
    pointer: u8,
    /// The register of a pending register/data write pair.
    pending: Option<u8>,
    ctrl_hum: u8,
    /// `ctrl_hum` only takes effect at the next `ctrl_meas` write.
    ctrl_hum_active: u8,
    ctrl_meas: u8,
    config: u8,
    /// 0xF7..=0xFE.
    data: [u8; 8],
    ready_at_us: u64,
    converting_until: Option<u64>,
    /// A finished conversion was being kept back when this transaction began.
    held: bool,
    conversions: u64,
    fault: Override,
    effects: Effects,
}

impl Bme280 {
    /// A powered, idle part in `environment` with the default calibration.
    pub fn new(environment: Environment) -> Self {
        Self {
            environment,
            calibration: Bme280Calibration::default(),
            seed: 0,
            pointer: 0,
            pending: None,
            ctrl_hum: 0,
            ctrl_hum_active: 0,
            ctrl_meas: 0,
            config: 0,
            data: DATA_RESET,
            ready_at_us: 0,
            converting_until: None,
            held: false,
            conversions: 0,
            fault: Override::default(),
            effects: Effects::default(),
        }
    }

    /// Choose the seed of the noise.
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self
    }

    /// Choose the factory calibration.
    ///
    /// # Panics
    ///
    /// If `h4` or `h5` does not fit the part's signed 12-bit fields
    /// (-2048..=2047). Storing it would silently keep different numbers from
    /// the ones the fake computes its readings with.
    pub fn with_calibration(mut self, calibration: Bme280Calibration) -> Self {
        let twelve_bits = -2048..=2047;
        assert!(
            twelve_bits.contains(&calibration.h4) && twelve_bits.contains(&calibration.h5),
            "h4 and h5 are 12-bit"
        );
        self.calibration = calibration;
        self
    }

    fn measurement_us(&self) -> u64 {
        let t = samples(self.ctrl_meas >> 5);
        let p = samples(self.ctrl_meas >> 2);
        let h = samples(self.ctrl_hum_active);
        let extra = |n: u64| if n == 0 { 0 } else { 2300 * n + 575 };
        1250 + 2300 * t + extra(p) + extra(h)
    }

    /// Raw values are 16 bits wide at ×1 oversampling and grow one bit per
    /// doubling, up to 20 (section 5.4); the filter gives all 20.
    fn step(&self, field: u8) -> i32 {
        if (self.config >> 2) & 7 != 0 {
            return 1;
        }
        let extra_bits = samples(field).max(1).trailing_zeros().min(4);
        1 << (4 - extra_bits)
    }

    /// Finish a measurement taken at time `at`: fill the data registers.
    fn measure(&mut self, at: u64) {
        let n = self.conversions;
        self.conversions = self.conversions.saturating_add(1);
        let env = self.environment;
        let cal = self.calibration;
        let (osrs_t, osrs_p) = (self.ctrl_meas >> 5, (self.ctrl_meas >> 2) & 7);

        let target = env.temperature_centi_c.at(at, self.seed, 0, n);
        let adc_t = invert(
            0xF_FFFF,
            self.step(osrs_t),
            i64::from(target),
            true,
            |raw| i64::from(cal.temperature(raw).0),
        );
        let t_fine = cal.temperature(adc_t).1;

        let target = env.pressure_pa.at(at, self.seed, 1, n);
        let adc_p = invert(
            0xF_FFFF,
            self.step(osrs_p),
            i64::from(target),
            false,
            |raw| i64::from(cal.pressure(raw, t_fine)),
        );

        let milli = i64::from(env.humidity_milli_pct.at(at, self.seed, 2, n));
        let target = milli * 1024 / 1000;
        let adc_h = invert(0xFFFF, 1, target, true, |raw| {
            i64::from(cal.humidity(raw, t_fine))
        });

        // A skipped channel keeps its "no measurement" code.
        let adc_t = if samples(osrs_t) == 0 {
            0x8_0000
        } else {
            adc_t
        };
        let adc_p = if samples(osrs_p) == 0 {
            0x8_0000
        } else {
            adc_p
        };
        let adc_h = if samples(self.ctrl_hum_active) == 0 {
            0x8000
        } else {
            adc_h
        };
        self.data = encode(adc_p, adc_t, adc_h);
    }

    fn normal_mode(&self) -> bool {
        self.ctrl_meas & 3 == 3
    }

    /// Bring the part up to time `now`.
    fn advance(&mut self, now: u64) {
        self.held = false;
        let Some(done) = self.converting_until else {
            return;
        };
        if now < done {
            return;
        }
        if self.fault.never_ready {
            self.held = true;
            return;
        }
        if self.normal_mode() {
            // Normal mode cycles for ever: jump to the last finished cycle
            // rather than replaying every one since the last read.
            let period = self.measurement_us() + STANDBY_US[usize::from(self.config >> 5)];
            let missed = (now - done) / period;
            self.conversions = self.conversions.saturating_add(missed);
            let last = done.saturating_add(missed.saturating_mul(period));
            self.measure(last);
            self.converting_until = Some(last.saturating_add(period));
        } else {
            self.measure(done);
            self.ctrl_meas &= !3; // forced mode returns to sleep
            self.converting_until = None;
        }
    }

    fn measuring(&self, now: u64) -> bool {
        // In normal mode the part is only busy during the active part of the
        // cycle, the last `measurement_us` before it completes.
        self.converting_until
            .is_some_and(|done| done.saturating_sub(now) <= self.measurement_us())
    }

    fn write_register(&mut self, now: u64, reg: u8, value: u8) {
        let forced_running = self.converting_until.is_some() && !self.normal_mode();
        match reg {
            0xE0 if value == 0xB6 => self.power_cycle(now),
            // Writes are ignored while a forced measurement runs (3.3.1).
            0xF2 if !forced_running => self.ctrl_hum = value & 7,
            0xF4 if !forced_running => {
                self.ctrl_meas = value;
                self.ctrl_hum_active = self.ctrl_hum;
                self.converting_until =
                    (value & 3 != 0).then(|| now.saturating_add(self.measurement_us()));
            }
            // "Writes to config in normal mode may be ignored": they are.
            0xF5 if !self.normal_mode() => self.config = value,
            _ => {}
        }
    }

    /// Read one register, noting any fault that showed in it.
    fn register(&mut self, now: u64, reg: u8) -> u8 {
        let starting = now < self.ready_at_us;
        match reg {
            0x88..=0xA1 | 0xE1..=0xE7 => match self.fault.calibration_fill {
                Some(fill) => {
                    self.effects.calibration_fill = true;
                    fill
                }
                None if starting => 0,
                None => self.calibration.byte(reg),
            },
            0xD0 => {
                self.effects.chip_id |= self.fault.chip_id.is_some();
                self.fault.chip_id.unwrap_or(CHIP_ID)
            }
            0xF2 => self.ctrl_hum,
            0xF3 => {
                self.effects.never_ready |= self.held;
                (u8::from(self.measuring(now)) << 3) | u8::from(starting)
            }
            0xF4 => self.ctrl_meas,
            0xF5 => self.config,
            0xF7..=0xFE => {
                let at = usize::from(reg - 0xF7);
                self.effects.never_ready |= self.held;
                self.effects.data |= self.fault.data.is_some();
                match self.fault.data {
                    None => self.data[at],
                    Some(Extreme::Low) => 0,
                    Some(Extreme::High) => encode(0xF_FFFF, 0xF_FFFF, 0xFFFF)[at],
                    Some(Extreme::NoMeasurement) => DATA_RESET[at],
                }
            }
            _ => 0,
        }
    }
}

impl I2cTarget for Bme280 {
    fn start(&mut self, now_us: u64) {
        self.pending = None;
        // Latching here, and not during the read, is the data sheet's
        // shadowing: one burst read is consistent, two reads may not be.
        self.advance(now_us);
    }

    /// Writes are register/data *pairs*; the address does not auto-increment
    /// (section 6.2.1). A lone byte just sets the read pointer.
    fn write_byte(&mut self, now_us: u64, byte: u8) -> bool {
        match self.pending.take() {
            None => {
                self.pending = Some(byte);
                self.pointer = byte;
            }
            Some(reg) => self.write_register(now_us, reg, byte),
        }
        true
    }

    fn read_byte(&mut self, now_us: u64) -> u8 {
        let value = self.register(now_us, self.pointer);
        self.pointer = self.pointer.wrapping_add(1);
        value
    }

    fn power_cycle(&mut self, now_us: u64) {
        self.ctrl_hum = 0;
        self.ctrl_hum_active = 0;
        self.ctrl_meas = 0;
        self.config = 0;
        self.data = DATA_RESET;
        self.pointer = 0;
        self.pending = None;
        self.converting_until = None;
        self.held = false;
        self.ready_at_us = now_us.saturating_add(STARTUP_US);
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
                | FaultKind::OutOfRange(_)
                | FaultKind::BlankCalibration(_)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Known answers from a source independent of this fake: the worked
    /// example of BST-BMP280-DS001-26 (revision 1.26), section 3.12, page 23.
    /// UT = 519888 and UP = 415148 give t_fine 128422, 25.08 °C, and
    /// 100653.27 Pa in floating point. (The figure labels the UT and UP
    /// register addresses the wrong way round; 0xF7 is pressure.)
    #[test]
    fn datasheet_worked_example() {
        let cal = Bme280Calibration::default();
        let (t, t_fine) = cal.temperature(519_888);
        assert_eq!((t, t_fine), (2508, 128_422));
        // The figure gives 100653 for the 32-bit integer form and notes that
        // integer results "may deviate slightly".
        let p = cal.pressure(415_148, t_fine);
        assert!((100_650..=100_656).contains(&p), "{p}");
    }

    #[test]
    fn a_zero_p1_cannot_divide_by_zero() {
        let cal = Bme280Calibration {
            p1: 0,
            ..Bme280Calibration::default()
        };
        assert_eq!(cal.pressure(415_148, 128_422), 0);
    }

    #[test]
    fn corrupt_calibration_never_panics() {
        for seed in 0..2_000u64 {
            let r = |i| crate::signal::noise(seed, i, 0);
            let cal = Bme280Calibration {
                t1: r(1) as u16,
                t2: r(2) as i16,
                t3: r(3) as i16,
                p1: r(4) as u16,
                p2: r(5) as i16,
                p3: r(6) as i16,
                p4: r(7) as i16,
                p5: r(8) as i16,
                p6: r(9) as i16,
                p7: r(10) as i16,
                p8: r(11) as i16,
                p9: r(12) as i16,
                h1: r(13) as u8,
                h2: r(14) as i16,
                h3: r(15) as u8,
                h4: r(16) as i16 >> 4,
                h5: r(17) as i16 >> 4,
                h6: r(18) as i8,
            };
            let raw = (r(19) & 0xF_FFFF) as i32;
            let (_, t_fine) = cal.temperature(raw);
            cal.pressure(raw, t_fine);
            cal.humidity(raw & 0xFFFF, t_fine);
        }
    }

    /// What the integer formulas (the ones a driver uses) decode from the
    /// fake's raw values, against what the scenario asked for.
    #[test]
    fn integer_decode_of_a_measurement_hits_the_scenario() {
        let (mut t_error, mut p_error, mut h_error) = (0, 0, 0);
        for seed in 0..5_000u64 {
            let pick = |stream, low: i32, high: i32| {
                low + (crate::signal::noise(seed, stream, 0) % (high - low) as u64) as i32
            };
            let t = pick(0, -4000, 8500);
            let p = pick(1, 30_000, 110_000);
            let h = pick(2, 1_000, 99_000);
            let mut part = Bme280::new(Environment {
                temperature_centi_c: Signal::constant(t),
                pressure_pa: Signal::constant(p),
                humidity_milli_pct: Signal::constant(h),
            });
            part.ctrl_hum_active = 1;
            part.ctrl_meas = 0x25;
            part.measure(0);
            let d = part.data;
            let twenty =
                |m: u8, l: u8, x: u8| i32::from(m) << 12 | i32::from(l) << 4 | i32::from(x) >> 4;
            let cal = part.calibration;
            let (got_t, t_fine) = cal.temperature(twenty(d[3], d[4], d[5]));
            let got_p = cal.pressure(twenty(d[0], d[1], d[2]), t_fine) as i32;
            let adc_h = i32::from(u16::from_be_bytes([d[6], d[7]]));
            let got_h = (i64::from(cal.humidity(adc_h, t_fine)) * 1000 / 1024) as i32;
            t_error = t_error.max((got_t - t).abs());
            p_error = p_error.max((got_p - p).abs());
            h_error = h_error.max((got_h - h).abs());
        }
        assert!(t_error <= 1, "{t_error}");
        assert!(p_error <= 4, "{p_error}");
        assert!(h_error <= 10, "{h_error}");
    }

    #[test]
    fn inversion_picks_the_nearest_step() {
        assert_eq!(invert(100, 1, 40, true, i64::from), 40);
        assert_eq!(invert(100, 16, 42, true, i64::from), 48);
        assert_eq!(invert(100, 16, 36, true, i64::from), 32);
        assert_eq!(invert(100, 1, -40, false, |v| -i64::from(v)), 40);
        assert_eq!(invert(100, 1, -5, true, i64::from), 0);
    }

    #[test]
    fn oversampling_fields() {
        assert_eq!([0, 1, 2, 3, 4, 5, 7].map(samples), [0, 1, 2, 4, 8, 16, 16]);
    }
}
