//! Deterministic SplitMix64 PRNG matching `coding_adventures_test_bootstrap::prng::SplitMix64`.
//!
//! Used for reproducible humanization jitter and random arpeggiator ordering.
//! Never relies on OS entropy or global mutable state (`capabilities: []`).

/// Deterministic 64-bit SplitMix64 PRNG (`state += 0x9e3779b97f4a7c15`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    /// Construct a generator from `seed`.
    #[inline]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Advance state and return the next 64-bit pseudo-random word.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Unbiased uniformly distributed integer in `0..n` for `n >= 1`.
    ///
    /// Uses Lemire/rejection-sampling threshold `(2^64 - n) % n == n.wrapping_neg() % n`
    /// so every remainder in `0..n` occurs with exact equal probability.
    pub fn bounded_u64(&mut self, n: u64) -> u64 {
        if n == 0 {
            return 0;
        }
        let threshold = n.wrapping_neg() % n;
        loop {
            let x = self.next_u64();
            if x >= threshold {
                return x % n;
            }
        }
    }

    /// Uniformly distributed signed integer in `[-capped, +capped]`
    /// where `capped = max_abs.min(i64::MAX as u64)`.
    ///
    /// Uses `u128` span `(capped * 2) + 1` so `r - capped` never overflows
    /// or wraps `i64` (**CWE-190 / CWE-681**).
    pub fn signed_range(&mut self, max_abs: u64) -> i64 {
        if max_abs == 0 {
            return 0;
        }
        let capped = max_abs.min(i64::MAX as u64);
        let span = u128::from(capped) * 2 + 1;
        let r = if span <= u128::from(u64::MAX) {
            u128::from(self.bounded_u64(span as u64))
        } else {
            self.bounded_u128(span)
        };
        (r as i128 - i128::from(capped)) as i64
    }

    fn bounded_u128(&mut self, n: u128) -> u128 {
        let threshold = n.wrapping_neg() % n;
        loop {
            let hi = u128::from(self.next_u64());
            let lo = u128::from(self.next_u64());
            let x = (hi << 64) | lo;
            if x >= threshold {
                return x % n;
            }
        }
    }
}
