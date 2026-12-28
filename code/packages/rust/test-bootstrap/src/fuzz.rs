//! # Coverage-Guided Fuzz Engine (VER06)
//!
//! Level 2 coverage-guided fuzz testing engine providing a deterministic mutator
//! algebra, 65,536-bit coverage bitmap feedback, seed energy scheduling, crash
//! deduplication via normalized FNV-1a stack hashing, crashing input minimization,
//! closed failure vocabulary, and privacy-preserving TAP reporting.
//!
//! There are two ways to run a campaign. [`fuzz_target`] trusts the target:
//! a panic fails the surrounding test, and a hang hangs it.
//! [`fuzz_target_guarded`] does not: it captures panics and enforces optional
//! [`Budgets`] (see "Guarded execution" below).
//!
//! Conforms to specification `code/specs/VER06-coverage-guided-fuzz-engine.md`.

use std::cell::Cell;
use std::collections::HashSet;
use std::num::NonZeroUsize;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use crate::counting_alloc;
use crate::prng::{fnv1a64, SplitMix64};

// --- Closed Failure Vocabulary (VER06 §5.1, §6) -----------------------------

pub const FID_FUZZ_CRASH: &str = "fuzz-crash";
pub const FID_FUZZ_TIMEOUT: &str = "fuzz-timeout";
pub const FID_FUZZ_OOM: &str = "fuzz-oom";
pub const FID_FUZZ_LEAK: &str = "fuzz-leak";
pub const FID_FUZZ_PANIC: &str = "fuzz-panic";

/// Check if a failure ID is in the closed fuzz vocabulary (VER06 §5.1).
pub fn is_registered_failure_id(id: &str) -> bool {
    matches!(
        id,
        FID_FUZZ_CRASH | FID_FUZZ_TIMEOUT | FID_FUZZ_OOM | FID_FUZZ_LEAK | FID_FUZZ_PANIC
    )
}

// --- Mutator Algebra (VER06 §3) ---------------------------------------------

/// Invert `count` consecutive bits starting at `bit_offset` modulo total bit length.
///
/// If `data` is empty, returns an empty vector.
///
/// The positions wrap around the buffer, so once `count` exceeds the number
/// of bits every bit is flipped `count / total_bits` times and the first
/// `count % total_bits` bits (from the start offset) once more. Only the
/// parity of those flips matters, so the work is O(len), never O(count): the
/// obvious `for i in 0..count` loop never terminates for `count = usize::MAX`,
/// which a corpus entry may legitimately name.
pub fn bit_flip(data: &[u8], bit_offset: usize, count: usize) -> Vec<u8> {
    if data.is_empty() {
        return Vec::new();
    }
    let mut buf = data.to_vec();
    let total_bits = buf.len() * 8;
    let base = bit_offset % total_bits;
    let full_cycles = count / total_bits;
    let remainder = count % total_bits;
    for step in 0..total_bits {
        let flips = full_cycles + usize::from(step < remainder);
        if flips % 2 == 1 {
            let pos = (base + step) % total_bits;
            buf[pos / 8] ^= 1 << (pos % 8);
        }
    }
    buf
}

/// Invert `count` consecutive bytes via XOR 0xFF starting at `byte_offset`
/// modulo total byte length.
///
/// If `data` is empty, returns an empty vector. Wrap-around is handled by
/// parity exactly as in [`bit_flip`], so a huge `count` costs O(len).
pub fn byte_flip(data: &[u8], byte_offset: usize, count: usize) -> Vec<u8> {
    if data.is_empty() {
        return Vec::new();
    }
    let mut buf = data.to_vec();
    let total_bytes = buf.len();
    let base = byte_offset % total_bytes;
    let full_cycles = count / total_bytes;
    let remainder = count % total_bytes;
    for step in 0..total_bytes {
        let flips = full_cycles + usize::from(step < remainder);
        if flips % 2 == 1 {
            buf[(base + step) % total_bytes] ^= 0xFF;
        }
    }
    buf
}

/// Add signed `delta` modulo `2^(8 * width)` to integer at `byte_offset`.
///
/// Supports widths 1, 2, 4, and 8 bytes in "little" or "big" endianness.
/// If `data.len() < width`, returns a copy of `data` unchanged.
pub fn byte_arithmetic(
    data: &[u8],
    byte_offset: usize,
    delta: i64,
    width: usize,
    endian: &str,
) -> Vec<u8> {
    if data.len() < width {
        return data.to_vec();
    }
    let mut buf = data.to_vec();
    let offset = byte_offset % (buf.len() - width + 1);
    let is_little = endian != "big";

    match width {
        1 => {
            let val = buf[offset];
            buf[offset] = val.wrapping_add(delta as u8);
        }
        2 => {
            let slice: [u8; 2] = buf[offset..offset + 2].try_into().unwrap();
            let val = if is_little {
                u16::from_le_bytes(slice)
            } else {
                u16::from_be_bytes(slice)
            };
            let new_val = val.wrapping_add(delta as u16);
            let bytes = if is_little {
                new_val.to_le_bytes()
            } else {
                new_val.to_be_bytes()
            };
            buf[offset..offset + 2].copy_from_slice(&bytes);
        }
        4 => {
            let slice: [u8; 4] = buf[offset..offset + 4].try_into().unwrap();
            let val = if is_little {
                u32::from_le_bytes(slice)
            } else {
                u32::from_be_bytes(slice)
            };
            let new_val = val.wrapping_add(delta as u32);
            let bytes = if is_little {
                new_val.to_le_bytes()
            } else {
                new_val.to_be_bytes()
            };
            buf[offset..offset + 4].copy_from_slice(&bytes);
        }
        8 => {
            let slice: [u8; 8] = buf[offset..offset + 8].try_into().unwrap();
            let val = if is_little {
                u64::from_le_bytes(slice)
            } else {
                u64::from_be_bytes(slice)
            };
            let new_val = val.wrapping_add(delta as u64);
            let bytes = if is_little {
                new_val.to_le_bytes()
            } else {
                new_val.to_be_bytes()
            };
            buf[offset..offset + 8].copy_from_slice(&bytes);
        }
        _ => {}
    }
    buf
}

/// Overwrite `width` bytes at `byte_offset` with boundary interest value `val`.
///
/// Supports widths 1, 2, 4, and 8 bytes in "little" or "big" endianness.
/// If `data.len() < width`, returns a copy of `data` unchanged.
pub fn boundary_insert(
    data: &[u8],
    byte_offset: usize,
    width: usize,
    val: u64,
    endian: &str,
) -> Vec<u8> {
    if data.len() < width {
        return data.to_vec();
    }
    let mut buf = data.to_vec();
    let offset = byte_offset % (buf.len() - width + 1);
    let is_little = endian != "big";

    match width {
        1 => {
            buf[offset] = val as u8;
        }
        2 => {
            let bytes = if is_little {
                (val as u16).to_le_bytes()
            } else {
                (val as u16).to_be_bytes()
            };
            buf[offset..offset + 2].copy_from_slice(&bytes);
        }
        4 => {
            let bytes = if is_little {
                (val as u32).to_le_bytes()
            } else {
                (val as u32).to_be_bytes()
            };
            buf[offset..offset + 4].copy_from_slice(&bytes);
        }
        8 => {
            let bytes = if is_little {
                val.to_le_bytes()
            } else {
                val.to_be_bytes()
            };
            buf[offset..offset + 8].copy_from_slice(&bytes);
        }
        _ => {}
    }
    buf
}

/// Delete `length` bytes at `offset % len(data)`.
///
/// Clamps length to the remaining buffer size. If `data` is empty or `length == 0`,
/// returns `data` unchanged.
pub fn block_delete(data: &[u8], offset: usize, length: usize) -> Vec<u8> {
    if data.is_empty() || length == 0 {
        return data.to_vec();
    }
    let actual_offset = offset % data.len();
    let actual_length = length.min(data.len() - actual_offset);
    let mut out = Vec::with_capacity(data.len() - actual_length);
    out.extend_from_slice(&data[..actual_offset]);
    out.extend_from_slice(&data[actual_offset + actual_length..]);
    out
}

/// Insert `insert_bytes` at `offset % (len(data) + 1)`.
///
/// If `data` is empty, returns a copy of `insert_bytes`.
pub fn block_insert(data: &[u8], offset: usize, insert_bytes: &[u8]) -> Vec<u8> {
    if data.is_empty() {
        return insert_bytes.to_vec();
    }
    let actual_offset = offset % (data.len() + 1);
    let mut out = Vec::with_capacity(data.len() + insert_bytes.len());
    out.extend_from_slice(&data[..actual_offset]);
    out.extend_from_slice(insert_bytes);
    out.extend_from_slice(&data[actual_offset..]);
    out
}

/// Duplicate `length` bytes starting at `src_offset` and insert them at `dst_offset`.
///
/// Clamps copied length to buffer boundary. If `data` is empty or `length == 0`,
/// returns `data` unchanged.
pub fn block_duplicate(
    data: &[u8],
    src_offset: usize,
    length: usize,
    dst_offset: usize,
) -> Vec<u8> {
    if data.is_empty() || length == 0 {
        return data.to_vec();
    }
    let actual_src = src_offset % data.len();
    let actual_len = length.min(data.len() - actual_src);
    let chunk = &data[actual_src..actual_src + actual_len];
    let actual_dst = dst_offset % (data.len() + 1);

    let mut out = Vec::with_capacity(data.len() + actual_len);
    out.extend_from_slice(&data[..actual_dst]);
    out.extend_from_slice(chunk);
    out.extend_from_slice(&data[actual_dst..]);
    out
}

/// Splice prefix of `target` before `target_split` with suffix of `donor` from `donor_split`.
pub fn splice(target: &[u8], donor: &[u8], target_split: usize, donor_split: usize) -> Vec<u8> {
    let t_split = target_split.min(target.len());
    let d_split = donor_split.min(donor.len());
    let mut out = Vec::with_capacity(t_split + (donor.len() - d_split));
    out.extend_from_slice(&target[..t_split]);
    out.extend_from_slice(&donor[d_split..]);
    out
}

/// Deterministic compound mutation sequence using SplitMix64 PRNG (VER06 §3.7).
///
/// Executes `steps` mutator invocations chosen by `rng.bounded(7)`.
pub fn mutate_sequence(data: &[u8], seed: u64, steps: usize) -> Vec<u8> {
    let mut rng = SplitMix64::new(seed);
    let mut current = data.to_vec();

    for _ in 0..steps {
        if current.is_empty() {
            current.push(0);
        }
        let op_choice = rng.bounded(7);
        match op_choice {
            0 => {
                let bit_off = rng.bounded((current.len() * 8) as u64) as usize;
                current = bit_flip(&current, bit_off, 1);
            }
            1 => {
                let byte_off = rng.bounded(current.len() as u64) as usize;
                current = byte_flip(&current, byte_off, 1);
            }
            2 => {
                const DELTAS: [i64; 6] = [-35, -8, -1, 1, 8, 35];
                let delta = DELTAS[rng.bounded(DELTAS.len() as u64) as usize];
                let byte_off = rng.bounded(current.len() as u64) as usize;
                current = byte_arithmetic(&current, byte_off, delta, 1, "little");
            }
            3 => {
                const INTEREST: [u64; 5] = [0, 1, 127, 128, 255];
                let val = INTEREST[rng.bounded(INTEREST.len() as u64) as usize];
                let byte_off = rng.bounded(current.len() as u64) as usize;
                current = boundary_insert(&current, byte_off, 1, val, "little");
            }
            4 => {
                if current.len() > 1 {
                    let max_del = (current.len() / 2).max(1);
                    let del_len = 1 + rng.bounded(max_del as u64) as usize;
                    let off = rng.bounded(current.len() as u64) as usize;
                    current = block_delete(&current, off, del_len);
                }
            }
            5 => {
                let ins_byte = [rng.bounded(256) as u8];
                let off = rng.bounded((current.len() + 1) as u64) as usize;
                current = block_insert(&current, off, &ins_byte);
            }
            _ => {
                if current.len() > 1 {
                    let max_dup = (current.len() / 2).max(1);
                    let dup_len = 1 + rng.bounded(max_dup as u64) as usize;
                    let src_off = rng.bounded(current.len() as u64) as usize;
                    let dst_off = rng.bounded((current.len() + 1) as u64) as usize;
                    current = block_duplicate(&current, src_off, dup_len, dst_off);
                }
            }
        }
    }
    current
}

// --- Corpus Admission & Coverage Bitmap (VER06 §4) ---------------------------

/// Pure check whether `trace_edges` discovers any novel edge absent from `existing_edges`.
///
/// Returns `(admitted, new_edges_count)`.
pub fn corpus_admit(existing_edges: &[usize], trace_edges: &[usize]) -> (bool, usize) {
    let existing: HashSet<usize> = existing_edges.iter().copied().collect();
    let mut unique_new = HashSet::new();
    for &edge in trace_edges {
        if !existing.contains(&edge) {
            unique_new.insert(edge);
        }
    }
    if !unique_new.is_empty() {
        (true, unique_new.len())
    } else {
        (false, 0)
    }
}

pub const COVERAGE_MAP_SIZE: usize = 65536;
pub const COVERAGE_BYTES: usize = COVERAGE_MAP_SIZE / 8; // 8192

/// Shared 65,536-bit execution coverage bitmap (VER06 §4.1).
#[derive(Clone)]
pub struct CoverageBitmap {
    bytes: [u8; COVERAGE_BYTES],
}

impl Default for CoverageBitmap {
    fn default() -> Self {
        Self::new()
    }
}

impl CoverageBitmap {
    /// Allocate an empty coverage bitmap with 0 edges covered.
    pub fn new() -> Self {
        CoverageBitmap {
            bytes: [0u8; COVERAGE_BYTES],
        }
    }

    /// Record that edge `edge` (modulo 65,536) was executed.
    pub fn record_edge(&mut self, edge: usize) {
        let e = edge % COVERAGE_MAP_SIZE;
        self.bytes[e / 8] |= 1 << (e % 8);
    }

    /// Check whether edge `edge` has been covered.
    pub fn has_edge(&self, edge: usize) -> bool {
        let e = edge % COVERAGE_MAP_SIZE;
        (self.bytes[e / 8] & (1 << (e % 8))) != 0
    }

    /// Admit execution trace edges: updates bitmap with unseen edges.
    ///
    /// Returns `(has_new, count_new)`.
    pub fn admit_trace(&mut self, trace: &[usize]) -> (bool, usize) {
        let mut count_new = 0;
        for &edge in trace {
            let e = edge % COVERAGE_MAP_SIZE;
            let byte_idx = e / 8;
            let bit_mask = 1 << (e % 8);
            if (self.bytes[byte_idx] & bit_mask) == 0 {
                self.bytes[byte_idx] |= bit_mask;
                count_new += 1;
            }
        }
        (count_new > 0, count_new)
    }

    /// Every covered edge, ascending. Skips all-zero bytes, so a sparse map
    /// costs far less than probing each of the 65,536 bits (the engine calls
    /// this once per target execution).
    pub fn covered_edges(&self) -> Vec<usize> {
        let mut edges = Vec::new();
        for (index, &byte) in self.bytes.iter().enumerate() {
            if byte != 0 {
                for bit in 0..8 {
                    if byte & (1 << bit) != 0 {
                        edges.push(index * 8 + bit);
                    }
                }
            }
        }
        edges
    }

    /// Total number of distinct covered edges.
    pub fn count(&self) -> usize {
        self.bytes.iter().map(|&b| b.count_ones() as usize).sum()
    }

    /// Merge cumulative coverage from another bitmap.
    pub fn merge(&mut self, other: &CoverageBitmap) {
        for (dst, src) in self.bytes.iter_mut().zip(other.bytes.iter()) {
            *dst |= *src;
        }
    }
}

// --- Crash Deduplication & Privacy-Preserving TAP (VER06 §5, VER00 §7.3) -----

/// Compute 8-hex-digit normalized crash signature hash (VER06 §5.2).
///
/// Hashes `kind:frame_1:frame_2:...` with FNV-1a 64-bit and formats lower 32 bits.
pub fn crash_signature(kind: &str, frames: &[&str]) -> String {
    let mut raw = String::from(kind);
    raw.push(':');
    raw.push_str(&frames.join(":"));
    let h = fnv1a64(raw.as_bytes());
    format!("{:08x}", (h & 0xFFFF_FFFF) as u32)
}

/// Check if two crash reports share an identical normalized signature.
pub fn is_duplicate_crash(
    kind_a: &str,
    frames_a: &[&str],
    kind_b: &str,
    frames_b: &[&str],
) -> bool {
    crash_signature(kind_a, frames_a) == crash_signature(kind_b, frames_b)
}

/// Format privacy-preserving TAP failure line (VER00 §7.3 / VER06 §5.2).
///
/// Contains NO raw input bytes: only target ID, failure vocabulary ID, and sig hash.
///
/// Each argument is reduced to the characters its grammar allows (ids:
/// `[A-Za-z0-9._/-]`; the hash: lowercase hex), every other character becoming
/// `_`. Without that, a target id containing a newline would let a caller
/// forge a second TAP line (`ok 2 - forged`) inside "an opaque closed token".
/// Well-formed arguments are untouched, so the pinned fuzz-v1 vectors hold.
pub fn format_tap_failure(
    test_num: usize,
    target_id: &str,
    failure_id: &str,
    sig_hash: &str,
) -> String {
    fn token(text: &str, allowed: fn(char) -> bool) -> String {
        text.chars()
            .map(|c| if allowed(c) { c } else { '_' })
            .collect()
    }
    let id_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-');
    format!(
        "not ok {test_num} - {} [{}:{}]",
        token(target_id, id_char),
        token(failure_id, id_char),
        token(sig_hash, |c| matches!(c, '0'..='9' | 'a'..='f')),
    )
}

// --- Energy Scheduling (VER06 §4.3) -----------------------------------------

/// Compute power schedule energy (mutation budget) for a corpus seed.
///
/// energy(S) = base_energy * (1 + new_edges / total_edges) / sqrt(len)
pub fn calculate_energy(
    base_energy: usize,
    seed_len: usize,
    new_edges: usize,
    total_edges: usize,
) -> usize {
    let base = base_energy.max(1) as f64;
    let edge_bonus = if total_edges > 0 {
        1.0 + (new_edges as f64 / total_edges as f64)
    } else {
        1.0
    };
    let len_factor = (seed_len.max(1) as f64).sqrt();
    let energy = (base * edge_bonus) / len_factor;
    (energy.round() as usize).max(1)
}

// --- Crash Minimization & Engine Runner (VER06 §5.3, §7) ---------------------

/// Outcome of a single target invocation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FuzzOutcome {
    Pass,
    Crash { kind: String, frames: Vec<String> },
    Timeout,
    Oom,
}

/// Configuration options for a bounded fuzz campaign.
#[derive(Clone, Debug)]
pub struct FuzzOptions {
    pub max_iterations: usize,
    pub seed: u64,
    pub max_input_len: usize,
    pub base_energy: usize,
}

impl Default for FuzzOptions {
    fn default() -> Self {
        FuzzOptions {
            max_iterations: 1000,
            seed: 42,
            max_input_len: 4096,
            base_energy: 10,
        }
    }
}

/// Deduplicated crash record.
///
/// Its `Debug` form is hand-written so that the raw crashing input never
/// reaches a log (VER00 §7.3): `assert!(report.is_clean(), "{report:?}")` is
/// the most natural line to write, and it must be safe. The `signature` is the
/// opaque token to quote; read `minimal_input` directly to reproduce locally.
#[derive(Clone)]
pub struct CrashRecord {
    pub signature: String,
    pub kind: String,
    pub frames: Vec<String>,
    pub minimal_input: Vec<u8>,
    pub hits: usize,
}

impl std::fmt::Debug for CrashRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CrashRecord")
            .field("signature", &self.signature)
            .field("kind", &self.kind)
            .field("frames", &self.frames)
            .field("minimal_input", &format_args!("<redacted>"))
            .field("hits", &self.hits)
            .finish()
    }
}

/// Summary report returned after a bounded fuzzing run.
#[derive(Clone, Debug)]
pub struct FuzzReport {
    /// Mutation iterations executed (initial-corpus triage is not counted).
    pub iterations: usize,
    pub admitted_seeds: usize,
    pub total_edges: usize,
    pub crashes: Vec<CrashRecord>,
    /// Executions (triage included) that returned [`FuzzOutcome::Timeout`].
    /// Before the audit these were silently dropped: a target that timed out
    /// on every input produced a report indistinguishable from a clean run.
    pub timeouts: usize,
    /// Executions (triage included) that returned [`FuzzOutcome::Oom`].
    pub ooms: usize,
}

impl FuzzReport {
    /// Can this report be read as "the campaign found nothing"?
    ///
    /// Only if at least one mutation iteration ran and no execution, triage
    /// included, crashed, timed out or ran out of memory. A campaign that never
    /// got past triage (every seed crashed or timed out, or
    /// `max_iterations == 0`) fuzzed nothing and is never clean.
    pub fn is_clean(&self) -> bool {
        self.iterations > 0 && self.crashes.is_empty() && self.timeouts == 0 && self.ooms == 0
    }
}

/// Minimize a crashing input while preserving its exact crash signature (VER06 §5.3).
///
/// 1. Tries block deletion of chunks (halving chunk sizes).
/// 2. Tries byte zeroing / normalization on individual non-essential bytes.
pub fn minimize_crashing_input<F>(input: &[u8], target_sig: &str, mut test_fn: F) -> Vec<u8>
where
    F: FnMut(&[u8]) -> FuzzOutcome,
{
    minimize_while(input, |candidate| match test_fn(candidate) {
        FuzzOutcome::Crash { kind, frames } => {
            let frame_refs: Vec<&str> = frames.iter().map(String::as_str).collect();
            if crash_signature(&kind, &frame_refs) == target_sig {
                Probe::Fails
            } else {
                Probe::Passes
            }
        }
        _ => Probe::Passes,
    })
}

/// What the minimizer is told about one candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Probe {
    /// The candidate still fails the same way: keep it and go on shrinking.
    Fails,
    /// It does not: discard it and try the next one.
    Passes,
    /// The search is over (out of probes, out of time): return what is held
    /// now and build no further candidate.
    ///
    /// Answering `Passes` for ever would give the same result, but the
    /// minimizer would still build every remaining candidate, and each is a
    /// copy of the input: about `2 * n * n` bytes copied for an `n`-byte
    /// input to learn nothing. Seeds are not truncated, so `n` can be large.
    Stop,
}

/// The minimizer itself: shrink `input` while `still_fails` holds. A crash, a
/// timeout and an OOM differ only in what "still fails" means, so they share
/// the two passes of [`minimize_crashing_input`] and ask in the same order.
fn minimize_while(input: &[u8], mut ask: impl FnMut(&[u8]) -> Probe) -> Vec<u8> {
    let mut current = input.to_vec();
    if current.is_empty() {
        return current;
    }

    // Start at half the input, but never below one byte: with a one-byte
    // input `len / 2` is 0 and the empty input would never be tried.
    let mut chunk_size = (current.len() / 2).max(1);
    while chunk_size > 0 {
        let mut offset = 0;
        while offset < current.len() {
            let actual_len = chunk_size.min(current.len() - offset);
            let mut candidate = Vec::with_capacity(current.len() - actual_len);
            candidate.extend_from_slice(&current[..offset]);
            candidate.extend_from_slice(&current[offset + actual_len..]);

            match ask(&candidate) {
                Probe::Fails => {
                    current = candidate;
                    continue;
                }
                Probe::Passes => {}
                Probe::Stop => return current,
            }
            offset += chunk_size;
        }
        chunk_size /= 2;
    }

    // Pass 2: byte zeroing
    for i in 0..current.len() {
        if current[i] == 0 {
            continue;
        }
        let original_byte = current[i];
        current[i] = 0;
        match ask(&current) {
            Probe::Fails => {}
            Probe::Passes => current[i] = original_byte,
            Probe::Stop => {
                current[i] = original_byte;
                return current;
            }
        }
    }

    current
}

/// Record one crash into `crashes`, deduplicating by signature (VER06 §5.2).
///
/// A signature seen before only increments `hits` (keeping the shorter input);
/// a new one is minimized (VER06 §5.3) with `probe`, which re-runs the target
/// on a candidate, before being stored.
///
/// With `shrink` false ([`Policy::no_shrink`]) a new crash is stored as found
/// and the minimizer is not entered, so `probe` is never called and no
/// candidate is built.
///
/// Returns `false` if the crash was new but `max_records` distinct crashes are
/// already held, so it was neither minimized nor stored.
fn record_crash<P>(
    crashes: &mut Vec<CrashRecord>,
    kind: String,
    frames: Vec<String>,
    input: Vec<u8>,
    max_records: Option<NonZeroUsize>,
    shrink: bool,
    mut probe: P,
) -> bool
where
    P: FnMut(&[u8]) -> FuzzOutcome,
{
    let frame_refs: Vec<&str> = frames.iter().map(String::as_str).collect();
    let signature = crash_signature(&kind, &frame_refs);
    if let Some(existing) = crashes.iter_mut().find(|c| c.signature == signature) {
        existing.hits += 1;
        if input.len() < existing.minimal_input.len() {
            existing.minimal_input = input;
        }
    } else if max_records.is_some_and(|max| crashes.len() >= max.get()) {
        return false;
    } else {
        let minimal_input = if shrink {
            minimize_crashing_input(&input, &signature, &mut probe)
        } else {
            input
        };
        crashes.push(CrashRecord {
            signature,
            kind,
            frames,
            minimal_input,
            hits: 1,
        });
    }
    true
}

/// The input that made a guarded execution time out or run out of memory.
///
/// A crash has a [`CrashRecord`]; a hang used to have only a count, which says
/// that *some* input hung and not which. [`GuardedReport`] keeps one witness
/// for timeouts and one for OOMs.
///
/// Like [`CrashRecord`], its `Debug` form never shows the input (VER00 §7.3);
/// read `minimal_input` directly to reproduce locally.
#[derive(Clone)]
pub struct HangWitness {
    /// The smallest input found so far that fails this way.
    pub minimal_input: Vec<u8>,
    /// True only if the minimizer ran and stopped by itself. False when it was
    /// not run ([`Budgets::hang_shrink_probes`] is 0), when it ran out of
    /// probes or of wall-clock time, or when a shorter input found later
    /// replaced the witness: a smaller failing input may then exist. Stopping
    /// by itself does not prove that none does.
    pub shrink_complete: bool,
}

impl std::fmt::Debug for HangWitness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HangWitness")
            .field("minimal_input", &format_args!("<redacted>"))
            .field("shrink_complete", &self.shrink_complete)
            .finish()
    }
}

/// Keep one witness for a kind of hang: the first input minimized, then any
/// shorter input seen later (which is kept as found).
///
/// `same` is the outcome being witnessed. `probe` re-runs the target on a
/// candidate, or returns `None` if the campaign may run nothing more. At most
/// `probes` candidates are tried. When the count is spent, or `probe` answers
/// `None`, the minimizer is told to stop ([`Probe::Stop`]): it returns what it
/// holds without building or asking about another candidate.
///
/// ```text
///   probes = 3, input = [5; 64], only the full length hangs
///   candidate [5; 32]  -> probe 1: passes
///   candidate [5; 32]' -> probe 2: passes
///   candidate [5; 48]  -> probe 3: passes
///   candidate ...      -> not run: the search was cut, shrink_complete = false
/// ```
fn keep_hang_witness<P>(
    slot: &mut Option<HangWitness>,
    input: Vec<u8>,
    same: &FuzzOutcome,
    probes: usize,
    mut probe: P,
) where
    P: FnMut(&[u8]) -> Option<FuzzOutcome>,
{
    if let Some(witness) = slot {
        if input.len() < witness.minimal_input.len() {
            witness.minimal_input = input;
            witness.shrink_complete = false;
        }
        return;
    }
    // With no probes the minimizer is not entered at all, so a target that
    // returns `Timeout` by hand is called exactly as often as before.
    let mut cut = probes == 0;
    let mut left = probes;
    let minimal_input = if cut {
        input
    } else {
        minimize_while(&input, |candidate| {
            if left == 0 {
                cut = true;
                return Probe::Stop;
            }
            left -= 1;
            match probe(candidate) {
                Some(outcome) if outcome == *same => Probe::Fails,
                Some(_) => Probe::Passes,
                None => {
                    cut = true;
                    Probe::Stop
                }
            }
        })
    };
    *slot = Some(HangWitness {
        minimal_input,
        shrink_complete: !cut,
    });
}

/// Re-run the target on a minimization candidate. The answer is `None`, and
/// nothing runs, if the campaign shrinks nothing ([`Policy::no_shrink`]) or
/// its time is up.
fn probe_once<F, S>(
    policy: Policy,
    target: &mut F,
    expired: &mut S,
    data: &[u8],
) -> Option<FuzzOutcome>
where
    F: FnMut(&[u8], &mut CoverageBitmap) -> FuzzOutcome,
    S: FnMut() -> bool,
{
    // `no_shrink` is asked first: a campaign that shrinks nothing must not
    // read the clock for a probe it will not run.
    if policy.no_shrink || expired() {
        None
    } else {
        Some(target(data, &mut CoverageBitmap::new()))
    }
}

/// What only a guarded campaign asks of [`run_campaign`]. The default asks for
/// nothing, and that is [`fuzz_target`].
#[derive(Clone, Copy, Default)]
struct Policy {
    /// [`Budgets::max_crash_records`].
    max_records: Option<NonZeroUsize>,
    /// [`Budgets::hang_shrink_probes`].
    hang_shrink_probes: usize,
    /// [`Budgets::private_inputs`]: run no minimization probe of any kind.
    no_shrink: bool,
}

/// What a campaign found that [`FuzzReport`] has no field for.
#[derive(Default)]
struct Extras {
    /// Crashing executions `max_records` left unrecorded.
    unrecorded: usize,
    timeout_witness: Option<HangWitness>,
    oom_witness: Option<HangWitness>,
}

/// Seed entry held in the active corpus.
#[derive(Clone, Debug)]
pub struct CorpusSeed {
    pub data: Vec<u8>,
    pub new_edges: usize,
    pub generation: usize,
}

/// Run a coverage-guided fuzz campaign over `initial_corpus` seeds (VER06 §7).
pub fn fuzz_target<F>(initial_corpus: &[Vec<u8>], opts: &FuzzOptions, target: F) -> FuzzReport
where
    F: FnMut(&[u8], &mut CoverageBitmap) -> FuzzOutcome,
{
    // No deadline: the campaign is bounded by `max_iterations` alone.
    run_campaign(initial_corpus, opts, Policy::default(), target, || false).0
}

/// The campaign shared by [`fuzz_target`] and [`fuzz_target_guarded`].
///
/// `expired` is asked before every seed, every mutation and every
/// minimization probe. It never draws from the PRNG, so a campaign that is
/// not stopped is byte-for-byte the same whoever runs it.
///
/// Also returns the [`Extras`] that only a guarded campaign reports.
fn run_campaign<F, S>(
    initial_corpus: &[Vec<u8>],
    opts: &FuzzOptions,
    policy: Policy,
    mut target: F,
    mut expired: S,
) -> (FuzzReport, Extras)
where
    F: FnMut(&[u8], &mut CoverageBitmap) -> FuzzOutcome,
    S: FnMut() -> bool,
{
    let mut rng = SplitMix64::new(opts.seed);
    let mut cumulative_coverage = CoverageBitmap::new();
    let mut corpus: Vec<CorpusSeed> = Vec::new();
    let mut crashes: Vec<CrashRecord> = Vec::new();
    let (mut timeouts, mut ooms) = (0usize, 0usize);
    let mut extras = Extras::default();
    let max_records = policy.max_records;
    let shrink = !policy.no_shrink;
    let hang_probes = if policy.no_shrink {
        0
    } else {
        policy.hang_shrink_probes
    };

    // 1. Initial corpus triage
    let seeds = if initial_corpus.is_empty() {
        vec![vec![0u8; 1]]
    } else {
        initial_corpus.to_vec()
    };

    for seed in seeds {
        if expired() {
            break;
        }
        let mut step_coverage = CoverageBitmap::new();
        let outcome = target(&seed, &mut step_coverage);
        match outcome {
            FuzzOutcome::Pass => {
                let trace = step_coverage.covered_edges();
                let (has_new, new_count) = cumulative_coverage.admit_trace(&trace);
                if has_new || corpus.is_empty() {
                    corpus.push(CorpusSeed {
                        data: seed,
                        new_edges: new_count,
                        generation: 0,
                    });
                }
            }
            FuzzOutcome::Crash { kind, frames } => {
                let recorded = record_crash(
                    &mut crashes,
                    kind,
                    frames,
                    seed,
                    max_records,
                    shrink,
                    |data| {
                        // Past the deadline every candidate "passes", which makes
                        // the minimizer finish quickly and keep what it has.
                        probe_once(policy, &mut target, &mut expired, data)
                            .unwrap_or(FuzzOutcome::Pass)
                    },
                );
                extras.unrecorded += usize::from(!recorded);
            }
            FuzzOutcome::Timeout => {
                timeouts += 1;
                keep_hang_witness(
                    &mut extras.timeout_witness,
                    seed,
                    &FuzzOutcome::Timeout,
                    hang_probes,
                    |data| probe_once(policy, &mut target, &mut expired, data),
                );
            }
            FuzzOutcome::Oom => {
                ooms += 1;
                keep_hang_witness(
                    &mut extras.oom_witness,
                    seed,
                    &FuzzOutcome::Oom,
                    hang_probes,
                    |data| probe_once(policy, &mut target, &mut expired, data),
                );
            }
        }
    }

    // 2. Fuzzing loop
    let mut iterations = 0;
    while iterations < opts.max_iterations && !corpus.is_empty() && !expired() {
        let seed_idx = rng.bounded(corpus.len() as u64) as usize;
        let seed = corpus[seed_idx].clone();
        let total_cov = cumulative_coverage.count();
        let energy = calculate_energy(opts.base_energy, seed.data.len(), seed.new_edges, total_cov);

        for _ in 0..energy {
            if iterations >= opts.max_iterations || expired() {
                break;
            }
            iterations += 1;

            let mutation_steps = 1 + rng.bounded(4) as usize;
            let sub_seed = rng.next_u64();
            let mut candidate = mutate_sequence(&seed.data, sub_seed, mutation_steps);

            // Splicing with another seed if corpus > 1 and rng chooses
            if corpus.len() > 1 && rng.bounded(4) == 0 {
                let donor_idx = rng.bounded(corpus.len() as u64) as usize;
                let donor = &corpus[donor_idx].data;
                let t_split = rng.bounded((candidate.len() + 1) as u64) as usize;
                let d_split = rng.bounded((donor.len() + 1) as u64) as usize;
                candidate = splice(&candidate, donor, t_split, d_split);
            }

            if candidate.len() > opts.max_input_len {
                candidate.truncate(opts.max_input_len);
            }

            let mut step_cov = CoverageBitmap::new();
            let outcome = target(&candidate, &mut step_cov);

            match outcome {
                FuzzOutcome::Pass => {
                    let trace = step_cov.covered_edges();
                    let (has_new, new_count) = cumulative_coverage.admit_trace(&trace);
                    if has_new {
                        corpus.push(CorpusSeed {
                            data: candidate,
                            new_edges: new_count,
                            generation: seed.generation + 1,
                        });
                    }
                }
                FuzzOutcome::Crash { kind, frames } => {
                    let recorded = record_crash(
                        &mut crashes,
                        kind,
                        frames,
                        candidate,
                        max_records,
                        shrink,
                        |data| {
                            probe_once(policy, &mut target, &mut expired, data)
                                .unwrap_or(FuzzOutcome::Pass)
                        },
                    );
                    extras.unrecorded += usize::from(!recorded);
                }
                FuzzOutcome::Timeout => {
                    timeouts += 1;
                    keep_hang_witness(
                        &mut extras.timeout_witness,
                        candidate,
                        &FuzzOutcome::Timeout,
                        hang_probes,
                        |data| probe_once(policy, &mut target, &mut expired, data),
                    );
                }
                FuzzOutcome::Oom => {
                    ooms += 1;
                    keep_hang_witness(
                        &mut extras.oom_witness,
                        candidate,
                        &FuzzOutcome::Oom,
                        hang_probes,
                        |data| probe_once(policy, &mut target, &mut expired, data),
                    );
                }
            }
        }
    }

    let report = FuzzReport {
        iterations,
        admitted_seeds: corpus.len(),
        total_edges: cumulative_coverage.count(),
        crashes,
        timeouts,
        ooms,
    };
    (report, extras)
}

// --- Guarded execution: panics, hangs, runaway allocation (#22830) ----------
//
// A fuzzer exists to feed code inputs its author did not imagine, so the
// three worst things that can happen are exactly the ones a plain function
// call cannot report:
//
//   | the target ...        | plain call            | guarded call          |
//   |-----------------------|-----------------------|-----------------------|
//   | panics                | the whole test fails  | `Crash`, minimized    |
//   | loops forever         | the test hangs        | `Timeout` (steps)     |
//   | allocates far too much| nobody notices        | `Oom` (bytes)         |
//   | is merely very slow   | the campaign drags on | campaign stops (clock)|
//
// ## Why `catch_unwind`
//
// A Rust panic unwinds the stack frame by frame, and `catch_unwind` is the one
// safe place to stop it. Stopping it turns "the first bad input ends the run"
// into an ordinary finding that can be deduplicated and shrunk like any other.
//
// **The unwind-safety caveat.** A panic can leave the target's captured state
// half-updated. Rust's `UnwindSafe` marker would reject most stateful
// closures, so the engine asserts it (`AssertUnwindSafe`) and takes on the
// obligation to tell you what that means: after a panic, the *same* closure is
// called again, and it sees whatever the interrupted call left behind (a
// half-filled cache, a poisoned `Mutex`). Targets should build their state
// afresh for each input. This is a correctness-of-findings concern, not a
// memory-safety one.
//
// Not catchable at all: `panic = "abort"` builds, stack overflow, a failed
// allocation (the process aborts) and crashes inside foreign code.
//
// **What still reaches stderr.** The standard panic hook prints the panic
// message before unwinding starts, and a message may quote the input. The
// report never does, but the engine does not replace the process-global hook
// (that would be monkey patching the host). Keep input data out of panic
// messages in targets whose logs are public.
//
// ## Why budgets, and why they count rather than time
//
// A stopwatch gives a different answer on a loaded CI machine than on a
// laptop, so a "hang" found by time may never reproduce. A *step count* is a
// pure function of the input: the same input trips the same budget everywhere.
// The price is cooperation — the target (or the loop it drives) must call
// [`StepCounter::tick`]. Likewise the allocation budget counts bytes
// requested, read from [`counting_alloc`].

/// A monotonic clock supplied by the caller.
///
/// This library never reads host time itself (CLAUDE.md rules 17-18): an
/// application hands in `Instant`-backed code, a test hands in a fake that
/// advances however the test needs.
pub trait Clock {
    /// Milliseconds since an arbitrary fixed origin; never decreases.
    fn now_millis(&self) -> u64;
}

/// Optional limits for a guarded campaign. The default is no limits.
#[derive(Clone, Copy, Default)]
pub struct Budgets<'a> {
    /// Most [`StepCounter::tick`] calls one input may make. Exceeding it is
    /// [`FuzzOutcome::Timeout`].
    pub max_steps: Option<u64>,
    /// Most bytes one input may request from the heap on the calling thread,
    /// summed over all its allocations (frees are not credited back).
    /// Exceeding it is [`FuzzOutcome::Oom`]. Requires
    /// [`install_counting_allocator!`](crate::install_counting_allocator).
    pub max_alloc_bytes: Option<u64>,
    /// Most milliseconds the whole campaign may run, and the clock that
    /// measures them. Checked between executions: it cannot interrupt one
    /// that is stuck, which is what `max_steps` is for.
    pub wall_clock: Option<(u64, &'a dyn Clock)>,
    /// Most distinct crash signatures to keep and minimize. Further new ones
    /// are only counted, in [`GuardedReport::unrecorded_crashes`]. This bounds
    /// the cost of a target whose messages defeat deduplication. `None` (the
    /// default) keeps them all. Non-zero, so a capped campaign that crashed
    /// can never look clean.
    pub max_crash_records: Option<NonZeroUsize>,
    /// Most extra executions to spend shrinking each hang witness
    /// ([`GuardedReport::timeout_witness`], [`GuardedReport::oom_witness`]).
    /// `0` (the default) spends none: the witness is the input as found, and
    /// the target is called exactly as often as without this field. A hang is
    /// the expensive outcome (each probe may burn a whole step budget), which
    /// is why this is a count the caller chooses and not "until done".
    pub hang_shrink_probes: usize,
    /// The inputs are private: keep the process panic hook from echoing more
    /// than one of them. `false` (the default) changes nothing.
    ///
    /// The report never shows an input, but the engine does not own the panic
    /// hook, and the hook prints the message of every captured panic, which
    /// may quote the input. Minimization makes that much worse: each probe
    /// that panics hands the hook another candidate. So a private campaign
    ///
    /// 1. runs no minimization probe at all (crashes and hang witnesses are
    ///    kept as found, and `hang_shrink_probes` is ignored),
    /// 2. stops at the first panic that unwinds out of the target, however
    ///    that execution is classified (a target that swallows a budget trip
    ///    and then panics is a `Timeout`, and still ends the campaign), and
    /// 3. gives every captured panic the constant frame `msg:private`. The
    ///    signature is printed, and an unkeyed 32-bit hash of a message that
    ///    quotes the input would let a guessed input be confirmed from it.
    ///
    /// One panic therefore reaches the hook, once. The price: all panics of a
    /// private campaign share one signature, and nothing is minimal. A
    /// `Crash` the target *returns* keeps its own kind and frames (they are
    /// the target's tokens) and does not stop the campaign.
    ///
    /// **Not covered:** a panic the target catches itself and does not
    /// re-raise never reaches the engine, so it is neither counted nor a
    /// reason to stop, although the hook printed it. Keeping such panics out
    /// of a private campaign's log is the target's responsibility.
    pub private_inputs: bool,
}

/// Why a guarded campaign refused to start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuardError {
    /// An allocation budget was set but the binary has no counting allocator.
    /// Every input would have "allocated 0 bytes" and passed, so the engine
    /// refuses instead of reporting a check it cannot perform.
    AllocatorNotInstalled,
}

impl std::fmt::Display for GuardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GuardError::AllocatorNotInstalled => f.write_str(
                "allocation budget set but the counting allocator is not installed \
                 (add install_counting_allocator!() to the test binary)",
            ),
        }
    }
}

impl std::error::Error for GuardError {}

/// Which budget an execution blew.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Trip {
    Steps,
    Alloc,
}

/// The private panic payload that unwinds an over-budget target. Being a
/// type nothing else can name, it can never be confused with a real panic.
struct BudgetTrip;

/// The per-input step counter handed to a guarded target.
pub struct StepCounter {
    used: u64,
    max_steps: Option<u64>,
    /// `(bytes already allocated on this thread when the input began, limit)`.
    alloc: Option<(u64, u64)>,
    tripped: Option<Trip>,
    /// The budget tripped while a panic was already unwinding the target.
    tripped_while_unwinding: bool,
}

impl StepCounter {
    fn start(budgets: &Budgets<'_>) -> Self {
        StepCounter {
            used: 0,
            max_steps: budgets.max_steps,
            alloc: budgets
                .max_alloc_bytes
                .map(|limit| (counting_alloc::thread_stats().bytes_allocated, limit)),
            tripped: None,
            tripped_while_unwinding: false,
        }
    }

    fn over_alloc(&self) -> bool {
        self.alloc.is_some_and(|(start, limit)| {
            counting_alloc::thread_stats()
                .bytes_allocated
                .saturating_sub(start)
                > limit
        })
    }

    /// Count one unit of work. Call it once per loop iteration (or per
    /// instruction, for an interpreter).
    ///
    /// If this input is now over its step or allocation budget, `tick` does
    /// not return: it unwinds out of the target, so even a `loop {}` that
    /// ignores results is stopped. Use `resume_unwind` rather than `panic!`
    /// so the panic hook stays silent. A target that catches unwinds itself
    /// should re-raise them; the verdict is recorded either way.
    ///
    /// The one exception: called while the thread is already unwinding (from
    /// a drop guard, say), `tick` records the trip and returns. A second
    /// unwind from inside a destructor would abort the whole process.
    pub fn tick(&mut self) {
        self.used = self.used.saturating_add(1);
        let over = if self.max_steps.is_some_and(|max| self.used > max) {
            Some(Trip::Steps)
        } else if self.over_alloc() {
            Some(Trip::Alloc)
        } else {
            None
        };
        let unwinding = std::thread::panicking();
        if let (None, Some(trip)) = (self.tripped, over) {
            self.tripped = Some(trip);
            self.tripped_while_unwinding = unwinding;
        }
        if self.tripped.is_some() && !unwinding {
            resume_unwind(Box::new(BudgetTrip));
        }
    }

    /// Ticks counted so far for this input.
    pub fn used(&self) -> u64 {
        self.used
    }
}

/// Reduce a panic message to a signature frame.
///
/// Messages such as `index out of bounds: the len is 3 but the index is 7`
/// differ on every input although the defect is one. Numbers, runs of two or
/// more hex digits (hex dumps), quoted text and bracketed lists are therefore
/// collapsed to `#` before hashing, and only a 32-bit hash is kept, so no part
/// of a message (which may quote the input) appears in a report. The hex rule
/// also eats letters in ordinary words (`add` becomes `#`); wording still
/// tells most messages apart. The trade-off: two panic sites with messages of
/// the same shape share one signature, because the payload carries no
/// location.
fn panic_frame(message: &str) -> String {
    let mut shape = String::new();
    // The hex digits seen since the last other character.
    let mut run = String::new();
    // The closer we are skipping towards, if inside "..." or [...].
    let mut skipping: Option<char> = None;
    for c in message.chars() {
        match skipping {
            Some(close) if c == close => {
                skipping = None;
                shape.push(c);
            }
            Some(_) => {}
            None if c.is_ascii_hexdigit() => run.push(c),
            None => {
                end_hex_run(&mut shape, &mut run);
                shape.push(c);
                if c == '"' || c == '[' {
                    skipping = Some(if c == '[' { ']' } else { '"' });
                    shape.push('#');
                }
            }
        }
    }
    end_hex_run(&mut shape, &mut run);
    format!("msg:{:08x}", fnv1a64(shape.as_bytes()) & 0xFFFF_FFFF)
}

/// Append a finished hex run to `shape`: a single letter `a`-`f` is wording
/// and stays; a digit or anything longer is data and becomes `#`.
fn end_hex_run(shape: &mut String, run: &mut String) {
    if run.len() >= 2 || run.starts_with(|c: char| c.is_ascii_digit()) {
        if !shape.ends_with('#') {
            shape.push('#');
        }
    } else {
        shape.push_str(run);
    }
    run.clear();
}

/// Turn a caught panic into its signature frame and dispose of the payload.
///
/// `panic_any` accepts any type, including one whose `Drop` panics, which
/// would escape the guard from here. So the payload is dropped inside a second
/// `catch_unwind`, and if that panics too, its payload is leaked rather than
/// dropped: the chain stops there.
fn take_panic(payload: Box<dyn std::any::Any + Send>) -> String {
    let message = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("non-string panic payload");
    let frame = panic_frame(message);
    if let Err(second) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
        std::mem::forget(second);
    }
    frame
}

/// The frame of every captured panic in a private campaign
/// ([`Budgets::private_inputs`]). It cannot collide with a hashed frame, which
/// is `msg:` and eight hex digits.
const PRIVATE_PANIC_FRAME: &str = "msg:private";

/// Run one input under the budgets and classify what happened.
///
/// Precedence: a tripped budget, then a panic (or a returned `Crash`), then
/// the after-the-fact allocation check, then the target's own verdict. A
/// crash outranks "also used too much memory" because it is the more specific
/// finding and can be minimized.
///
/// `captured_panic` is set whenever a real panic unwound out of the target,
/// **whatever the outcome is classified as**, because that is when the process
/// panic hook has run. The classification and the hook are separate questions:
///
/// ```text
///   target: if catch_unwind(|| work(steps)).is_err() { panic!("failed on {input:?}") }
///
///   work ticks past the budget   -> BudgetTrip unwinds (silent, no hook)
///   target swallows it, panics   -> the hook prints the input
///   outcome                      -> Timeout (the trip came first)
///   captured_panic               -> true   (a private campaign must stop)
/// ```
///
/// Only the engine's own `BudgetTrip` payload is known not to have gone through
/// the hook; any other payload may have.
fn guarded_call<F>(
    target: &mut F,
    budgets: &Budgets<'_>,
    captured_panic: &Cell<bool>,
    input: &[u8],
    coverage: &mut CoverageBitmap,
) -> FuzzOutcome
where
    F: FnMut(&[u8], &mut CoverageBitmap, &mut StepCounter) -> FuzzOutcome,
{
    let mut steps = StepCounter::start(budgets);
    let result = catch_unwind(AssertUnwindSafe(|| target(input, coverage, &mut steps)));
    // Read the heap tally before the engine allocates anything of its own.
    let over_alloc = steps.over_alloc();
    let hook_may_have_run = matches!(&result, Err(payload) if !payload.is::<BudgetTrip>());
    if hook_may_have_run {
        captured_panic.set(true);
    }
    let result = result.map_err(take_panic);
    let crash = |frame: String| {
        let frame = if budgets.private_inputs {
            PRIVATE_PANIC_FRAME.to_string()
        } else {
            frame
        };
        FuzzOutcome::Crash {
            kind: "panic".into(),
            frames: vec![frame],
        }
    };

    match (steps.tripped, result) {
        // A real panic came first; the budget only tripped in its cleanup.
        (Some(_), Err(frame)) if steps.tripped_while_unwinding => crash(frame),
        (Some(Trip::Steps), _) => FuzzOutcome::Timeout,
        (Some(Trip::Alloc), _) => FuzzOutcome::Oom,
        (None, Err(frame)) => crash(frame),
        (None, Ok(found @ FuzzOutcome::Crash { .. })) => found,
        (None, Ok(_)) if over_alloc => FuzzOutcome::Oom,
        (None, Ok(outcome)) => outcome,
    }
}

/// What a guarded campaign found.
#[derive(Clone, Debug)]
pub struct GuardedReport {
    /// The ordinary campaign report.
    pub report: FuzzReport,
    /// True if the wall-clock budget ended the campaign (or cut a
    /// minimization short). `report.iterations` says how far it got.
    pub stopped_by_time: bool,
    /// Crashing executions not recorded because
    /// [`Budgets::max_crash_records`] was reached.
    pub unrecorded_crashes: usize,
    /// An input that timed out, if any execution did: the first one, shrunk
    /// with at most [`Budgets::hang_shrink_probes`] probes, or a shorter one
    /// found later.
    pub timeout_witness: Option<HangWitness>,
    /// The same for [`FuzzOutcome::Oom`].
    pub oom_witness: Option<HangWitness>,
}

impl GuardedReport {
    /// [`FuzzReport::is_clean`], and the campaign was not cut short by the
    /// clock. A run that stopped early has not shown what the options asked
    /// it to show. Prefer this to `self.report.is_clean()`.
    pub fn is_clean(&self) -> bool {
        self.report.is_clean() && !self.stopped_by_time
    }

    /// Opaque TAP failure lines (VER06 §6), numbered from 1: one per crash
    /// signature, then one each for timeouts and OOMs. No input bytes, panic
    /// text or frames appear in them.
    pub fn failure_lines(&self, target_id: &str) -> Vec<String> {
        let report = &self.report;
        let mut findings: Vec<(&str, String)> = report
            .crashes
            .iter()
            .map(|c| (FID_FUZZ_CRASH, c.signature.clone()))
            .collect();
        if report.timeouts > 0 {
            findings.push((FID_FUZZ_TIMEOUT, crash_signature("timeout", &[])));
        }
        if report.ooms > 0 {
            findings.push((FID_FUZZ_OOM, crash_signature("oom", &[])));
        }
        findings
            .iter()
            .enumerate()
            .map(|(i, (id, sig))| format_tap_failure(i + 1, target_id, id, sig))
            .collect()
    }
}

/// [`fuzz_target`] with panics captured and optional [`Budgets`] enforced.
///
/// ```
/// use coding_adventures_test_bootstrap::fuzz::{
///     fuzz_target_guarded, Budgets, FuzzOptions, FuzzOutcome,
/// };
///
/// let budgets = Budgets { max_steps: Some(1_000), ..Budgets::default() };
/// let found = fuzz_target_guarded(
///     &[vec![1, 2, 3]],
///     &FuzzOptions { max_iterations: 50, ..FuzzOptions::default() },
///     &budgets,
///     |input, _coverage, steps| {
///         for _byte in input {
///             steps.tick();
///         }
///         FuzzOutcome::Pass
///     },
/// )
/// .expect("no allocation budget, so nothing to refuse");
/// assert!(found.is_clean());
/// ```
pub fn fuzz_target_guarded<F>(
    initial_corpus: &[Vec<u8>],
    opts: &FuzzOptions,
    budgets: &Budgets<'_>,
    mut target: F,
) -> Result<GuardedReport, GuardError>
where
    F: FnMut(&[u8], &mut CoverageBitmap, &mut StepCounter) -> FuzzOutcome,
{
    if budgets.max_alloc_bytes.is_some() && !counting_alloc::is_installed() {
        return Err(GuardError::AllocatorNotInstalled);
    }

    let deadline = budgets
        .wall_clock
        .map(|(limit, clock)| (clock.now_millis(), limit, clock));
    let mut stopped_by_time = false;
    let policy = Policy {
        max_records: budgets.max_crash_records,
        hang_shrink_probes: budgets.hang_shrink_probes,
        no_shrink: budgets.private_inputs,
    };
    let captured_panic = Cell::new(false);
    let (report, extras) = run_campaign(
        initial_corpus,
        opts,
        policy,
        |input, coverage| guarded_call(&mut target, budgets, &captured_panic, input, coverage),
        || {
            if let Some((start, limit, clock)) = deadline {
                stopped_by_time |= clock.now_millis().saturating_sub(start) >= limit;
            }
            // A private campaign is over at its first captured panic. This is
            // asked after the clock so that the clock is read as often as in
            // a campaign that is not private.
            stopped_by_time || (budgets.private_inputs && captured_panic.get())
        },
    );
    Ok(GuardedReport {
        report,
        stopped_by_time,
        unrecorded_crashes: extras.unrecorded,
        timeout_witness: extras.timeout_witness,
        oom_witness: extras.oom_witness,
    })
}

// --- Unit Tests (VER06 §6, §7) -----------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_failure_vocabulary() {
        assert!(is_registered_failure_id(FID_FUZZ_CRASH));
        assert!(is_registered_failure_id(FID_FUZZ_TIMEOUT));
        assert!(is_registered_failure_id(FID_FUZZ_OOM));
        assert!(is_registered_failure_id(FID_FUZZ_LEAK));
        assert!(is_registered_failure_id(FID_FUZZ_PANIC));
        assert!(!is_registered_failure_id("assertion-failure"));
        assert!(!is_registered_failure_id("unknown-id"));
    }

    #[test]
    fn test_bit_flip() {
        assert_eq!(bit_flip(&[], 0, 1), Vec::<u8>::new());
        assert_eq!(bit_flip(&[0x00, 0x00], 0, 1), vec![0x01, 0x00]);
        assert_eq!(bit_flip(&[0x00, 0x00], 9, 1), vec![0x00, 0x02]);
        assert_eq!(bit_flip(&[0x00, 0x00], 2, 4), vec![0x3C, 0x00]);
        assert_eq!(bit_flip(&[0x00, 0x00], usize::MAX, 2), vec![0x01, 0x80]);
    }

    #[test]
    fn test_byte_flip() {
        assert_eq!(byte_flip(&[], 0, 1), Vec::<u8>::new());
        assert_eq!(byte_flip(&[0x12, 0x34, 0x56], 0, 1), vec![0xED, 0x34, 0x56]);
        assert_eq!(byte_flip(&[0x12, 0x34, 0x56], 1, 2), vec![0x12, 0xCB, 0xA9]);
        assert_eq!(
            byte_flip(&[0x12, 0x34, 0x56], usize::MAX, 2),
            vec![0xED, 0xCB, 0x56]
        );
    }

    #[test]
    fn test_byte_arithmetic() {
        assert_eq!(byte_arithmetic(&[], 0, 1, 1, "little"), Vec::<u8>::new());
        assert_eq!(
            byte_arithmetic(&[0x10, 0x20], 0, 1, 1, "little"),
            vec![0x11, 0x20]
        );
        assert_eq!(
            byte_arithmetic(&[0x00, 0x00], 0, -1, 1, "little"),
            vec![0xFF, 0x00]
        );
        assert_eq!(
            byte_arithmetic(&[0xFF, 0x00], 0, 1, 2, "little"),
            vec![0x00, 0x01]
        );
        assert_eq!(
            byte_arithmetic(&[0x00, 0xFF], 0, 1, 2, "big"),
            vec![0x01, 0x00]
        );
        assert_eq!(
            byte_arithmetic(&[0x00, 0x00, 0x00, 0x00], 0, 1, 4, "little"),
            vec![0x01, 0x00, 0x00, 0x00]
        );
        assert_eq!(
            byte_arithmetic(&[0x00, 0x00, 0x00, 0x00], 0, 1, 4, "big"),
            vec![0x00, 0x00, 0x00, 0x01]
        );
        assert_eq!(
            byte_arithmetic(
                &[0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
                0,
                1,
                8,
                "little"
            ),
            vec![0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]
        );
        assert_eq!(
            byte_arithmetic(
                &[0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
                0,
                1,
                8,
                "big"
            ),
            vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01]
        );
    }

    #[test]
    fn test_boundary_insert() {
        assert_eq!(boundary_insert(&[], 0, 1, 1, "little"), Vec::<u8>::new());
        assert_eq!(
            boundary_insert(&[0x00, 0x00], 0, 1, 0x7F, "little"),
            vec![0x7F, 0x00]
        );
        assert_eq!(
            boundary_insert(&[0x00, 0x00], 0, 2, 0x7FFF, "little"),
            vec![0xFF, 0x7F]
        );
        assert_eq!(
            boundary_insert(&[0x00, 0x00], 0, 2, 0x7FFF, "big"),
            vec![0x7F, 0xFF]
        );
        assert_eq!(
            boundary_insert(&[0x00, 0x00, 0x00, 0x00], 0, 4, 0x7FFFFFFF, "little"),
            vec![0xFF, 0xFF, 0xFF, 0x7F]
        );
        assert_eq!(
            boundary_insert(
                &[0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
                0,
                8,
                0x7FFFFFFFFFFFFFFF,
                "little"
            ),
            vec![0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F]
        );
        assert_eq!(
            boundary_insert(
                &[0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
                0,
                8,
                0x7FFFFFFFFFFFFFFF,
                "big"
            ),
            vec![0x7F, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]
        );
    }

    #[test]
    fn test_block_delete() {
        assert_eq!(block_delete(&[], 0, 1), Vec::<u8>::new());
        assert_eq!(block_delete(&[1, 2, 3], 0, 0), vec![1, 2, 3]);
        assert_eq!(block_delete(&[1, 2, 3, 4, 5], 1, 2), vec![1, 4, 5]);
        assert_eq!(block_delete(&[1, 2, 3, 4, 5], 4, 3), vec![1, 2, 3, 4]);
    }

    #[test]
    fn test_block_insert() {
        assert_eq!(block_insert(&[], 0, &[1, 2]), vec![1, 2]);
        assert_eq!(block_insert(&[1, 4], 1, &[2, 3]), vec![1, 2, 3, 4]);
        assert_eq!(block_insert(&[1, 2], 2, &[3]), vec![1, 2, 3]);
    }

    #[test]
    fn test_block_duplicate() {
        assert_eq!(block_duplicate(&[], 0, 1, 0), Vec::<u8>::new());
        assert_eq!(block_duplicate(&[1, 2], 0, 0, 0), vec![1, 2]);
        assert_eq!(block_duplicate(&[1, 2, 3], 0, 2, 3), vec![1, 2, 3, 1, 2]);
    }

    #[test]
    fn test_splice() {
        assert_eq!(splice(&[1, 2, 3, 4], &[5, 6, 7, 8], 2, 2), vec![1, 2, 7, 8]);
        assert_eq!(splice(&[1, 2], &[3, 4], 0, 0), vec![3, 4]);
        assert_eq!(splice(&[1, 2], &[3, 4], 10, 10), vec![1, 2]);
    }

    #[test]
    fn test_mutate_sequence() {
        let initial = vec![1, 2, 3, 4, 5];
        let mutated1 = mutate_sequence(&initial, 12345, 10);
        let mutated2 = mutate_sequence(&initial, 12345, 10);
        assert_eq!(mutated1, mutated2);
        assert_ne!(mutated1, initial);

        // Empty input test
        let from_empty = mutate_sequence(&[], 999, 5);
        assert!(!from_empty.is_empty());
    }

    #[test]
    fn test_corpus_admit() {
        let existing = vec![10, 20, 30];
        let trace1 = vec![20, 30];
        assert_eq!(corpus_admit(&existing, &trace1), (false, 0));

        let trace2 = vec![20, 40, 50];
        assert_eq!(corpus_admit(&existing, &trace2), (true, 2));
    }

    #[test]
    fn test_coverage_bitmap() {
        let mut map = CoverageBitmap::new();
        assert_eq!(map.count(), 0);
        assert!(!map.has_edge(42));

        map.record_edge(42);
        assert!(map.has_edge(42));
        assert_eq!(map.count(), 1);

        let (admitted, count) = map.admit_trace(&[42, 100, 200]);
        assert!(admitted);
        assert_eq!(count, 2);
        assert_eq!(map.count(), 3);

        let mut other = CoverageBitmap::new();
        other.record_edge(300);
        map.merge(&other);
        assert!(map.has_edge(300));
        assert_eq!(map.count(), 4);
    }

    #[test]
    fn test_coverage_bitmap_default() {
        let map = CoverageBitmap::default();
        assert_eq!(map.count(), 0);
    }

    #[test]
    fn test_crash_deduplication() {
        let sig1 = crash_signature("panic", &["eval", "step"]);
        let sig2 = crash_signature("panic", &["eval", "step"]);
        let sig3 = crash_signature("panic", &["other", "step"]);
        assert_eq!(sig1, sig2);
        assert_ne!(sig1, sig3);

        assert!(is_duplicate_crash(
            "panic",
            &["eval", "step"],
            "panic",
            &["eval", "step"]
        ));
        assert!(!is_duplicate_crash(
            "panic",
            &["eval", "step"],
            "sigsegv",
            &["eval", "step"]
        ));
    }

    #[test]
    fn test_tap_failure_formatting() {
        let line = format_tap_failure(1, "target_calc", FID_FUZZ_CRASH, "a1b2c3d4");
        assert_eq!(line, "not ok 1 - target_calc [fuzz-crash:a1b2c3d4]");
        // Privacy invariant: line contains no raw payload bytes
        assert!(!line.contains("secret"));
    }

    #[test]
    fn test_energy_calculation() {
        let e1 = calculate_energy(10, 16, 5, 20);
        assert!(e1 > 0);
        let e2 = calculate_energy(10, 256, 5, 20);
        assert!(e1 > e2); // Shorter seed receives higher energy
    }

    #[test]
    fn test_minimization() {
        // Crash triggers if slice contains [0xDE, 0xAD]
        let crashing_input = vec![1, 2, 3, 0xDE, 0xAD, 4, 5, 6, 7, 8];
        let target_sig = crash_signature("panic", &["detect_dead"]);

        let test_fn = |slice: &[u8]| {
            if slice.windows(2).any(|w| w == [0xDE, 0xAD]) {
                FuzzOutcome::Crash {
                    kind: "panic".into(),
                    frames: vec!["detect_dead".into()],
                }
            } else {
                FuzzOutcome::Pass
            }
        };

        let minimized = minimize_crashing_input(&crashing_input, &target_sig, test_fn);
        assert_eq!(minimized, vec![0xDE, 0xAD]);

        assert_eq!(
            minimize_crashing_input(&[], "any", |_| FuzzOutcome::Pass),
            Vec::<u8>::new()
        );
    }

    /// Once the predicate says stop, the minimizer asks nothing more and
    /// builds nothing more: it returns what it held.
    #[test]
    fn a_stopped_minimizer_asks_nothing_more() {
        for stop_at in [1usize, 2, 5, 40] {
            let mut asked = 0usize;
            let mut after_stop = 0usize;
            let input = vec![7u8; 4096];
            let kept = minimize_while(&input, |candidate| {
                if asked >= stop_at {
                    after_stop += 1;
                }
                asked += 1;
                if asked == stop_at {
                    return Probe::Stop;
                }
                // Anything of at least 100 bytes "still fails".
                if candidate.len() >= 100 {
                    Probe::Fails
                } else {
                    Probe::Passes
                }
            });
            assert_eq!(asked, stop_at);
            assert_eq!(after_stop, 0, "asked again after the stop");
            assert!(kept.len() >= 100, "what it held still fails");
            assert!(kept.iter().all(|&b| b == 7), "no half-applied candidate");
        }
        // Control: never stopped, the same predicate is asked far more often
        // and reaches the smallest failing length.
        let mut asked = 0usize;
        let kept = minimize_while(&[7u8; 4096], |candidate| {
            asked += 1;
            if candidate.len() >= 100 {
                Probe::Fails
            } else {
                Probe::Passes
            }
        });
        assert_eq!(kept.len(), 100);
        assert!(asked > 40, "{asked}");
    }

    /// A stop during the zeroing pass puts the byte it was trying back.
    #[test]
    fn a_stop_while_zeroing_restores_the_byte() {
        let mut asked = 0usize;
        // Nothing can be deleted from [1, 2]: three deletion probes pass,
        // then the first zeroing probe is told to stop.
        let kept = minimize_while(&[1, 2], |_| {
            asked += 1;
            if asked <= 3 {
                Probe::Passes
            } else {
                Probe::Stop
            }
        });
        assert_eq!(kept, [1, 2]);
        assert_eq!(asked, 4);
    }

    /// With `shrink` off a new crash is stored as found and the probe is
    /// never called; with it on, the same crash is minimized.
    #[test]
    fn record_crash_without_shrink_never_probes() {
        for (shrink, probed) in [(false, false), (true, true)] {
            let mut crashes = Vec::new();
            let mut probes = 0usize;
            let recorded = record_crash(
                &mut crashes,
                "k".into(),
                vec![],
                vec![9; 64],
                None,
                shrink,
                |_| {
                    probes += 1;
                    FuzzOutcome::Crash {
                        kind: "k".into(),
                        frames: vec![],
                    }
                },
            );
            assert!(recorded);
            assert_eq!(probes > 0, probed);
            assert_eq!(crashes[0].minimal_input.len() == 64, !probed);
        }
    }

    /// The cap on hang probes ends the search: the probe is called exactly
    /// `probes` times however large the input is.
    #[test]
    fn a_spent_hang_probe_budget_ends_the_search() {
        let mut slot = None;
        let mut probes = 0usize;
        keep_hang_witness(
            &mut slot,
            vec![3; 1 << 16],
            &FuzzOutcome::Timeout,
            5,
            |_| {
                probes += 1;
                Some(FuzzOutcome::Pass)
            },
        );
        assert_eq!(probes, 5);
        let witness = slot.expect("witness");
        assert_eq!(witness.minimal_input.len(), 1 << 16);
        assert!(!witness.shrink_complete);

        // A probe that may not run (`None`) ends it too, at once.
        let (mut slot, mut probes) = (None, 0usize);
        keep_hang_witness(&mut slot, vec![3; 64], &FuzzOutcome::Oom, 99, |_| {
            probes += 1;
            None
        });
        assert_eq!(probes, 1);
        assert!(!slot.expect("witness").shrink_complete);
    }

    #[test]
    fn panic_frames_ignore_varying_data_but_not_wording() {
        let a = panic_frame("index out of bounds: the len is 3 but the index is 17");
        let b = panic_frame("index out of bounds: the len is 40 but the index is 9");
        assert_eq!(a, b);
        assert_eq!(
            panic_frame("bad \"ab\" in [1, 2]"),
            panic_frame("bad \"c\" in [3]")
        );
        assert_ne!(a, panic_frame("attempt to add with overflow"));
    }

    #[test]
    fn test_fuzz_options_default() {
        let opts = FuzzOptions::default();
        assert_eq!(opts.max_iterations, 1000);
        assert_eq!(opts.seed, 42);
    }

    #[test]
    fn test_fuzz_target_runner() {
        let opts = FuzzOptions {
            max_iterations: 100,
            seed: 7,
            max_input_len: 64,
            base_energy: 5,
        };

        let report = fuzz_target(&[vec![0; 4]], &opts, |input, cov| {
            if !input.is_empty() {
                cov.record_edge(input[0] as usize);
            }
            if input.len() >= 2 && input[0] == 0x42 && input[1] == 0x24 {
                FuzzOutcome::Crash {
                    kind: "panic".into(),
                    frames: vec!["magic_match".into()],
                }
            } else {
                FuzzOutcome::Pass
            }
        });

        assert_eq!(report.iterations, 100);
        assert!(report.total_edges > 0);
    }

    #[test]
    fn test_fuzz_target_empty_corpus_and_crashing_dedup() {
        let opts = FuzzOptions {
            max_iterations: 30,
            seed: 42,
            max_input_len: 16,
            base_energy: 10,
        };

        let report = fuzz_target(&[], &opts, |input, cov| {
            cov.record_edge(input.len());
            if input.len() > 1 && input[0] == 0 {
                FuzzOutcome::Crash {
                    kind: "panic".into(),
                    frames: vec!["repeat".into()],
                }
            } else if input.len() > 10 {
                FuzzOutcome::Timeout
            } else {
                FuzzOutcome::Pass
            }
        });
        if !report.crashes.is_empty() {
            assert!(report.crashes[0].hits >= 1);
        }
    }
}
