//! Physical scenarios: what the world around a sensor is doing.
//!
//! A scenario is written in physical units ("temperature ramps from 20 °C to
//! 30 °C over one minute, with a little noise"), never in register values. The
//! part models turn it into raw register values.
//!
//! Randomness is *computed*, not stored: [`noise`] hashes a seed and some
//! indices, so asking twice gives the same answer and nothing has to remember
//! what was drawn before.

/// A pseudo-random 64-bit value for `(seed, stream, index)`.
///
/// This is the SplitMix64 finaliser. It is not cryptographic; it only needs to
/// look scattered and be the same on every machine.
pub fn noise(seed: u64, stream: u64, index: u64) -> u64 {
    let mut z = seed
        .wrapping_add(stream.wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_add(index.wrapping_mul(0xBF58_476D_1CE4_E5B9))
        .wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A value that ramps linearly from `from` to `to` over `over_us`, then holds,
/// plus uniform noise in `-noise..=noise`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signal {
    pub from: i32,
    pub to: i32,
    pub over_us: u64,
    pub noise: i32,
}

impl Signal {
    /// A value that never changes.
    pub const fn constant(value: i32) -> Self {
        Self::ramp(value, value, 0)
    }

    /// A ramp that starts at time zero.
    pub const fn ramp(from: i32, to: i32, over_us: u64) -> Self {
        Self {
            from,
            to,
            over_us,
            noise: 0,
        }
    }

    /// The same signal with noise added.
    pub const fn with_noise(mut self, noise: i32) -> Self {
        self.noise = noise;
        self
    }

    /// The value at time `t_us`, for noise sample number `index` of `stream`.
    pub fn at(&self, t_us: u64, seed: u64, stream: u64, index: u64) -> i32 {
        let base = if self.over_us == 0 || t_us >= self.over_us {
            i64::from(self.to)
        } else {
            let span = i128::from(self.to) - i128::from(self.from);
            let step = span * i128::from(t_us) / i128::from(self.over_us);
            i64::from(self.from) + step as i64
        };
        let wobble = if self.noise > 0 {
            let width = 2 * u64::from(self.noise.unsigned_abs()) + 1;
            (noise(seed, stream, index) % width) as i64 - i64::from(self.noise)
        } else {
            0
        };
        (base + wobble).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    }
}
