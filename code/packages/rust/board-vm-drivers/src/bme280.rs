//! The Bosch BME280: temperature, pressure and humidity.
//!
//! Registers and the 32-bit integer formulas are from data sheet
//! BST-BME280-DS001; the sequence is BVM24's `sensor-log`.
//!
//! # Open
//!
//! ```text
//!   t1  read id (0xD0)                                  must be 0x60
//!   t2  write E0 B6 (reset); sleep 3; poll F3 im_update; read 0x88, 26
//!   t3  read 0xE1, 7
//!   t4  write F2 01 (humidity x1); write F5 00 (filter off)
//! ```
//!
//! # Read
//!
//! ```text
//!   write F4 25 (forced, x1); sleep 10; poll F3 measuring; read 0xF7, 8
//! ```
//!
//! # Exact arithmetic, narrow checks
//!
//! The data sheet's C code has 32-bit variables. With a real calibration
//! nothing overflows; with a corrupted one C would silently wrap into a
//! believable pressure. So every step is computed exactly in `i64` and then
//! checked to fit the type the data sheet gives it. A value that does not fit
//! is `reading_out_of_range`, never a wrapped number.

use crate::driver::{
    all_ones, Channel, Driver, Fault, Reading, Request, Requirements, Step, TxResult,
};
use crate::error::ErrorKind;
use crate::transaction::BusTransaction;
use board_vm_ir::features::{Feature, FeatureSet};

const CHIP_ID: u8 = 0x60;
/// Bytes of the two calibration blocks.
const BLOCK_A: u8 = 26;
const BLOCK_B: u8 = 7;
/// Bytes of one measurement, 0xF7 to 0xFE.
const DATA: u8 = 8;
/// The raw counts that mean "this measurement was skipped".
const SKIPPED_20: i32 = 0x8_0000;
const SKIPPED_16: i32 = 0x8000;
const TEMPERATURE_RANGE: (i64, i64) = (-4000, 8500);
const PRESSURE_RANGE: (i64, i64) = (30_000, 110_000);

/// The factory trimming values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Calibration {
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
    /// A signed 12-bit value.
    pub h4: i16,
    /// A signed 12-bit value.
    pub h5: i16,
    pub h6: i8,
}

impl Calibration {
    /// The block read from 0x88 (26 bytes; 0xA0 is unused) and from 0xE1 (7).
    pub fn parse(a: &[u8; 26], b: &[u8; 7]) -> Self {
        let u = |i: usize| u16::from_le_bytes([a[i], a[i + 1]]);
        let s = |i: usize| i16::from_le_bytes([a[i], a[i + 1]]);
        // H4 and H5 are 12-bit two's complement sharing the byte at 0xE5: put
        // the twelve bits at the top of an i16 and shift back to sign-extend.
        let twelve =
            |high: u8, low: u8| (((u16::from(high) << 4) | u16::from(low)) << 4) as i16 >> 4;
        Self {
            t1: u(0),
            t2: s(2),
            t3: s(4),
            p1: u(6),
            p2: s(8),
            p3: s(10),
            p4: s(12),
            p5: s(14),
            p6: s(16),
            p7: s(18),
            p8: s(20),
            p9: s(22),
            h1: a[25],
            h2: i16::from_le_bytes([b[0], b[1]]),
            h3: b[2],
            h4: twelve(b[3], b[4] & 0x0F),
            h5: twelve(b[5], b[4] >> 4),
            h6: b[6] as i8,
        }
    }

    /// The only source of `calibration`: what `open` checks.
    pub fn check(&self) -> Result<(), ErrorKind> {
        let twelve_bits = -2048..=2047;
        if !twelve_bits.contains(&self.h4) || !twelve_bits.contains(&self.h5) {
            return Err(ErrorKind::Calibration);
        }
        // A block of 0x00 decodes to zeros; one of 0xFF to the largest
        // unsigned values and -1.
        let ones = Self {
            t1: u16::MAX,
            t2: -1,
            t3: -1,
            p1: u16::MAX,
            p2: -1,
            p3: -1,
            p4: -1,
            p5: -1,
            p6: -1,
            p7: -1,
            p8: -1,
            p9: -1,
            h1: u8::MAX,
            h2: -1,
            h3: u8::MAX,
            h4: -1,
            h5: -1,
            h6: -1,
        };
        // A dig_P1 of 0 makes the pressure divisor zero for every reading.
        if *self == Self::default() || *self == ones || self.p1 == 0 {
            return Err(ErrorKind::Calibration);
        }
        Ok(())
    }
}

/// The three channel integers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Compensated {
    /// 0.01 °C.
    pub temperature: i32,
    /// Pa.
    pub pressure: i32,
    /// 0.001 %RH.
    pub humidity: i32,
}

type Checked = Result<i64, ErrorKind>;

/// `value` if it fits a signed 32-bit word.
fn s32(value: i64) -> Checked {
    i32::try_from(value)
        .map(i64::from)
        .map_err(|_| ErrorKind::ReadingOutOfRange)
}

/// `value` if it fits 32 unsigned bits.
fn u32_(value: i64) -> Checked {
    u32::try_from(value)
        .map(i64::from)
        .map_err(|_| ErrorKind::ReadingOutOfRange)
}

fn in_range(value: i64, (low, high): (i64, i64)) -> Checked {
    if (low..=high).contains(&value) {
        Ok(value)
    } else {
        Err(ErrorKind::ReadingOutOfRange)
    }
}

/// `t_fine`, the temperature term all three formulas share.
fn fine_temperature(c: &Calibration, adc_t: i64) -> Checked {
    let (t1, t2, t3) = (i64::from(c.t1), i64::from(c.t2), i64::from(c.t3));
    let var1 = s32(s32(((adc_t >> 3) - (t1 << 1)) * t2)? >> 11)?;
    let delta = (adc_t >> 4) - t1;
    let var2 = s32(s32((s32(delta * delta)? >> 12) * t3)? >> 14)?;
    s32(var1 + var2)
}

/// Pascals, by the data sheet's 32-bit form.
fn pressure(c: &Calibration, t_fine: i64, adc_p: i64) -> Checked {
    let p = |v: i16| i64::from(v);
    let var1 = s32((t_fine >> 1) - 64000)?;
    let quarter = s32((var1 >> 2) * (var1 >> 2))?;
    let var2 = s32((quarter >> 11) * p(c.p6))?;
    let var2 = s32(var2 + s32(s32(var1 * p(c.p5))? << 1)?)?;
    let var2 = s32((var2 >> 2) + (p(c.p4) << 16))?;
    let var1 = s32((s32(p(c.p3) * (quarter >> 13))? >> 3) + (s32(p(c.p2) * var1)? >> 1))? >> 18;
    let divisor = s32((32768 + var1) * i64::from(c.p1))? >> 15;
    if divisor <= 0 {
        return Err(ErrorKind::ReadingOutOfRange);
    }
    let q = u32_((1_048_576 - adc_p) - (var2 >> 12))?;
    let q = u32_(q * 3125)?;
    let q = if q < (1 << 31) {
        u32_((q << 1) / divisor)?
    } else {
        u32_((q / divisor) * 2)?
    };
    let eighth = u32_((q >> 3) * (q >> 3))?;
    let var1 = s32(p(c.p9) * s32(eighth >> 13)?)? >> 12;
    let var2 = s32((q >> 2) * p(c.p8))? >> 13;
    u32_(s32(q)? + (s32(var1 + var2 + p(c.p7))? >> 4))
}

/// %RH times 1024 (Q22.10), clamped to 0..100 %RH as the data sheet does.
fn humidity_q10(c: &Calibration, t_fine: i64, adc_h: i64) -> Checked {
    let (h1, h2, h3) = (i64::from(c.h1), i64::from(c.h2), i64::from(c.h3));
    let (h4, h5, h6) = (i64::from(c.h4), i64::from(c.h5), i64::from(c.h6));
    let v = s32(t_fine - 76800)?;
    let left = s32(s32(s32((adc_h << 14) - (h4 << 20))? - s32(h5 * v)?)? + 16384)? >> 15;
    let inner = s32((s32(v * h6)? >> 10) * s32((s32(v * h3)? >> 11) + 32768)?)?;
    let right = s32(s32(s32((inner >> 10) + 2_097_152)? * h2)? + 8192)? >> 14;
    let v = s32(left * right)?;
    let v = s32(v - (s32(s32(s32((v >> 15) * (v >> 15))? >> 7)? * h1)? >> 4))?;
    Ok(v.clamp(0, 419_430_400) >> 12)
}

/// The channel integers from the three raw counts.
///
/// The order is part of the contract: the calibration check, then a skipped
/// measurement (`not_ready`), then temperature, pressure and humidity, each
/// with its arithmetic and then its range.
pub fn compensate(
    c: &Calibration,
    adc_t: i32,
    adc_p: i32,
    adc_h: i32,
) -> Result<Compensated, ErrorKind> {
    c.check()?;
    if adc_t == SKIPPED_20 || adc_p == SKIPPED_20 || adc_h == SKIPPED_16 {
        return Err(ErrorKind::NotReady);
    }
    let t_fine = fine_temperature(c, adc_t.into())?;
    let temperature = in_range(s32(t_fine * 5 + 128)? >> 8, TEMPERATURE_RANGE)?;
    let pressure = in_range(pressure(c, t_fine, adc_p.into())?, PRESSURE_RANGE)?;
    // H is at most 102400, so this is at most 100000.
    let humidity = humidity_q10(c, t_fine, adc_h.into())? * 1000 / 1024;
    Ok(Compensated {
        temperature: temperature as i32,
        pressure: pressure as i32,
        humidity: humidity as i32,
    })
}

/// Where the driver is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Closed,
    ChipId,
    BlockA,
    BlockB,
    Configure,
    Idle,
    Reading,
}

/// The driver. Construction is inert; `open` reads the chip id and the
/// calibration.
#[derive(Debug, Clone)]
pub struct Bme280 {
    state: State,
    block_a: [u8; 26],
    calibration: Option<Calibration>,
}

impl Default for Bme280 {
    fn default() -> Self {
        Self::new()
    }
}

fn fail(kind: ErrorKind, detail: &'static str) -> Step {
    Step::Fail(Fault::new(kind, detail))
}

/// The transactions are constants; a failure to build one is a defect.
fn run(transaction: Result<BusTransaction, crate::DeviceError>) -> Step {
    match transaction {
        Ok(transaction) => Step::Run(transaction),
        Err(_) => fail(ErrorKind::Internal, "the driver built a bad transaction"),
    }
}

impl Bme280 {
    pub fn new() -> Self {
        Self {
            state: State::Closed,
            block_a: [0; 26],
            calibration: None,
        }
    }

    /// The calibration read by `open`.
    pub fn calibration(&self) -> Option<&Calibration> {
        self.calibration.as_ref()
    }

    fn malformed(&mut self, bytes: &[u8]) -> Step {
        self.settle();
        Step::Fail(
            Fault::new(
                ErrorKind::MalformedReading,
                "the board returned data that cannot be a reading",
            )
            .with_raw(bytes),
        )
    }

    /// After a failure: open if it was open before, closed otherwise.
    fn settle(&mut self) {
        self.state = if self.calibration.is_some() {
            State::Idle
        } else {
            State::Closed
        };
    }

    fn reading(&mut self, data: &[u8]) -> Step {
        self.state = State::Idle;
        let (Ok(d), Some(calibration)) = (<&[u8; 8]>::try_from(data), self.calibration) else {
            return self.malformed(data);
        };
        // The low four bits of both `xlsb` registers (0xF9, 0xFC) are always
        // zero on the part. A part that goes away in the middle of a read
        // leaves the rest of the block at 0xFF, with no error (the pulled-up
        // line reads as ones), and this catches it.
        if all_ones(d) || d[2] & 0x0F != 0 || d[5] & 0x0F != 0 {
            return self.malformed(data);
        }
        // adc_P = F7 << 12 | F8 << 4 | F9 >> 4, and adc_T likewise from FA.
        let twenty = |i: usize| {
            (i32::from(d[i]) << 12) | (i32::from(d[i + 1]) << 4) | (i32::from(d[i + 2]) >> 4)
        };
        let adc_h = (i32::from(d[6]) << 8) | i32::from(d[7]);
        let (adc_t, adc_p) = (twenty(3), twenty(0));
        // A field of all ones is what a tail lost as 0xFF looks like where the
        // zero bits above do not reach: humidity has none.
        if adc_t == 0xF_FFFF || adc_p == 0xF_FFFF || adc_h == 0xFFFF {
            return self.malformed(data);
        }
        match compensate(&calibration, adc_t, adc_p, adc_h) {
            Ok(v) => {
                let channel = |name, unit, scale, value| Channel {
                    name,
                    unit,
                    scale,
                    value,
                };
                Step::Done(Reading::new(
                    &[
                        channel("temperature", "degC", 100, v.temperature),
                        channel("pressure", "Pa", 1, v.pressure),
                        channel("humidity", "percentRH", 1000, v.humidity),
                    ],
                    data,
                ))
            }
            Err(kind) => Step::Fail(Fault::new(kind, kind.message()).with_raw(data)),
        }
    }
}

impl Driver for Bme280 {
    fn part(&self) -> &'static str {
        "bme280"
    }

    fn requirements(&self) -> Requirements {
        Requirements {
            features: FeatureSet::EMPTY.with(Feature::I2c).with(Feature::Time),
            max_read_bytes: BLOCK_A,
            max_module_bytes: 92,
        }
    }

    fn begin(&mut self, request: Request) -> Step {
        match request {
            Request::Open => {
                self.calibration = None;
                self.state = State::ChipId;
                run(BusTransaction::new().read(&[0xD0], 1))
            }
            Request::Read => {
                if self.calibration.is_none() {
                    return fail(ErrorKind::Closed, "the sensor is not open");
                }
                self.state = State::Reading;
                run(BusTransaction::new()
                    .write(&[0xF4, 0x25])
                    .and_then(|t| t.sleep_ms(10))
                    .and_then(|t| t.poll(0xF3, 0x08, 0x00, 5))
                    .and_then(|t| t.read(&[0xF7], DATA)))
            }
        }
    }

    fn resume(&mut self, result: TxResult<'_>) -> Step {
        let state = self.state;
        match (state, result) {
            (State::Closed | State::Idle, _) => {
                fail(ErrorKind::Internal, "no transaction was asked for")
            }
            (_, TxResult::GaveUp(_)) => {
                self.settle();
                fail(ErrorKind::NotReady, "a bounded poll gave up")
            }
            (State::ChipId, TxResult::Bytes(&[CHIP_ID])) => {
                self.state = State::BlockA;
                run(BusTransaction::new()
                    .write(&[0xE0, 0xB6])
                    .and_then(|t| t.sleep_ms(3))
                    .and_then(|t| t.poll(0xF3, 0x01, 0x00, 5))
                    .and_then(|t| t.read(&[0x88], BLOCK_A)))
            }
            (State::ChipId, TxResult::Bytes(&[_])) => {
                self.settle();
                fail(ErrorKind::WrongChip, "the chip id is not 0x60")
            }
            (State::BlockA, TxResult::Bytes(bytes)) => match <[u8; 26]>::try_from(bytes) {
                Ok(block) if !all_ones(&block) => {
                    self.block_a = block;
                    self.state = State::BlockB;
                    run(BusTransaction::new().read(&[0xE1], BLOCK_B))
                }
                // An all-ones block is also how a blank part reads.
                Ok(_) => {
                    self.settle();
                    fail(ErrorKind::Calibration, "the calibration block is all 0xFF")
                }
                Err(_) => self.malformed(bytes),
            },
            (State::BlockB, TxResult::Bytes(bytes)) => match <[u8; 7]>::try_from(bytes) {
                // Each block is checked on its own. A part that lost power
                // between the two reads returns zeros for the second while it
                // starts up; taken with a good first block that would make
                // every later humidity 0, with no error.
                Ok(block) if !all_ones(&block) && block != [0; 7] => {
                    let calibration = Calibration::parse(&self.block_a, &block);
                    if let Err(kind) = calibration.check() {
                        self.settle();
                        return fail(kind, "the calibration block is unusable");
                    }
                    // Kept aside until the configuration writes succeed.
                    self.state = State::Configure;
                    self.calibration = Some(calibration);
                    run(BusTransaction::new()
                        .write(&[0xF2, 0x01])
                        .and_then(|t| t.write(&[0xF5, 0x00])))
                }
                Ok(_) => {
                    self.settle();
                    fail(
                        ErrorKind::Calibration,
                        "the second calibration block is blank",
                    )
                }
                Err(_) => self.malformed(bytes),
            },
            (State::Configure, TxResult::None) => {
                self.state = State::Idle;
                Step::Opened
            }
            (State::Reading, TxResult::Bytes(bytes)) => self.reading(bytes),
            (State::Configure, TxResult::Bytes(bytes)) => {
                self.calibration = None;
                self.malformed(bytes)
            }
            (_, TxResult::Bytes(bytes)) => self.malformed(bytes),
            (_, TxResult::None) => self.malformed(&[]),
        }
    }
}
