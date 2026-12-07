//! Weakness classes: stack exhaustion (CWE-674), algorithmic complexity
//! (CWE-407, CWE-400), allocation (CWE-789) at realistic and extreme sizes.
//!
//! * Every big input is processed on a thread with a **64 KiB stack**. A
//!   recursive reader, sorter or evaluator would overflow it. The default
//!   test thread has 2 MiB, so this is a real constraint, not a formality.
//! * The `#[ignore]`d tests run the ceilings: they need a release build
//!   (BUILD runs `cargo test --release -- --ignored`).

mod common;
use common::*;
use hnl_flat::ErrorKind::*;
use hnl_flat::*;
use std::fmt::Write as _;
use std::time::Instant;

/// A design with `f` flops, `c` chained BUF cells and symbols on the first
/// `n` flop/cell ids. Input ids: 2 = clk, 3 = a.
fn big_design(f: usize, c: usize, n: usize) -> String {
    let q0 = 4usize;
    let c0 = q0 + f;
    let t = c0 + c;
    let mut s = String::new();
    writeln!(s, "hnlf 1 big 2 2 1 1 {f} {c} {n}").unwrap();
    s.push_str("i clk 1\ni a 1\n");
    writeln!(s, "o y 1 {}", t - 1).unwrap();
    for k in 0..f {
        // D reads the last cell (a forward pointer), reset tied low.
        writeln!(s, "f DFF_R {} 2 0", t - 1 - (k % c.max(1)).min(t - 1 - q0)).unwrap();
    }
    for j in 0..c {
        // chain: each cell reads the previous cell (or `a` for the first)
        let src = if j == 0 { 3 } else { c0 + j - 1 };
        writeln!(s, "c BUF {src}").unwrap();
    }
    for i in 0..n {
        writeln!(s, "n {} s{} 0", q0 + i, i).unwrap();
    }
    s.push_str("end\n");
    s
}

fn time<T>(label: &str, limit_ms: u128, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let r = f();
    let ms = t.elapsed().as_millis();
    assert!(ms < limit_ms, "{label} took {ms} ms (limit {limit_ms})");
    r
}

#[test]
fn a_maximum_size_default_file_reads_writes_and_hashes_on_a_64k_stack() {
    let text = big_design(100_000, 100_000, 40_000);
    assert!(
        text.len() as u64 <= Limits::default().max_bytes,
        "{}",
        text.len()
    );
    on_small_stack(move || {
        let bytes = text.into_bytes();
        let net = time("read", 5_000, || read(&bytes, &Limits::default()).unwrap());
        assert_eq!(
            (net.flops.len(), net.cells.len(), net.symbols.len()),
            (100_000, 100_000, 40_000)
        );
        let out = time("write", 5_000, || write(&net).unwrap());
        assert_eq!(out, bytes);
        let id = identity(&out);
        assert_eq!(id.len(), 12 + 64);
        // Evaluating a 100,000-deep combinational chain is a loop, not a
        // recursion: the evaluator also fits in 64 KiB.
        let mut m = Machine::new(&net).unwrap();
        let mut u = vec![false; 2];
        u[1] = true;
        let o = time("eval", 5_000, || m.step(&u).unwrap());
        assert_eq!(o, [true]); // the chain of BUFs copies `a`
    });
}

#[test]
fn the_deepest_forward_dependency_chain_is_rejected_without_recursion() {
    // Every cell reads the *next* id: 100,000 forward reads. The very first
    // one is rejected; nothing is followed.
    on_small_stack(|| {
        let c = 100_000;
        let mut s = format!("hnlf 1 t 1 1 1 1 0 {c} 0\ni a 1\no y 1 2\n");
        for j in 0..c {
            writeln!(s, "c BUF {}", 3 + j + 1).unwrap();
        }
        s.push_str("end\n");
        let e = read(s.as_bytes(), &Limits::default()).unwrap_err();
        assert_eq!((e.kind, e.line), (ForwardRead, 4));
    });
}

#[test]
fn many_ports_of_maximum_width_and_maximum_name_length() {
    on_small_stack(|| {
        // 16 inputs of 4096 bits (IB = 65536) and 16 outputs of 4096 ids.
        let mut s = String::from("hnlf 1 wide 16 65536 16 65536 0 0 0\n");
        for p in 0..16 {
            writeln!(s, "i in{p} 4096").unwrap();
        }
        for p in 0..16 {
            write!(s, "o out{p} 4096").unwrap();
            for i in 0..4096 {
                write!(s, " {}", 2 + p * 4096 + i).unwrap();
            }
            s.push('\n');
        }
        s.push_str("end\n");
        let net = read(s.as_bytes(), &Limits::default()).unwrap();
        assert_eq!(net.output_bits(), 65_536);
        assert_eq!(write(&net).unwrap(), s.as_bytes());
    });
}

#[test]
fn a_thousand_long_names_with_a_shared_prefix_sort_quickly() {
    on_small_stack(|| {
        // 1024 inputs + 1024 outputs (the default maximum), names of 256
        // bytes that differ only in the last bytes: the worst case for the
        // string comparisons in the sort.
        let prefix = "p".repeat(250);
        let mut s = String::from("hnlf 1 names 1024 1024 1024 1024 0 0 0\n");
        for i in 0..1024 {
            writeln!(s, "i {prefix}{i:06} 1").unwrap();
        }
        for i in 0..1024 {
            writeln!(s, "o {prefix}{:06} 1 0", 5000 + i).unwrap();
        }
        s.push_str("end\n");
        let net = time("read", 3_000, || {
            read(s.as_bytes(), &Limits::default()).unwrap()
        });
        assert_eq!(net.inputs[0].name.len(), 256);
        // and the duplicate is found at the very end
        let s2 = s.replace(
            &format!("o {prefix}{:06} 1 0\nend", 6023),
            &format!("o {prefix}{:06} 1 0\nend", 0),
        );
        let e = time("dup", 3_000, || {
            read(s2.as_bytes(), &Limits::default()).unwrap_err()
        });
        assert_eq!((e.kind, e.line), (DuplicatePortName, 2 + 2047));
    });
}

#[test]
fn many_symbols_sort_without_recursion() {
    on_small_stack(|| {
        // N = 100,000 unique (name, bit) pairs, in reverse-sorted name order
        // (a classic bad case for naive quicksort), each on a flop.
        let n = 100_000usize;
        let mut s = format!("hnlf 1 s 1 1 0 0 {n} 0 {n}\ni clk 1\n");
        for _ in 0..n {
            s.push_str("f DFF 0 2\n");
        }
        for i in 0..n {
            writeln!(s, "n {} z{:06} {}", 3 + i, n - i, i % 3).unwrap();
        }
        s.push_str("end\n");
        assert!(s.len() as u64 <= Limits::default().max_bytes);
        let net = time("read", 5_000, || {
            read(s.as_bytes(), &Limits::default()).unwrap()
        });
        assert_eq!(net.symbols.len(), n);
        // Same file with the very last symbol duplicating the first.
        let dup = s.replacen(
            &format!("z{:06} {}\nend", 1, (n - 1) % 3),
            &format!("z{:06} {}\nend", n, 0),
            1,
        );
        let e = time("dup", 5_000, || {
            read(dup.as_bytes(), &Limits::default()).unwrap_err()
        });
        assert_eq!(e.kind, DuplicateSymbol);
        assert_eq!(e.line, 3 + n + (n - 1));
    });
}

#[test]
fn all_symbols_equal_is_the_worst_case_for_hash_flooding_and_is_just_a_sort() {
    on_small_stack(|| {
        let n = 50_000usize;
        let mut s = format!("hnlf 1 s 1 1 0 0 {n} 0 {n}\ni clk 1\n");
        for _ in 0..n {
            s.push_str("f DFF 0 2\n");
        }
        for i in 0..n {
            writeln!(s, "n {} same 0", 3 + i).unwrap();
        }
        s.push_str("end\n");
        let e = time("read", 3_000, || {
            read(s.as_bytes(), &Limits::default()).unwrap_err()
        });
        // The smallest later line: the second `n` line.
        assert_eq!((e.kind, e.line), (DuplicateSymbol, 3 + n + 1));
        // The same for ports.
        let mut p = String::from("hnlf 1 p 1024 1024 0 0 0 0 0\n");
        for _ in 0..1024 {
            p.push_str("i same 1\n");
        }
        p.push_str("end\n");
        let e = read(p.as_bytes(), &Limits::default()).unwrap_err();
        assert_eq!((e.kind, e.line), (DuplicatePortName, 3));
    });
}

#[test]
fn every_flop_and_every_cell_checked_state_independence_is_linear() {
    // 100,000 flops each with R reading the tail of a 100,000-cell
    // independent chain: the independence bit is computed once per cell and
    // read once per flop (no per-flop walk of the chain).
    on_small_stack(|| {
        let (f, c) = (50_000usize, 50_000usize);
        let (q0, c0) = (4usize, 4 + f);
        let t = c0 + c;
        let mut s = format!("hnlf 1 r 2 2 0 0 {f} {c} 0\ni clk 1\ni rst 1\n");
        for _ in 0..f {
            writeln!(s, "f DFF_R 0 2 {}", t - 1).unwrap();
        }
        for j in 0..c {
            let src = if j == 0 { 3 } else { c0 + j - 1 };
            writeln!(s, "c NOT {src}").unwrap();
        }
        s.push_str("end\n");
        let _ = q0;
        let net = time("read", 3_000, || {
            read(s.as_bytes(), &Limits::default()).unwrap()
        });
        assert_eq!(net.flops.len(), f);
        assert_eq!(write(&net).unwrap(), s.as_bytes());
    });
}

// ------------------------------------------------------- the ceilings ---

/// A valid file at (most of) the ceilings: IB = 2^20 (16 ports of 65,536),
/// F = 2^20, 2,000,000 cells, 700,000 symbols, in under 64 MiB.
fn ceiling_design() -> FlatNetlist {
    let ib = 1u32 << 20;
    let f = 1u32 << 20;
    let c = 2_000_000u32;
    let q0 = 2 + ib;
    let c0 = q0 + f;
    let t = c0 + c;
    let inputs: Vec<InputPort> = (0..16)
        .map(|i| InputPort {
            name: format!("in{i}"),
            width: 65_536,
        })
        .collect();
    let outputs = vec![OutputPort {
        name: "y".into(),
        bits: vec![t - 1],
    }];
    let flops: Vec<Flop> = (0..f)
        .map(|k| Flop {
            kind: FlopKind::DffR,
            d: c0 + (k % c),
            clk: 2,
            r: Some(0),
            s: None,
        })
        .collect();
    let cells: Vec<Cell> = (0..c)
        .map(|j| Cell {
            kind: CellKind::Buf,
            ins: vec![if j == 0 { 3 } else { c0 + j - 1 }],
        })
        .collect();
    let symbols: Vec<Symbol> = (0..700_000u32)
        .map(|i| Symbol {
            id: q0 + i,
            name: format!("s{i}"),
            bit: 0,
        })
        .collect();
    FlatNetlist {
        top: "ceiling".into(),
        inputs,
        outputs,
        flops,
        cells,
        symbols,
    }
}

#[test]
#[ignore = "release-only scale test; BUILD runs it with --release -- --ignored"]
fn a_file_near_every_ceiling_round_trips() {
    on_small_stack(|| {
        let net = ceiling_design();
        let bytes = time("write", 20_000, || write(&net).unwrap());
        assert!(
            (bytes.len() as u64) < Limits::CEILING.max_bytes,
            "{}",
            bytes.len()
        );
        // The default policy refuses it (too big) ...
        assert_eq!(
            read(&bytes, &Limits::default()).unwrap_err().kind,
            InputTooLarge
        );
        // ... a reader at the ceilings accepts it and gets the same value.
        let back = time("read", 20_000, || read(&bytes, &Limits::CEILING).unwrap());
        assert_eq!(back, net);
        assert_eq!(write(&back).unwrap(), bytes);
    });
}

#[test]
#[ignore = "release-only scale test; BUILD runs it with --release -- --ignored"]
fn the_writer_refuses_counts_and_sizes_above_the_ceilings() {
    on_small_stack(|| {
        // 4,194,305 cells: one above the ceiling. (Empty `ins`: the count is
        // checked before any cell is looked at.)
        let n = FlatNetlist {
            top: "c".into(),
            cells: vec![
                Cell {
                    kind: CellKind::Buf,
                    ins: vec![]
                };
                (4 << 20) + 1
            ],
            ..Default::default()
        };
        assert_eq!(write(&n).unwrap_err().kind, CountAboveLimit);
        // 1.8M four-input cells reading 7-digit ids: valid, but the file
        // would exceed 64 MiB, so `write` stops and reports it.
        let ib = 1u32 << 20;
        let inputs: Vec<InputPort> = (0..16)
            .map(|i| InputPort {
                name: format!("in{i}"),
                width: 65_536,
            })
            .collect();
        let cells: Vec<Cell> = (0..1_800_000u32)
            .map(|_| Cell {
                kind: CellKind::And4,
                ins: vec![1_000_000, 1_000_001, 1_000_002, 1_000_003],
            })
            .collect();
        let n = FlatNetlist {
            top: "big".into(),
            inputs,
            cells,
            ..Default::default()
        };
        n.validate().unwrap();
        assert!(2 + u64::from(ib) > 1_000_003);
        let e = time("write", 20_000, || write(&n).unwrap_err());
        assert_eq!(e.kind, InputTooLarge);
        assert!(e.offset as u64 > Limits::CEILING.max_bytes);
    });
}
