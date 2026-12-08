//! Worst case at the limits: time, heap and peak resident memory of
//! `hnl_aig::import_with`.
//!
//! Run in release mode; with no argument every scenario runs in its own
//! process (peak RSS is monotonic, so a shared process would blame the
//! biggest scenario for all of them) and the table rows are printed:
//!
//! ```text
//! cargo run --release -p hnl-aig --example worst_case
//! cargo run --release -p hnl-aig --example worst_case -- ceiling_chain
//! ```
//!
//! "heap" is the peak number of live bytes requested from the allocator
//! *above the input value* while the import ran (a counting global
//! allocator: exact, independent of the OS). The `FlatNetlist` is built
//! before the measurement, so it is not in "heap", but it is in "RSS" (a
//! process-wide `VmHWM`), which is therefore an upper bound on the importer.
//!
//! The bar (ING00 section 9 / VER18): at most about 2 s and 256 MB.

use hnl_aig::{import_with, ImportError, ImportLimits, StateSymbols};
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

fn vm_hwm_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmHWM:"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
        })
        .unwrap_or(0)
}

/// What a design is made of.
struct Spec {
    /// Input bits (one port per `pw` bits).
    ib: usize,
    /// Output bits, spread over all ids.
    ob: usize,
    /// Flops (`DFF_RS`; R and S are state-independent cells or inputs).
    f: usize,
    /// Cells.
    c: usize,
    /// Cell kind for the chain: `Xor3` is the most ANDs per cell (6), `Buf` none.
    kind: CellKind,
    /// Symbols on flops, with names of this many bytes (0: none).
    sym_len: usize,
    /// Port width.
    pw: usize,
}

/// Build the design. Cell `j` reads its two predecessors and one input bit
/// (so every cell is a distinct function: nothing folds or hashes away), the
/// flops read cells spread over the whole range and take R and S from the
/// first few cells (state-independent: they read inputs only).
fn design(s: &Spec) -> FlatNetlist {
    let (ib, f, c) = (s.ib as u32, s.f as u32, s.c as u32);
    let (q0, c0) = (2 + ib, 2 + ib + f);
    let ports = |bits: usize| bits.div_ceil(s.pw).max(1);
    let mut inputs = Vec::new();
    let mut left = s.ib;
    for p in 0..ports(s.ib) {
        let w = left.min(s.pw);
        left -= w;
        inputs.push(InputPort {
            name: format!("in{p}"),
            width: w as u32,
        });
    }
    let t = c0 + c;
    let mut outputs = Vec::new();
    let mut left = s.ob;
    let mut next = 0u64;
    for p in 0..ports(s.ob) {
        let w = left.min(s.pw);
        left -= w;
        let bits = (0..w)
            .map(|_| {
                next += 7919;
                {
                    let id = (next % u64::from(t.max(4))) as u32;
                    if id == 2 {
                        3
                    } else {
                        id
                    } // never the clock
                }
            })
            .collect();
        outputs.push(OutputPort {
            name: format!("out{p}"),
            bits,
        });
    }
    // The clock is input id 2, so no cell may read it: data inputs are 3..
    let data = |k: u32| 3 + k % (ib - 1);
    let mut cells = Vec::with_capacity(s.c);
    for j in 0..c {
        let own = c0 + j;
        let a = if j >= 1 { own - 1 } else { data(0) };
        let b = if j >= 2 { own - 2 } else { data(1) };
        let ins = match s.kind.arity() {
            1 => vec![a],
            2 => vec![a, data(j * 7 + 2)],
            3 => vec![a, b, data(j * 7 + 2)],
            _ => vec![a, b, data(j), data(j * 7 + 2)],
        };
        cells.push(Cell { kind: s.kind, ins });
    }
    // R and S: the first cells are state-independent (they read inputs and
    // earlier such cells only); with no cells, plain inputs.
    let ctl = |k: u32| if c > 4 { c0 + (k % 4) } else { data(k) };
    let flops: Vec<Flop> = (0..f)
        .map(|k| Flop {
            kind: FlopKind::DffRs,
            d: if c > 0 {
                c0 + (k.wrapping_mul(7919) % c)
            } else {
                0
            },
            clk: 2,
            r: Some(ctl(k)),
            s: Some(ctl(k + 1)),
        })
        .collect();
    let name = "s".repeat(s.sym_len.saturating_sub(8));
    let symbols: Vec<Symbol> = (0..if s.sym_len > 0 { f } else { 0 })
        .map(|k| Symbol {
            id: q0 + k,
            name: format!("{name}{k:08}"),
            bit: 0,
        })
        .collect();
    FlatNetlist {
        top: "worst".into(),
        inputs,
        outputs,
        flops,
        cells,
        symbols,
    }
}

/// Run `f` (which returns the outcome text), print one table row.
fn row(scenario: &str, f: impl FnOnce() -> String) {
    let base = CURRENT.load(Relaxed);
    PEAK.store(base, Relaxed);
    let t = Instant::now();
    let outcome = f();
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    let heap = PEAK.load(Relaxed).saturating_sub(base);
    println!(
        "| {scenario} | {outcome} | {ms:.0} ms | {:.1} MB | {:.0} MB |",
        heap as f64 / 1e6,
        vm_hwm_kb() as f64 / 1e3
    );
}

fn outcome<T>(r: Result<T, ImportError>, ok: impl FnOnce(T) -> String) -> String {
    match r {
        Ok(v) => ok(v),
        Err(ImportError::TooLarge { what, .. }) => format!("refused: {what}"),
        Err(e) => format!("refused: {e}"),
    }
}

/// Run `import_with`, print one table row.
fn measure(scenario: &str, net: &FlatNetlist, lim: &ImportLimits) {
    row(scenario, || {
        outcome(import_with(net, lim), |cut| {
            format!("{} ANDs", cut.aig.num_ands())
        })
    });
}

/// Resolve symbols (the sorted borrowed view), print one table row.
fn measure_symbols(scenario: &str, net: &FlatNetlist, lim: &ImportLimits) {
    row(scenario, || {
        outcome(StateSymbols::new(net, lim), |_| "view built".to_string())
    });
}

const ALL: [&str; 12] = [
    "default_xor3",
    "default_bits",
    "default_ports",
    "default_symbols",
    "default_symbols_adv",
    "default_longnames",
    "default_portnames",
    "ceiling_chain",
    "ceiling_xor3",
    "ceiling_bits",
    "ceiling_symbols",
    "ceiling_symbols_adv",
];

/// A symbol on every flop and cell: 256-byte names that share a 248-byte
/// prefix and differ in the last eight digits.
fn adversarial_symbols(n: &mut FlatNetlist) {
    let q0 = 2 + n.input_bits() as u32;
    let total = (n.flops.len() + n.cells.len()) as u32;
    let prefix = "s".repeat(248);
    n.symbols = (0..total)
        .map(|k| Symbol {
            id: q0 + k,
            name: format!("{prefix}{k:08}"),
            bit: 0,
        })
        .collect();
}

fn scenario(name: &str) {
    let d = ImportLimits::default();
    let c = ImportLimits::CEILING;
    let base = Spec {
        ib: 4096,
        ob: 4096,
        f: 0,
        c: 0,
        kind: CellKind::Xor3,
        sym_len: 0,
        pw: 4096,
    };
    match name {
        // 100,000 flops (DFF_RS) and 100,000 XOR3 cells: the most AIG the
        // default limits allow (6 ANDs per cell, 4 per flop).
        "default_xor3" => {
            let n = design(&Spec {
                ib: 4096,
                ob: 65_536,
                f: 100_000,
                c: 100_000,
                pw: 4096,
                ..base
            });
            measure("default_xor3 (100k DFF_RS + 100k XOR3)", &n, &d)
        }
        // 65,536 input bits and 65,536 output bits, a few cells.
        "default_bits" => {
            let n = design(&Spec {
                ib: 65_536,
                ob: 65_536,
                f: 8,
                c: 64,
                pw: 4096,
                ..base
            });
            measure("default_bits (65,536 in + 65,536 out)", &n, &d)
        }
        // 1,024 ports each way.
        "default_ports" => {
            let n = design(&Spec {
                ib: 65_536,
                ob: 65_536,
                f: 8,
                c: 64,
                pw: 64,
                ..base
            });
            measure("default_ports (1,024 + 1,024 ports)", &n, &d)
        }
        // 100,000 flops, each with a 256-byte symbol name (the importer
        // keeps a copy of every flop symbol).
        "default_symbols" => {
            let n = design(&Spec {
                f: 100_000,
                c: 1000,
                sym_len: 256,
                ..base
            });
            measure(
                "default_symbols: import (100k flops, 256-byte names)",
                &n,
                &d,
            );
            measure_symbols("default_symbols: StateSymbols view", &n, &d)
        }
        // Adversarial for the symbol sort: every flop and cell has a symbol
        // (200,000), names of 256 bytes sharing a 248-byte prefix.
        "default_symbols_adv" => {
            let mut n = design(&Spec {
                f: 100_000,
                c: 100_000,
                kind: CellKind::Buf,
                ..base
            });
            adversarial_symbols(&mut n);
            measure_symbols(
                "default_symbols_adv: StateSymbols view (200k, 248-byte shared prefix)",
                &n,
                &d,
            )
        }
        // The hostile case: 200,000 symbols of 1,500 bytes (300 MB of names).
        // import never reads symbols; StateSymbols refuses by length.
        "default_longnames" => {
            let mut n = design(&Spec {
                f: 100_000,
                c: 100_000,
                kind: CellKind::Buf,
                ..base
            });
            let q0 = 2 + n.input_bits() as u32;
            let name = "n".repeat(1500);
            n.symbols = (0..200_000u32)
                .map(|k| Symbol {
                    id: q0 + k,
                    name: name.clone(),
                    bit: 0,
                })
                .collect();
            measure(
                "default_longnames: import (200k symbols, 1,500-byte names)",
                &n,
                &d,
            );
            measure_symbols("default_longnames: StateSymbols view", &n, &d)
        }
        // 1,024 + 1,024 ports with 256-byte names (the longest allowed).
        "default_portnames" => {
            let pad = "p".repeat(251);
            let n = FlatNetlist {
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
            };
            measure("default_portnames (2,048 ports, 256-byte names)", &n, &d)
        }
        // The ceilings of the format, with cells that cost no AND: the
        // largest value the importer can accept at CEILING.
        "ceiling_chain" => {
            let n = design(&Spec {
                ib: 1 << 20,
                ob: 1 << 20,
                f: 1 << 20,
                c: 4 << 20,
                kind: CellKind::Buf,
                pw: 65_536,
                ..base
            });
            measure("ceiling_chain (1 Mi flops, 4 Mi BUF)", &n, &c)
        }
        // 4 Mi XOR3 cells at CEILING: the AND budget (3 Mi ANDs) refuses it.
        "ceiling_xor3" => {
            let n = design(&Spec {
                ib: 4096,
                ob: 4096,
                f: 1 << 10,
                c: 4 << 20,
                kind: CellKind::Xor3,
                ..base
            });
            measure("ceiling_xor3 (4 Mi XOR3, budget 3 Mi ANDs)", &n, &c)
        }
        // The ceiling's worst case for the symbol sort: 5,242,880 symbols
        // (every flop and cell), 256-byte names sharing a 248-byte prefix.
        "ceiling_symbols_adv" => {
            let mut n = design(&Spec {
                f: 1 << 20,
                c: 4 << 20,
                kind: CellKind::Buf,
                ..base
            });
            adversarial_symbols(&mut n);
            measure_symbols(
                "ceiling_symbols_adv: StateSymbols view (5,242,880, 248-byte shared prefix)",
                &n,
                &c,
            )
        }
        "ceiling_bits" => {
            let n = design(&Spec {
                ib: 1 << 20,
                ob: 1 << 20,
                f: 0,
                c: 0,
                pw: 65_536,
                ..base
            });
            measure("ceiling_bits (1 Mi in + 1 Mi out)", &n, &c)
        }
        // 1 Mi flops with 256-byte symbol names.
        "ceiling_symbols" => {
            let n = design(&Spec {
                f: 1 << 20,
                c: 1000,
                sym_len: 256,
                ..base
            });
            measure(
                "ceiling_symbols: import (1 Mi flops, 256-byte names)",
                &n,
                &c,
            );
            measure_symbols("ceiling_symbols: StateSymbols view", &n, &c)
        }
        other => {
            eprintln!("unknown scenario {other}");
            std::process::exit(2);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(name) = args.first() {
        scenario(name);
        return;
    }
    println!("| scenario | result | time | heap (peak, above input) | RSS (process peak) |");
    println!("|---|---|---|---|---|");
    let exe = std::env::current_exe().expect("current_exe");
    for name in ALL {
        let out = std::process::Command::new(&exe)
            .arg(name)
            .output()
            .expect("spawn");
        print!("{}", String::from_utf8_lossy(&out.stdout));
        if !out.status.success() {
            eprintln!("{name} failed: {}", String::from_utf8_lossy(&out.stderr));
        }
    }
}
