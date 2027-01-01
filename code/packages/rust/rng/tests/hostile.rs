//! Attack-shaped arguments: extreme seeds and ranges. The crate reads no
//! untrusted bytes, so there is no fuzz target; these pin the edges where the
//! span arithmetic could overflow or divide by zero.

use rng::{Lcg, Pcg32, Xorshift64};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Ranges whose span is 1, about 2^32, about 2^63 and exactly 2^64.
const RANGES: [(i64, i64); 9] = [
    (0, 0),
    (i64::MIN, i64::MIN),
    (i64::MAX, i64::MAX),
    (0, u32::MAX as i64),
    (0, 1 << 32),
    (-1, 1 << 32),
    (i64::MIN, 0),
    (i64::MIN, i64::MAX - 1),
    (i64::MIN, i64::MAX),
];

#[test]
fn extreme_seeds_and_ranges_stay_in_range() {
    for seed in [0, 1, u64::MAX, 1 << 63] {
        let mut lcg = Lcg::new(seed);
        let mut xor = Xorshift64::new(seed);
        let mut pcg = Pcg32::new(seed);
        for (min, max) in RANGES {
            for _ in 0..200 {
                for v in [
                    lcg.next_int_in_range(min, max),
                    xor.next_int_in_range(min, max),
                    pcg.next_int_in_range(min, max),
                ] {
                    assert!((min..=max).contains(&v), "{seed} {min}..={max}: {v}");
                }
            }
        }
    }
}

/// An empty range is a caller bug and is refused loudly, not answered.
#[test]
fn a_reversed_range_panics() {
    let mut g = Pcg32::new(1);
    let result = catch_unwind(AssertUnwindSafe(|| g.next_int_in_range(1, 0)));
    assert!(result.is_err());
}
