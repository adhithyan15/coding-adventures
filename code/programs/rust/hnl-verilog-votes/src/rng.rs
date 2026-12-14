//! # A seeded generator (xorshift64*)
//!
//! The corpus must be the same bytes on every machine, so the random netlists
//! and random stimulus come from this fixed generator and a fixed seed.  It is
//! Vigna's xorshift64* with the usual constants: three shifts and one
//! multiplication.  It is *not* a source of cryptographic randomness and is
//! not used as one.

/// The generator state: any non-zero 64-bit value.
pub struct Rng(u64);

impl Rng {
    /// Seed it.  A zero seed would be a fixed point, so it is replaced.
    pub fn new(seed: u64) -> Self {
        Rng(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    /// The next 64 bits.
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A value in `0..n` (`n > 0`).  The modulo bias is irrelevant here.
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() >> 11) as usize % n
    }

    /// `true` with probability `num / den`.
    pub fn chance(&mut self, num: usize, den: usize) -> bool {
        self.below(den) < num
    }

    /// A fair coin.
    pub fn bit(&mut self) -> bool {
        self.next_u64() >> 63 == 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_stream() {
        let mut a = Rng::new(7);
        let mut b = Rng::new(7);
        for _ in 0..50 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        assert_ne!(Rng::new(7).next_u64(), Rng::new(8).next_u64());
    }

    #[test]
    fn zero_seed_is_replaced() {
        let mut z = Rng::new(0);
        assert_ne!(z.next_u64(), 0);
    }

    #[test]
    fn below_and_chance_stay_in_range() {
        let mut r = Rng::new(3);
        for _ in 0..200 {
            assert!(r.below(5) < 5);
        }
        assert!((0..100).any(|_| r.chance(1, 2)));
        assert!((0..100).any(|_| !r.chance(1, 2)));
        assert!((0..100).any(|_| r.bit()));
        assert!((0..100).any(|_| !r.bit()));
    }
}
