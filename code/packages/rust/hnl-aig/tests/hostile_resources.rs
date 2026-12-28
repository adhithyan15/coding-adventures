//! Resource limits: time and memory at the HNLF limits stay inside the bar of
//! about 2 s and 256 MB (ING00 section 9 / VER18), the importer never
//! recurses (a 64 KiB stack is enough for a 100,000-cell chain), and a
//! refusal costs nothing. The counting allocator makes the memory numbers
//! exact. The symbol view's work is counted, not timed (ING01 section 1,
//! item 6): its meter reports name bytes read and comparisons, which are the
//! same on every machine. Ceiling-sized scenarios are `#[ignore]` (they
//! build values of hundreds of MB); `BUILD` runs them in release mode.
//!
//! The same scenarios, with the table of numbers, are in
//! `examples/worst_case.rs` and the README.

mod common;
use common::*;
use hnl_aig::{
    import, import_with, ImportError, ImportLimits, StateSymbols, SymbolCost, SymbolMeter,
};
use hnl_flat::{Cell, CellKind, FlatNetlist, Flop, FlopKind, InputPort, OutputPort, Symbol};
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

/// The work budget of a symbol view of `n` symbols whose names add up to
/// `name_bytes` bytes, none of whose fingerprints collide, and the check
/// that `cost` stays inside it. `Err` says which bound broke, and by how
/// much.
///
/// Why counts and not seconds: this test used to assert `secs < 2 s`, then
/// `secs < max(2 s, 4 x floor)` with the floor timed on the same machine.
/// Both failed on shared CI runners (11 of 18 scheduled runs, issue #22493)
/// at 4.2 to 9.4 times the floor, with the code unchanged: the view was
/// timed once, after the floor, under whatever load the runner had by then.
/// A stopwatch measures the machine. The property worth pinning is the one
/// the module documentation of `symbols.rs` states, and it can be counted
/// exactly:
///
/// | unit | bound | why |
/// |---|---|---|
/// | name bytes read | `== 2 * name_bytes` | one grammar scan and one fingerprint per name; never a third read |
/// | key comparisons | `>= 2 (n - 1)` | any sort compares at least `n - 1` times, and the run scan `n - 1` more: the meter is really wired in |
/// | key comparisons | `<= (n - 1) + 1.25 n ceil(log2 n)` | the run scan, plus an `O(n log n)` sort with an explicit constant ([`KEY_SORT_C_PERCENT`]) |
/// | full-name comparisons | `== 0` | honest names do not collide in 64 bits (expected pairs at the ceiling: n^2 / 2^65, about 7e-7) |
///
/// A quadratic sort breaks the key bound by a factor of about `n / 60`. A
/// sort on the names themselves breaks the full-name bound with at least one
/// comparison of up to 256 bytes per symbol (`n log2 n` of them when the names
/// do not arrive in order), and a fingerprint that collides on these names
/// does too. `a_quadratic_or_whole_name_view_breaks_the_budget`
/// below shows both, at 4,096 symbols, through the same `SymbolMeter` seam.
fn within_symbol_budget(n: u64, name_bytes: u64, cost: &SymbolCost) -> Result<(), String> {
    let lg = u64::from(n.max(2).next_power_of_two().trailing_zeros());
    let key_max = n.saturating_sub(1) + KEY_SORT_C_PERCENT * n * lg / 100;
    let key_min = 2 * n.saturating_sub(1);
    let mut broken = Vec::new();
    if cost.name_bytes != 2 * name_bytes {
        broken.push(format!(
            "name bytes read {} != 2 x {name_bytes} (one grammar scan and one fingerprint)",
            cost.name_bytes
        ));
    }
    if cost.key_compares > key_max {
        broken.push(format!(
            "key comparisons {} > {key_max} ({:.1}x the O(n log n) budget)",
            cost.key_compares,
            cost.key_compares as f64 / key_max as f64
        ));
    }
    if cost.key_compares < key_min {
        broken.push(format!(
            "key comparisons {} < {key_min}: the meter is not wired into the sort",
            cost.key_compares
        ));
    }
    if cost.name_compares != 0 {
        broken.push(format!(
            "full-name comparisons {} != 0 (no fingerprint collides)",
            cost.name_compares
        ));
    }
    if broken.is_empty() {
        Ok(())
    } else {
        Err(broken.join("; "))
    }
}

/// The constant of the sort term of the key budget, in percent:
/// `key comparisons <= (n - 1) + 1.25 n ceil(log2 n)`.
///
/// Measured with Rust 1.97's `sort_unstable`, as a share of
/// `n ceil(log2 n)` (the counts are identical on every run):
///
/// | symbols | key comparisons | of which the sort | share |
/// |---|---|---|---|
/// | 4,096 | 55,997 | 51,902 | 1.056 |
/// | 5,242,880 (the ceiling) | 124,857,438 | 119,614,559 | 0.992 |
///
/// The margin, about 18% above the larger share, is for the standard
/// library's sort changing between toolchains (CI installs the current
/// stable). No comparison sort can do much better than `n log2 n` on these
/// keys, so a sort that needs more than 1.25 of it is a regression worth a
/// look. A quadratic sort needs about `n / 4` comparisons per element.
const KEY_SORT_C_PERCENT: u64 = 125;

/// The view at the ceiling and the one at 4,096 symbols share this layout:
/// a symbol on every flop and every cell, 256-byte names sharing a 248-byte
/// prefix (the worst case for anything that compares names).
fn adversarial_symbols(n: &mut FlatNetlist) -> u64 {
    let q0 = 2 + n.input_bits() as u32;
    let prefix = "s".repeat(248);
    n.symbols = (0..(n.flops.len() + n.cells.len()) as u32)
        .map(|k| Symbol {
            id: q0 + k,
            name: format!("{prefix}{k:08}"),
            bit: 0,
        })
        .collect();
    n.symbols.iter().map(|s| s.name.len() as u64).sum()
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

/// The reviewer's hostile case: 100,000 flops with 200,000 symbols of 1,500
/// bytes each (300 MB of names). The heap of an import must not depend on the
/// name bytes: `import` does not read symbols, and `StateSymbols` refuses the
/// names by length before copying or sorting anything.
#[test]
fn long_symbol_names_cost_the_import_nothing() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut n = design(64, 64, 100_000, 100_000, CellKind::Buf);
    let (_, base_heap, _) = measured(|| import(&n).map(|c| c.aig.num_nodes()));
    let q0 = 2 + 64;
    let name = "n".repeat(1500);
    n.symbols = (0..200_000u32)
        .map(|k| Symbol {
            id: q0 + k,
            name: name.clone(),
            bit: k,
        })
        .collect();
    let (r, heap, _) = measured(|| import(&n).map(|c| c.aig.num_nodes()));
    assert!(r.is_ok());
    println!("symbols: heap {heap} B with 300 MB of names, {base_heap} B without");
    assert!(heap <= base_heap + 4096, "heap {heap} vs {base_heap}");
    let (r, heap, _) = measured(|| StateSymbols::new(&n, &ImportLimits::default()).map(|_| ()));
    assert_eq!(r, Err(ImportError::SymbolNameTooLong { id: q0 }));
    assert!(heap <= 2048, "{heap}");
    // names within the limit: a sorted view of 16-byte (fingerprint, index) pairs only
    for (k, s) in n.symbols.iter_mut().enumerate() {
        s.name = format!("s{k}"); // distinct, short
        s.bit = 0;
    }
    let (r, heap, _) = measured(|| StateSymbols::new(&n, &ImportLimits::default()).map(|_| ()));
    assert!(r.is_ok());
    assert!(
        heap <= 16 * 200_000 + 4096,
        "{heap} B: indices plus the sort buffer"
    );
}

/// 1,024 + 1,024 ports with 50 kB names: refused by name length before any
/// copy or sort; with 256-byte names accepted, with heap bounded by the
/// 2,048 names (0.5 MB) and nothing else.
#[test]
fn long_port_names_cost_the_import_nothing() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let ports = |len: usize| -> FlatNetlist {
        let pad = "p".repeat(len - 5);
        FlatNetlist {
            top: "names".into(),
            inputs: (0..1024)
                .map(|k| InputPort {
                    name: format!("{pad}i{k:04}"),
                    width: 1,
                })
                .collect(),
            outputs: (0..1024)
                .map(|k| OutputPort {
                    name: format!("{pad}o{k:04}"),
                    bits: vec![0],
                })
                .collect(),
            ..FlatNetlist::default()
        }
    };
    let n = ports(50_000);
    let (r, heap, _) = measured(|| import(&n).map(|_| ()));
    assert!(matches!(
        r,
        Err(ImportError::TooLarge {
            what: "port name length",
            ..
        })
    ));
    assert!(heap <= 2048, "{heap}");
    let n = ports(256);
    let (r, heap, _) = measured(|| import(&n));
    let cut = r.unwrap();
    println!("ports: 2,048 names of 256 bytes: {heap} B heap");
    assert!(heap < 2_000_000, "{heap}");
    assert!(cut.input_port(&n.inputs[1023].name).is_some());
    assert!(cut.output_port(&n.outputs[0].name).is_some());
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

/// The worst case for the symbol view at the ceiling: 5,242,880 symbols, 256
/// byte names sharing a 248-byte prefix. The sort key is a fingerprint, so
/// name bytes are scanned once (grammar and hash) and compared only inside
/// equal-fingerprint runs. Its work is counted and held to
/// [`within_symbol_budget`]; the heap is exact. Seconds are printed for the
/// README table only: they are not asserted (see the budget for why).
/// Ignored: the value is about 1.6 GB.
#[test]
#[ignore = "builds 5,242,880 symbols of 256 bytes (about 1.6 GB); BUILD runs it in release"]
fn the_ceiling_symbol_view_stays_inside_its_work_budget() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut n = design(4096, 4096, 1 << 20, 4 << 20, CellKind::Buf);
    let name_bytes = adversarial_symbols(&mut n);
    assert_eq!(n.symbols.len(), 5_242_880);
    assert_eq!(name_bytes, 256 * 5_242_880);
    let mut cost = SymbolCost::default();
    let (r, heap, secs) = measured(|| {
        StateSymbols::new_metered(&n, &ImportLimits::CEILING, &mut cost)
            .map(|t| t.get(&n.symbols[77].name, 0))
    });
    println!(
        "ceiling symbol view: {:.1} MB heap, {cost:?}, {secs:.2} s (information only)",
        heap as f64 / 1e6
    );
    assert_eq!(r.unwrap(), Ok(77));
    assert!(heap < 256_000_000, "{heap} B");
    if let Err(why) = within_symbol_budget(n.symbols.len() as u64, name_bytes, &cost) {
        panic!("ceiling symbol view: {why}");
    }
}

/// The same budget at 4,096 symbols, run by every build (debug and release):
/// the real view passes it, with the same counts every time.
#[test]
fn the_symbol_view_stays_inside_its_work_budget() {
    // Its allocations would show in another test's heap peak: one at a time.
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut n = design(8, 8, 1024, 3072, CellKind::Buf);
    let name_bytes = adversarial_symbols(&mut n);
    let count = n.symbols.len() as u64;
    assert_eq!(count, 4096);
    let run = || {
        let mut cost = SymbolCost::default();
        let t = StateSymbols::new_metered(&n, &ImportLimits::CEILING, &mut cost).unwrap();
        assert_eq!(t.get(&n.symbols[77].name, 0), Ok(77));
        cost
    };
    let cost = run();
    println!("symbol view, 4,096 symbols: {cost:?}");
    within_symbol_budget(count, name_bytes, &cost).unwrap();
    assert_eq!(run(), cost, "the counts are deterministic");
    // `new` is `new_metered` with a meter that counts nothing: same view.
    let plain = StateSymbols::new(&n, &ImportLimits::CEILING).unwrap();
    assert_eq!(
        plain.get(&n.symbols[4095].name, 0),
        Err(ImportError::SymbolNotState {
            id: n.symbols[4095].id
        })
    );
}

/// Negative controls: the budget is not decoration. Two views that are
/// correct but do the work the budget forbids, both reporting through the
/// same [`SymbolMeter`] seam as the real one, on the same 4,096 symbols:
///
/// * `quadratic`: fingerprints sorted by insertion (O(n^2) comparisons);
/// * `whole_names`: the symbols sorted by their full `(name, bit)` (the
///   O(n log n x L) sort that took 13-20 s at the ceiling).
///
/// Each must break the budget, and by a wide margin: the quadratic view
/// needs more than 20 times the key budget, the whole-name view at least one
/// full-name comparison per symbol where the budget allows none.
#[test]
fn a_quadratic_or_whole_name_view_breaks_the_budget() {
    // Its allocations would show in another test's heap peak: one at a time.
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut n = design(8, 8, 1024, 3072, CellKind::Buf);
    let name_bytes = adversarial_symbols(&mut n);
    let count = n.symbols.len() as u64;
    let lg = u64::from(count.next_power_of_two().trailing_zeros());
    let key_max = count - 1 + KEY_SORT_C_PERCENT * count * lg / 100;
    // Both read every name twice, as the real view does, so the name-byte
    // bound holds and only the comparison bounds can catch them.
    let read = |m: &mut SymbolCost| {
        for s in &n.symbols {
            m.name_bytes(2 * s.name.len() as u64);
        }
    };
    let fp = |s: &Symbol| {
        let (words, _) = s.name.as_bytes().as_chunks::<8>();
        words.iter().fold(u64::from(s.bit), |h, w| {
            (h ^ u64::from_le_bytes(*w)).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        })
    };

    let mut quadratic = SymbolCost::default();
    read(&mut quadratic);
    let mut keys: Vec<(u64, u32)> = n
        .symbols
        .iter()
        .enumerate()
        .map(|(k, s)| (fp(s), k as u32))
        .collect();
    for i in 1..keys.len() {
        let mut j = i;
        while j > 0 && {
            quadratic.key_compare();
            keys[j - 1] > keys[j]
        } {
            keys.swap(j - 1, j);
            j -= 1;
        }
    }
    for _ in 1..keys.len() {
        quadratic.key_compare(); // the run scan
    }
    assert!(keys.is_sorted());
    let why = within_symbol_budget(count, name_bytes, &quadratic).unwrap_err();
    println!("quadratic view: {quadratic:?}: {why}");
    assert!(why.contains("key comparisons"), "{why}");
    assert!(
        quadratic.key_compares > 20 * key_max,
        "the quadratic view must break the key budget by a wide margin: {} vs {key_max}",
        quadratic.key_compares
    );

    let mut whole_names = SymbolCost::default();
    read(&mut whole_names);
    let mut order: Vec<u32> = (0..count as u32).collect();
    order.sort_unstable_by(|&a, &b| {
        whole_names.name_compare();
        let (a, b) = (&n.symbols[a as usize], &n.symbols[b as usize]);
        (a.name.as_str(), a.bit).cmp(&(b.name.as_str(), b.bit))
    });
    for _ in 1..order.len() {
        whole_names.name_compare(); // the duplicate check
    }
    let why = within_symbol_budget(count, name_bytes, &whole_names).unwrap_err();
    println!("whole-name view: {whole_names:?}: {why}");
    assert!(why.contains("full-name comparisons"), "{why}");
    // These names arrive in order, so the sort only confirms it: n - 1
    // comparisons of 256 bytes, then n - 1 more for the duplicate check.
    assert!(
        whole_names.name_compares >= count - 1,
        "a full-name comparison per symbol: {}",
        whole_names.name_compares
    );
}
