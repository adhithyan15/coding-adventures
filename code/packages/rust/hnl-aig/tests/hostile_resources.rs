//! Resource limits: time and memory at the HNLF limits stay inside the bar of
//! about 2 s and 256 MB (ING00 section 9 / VER18), the importer never
//! recurses (a 64 KiB stack is enough for a 100,000-cell chain), and a
//! refusal costs nothing. The counting allocator makes the memory numbers
//! exact. Ceiling-sized scenarios are `#[ignore]` (they build values of
//! hundreds of MB); `BUILD` runs them in release mode.
//!
//! The same scenarios, with the table of numbers, are in
//! `examples/worst_case.rs` and the README.

mod common;
use common::*;
use hnl_aig::{import, import_with, ImportError, ImportLimits};
use hnl_flat::{Cell, CellKind, FlatNetlist, Flop, FlopKind, InputPort, OutputPort};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

struct Counting;

// SAFETY: forwards every call to the system allocator unchanged; the
// counters are plain atomics.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let now = CURRENT.fetch_add(l.size(), Relaxed) + l.size();
        PEAK.fetch_max(now, Relaxed);
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        CURRENT.fetch_sub(l.size(), Relaxed);
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if n >= l.size() {
            let now = CURRENT.fetch_add(n - l.size(), Relaxed) + (n - l.size());
            PEAK.fetch_max(now, Relaxed);
        } else {
            CURRENT.fetch_sub(l.size() - n, Relaxed);
        }
        System.realloc(p, l, n)
    }
}

#[global_allocator]
static A: Counting = Counting;

/// The tests of this file run one at a time: the allocator counters are
/// process-wide.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Peak live bytes requested while `f` ran, above what was live before.
fn measured<T>(f: impl FnOnce() -> T) -> (T, usize, f64) {
    let base = CURRENT.load(Relaxed);
    PEAK.store(base, Relaxed);
    let t = Instant::now();
    let r = f();
    let secs = t.elapsed().as_secs_f64();
    (r, PEAK.load(Relaxed).saturating_sub(base), secs)
}

/// `f` flops (`DFF_RS`), `c` cells of `kind` chained on their predecessors,
/// `ib` input bits (clock first), `ob` output bits.
fn design(ib: u32, ob: usize, f: u32, c: u32, kind: CellKind) -> FlatNetlist {
    let (c0, t) = (2 + ib + f, 2 + ib + f + c);
    let data = |k: u32| 3 + k % (ib - 1);
    let cells: Vec<Cell> = (0..c)
        .map(|j| {
            let own = c0 + j;
            let a = if j >= 1 { own - 1 } else { data(0) };
            let b = if j >= 2 { own - 2 } else { data(1) };
            let ins = match kind.arity() {
                1 => vec![a],
                2 => vec![a, data(j * 7 + 2)],
                3 => vec![a, b, data(j * 7 + 2)],
                _ => vec![a, b, data(j), data(j * 7 + 2)],
            };
            Cell { kind, ins }
        })
        .collect();
    let ctl = |k: u32| if c > 4 { c0 + k % 4 } else { data(k) };
    // Ports of at most 4,096 bits (the default per-port limit).
    let split = |bits: usize| -> Vec<usize> {
        let mut v = vec![4096; bits / 4096];
        if !bits.is_multiple_of(4096) {
            v.push(bits % 4096);
        }
        v
    };
    let mut next = 0u64;
    FlatNetlist {
        top: "big".into(),
        inputs: split(ib as usize)
            .iter()
            .enumerate()
            .map(|(p, &w)| InputPort {
                name: format!("in{p}"),
                width: w as u32,
            })
            .collect(),
        outputs: split(ob)
            .iter()
            .enumerate()
            .map(|(p, &w)| OutputPort {
                name: format!("out{p}"),
                bits: (0..w)
                    .map(|_| {
                        next += 7919;
                        let id = (next % u64::from(t.max(4))) as u32;
                        if id == 2 {
                            3
                        } else {
                            id
                        } // never the clock
                    })
                    .collect(),
            })
            .collect(),
        flops: (0..f)
            .map(|k| Flop {
                kind: FlopKind::DffRs,
                d: if c > 0 {
                    c0 + k.wrapping_mul(7919) % c
                } else {
                    0
                },
                clk: 2,
                r: Some(ctl(k)),
                s: Some(ctl(k + 1)),
            })
            .collect(),
        cells,
        symbols: vec![],
    }
}

/// The most AIG the default limits allow: 100,000 `DFF_RS` and 100,000
/// `XOR3` (6 ANDs per cell, 4 per flop). In the bar, and exact.
#[test]
fn the_default_limits_worst_case_is_inside_the_bar() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let n = design(4096, 4096, 100_000, 100_000, CellKind::Xor3);
    let (r, heap, secs) = measured(|| import(&n));
    let cut = r.unwrap();
    println!(
        "default max: {} ANDs, {:.1} MB heap, {:.3} s",
        cut.aig.num_ands(),
        heap as f64 / 1e6,
        secs
    );
    assert!(cut.aig.num_ands() as u64 <= ImportLimits::default().max_ands);
    // the work bound of the audit: at most 6 `Aig::and` calls per cell, 4 per flop
    assert!(cut.aig.and_calls() <= 6 * 100_000 + 4 * 100_000);
    assert!(heap < 256_000_000, "heap {heap}");
    if !cfg!(debug_assertions) {
        assert!(secs < 2.0, "{secs} s");
    }
    // and it is still *correct* at this size: a few lanes against the model
    let mut rng = Rng::new(11);
    let probs = probs_mixed(&cut);
    diff_machine(&n, &cut, &mut rng, 3, 4, &probs);
}

/// No recursion anywhere: a 100,000-cell chain on a 64 KiB stack.
#[test]
fn a_long_chain_needs_no_stack() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let n = design(8, 8, 4, 100_000, CellKind::Not);
    let cut = std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(move || import(&n).map(|c| c.aig.num_nodes()))
        .unwrap()
        .join()
        .unwrap();
    assert!(cut.is_ok());
}

/// A value far above the limits is refused after reading counts only: the
/// importer allocates (almost) nothing.
#[test]
fn oversized_values_are_refused_without_allocating() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let n = design(8, 8, 4, 150_000, CellKind::Buf);
    let (r, heap, _) = measured(|| import(&n));
    assert!(matches!(
        r,
        Err(ImportError::TooLarge { what: "cells", .. })
    ));
    assert!(heap <= 2048, "a refusal by count allocates {heap} bytes");
}

/// Refusals found while *checking* (before any AIG exists) cost one pass over
/// the cells and a bounded boolean vector, not an AIG.
#[test]
fn a_late_structural_error_allocates_no_aig() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut n = design(8, 8, 4, 100_000, CellKind::Buf);
    let last = n.cells.len() - 1;
    n.cells[last].ins[0] = u32::MAX; // the very last cell reads garbage
    let (r, heap, _) = measured(|| import(&n));
    assert!(matches!(r, Err(ImportError::ForwardRead { .. })));
    assert!(heap <= 100_000 + 4096, "{heap} bytes: only the indep flags");
}

#[test]
#[ignore = "builds a 1 Mi flop, 4 Mi cell value (about 0.5 GB); BUILD runs it in release"]
fn the_ceiling_values_are_accepted_or_refused_in_bounded_time() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let c = ImportLimits::CEILING;
    // The largest value without ANDs: accepted.
    let n = design(1 << 20, 1 << 20, 1 << 20, 4 << 20, CellKind::Buf);
    let (r, heap, secs) = measured(|| import_with(&n, &c));
    println!(
        "ceiling chain: {:.1} MB heap, {secs:.2} s",
        heap as f64 / 1e6
    );
    assert!(r.is_ok());
    assert!(secs < 2.0 && heap < 512_000_000, "{secs} s, {heap} B");
    drop(n);
    // 4 Mi XOR3: the AND budget refuses it.
    let n = design(4096, 4096, 1 << 10, 4 << 20, CellKind::Xor3);
    let (r, heap, secs) = measured(|| import_with(&n, &c));
    println!(
        "ceiling xor3: {:.1} MB heap, {secs:.2} s",
        heap as f64 / 1e6
    );
    assert!(matches!(
        r,
        Err(ImportError::TooLarge {
            what: "AND nodes",
            ..
        })
    ));
    assert!(secs < 2.0 && heap < 256_000_000, "{secs} s, {heap} B");
}
