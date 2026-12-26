//! Radio types, as data (RAD01 section 5.3), and interferers (5.4).
//!
//! **The constants are illustrative.** The airtime formulas and channel
//! frequencies are RAD01's. Turnaround, noise floor, sensitivity, capture
//! margin, clear-channel threshold, the 802.15.4 channel width and the error
//! tables have not been checked against any standard.

use crate::air::MAX_TIME;
use crate::AirError;

/// A slice of spectrum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Channel {
    /// Centre frequency.
    pub center_khz: u32,
    /// Width.
    pub width_khz: u32,
}

impl Channel {
    /// IEEE 802.15.4 channel 11 to 26 at 2.4 GHz.
    pub fn ieee802154(k: u8) -> Option<Self> {
        (11..=26).contains(&k).then(|| Self {
            center_khz: 2_405_000 + 5_000 * u32::from(k - 11),
            width_khz: 2_000,
        })
    }

    /// Bluetooth LE radio-frequency channel 0 to 39 (2402 to 2480 MHz).
    pub fn ble_rf(k: u8) -> Option<Self> {
        (k < 40).then(|| Self {
            center_khz: 2_402_000 + 2_000 * u32::from(k),
            width_khz: 2_000,
        })
    }

    /// Wi-Fi channel 1 to 13 at 2.4 GHz, 20 MHz wide.
    pub fn wifi_2ghz(k: u8) -> Option<Self> {
        (1..=13).contains(&k).then(|| Self {
            center_khz: 2_407_000 + 5_000 * u32::from(k),
            width_khz: 20_000,
        })
    }

    /// How many kHz two channels share.
    pub(crate) fn overlap_khz(self, other: Self) -> u32 {
        let low = |c: Self| c.center_khz.saturating_sub(c.width_khz / 2);
        let high = |c: Self| c.center_khz.saturating_add(c.width_khz / 2);
        high(self)
            .min(high(other))
            .saturating_sub(low(self).max(low(other)))
    }
}

/// How long a frame of `n` bytes is on the air.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Airtime {
    /// `(overhead + n) * byte_ns`.
    Linear {
        /// Preamble and header, counted in bytes.
        overhead_bytes: u32,
        /// Nanoseconds per byte.
        byte_ns: u32,
    },
    /// `20 us + 4 us * ceil((22 + 8n) / bits_per_symbol) + extension`.
    Ofdm {
        /// Data bits per symbol (NDBPS).
        bits_per_symbol: u32,
        /// 6,000 on 2.4 GHz (the signal extension), 0 on 5 GHz.
        extension_ns: u32,
    },
}

impl Airtime {
    /// Nanoseconds for `n` bytes.
    pub fn of(self, n: usize) -> u64 {
        let n = n as u64;
        match self {
            Self::Linear {
                overhead_bytes,
                byte_ns,
            } => (u64::from(overhead_bytes).saturating_add(n)).saturating_mul(u64::from(byte_ns)),
            Self::Ofdm {
                bits_per_symbol,
                extension_ns,
            } => {
                // Saturating: `n` is the caller's and may be anything.
                let bits = n.saturating_mul(8).saturating_add(22);
                let symbols = bits.div_ceil(u64::from(bits_per_symbol.max(1)));
                symbols
                    .saturating_mul(4_000)
                    .saturating_add(20_000)
                    .saturating_add(u64::from(extension_ns))
            }
        }
    }

    /// When byte `i` of a frame starts, from the start of the frame.
    pub(crate) fn byte_start(self, i: usize) -> u64 {
        let i = i as u64;
        match self {
            Self::Linear {
                overhead_bytes,
                byte_ns,
            } => (u64::from(overhead_bytes) + i) * u64::from(byte_ns),
            Self::Ofdm {
                bits_per_symbol, ..
            } => 20_000 + (16 + 8 * i) * 4_000 / u64::from(bits_per_symbol.max(1)),
        }
    }
}

/// Everything about one radio type. Radios decode only frames of an equal
/// profile on their own channel; all others are interference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    /// The airtime formula.
    pub airtime: Airtime,
    /// The longest frame, 1 to 4,096 bytes.
    pub max_frame: u16,
    /// Time to switch between receiving and sending.
    pub turnaround_ns: u32,
    /// The weakest signal received, in hundredths of a dBm.
    pub sensitivity_cdbm: i32,
    /// The noise added to every sum.
    pub noise_cdbm: i32,
    /// How far above the sum a signal must stand, in hundredths of a dB.
    pub capture_cdb: u32,
    /// The channel counts as busy from this level.
    pub cca_cdbm: i32,
    /// `(bound, ppb)`, bounds ascending: below `bound` dB of signal to
    /// interference each byte is damaged with probability `ppb` parts per
    /// billion. The first matching row wins; none means no damage.
    pub errors: &'static [(u8, u32)],
}

/// Illustrative: damage grows as the ratio falls.
const ERRORS: &[(u8, u32)] = &[(4, 200_000_000), (7, 20_000_000), (10, 100_000)];

impl Profile {
    const fn linear(overhead_bytes: u32, byte_ns: u32, max_frame: u16, turnaround_ns: u32) -> Self {
        Self {
            airtime: Airtime::Linear {
                overhead_bytes,
                byte_ns,
            },
            max_frame,
            turnaround_ns,
            sensitivity_cdbm: -9_500,
            noise_cdbm: -11_000,
            capture_cdb: 300,
            cca_cdbm: -8_000,
            errors: ERRORS,
        }
    }

    /// IEEE 802.15.4 O-QPSK at 2.4 GHz.
    pub const fn ieee802154() -> Self {
        Self::linear(6, 32_000, 127, 192_000)
    }

    /// Bluetooth LE 1M; `n` is the PDU payload.
    pub const fn ble_1m() -> Self {
        Self::linear(10, 8_000, 255, 150_000)
    }

    /// Bluetooth LE 2M.
    pub const fn ble_2m() -> Self {
        Self::linear(11, 4_000, 255, 150_000)
    }

    /// Wi-Fi OFDM with `bits_per_symbol` (24 is 6 Mbit/s).
    pub const fn wifi_ofdm(bits_per_symbol: u32, two_ghz: bool) -> Self {
        let mut profile = Self::linear(0, 0, 2_346, 16_000);
        profile.airtime = Airtime::Ofdm {
            bits_per_symbol,
            extension_ns: if two_ghz { 6_000 } else { 0 },
        };
        profile
    }

    pub(crate) fn check(&self) -> Result<(), AirError> {
        let sound = (1..=4_096).contains(&self.max_frame)
            && self.turnaround_ns <= 10_000_000
            && self.capture_cdb <= 3_000
            && (-20_000..=0).contains(&self.sensitivity_cdbm)
            && (-20_000..=0).contains(&self.noise_cdbm)
            && (-20_000..=0).contains(&self.cca_cdbm)
            && self.airtime.of(1) > 0
            && self.airtime.of(usize::from(self.max_frame)) <= 50_000_000;
        match sound {
            true => Ok(()),
            false => Err(AirError::InvalidValue),
        }
    }
}

/// The shortest period or slot: it bounds the work of one long reception.
const MIN_SLOT_NS: u64 = 10_000;

/// When an interferer emits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pattern {
    /// Always.
    Constant,
    /// On for the first `on_ns` of every `period_ns`.
    Periodic {
        /// Time on in each period.
        on_ns: u64,
        /// At least 10,000 and below 2^63.
        period_ns: u64,
    },
    /// Each slot is on or off by a seeded draw.
    Bursty {
        /// At least 10,000 and below 2^63.
        slot_ns: u64,
        /// Chance that a slot is on, in parts per billion.
        on_ppb: u32,
    },
}

impl Pattern {
    pub(crate) fn check(&self) -> Result<(), AirError> {
        // Below the end of time, so that an edge cannot pass `u64::MAX`.
        let length =
            |ns: u64| ns >= MIN_SLOT_NS && ((ns < MAX_TIME) | flawed!(accepts_endless_periods));
        let sound = match *self {
            Self::Constant => true,
            Self::Periodic { on_ns, period_ns } => length(period_ns) && on_ns <= period_ns,
            Self::Bursty { slot_ns, on_ppb } => length(slot_ns) && on_ppb <= 1_000_000_000,
        };
        match sound {
            true => Ok(()),
            false => Err(AirError::InvalidValue),
        }
    }
}
