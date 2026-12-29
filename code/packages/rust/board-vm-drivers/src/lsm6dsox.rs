//! The ST LSM6DSOX: accelerometer, gyroscope and die temperature.
//!
//! Registers and sensitivities are from data sheet DS12814 revision 4.
//!
//! # Open
//!
//! ```text
//!   t1  read WHO_AM_I (0x0F)                               must be 0x6C
//!   t2  write 12 01 (reset); sleep 2
//!       write 12 44 (block data update, auto-increment)
//!       write 10 CTRL1_XL; write 11 CTRL2_G; sleep 100 (first samples)
//! ```
//!
//! # Read
//!
//! One module: check that the three registers written still hold what was
//! written (a part that lost power has forgotten them, and would report
//! believable zeros), then read 0x1E..0x2D in one burst:
//!
//! ```text
//!   0x1E status | 0x1F reserved | 0x20 temperature | 0x22 gyro x y z
//!               | 0x28 accel x y z                          (little-endian)
//! ```
//!
//! `STATUS_REG` says whether there is a sample not yet read: bit 0 (`XLDA`)
//! for the accelerometer, bit 1 (`GDA`) for the gyroscope. Without both the
//! reading is `not_ready`, so reading faster than `rate_hz` is an error and
//! not a repeated sample. Reading through the reserved 0x1F is **\[N\]**, not yet
//! confirmed on hardware (BVM26 item H1).
//!
//! 0x1A..0x1D are not read: they are interrupt source registers.

use crate::driver::{
    all_ones, Channel, Driver, Fault, Reading, Request, Requirements, Step, TxResult,
};
use crate::error::{DeviceError, ErrorKind};
use crate::transaction::BusTransaction;
use board_vm_ir::features::{Feature, FeatureSet};

const CHIP_ID: u8 = 0x6C;
const CTRL1_XL: u8 = 0x10;
const CTRL2_G: u8 = 0x11;
const CTRL3_C: u8 = 0x12;
/// Block data update and address auto-increment.
const CTRL3_VALUE: u8 = 0x44;
const STATUS_REG: u8 = 0x1E;
/// `XLDA` and `GDA`.
const FRESH: u8 = 0b11;
/// Bits 7:3 of `STATUS_REG` are always 0 on the part.
const ALWAYS_ZERO: u8 = 0b1111_1000;
/// Status, the reserved byte and seven words.
const DATA: u8 = 16;

/// The options, checked. There are no defaults: each changes a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lsm6dsoxOptions {
    accel_range_g: u8,
    gyro_range_dps: u16,
    rate_hz: u16,
}

impl Lsm6dsoxOptions {
    /// `accel_range_g` is 2, 4, 8 or 16; `gyro_range_dps` 125, 250, 500, 1000
    /// or 2000; `rate_hz` 26, 52, 104 or 208. Anything else is `config`.
    pub fn new(accel_range_g: i64, gyro_range_dps: i64, rate_hz: i64) -> Result<Self, DeviceError> {
        let bad = |detail| DeviceError::because(ErrorKind::Config, detail);
        if ![2, 4, 8, 16].contains(&accel_range_g) {
            return Err(bad("accel_range_g is 2, 4, 8 or 16"));
        }
        if ![125, 250, 500, 1000, 2000].contains(&gyro_range_dps) {
            return Err(bad("gyro_range_dps is 125, 250, 500, 1000 or 2000"));
        }
        if ![26, 52, 104, 208].contains(&rate_hz) {
            return Err(bad("rate_hz is 26, 52, 104 or 208"));
        }
        Ok(Self {
            accel_range_g: accel_range_g as u8,
            gyro_range_dps: gyro_range_dps as u16,
            rate_hz: rate_hz as u16,
        })
    }

    /// The output data rate code of both `CTRL1_XL` and `CTRL2_G`.
    fn odr(&self) -> u8 {
        match self.rate_hz {
            26 => 2,
            52 => 3,
            104 => 4,
            _ => 5,
        }
    }

    fn ctrl1(&self) -> u8 {
        // FS_XL is not in order of size: 00 = 2 g, 01 = 16 g, 10 = 4 g.
        let full_scale = match self.accel_range_g {
            2 => 0,
            16 => 1,
            4 => 2,
            _ => 3,
        };
        (self.odr() << 4) | (full_scale << 2)
    }

    fn ctrl2(&self) -> u8 {
        // FS_125 is bit 1; otherwise FS_G in bits 3:2.
        let full_scale = match self.gyro_range_dps {
            125 => 0b0010,
            250 => 0b0000,
            500 => 0b0100,
            1000 => 0b1000,
            _ => 0b1100,
        };
        (self.odr() << 4) | full_scale
    }

    /// Thousandths of g: 0.061 mg per count at ±2 g, doubling with range.
    pub fn accel_milli_g(&self, raw: i16) -> i32 {
        let k = i64::from(self.accel_range_g / 2);
        (i64::from(raw) * 61 * k).div_euclid(1000) as i32
    }

    /// Thousandths of a degree per second: 4.375 = 35/8 mdps per count at
    /// ±125 dps, doubling with range.
    pub fn gyro_milli_dps(&self, raw: i16) -> i32 {
        let m = i64::from(self.gyro_range_dps / 125);
        (i64::from(raw) * 35 * m).div_euclid(8) as i32
    }
}

/// Hundredths of a degree: 256 counts per degree, zero at 25 °C.
pub fn die_centi_c(raw: i16) -> i32 {
    2500 + (i64::from(raw) * 100).div_euclid(256) as i32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Closed,
    ChipId,
    Configure,
    Idle,
    Reading,
}

/// The driver.
#[derive(Debug, Clone)]
pub struct Lsm6dsox {
    options: Lsm6dsoxOptions,
    state: State,
    open: bool,
}

fn fail(kind: ErrorKind, detail: &'static str) -> Step {
    Step::Fail(Fault::new(kind, detail))
}

/// The transactions are constants; a failure to build one is a defect.
fn run(transaction: Result<BusTransaction, DeviceError>) -> Step {
    match transaction {
        Ok(transaction) => Step::Run(transaction),
        Err(_) => fail(ErrorKind::Internal, "the driver built a bad transaction"),
    }
}

impl Lsm6dsox {
    pub fn new(options: Lsm6dsoxOptions) -> Self {
        Self {
            options,
            state: State::Closed,
            open: false,
        }
    }

    fn settle(&mut self) {
        self.state = if self.open {
            State::Idle
        } else {
            State::Closed
        };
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

    fn reading(&mut self, data: &[u8]) -> Step {
        self.state = State::Idle;
        let Ok(d) = <&[u8; 16]>::try_from(data) else {
            return self.malformed(data);
        };
        // Every output byte 0xFF: nothing was driving the line. A status
        // byte with an always-zero bit set is not from this part either.
        if all_ones(&d[2..]) || d[0] & ALWAYS_ZERO != 0 {
            return self.malformed(data);
        }
        if d[0] & FRESH != FRESH {
            return Step::Fail(
                Fault::new(ErrorKind::NotReady, "the part has no new sample yet").with_raw(data),
            );
        }
        let word = |i: usize| i16::from_le_bytes([d[2 + 2 * i], d[3 + 2 * i]]);
        let o = &self.options;
        let channel = |name, unit, scale, value| Channel {
            name,
            unit,
            scale,
            value,
        };
        Step::Done(Reading::new(
            &[
                channel("accel_x", "g", 1000, o.accel_milli_g(word(4))),
                channel("accel_y", "g", 1000, o.accel_milli_g(word(5))),
                channel("accel_z", "g", 1000, o.accel_milli_g(word(6))),
                channel("gyro_x", "dps", 1000, o.gyro_milli_dps(word(1))),
                channel("gyro_y", "dps", 1000, o.gyro_milli_dps(word(2))),
                channel("gyro_z", "dps", 1000, o.gyro_milli_dps(word(3))),
                channel("die_temperature", "degC", 100, die_centi_c(word(0))),
            ],
            data,
        ))
    }
}

impl Driver for Lsm6dsox {
    fn part(&self) -> &'static str {
        "lsm6dsox"
    }

    fn requirements(&self) -> Requirements {
        Requirements {
            features: FeatureSet::EMPTY.with(Feature::I2c).with(Feature::Time),
            max_read_bytes: DATA,
            max_module_bytes: 96,
        }
    }

    fn begin(&mut self, request: Request) -> Step {
        match request {
            Request::Open => {
                self.open = false;
                self.state = State::ChipId;
                run(BusTransaction::new().read(&[0x0F], 1))
            }
            Request::Read => {
                if !self.open {
                    return fail(ErrorKind::Closed, "the sensor is not open");
                }
                self.state = State::Reading;
                let (c1, c2) = (self.options.ctrl1(), self.options.ctrl2());
                run(BusTransaction::new()
                    .poll(CTRL1_XL, 0xFF, c1, 1)
                    .and_then(|t| t.poll(CTRL2_G, 0xFF, c2, 1))
                    .and_then(|t| t.poll(CTRL3_C, 0xFF, CTRL3_VALUE, 1))
                    .and_then(|t| t.read(&[STATUS_REG], DATA)))
            }
        }
    }

    fn resume(&mut self, result: TxResult<'_>) -> Step {
        match (self.state, result) {
            (State::Closed | State::Idle, _) => {
                fail(ErrorKind::Internal, "no transaction was asked for")
            }
            (State::Reading, TxResult::GaveUp(_)) => {
                self.settle();
                fail(
                    ErrorKind::ConfigLost,
                    "a configuration register no longer holds what was written",
                )
            }
            (State::ChipId, TxResult::Bytes(&[CHIP_ID])) => {
                self.state = State::Configure;
                let (c1, c2) = (self.options.ctrl1(), self.options.ctrl2());
                run(BusTransaction::new()
                    .write(&[CTRL3_C, 0x01])
                    .and_then(|t| t.sleep_ms(2))
                    .and_then(|t| t.write(&[CTRL3_C, CTRL3_VALUE]))
                    .and_then(|t| t.write(&[CTRL1_XL, c1]))
                    .and_then(|t| t.write(&[CTRL2_G, c2]))
                    // Turn-on: the gyroscope takes 35 ms and then one period
                    // of the slowest rate (38.5 ms at 26 Hz). The status bits
                    // say that a sample exists, not that it has settled.
                    .and_then(|t| t.sleep_ms(100)))
            }
            (State::ChipId, TxResult::Bytes(&[_])) => {
                self.settle();
                fail(ErrorKind::WrongChip, "WHO_AM_I is not 0x6C")
            }
            (State::Configure, TxResult::None) => {
                self.open = true;
                self.state = State::Idle;
                Step::Opened
            }
            (State::Reading, TxResult::Bytes(bytes)) => self.reading(bytes),
            (_, TxResult::Bytes(bytes)) => self.malformed(bytes),
            (_, TxResult::None | TxResult::GaveUp(_)) => self.malformed(&[]),
        }
    }
}
