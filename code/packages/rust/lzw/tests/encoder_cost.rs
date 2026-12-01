//! SEC-002a: the encoder's cost must be linear in the input, and its output
//! must not change.
//!
//! The first encoder kept its dictionary as `HashMap<Vec<u8>, u16>` and asked
//! "is `w + [b]` known?" for every input byte, which hashes the *whole* current
//! prefix.  On redundant input the prefix grows by one byte per emitted code,
//! so the cost is the sum of the prefix lengths: a megabyte of zeros took
//! seconds, sixteen megabytes minutes.  `compress` has no error channel, so a
//! caller feeding it a large redundant file (or an attacker feeding one) could
//! not even bound the time.  The fix keys the dictionary by `(prefix code,
//! next byte)`, a constant-size key, so each input byte costs one lookup.
//!
//! Two things are tested here:
//!
//! 1. `compress` stays within the empirical ratio bound on redundant input. A fixed wall-clock bound
//!    cannot tell the two encoders apart on every runner (a debug build on a slow
//!    Windows runner took 12 s for the *linear* encoder; the old one needed about
//!    15 s for 4 MiB on a fast machine), so the test compares the encoder with
//!    itself: it times 256 KiB and 4 MiB of zeros (16x the input) and bounds the
//!    ratio. The ratio reduces dependence on absolute machine speed, but host
//!    load and profile still affect the result. Earlier measurements were near
//!    16 for the current encoder and 54 for the old prefix-hashing encoder; the
//!    threshold of 32 separates those workload observations, not all algorithms
//!    by complexity. Each size takes the minimum of several
//!    runs. The timing and reference tests share a test-local lock to prevent
//!    their work from overlapping; the lock does not isolate other processes.
//!    Every timed sample is retained so a failed comparison can be diagnosed.
//! 2. The output is byte for byte what the old algorithm produced.  The old
//!    encoder is kept below as `reference_compress`, written from CMP03 and
//!    deliberately simple, and compared on structured and seeded random inputs.
//!    The wire format is a contract with every other port, so "faster" must
//!    never mean "different".

use lzw::{compress, decompress};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Serialize the timing measurement with the reference test in this binary.
/// Poison recovery lets both tests report their own failures if one panics.
fn encoder_cost_test_guard() -> MutexGuard<'static, ()> {
    static TEST_LOCK: Mutex<()> = Mutex::new(());
    TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct Measurements {
    samples: Vec<Duration>,
    best: Duration,
    last_output_len: usize,
}

/// Time only each call to `compress(data)` and retain every elapsed sample.
fn measure(runs: usize, data: &[u8]) -> Measurements {
    let mut best = Duration::MAX;
    let mut last_output_len = 0;
    let mut samples = Vec::with_capacity(runs);
    for _ in 0..runs {
        let start = Instant::now();
        let packed = compress(data);
        let elapsed = start.elapsed();
        last_output_len = packed.len();
        best = best.min(elapsed);
        samples.push(elapsed);
        drop(packed);
    }
    Measurements {
        samples,
        best,
        last_output_len,
    }
}

#[test]
fn compress_of_redundant_input_is_linear_time() {
    let _guard = encoder_cost_test_guard();
    const SMALL: usize = 256 * 1024;
    const LARGE: usize = 16 * SMALL; // 4 MiB
    let small = measure(5, &vec![0u8; SMALL]);
    let large = measure(2, &vec![0u8; LARGE]);
    // Clamp the divisor so a coarse clock cannot divide by zero.
    let ratio = large.best.as_secs_f64() / small.best.as_secs_f64().max(1e-6);
    let diagnostics = format!(
        "small samples={:?}, small min={:?}; large samples={:?}, large min={:?}; \
         ratio={ratio:.3}; final large output={} bytes",
        small.samples, small.best, large.samples, large.best, large.last_output_len
    );
    assert!(
        large.last_output_len < 16 * 1024,
        "zeros compress below 16 KiB; {diagnostics}"
    );
    assert!(
        ratio < 32.0,
        "16x the input must take less than 32x the minimum time; {diagnostics}"
    );
}

/// CMP03 section "Encoding Algorithm", transcribed directly: a dictionary of
/// byte strings, a growing prefix `w`, and the bit packing of the wire format.
fn reference_compress(data: &[u8]) -> Vec<u8> {
    fn put(out: &mut Vec<u8>, buf: &mut u64, n: &mut u32, code: u32, size: u32) {
        *buf |= (code as u64) << *n;
        *n += size;
        while *n >= 8 {
            out.push((*buf & 0xFF) as u8);
            *buf >>= 8;
            *n -= 8;
        }
    }
    let mut dict: HashMap<Vec<u8>, u32> = (0u32..256).map(|b| (vec![b as u8], b)).collect();
    let (mut out, mut buf, mut n) = (Vec::new(), 0u64, 0u32);
    let (mut next_code, mut size) = (258u32, 9u32);
    put(&mut out, &mut buf, &mut n, 256, size);
    let mut w: Vec<u8> = Vec::new();
    for &b in data {
        w.push(b);
        if !dict.contains_key(&w) {
            w.pop();
            put(&mut out, &mut buf, &mut n, dict[&w], size);
            if next_code < 65536 {
                let mut e = w.clone();
                e.push(b);
                dict.insert(e, next_code);
                next_code += 1;
                if next_code > (1 << size) && size < 16 {
                    size += 1;
                }
            } else {
                put(&mut out, &mut buf, &mut n, 256, size);
                dict = (0u32..256).map(|b| (vec![b as u8], b)).collect();
                next_code = 258;
                size = 9;
            }
            w = vec![b];
        }
    }
    if !w.is_empty() {
        put(&mut out, &mut buf, &mut n, dict[&w], size);
    }
    put(&mut out, &mut buf, &mut n, 257, size);
    if n > 0 {
        out.push((buf & 0xFF) as u8);
    }
    let mut stream = (data.len() as u32).to_be_bytes().to_vec();
    stream.extend_from_slice(&out);
    stream
}

/// Small deterministic xorshift generator (no dependencies).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

#[test]
fn output_is_byte_identical_to_the_reference_encoder() {
    let _guard = encoder_cost_test_guard();
    let mut rng = Rng(0x1D2B_3C4D_5E6F_7081);
    let mut inputs: Vec<Vec<u8>> = vec![
        vec![],
        vec![0],
        b"TOBEORNOTTOBEORTOBEORNOT".to_vec(),
        vec![7; 3000],
        (0..=255u8).collect(),
        (0..70_000u32).map(|i| (i % 251) as u8).collect(),
    ];
    // Random inputs over alphabets of 2, 4, 16 and 256 symbols, lengths up to
    // about 2000 (matches and dictionary growth occur).
    for i in 0..120 {
        let len = (rng.next() % 2000) as usize;
        let alphabet = [2u64, 4, 16, 256][i % 4];
        inputs.push((0..len).map(|_| (rng.next() % alphabet) as u8).collect());
    }
    // One input long enough to fill the 65,536-entry dictionary and trigger
    // the mid-stream CLEAR_CODE reset (random bytes fill it in ~70 KB).
    inputs.push((0..300_000).map(|_| (rng.next() % 256) as u8).collect());

    for data in &inputs {
        let got = compress(data);
        assert_eq!(
            got,
            reference_compress(data),
            "wire format changed for a {}-byte input",
            data.len()
        );
        assert_eq!(
            decompress(&got).unwrap(),
            *data,
            "round trip for a {}-byte input",
            data.len()
        );
    }
}
