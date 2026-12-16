//! Shared helpers: a tiny seeded generator (no dependencies) and state builders.
#![allow(dead_code)]

use ingotg1_isa::state::{ArrayScalar, LaneScalar};

/// xorshift64*: deterministic, good enough for a sweep.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn byte(&mut self) -> u8 {
        (self.next() >> 24) as u8
    }
    pub fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 16) % n
    }
    pub fn flag(&mut self) -> bool {
        self.next() >> 40 & 1 == 1
    }
}

/// A random ("dirty") array state: registers are not cleared per group.
pub fn random_state(rng: &mut Rng) -> ArrayScalar {
    let mut s = ArrayScalar::default();
    for l in s.lanes.iter_mut() {
        *l = LaneScalar {
            r: [rng.byte(), rng.byte(), rng.byte(), rng.byte()],
            moff: rng.flag(),
            c: rng.byte() & 63,
            d: rng.byte() & 63,
        };
    }
    s.done = rng.flag();
    s
}
