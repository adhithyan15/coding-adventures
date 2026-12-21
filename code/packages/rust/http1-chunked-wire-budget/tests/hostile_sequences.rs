//! Hostile-sequence harness for [`Http1ChunkedWireBudget`] (backlog H2).
//!
//! Twin of the body-budget harness: a u128 model must agree with the
//! implementation on Ok/Err, exact wire counters, and exact error
//! variants over 30k seeded random cases, plus scale tests (1M tiny
//! advances) and usize-edge corners. std-only xorshift64*.

use http1_chunked_wire_budget::{
    Http1ChunkedWireBudget, Http1ChunkedWireBudgetError, Http1ChunkedWireLimit,
};

/// Deterministic xorshift64* (seed != 0).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// usize skewed toward edges: 0, 1, small, MAX-1, MAX, and uniform.
    fn edge_usize(&mut self) -> usize {
        match self.next() % 8 {
            0 => 0,
            1 => 1,
            2 => (self.next() % 256) as usize,
            3 => usize::MAX,
            4 => usize::MAX - 1,
            5 => usize::MAX - (self.next() % 1024) as usize,
            6 => (self.next() % 4096) as usize,
            _ => self.next() as usize,
        }
    }

    fn small_limit(&mut self) -> usize {
        match self.next() % 6 {
            0 => 0,
            1 => 1,
            2 => (self.next() % 8) as usize,
            3 => (self.next() % 257) as usize,
            4 => usize::MAX,
            _ => (self.next() % 100_000) as usize,
        }
    }
}

/// Reference semantics in u128: zero, then platform overflow, then limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModelOutcome {
    Ok { bytes: u128 },
    Err(Http1ChunkedWireBudgetError),
}

fn model_advance(consumed: u128, max: u128, size: u128) -> ModelOutcome {
    use Http1ChunkedWireBudgetError::{WireBudgetExceeded, WireLengthOverflow, ZeroLengthAdvance};
    use ModelOutcome::{Err, Ok};
    if size == 0 {
        return Err(ZeroLengthAdvance);
    }
    let next = consumed + size;
    if next > usize::MAX as u128 {
        return Err(WireLengthOverflow);
    }
    if next > max {
        return Err(WireBudgetExceeded);
    }
    Ok { bytes: next }
}

fn run_case(seed: u64, max: usize, sizes: &[usize]) {
    let mut budget = Http1ChunkedWireBudget::new(Http1ChunkedWireLimit::new(max));
    let mut m_bytes = 0u128;
    for (step, &size) in sizes.iter().enumerate() {
        let expected = model_advance(m_bytes, max as u128, size as u128);
        match (budget.advance(size), expected) {
            (Ok(next), ModelOutcome::Ok { bytes }) => {
                assert_eq!(
                    next.accounted_wire_bytes() as u128,
                    bytes,
                    "seed {seed} step {step}: bytes"
                );
                assert_eq!(
                    next.remaining_wire_bytes() as u128,
                    max as u128 - bytes,
                    "seed {seed} step {step}: remaining"
                );
                budget = next;
                m_bytes = bytes;
            }
            (Err(actual), ModelOutcome::Err(expected)) => {
                assert_eq!(actual, expected, "seed {seed} step {step}: variant");
                return;
            }
            (actual, expected) => {
                panic!("seed {seed} step {step}: impl {actual:?} != model {expected:?}")
            }
        }
    }
}

#[test]
fn model_agrees_over_seeded_hostile_sequences() {
    let mut rng = Rng(0xF15E_EDCA_750D);
    for case in 0..30_000u64 {
        let max = rng.small_limit();
        let len = (rng.next() % 48) as usize + 1;
        let sizes: Vec<usize> = (0..len).map(|_| rng.edge_usize()).collect();
        run_case(case, max, &sizes);
    }
}

#[test]
fn million_tiny_advances_trip_bytes_not_count() {
    // The wire budget has no count dimension: 1M 1-byte advances must
    // die exactly when cumulative bytes pass the limit.
    let mut budget = Http1ChunkedWireBudget::new(Http1ChunkedWireLimit::new(1000));
    for i in 0..1_000_000usize {
        match budget.advance(1) {
            Ok(next) => budget = next,
            Err(Http1ChunkedWireBudgetError::WireBudgetExceeded) => {
                assert_eq!(i, 1000, "byte limit must trip exactly at advance 1001");
                return;
            }
            Err(other) => panic!("expected WireBudgetExceeded, got {other:?} at advance {i}"),
        }
    }
    panic!("1M tiny advances never tripped the byte limit");
}

#[test]
fn usize_max_corners_are_exact() {
    let budget = Http1ChunkedWireBudget::new(Http1ChunkedWireLimit::new(usize::MAX))
        .advance(usize::MAX)
        .expect("MAX advance within MAX limit");
    assert_eq!(budget.accounted_wire_bytes(), usize::MAX);
    assert_eq!(budget.remaining_wire_bytes(), 0);
    let err = budget.advance(1).unwrap_err();
    assert_eq!(err, Http1ChunkedWireBudgetError::WireLengthOverflow);
    let budget = Http1ChunkedWireBudget::new(Http1ChunkedWireLimit::new(usize::MAX - 1))
        .advance(usize::MAX - 1)
        .expect("MAX-1 within limit");
    let err = budget.advance(1).unwrap_err();
    assert_eq!(err, Http1ChunkedWireBudgetError::WireBudgetExceeded);
    let budget = Http1ChunkedWireBudget::new(Http1ChunkedWireLimit::new(0));
    let err = budget.advance(1).unwrap_err();
    assert_eq!(err, Http1ChunkedWireBudgetError::WireBudgetExceeded);
}

#[test]
fn error_display_strings_are_stable() {
    use Http1ChunkedWireBudgetError::*;
    assert_eq!(
        ZeroLengthAdvance.to_string(),
        "HTTP chunked wire accounting requires a positive length"
    );
    assert_eq!(
        WireLengthOverflow.to_string(),
        "HTTP chunked wire length overflows the platform size"
    );
    assert_eq!(
        WireBudgetExceeded.to_string(),
        "HTTP chunked transfer exceeds its wire-byte limit"
    );
}
