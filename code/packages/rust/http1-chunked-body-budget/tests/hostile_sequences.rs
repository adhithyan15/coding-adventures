//! Hostile-sequence harness for [`Http1ChunkedBodyBudget`] (backlog H2).
//!
//! The hand-written suite pins single boundaries; this file pins
//! ADVERSARIAL SEQUENCES: a u128 model (obviously-correct reference
//! semantics) must agree with the implementation on Ok/Err, exact
//! counters, and exact error variants over 30k seeded random cases,
//! plus scale tests (1M tiny chunks) and usize-edge corners. std-only
//! xorshift64* — deterministic, no new dependencies.

use http1_chunked_body_budget::{
    Http1ChunkedBodyBudget, Http1ChunkedBodyBudgetError, Http1ChunkedBodyLimits,
};

/// Deterministic xorshift64* (seed != 0). Good enough for adversarial
/// shapes; reproducibility matters, statistical quality does not.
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

/// Reference semantics in u128 (cannot overflow): the documented
/// check order — zero, then count, then length-overflow, then limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModelOutcome {
    Ok { bytes: u128, count: u128 },
    Err(Http1ChunkedBodyBudgetError),
}

fn model_advance(
    bytes: u128,
    count: u128,
    max_bytes: u128,
    max_chunks: u128,
    size: u128,
) -> ModelOutcome {
    use Http1ChunkedBodyBudgetError::{
        DecodedBodyTooLarge, DecodedLengthOverflow, TooManyChunks, ZeroSizedDataChunk,
    };
    use ModelOutcome::{Err, Ok};
    if size == 0 {
        return Err(ZeroSizedDataChunk);
    }
    let next_count = count + 1;
    if next_count > max_chunks {
        return Err(TooManyChunks);
    }
    let next_bytes = bytes + size;
    if next_bytes > usize::MAX as u128 {
        return Err(DecodedLengthOverflow);
    }
    if next_bytes > max_bytes {
        return Err(DecodedBodyTooLarge);
    }
    Ok {
        bytes: next_bytes,
        count: next_count,
    }
}

fn run_case(seed: u64, max_bytes: usize, max_chunks: usize, sizes: &[usize]) {
    let limits = Http1ChunkedBodyLimits::new(max_bytes, max_chunks);
    let mut budget = Http1ChunkedBodyBudget::new(limits);
    let (mut m_bytes, mut m_count) = (0u128, 0u128);
    for (step, &size) in sizes.iter().enumerate() {
        let expected = model_advance(
            m_bytes,
            m_count,
            max_bytes as u128,
            max_chunks as u128,
            size as u128,
        );
        match (budget.advance(size), expected) {
            (Ok(next), ModelOutcome::Ok { bytes, count }) => {
                assert_eq!(
                    next.decoded_body_bytes() as u128,
                    bytes,
                    "seed {seed} step {step}: bytes"
                );
                assert_eq!(
                    next.non_terminal_chunk_count() as u128,
                    count,
                    "seed {seed} step {step}: count"
                );
                // Remaining counters must stay exact too (const subtraction).
                assert_eq!(
                    next.remaining_decoded_body_bytes() as u128,
                    max_bytes as u128 - bytes,
                    "seed {seed} step {step}: remaining bytes"
                );
                assert_eq!(
                    next.remaining_non_terminal_chunks() as u128,
                    max_chunks as u128 - count,
                    "seed {seed} step {step}: remaining chunks"
                );
                budget = next;
                m_bytes = bytes;
                m_count = count;
            }
            (Err(actual), ModelOutcome::Err(expected)) => {
                assert_eq!(actual, expected, "seed {seed} step {step}: variant");
                return; // Terminal: budget is consumed; sequence ends here.
            }
            (actual, expected) => {
                panic!("seed {seed} step {step}: impl {actual:?} != model {expected:?}")
            }
        }
    }
}

#[test]
fn model_agrees_over_seeded_hostile_sequences() {
    let mut rng = Rng(0x00C4_0ECA_FE5E_ED1F);
    for case in 0..30_000u64 {
        let max_bytes = rng.small_limit();
        let max_chunks = rng.small_limit();
        let len = (rng.next() % 48) as usize + 1;
        let sizes: Vec<usize> = (0..len).map(|_| rng.edge_usize()).collect();
        run_case(case, max_bytes, max_chunks, &sizes);
    }
}

#[test]
fn million_tiny_chunks_trip_count_not_bytes() {
    // Framing amplification: 1M individually-acceptable 1-byte chunks
    // must die on the COUNT limit with bytes far below it — and must
    // do so without panic, wrap, or slowdown.
    let limits = Http1ChunkedBodyLimits::new(usize::MAX, 1000);
    let mut budget = Http1ChunkedBodyBudget::new(limits);
    for i in 0..1_000_000usize {
        match budget.advance(1) {
            Ok(next) => budget = next,
            Err(Http1ChunkedBodyBudgetError::TooManyChunks) => {
                assert_eq!(i, 1000, "count limit must trip exactly at advance 1001");
                return;
            }
            Err(other) => panic!("expected TooManyChunks, got {other:?} at advance {i}"),
        }
    }
    panic!("1M tiny chunks never tripped the count limit");
}

#[test]
fn usize_max_corners_are_exact() {
    // MAX chunk against MAX limit: single advance consumes everything.
    let limits = Http1ChunkedBodyLimits::new(usize::MAX, usize::MAX);
    let budget = Http1ChunkedBodyBudget::new(limits)
        .advance(usize::MAX)
        .expect("MAX chunk within MAX limits");
    assert_eq!(budget.decoded_body_bytes(), usize::MAX);
    assert_eq!(budget.remaining_decoded_body_bytes(), 0);
    // One more byte overflows the platform length (not merely the limit).
    let err = budget.advance(1).unwrap_err();
    assert_eq!(err, Http1ChunkedBodyBudgetError::DecodedLengthOverflow);
    // MAX-1 accumulation + 1 more byte: limit trip, not overflow.
    let limits = Http1ChunkedBodyLimits::new(usize::MAX - 1, usize::MAX);
    let budget = Http1ChunkedBodyBudget::new(limits)
        .advance(usize::MAX - 1)
        .expect("MAX-1 within limit");
    let err = budget.advance(1).unwrap_err();
    assert_eq!(err, Http1ChunkedBodyBudgetError::DecodedBodyTooLarge);
    // Zero limits reject everything, including size 1 (count first).
    let limits = Http1ChunkedBodyLimits::new(0, 0);
    let budget = Http1ChunkedBodyBudget::new(limits);
    let err = budget.advance(1).unwrap_err();
    assert_eq!(err, Http1ChunkedBodyBudgetError::TooManyChunks);
}

#[test]
fn error_display_strings_are_stable() {
    use Http1ChunkedBodyBudgetError::*;
    assert_eq!(
        ZeroSizedDataChunk.to_string(),
        "zero-sized HTTP data chunk is terminal framing"
    );
    assert_eq!(
        TooManyChunks.to_string(),
        "HTTP chunked body exceeds its non-terminal chunk limit"
    );
    assert_eq!(
        DecodedLengthOverflow.to_string(),
        "HTTP decoded body length overflows the platform size"
    );
    assert_eq!(
        DecodedBodyTooLarge.to_string(),
        "HTTP decoded body exceeds its byte limit"
    );
}
