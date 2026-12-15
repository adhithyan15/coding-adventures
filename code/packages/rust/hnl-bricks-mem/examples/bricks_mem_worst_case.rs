//! Worst-case shapes at the limits: how long does each take and how much
//! memory (Linux `VmHWM`, the process high-water mark) does it need?
//!
//! One shape per process, so the high-water mark belongs to that shape:
//!
//! ```text
//! cargo run --release -p hnl-bricks-mem --example bricks_mem_worst_case -- wires_1m
//! cargo run --release -p hnl-bricks-mem --example bricks_mem_worst_case -- all     # re-runs itself per shape
//! cargo run --release -p hnl-bricks-mem --example bricks_mem_worst_case -- list    # the shape names
//! cargo run --release -p hnl-bricks-mem --example bricks_mem_worst_case -- mux_flat_max 70032
//! ```
//!
//! A number after the shape name overrides its main size (and a second
//! number its second size), for finding where a limit starts to bite.
//!
//! Each line is `shape=<name> verdict=<ok|refused:why> secs=<f> hwm_kb=<n>
//! stored=<bytes>` (`stored` is what the storage ledger charged, printed by
//! the `fill_*` shapes only).
//! `tests/hostile_release.rs` runs every shape and asserts the 2 s / 256 MB
//! envelope (release builds only).  This example, not the library, reads the
//! clock and `/proc`: the library itself stays free of both.

use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use gate_netlist_format::{MAX_HIER_DEPTH, MAX_NAME_LEN};
use hnl_bricks_comb::clog2;
use hnl_bricks_mem::{regfile, RegFileCfg, WritePort};
use hnl_builder::{
    Bus, Limits, NetlistBuilder, HARD_MAX_FLAT_BYTES, HARD_MAX_NETS, HARD_MAX_STORED_BYTES,
};

/// Every shape, in the order of the README table.  The first group is
/// accepted, the second refused, the third uses raised limits.
pub const SHAPES: &[&str] = &[
    // accepted with the default limits
    "wires_250k",
    "cells_100k",
    "regfile_512x32",
    "mux_flat_max",
    "ports_61x4096",
    "modules_4096",
    "ports_99k_instance",
    "ports_max_instance",
    "long_names",
    "deep_chain_63",
    "unused_plus_amplified",
    "name_clash_amplified",
    "long_prefix_amplified",
    "work_max",
    "builder_ids_1m",
    "combined_worst",
    // storage ledger filled to the brim with the things that have the most
    // allocator overhead per charged byte (`stored=` is what was charged)
    "fill_one_port",
    "fill_long_ports",
    "fill_long_names",
    "fill_tiny_modules",
    "fill_const_same",
    // refused with the default limits
    "fanout_outputs",
    "empty_instances",
    "gather_instances",
    "wide_instance_outputs",
    "hier_doubling",
    "total_bits",
    "pins_mem_100",
    "pins_mem_4096",
    "output_pins_mem",
    "multi_cells",
    "multi_empty_inst",
    "multi_wires",
    "deep_chain_100",
    "bits_amp",
    "and4_100k",
    "long_name_wires",
    "work_amp",
    "mods_4097",
    "review3_combined",
    "review3_combined_raised",
    // limits raised to their hard ceilings (outside the default envelope)
    "wires_raised",
    "cells_raised",
    "raised_both_ledgers",
    "combined_worst_raised",
];

fn hwm_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmHWM"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
        })
        .unwrap_or(0)
}

fn verdict<T>(r: Result<T, hnl_builder::BuildError>) -> String {
    match r {
        Ok(_) => "ok".to_string(),
        Err(e) => format!("refused:{}", e.to_string().replace(' ', "_")),
    }
}

/// Every limit at its hard ceiling.
fn raised() -> Limits {
    Limits {
        max_nets: HARD_MAX_NETS,
        max_stored_bytes: HARD_MAX_STORED_BYTES,
        max_flat_bytes: HARD_MAX_FLAT_BYTES,
        // review round 4, INFO-1: names and nesting at their ceilings too
        max_name_len: MAX_NAME_LEN,
        max_module_depth: MAX_HIER_DEPTH,
        ..Limits::DEFAULT
    }
}

/// One-bit wires with every limit raised to its ceiling.
const WIRES_RAISED_MAX: usize = 374_487;
/// MUX2 cells in the largest flat chain the default limits accept.
const MUX_FLAT_MAX: usize = 70_031;
/// ... and with every limit raised to its ceiling.
const MUX_RAISED_MAX: usize = 75_935;
/// NOT cells in the module nobody instantiates.
const UNUSED_CELLS: usize = 99_000;
/// Instances of the 100-cell module in `unused_plus_amplified` (639 is the
/// most the flat-byte limit allows).
const AMPLIFIED: usize = 635;
/// The same two sizes for `raised_both_ledgers`.
const RAISED_UNUSED_CELLS: usize = 108_000;
const RAISED_AMPLIFIED: usize = 650;
/// Pairs of colliding instances in `name_clash_amplified`.
const CLASH_PAIRS: usize = 315;
/// Towers in `long_prefix_amplified`.
const LONG_PREFIX_TOWERS: usize = 20;

/// Ports of the single instance in `ports_max_instance`.
const PORTS_MAX: usize = 130_371;
/// `combined_worst`: instances in the storage filler, and top instances of
/// the colliding tower.  Both are at their accept boundary: one more of
/// either is refused (`tests/hostile_release.rs` checks it).
const COMBINED_FILL: usize = 33_521;
const COMBINED_TOWERS: usize = 195;
/// The same with every limit at its ceiling.
const COMBINED_RAISED_FILL: usize = 35_917;
const COMBINED_RAISED_TOWERS: usize = 208;

/// Storage filler, part 1 (review round 3): `n` instances of a module with
/// a single one-bit port, in modules nobody instantiates.  A one-port
/// instance is the stored thing with the most allocator overhead per
/// payload byte: a 320-byte connection table for one entry and five heap
/// blocks of the 32-byte minimum.
fn fill_one_port_instances(b: &mut NetlistBuilder, n: usize) {
    b.define_module("e1", |m| {
        let _ = m.input("a", 1);
    });
    let (mut left, mut k) = (n, 0);
    while left > 0 && b.is_ok() {
        let count = left.min(90_000);
        left -= count;
        b.define_module(&format!("fill{k}"), |m| {
            let a = m.input("a", 1);
            for _ in 0..count {
                let _ = m.instance("u", "e1", &[("a", &a)]);
            }
            m.output_bus("y", &a);
        });
        k += 1;
    }
}

/// Storage filler, part 2: `n` instances of a module with ten ports whose
/// names are 100 bytes long, in modules nobody instantiates.  Nearly all
/// of what is charged for them is the finished netlist itself (pin names
/// are copied into every instance), so this is the filler whose real
/// memory comes closest to the charge (measured: 0.96).
fn fill_long_port_instances(b: &mut NetlistBuilder, n: usize) {
    let names: Vec<String> = (0..10).map(|i| format!("{}{i}", "q".repeat(100))).collect();
    b.define_module("ep", |m| {
        for p in &names {
            let _ = m.input(p, 1);
        }
    });
    let (mut left, mut k) = (n, 0);
    while left > 0 && b.is_ok() {
        let count = left.min(20_000);
        left -= count;
        b.define_module(&format!("fill{k}"), |m| {
            let a = m.input("a", 1);
            let conns: Vec<(&str, &Bus)> = names.iter().map(|p| (p.as_str(), &a)).collect();
            for i in 0..count {
                let _ = m.instance(&format!("u{i}"), "ep", &conns);
            }
            m.output_bus("y", &a);
        });
        k += 1;
    }
}

/// Flat load (review round 3): `towers` top-level instances of a six-level
/// tower whose leaves are two modules of 100 undriven wires each, named so
/// that every flattened net name of one collides with one of the other
/// (`..._u` + `w..._N` against `...` + `u_w..._N`), with 100 to 120 byte
/// names at every level.  The stored netlist is tiny; `flatten()` creates
/// 200 nets with names of about 900 bytes per tower.
fn colliding_towers(b: &mut NetlistBuilder, towers: usize) {
    let wires = |b: &mut NetlistBuilder, name: &str, hint: &str| {
        b.define_module(name, |m| {
            let a = m.input_bit("a");
            for _ in 0..100 {
                let _ = m.wire(hint);
            }
            m.output_sig("y", a);
        });
    };
    let h = "w".repeat(100);
    wires(b, "c1", &h);
    wires(b, "c2", &format!("u_{h}"));
    let y = "y".repeat(100);
    b.define_module("w0", |m| {
        let a = m.input("a", 1);
        let _ = m.instance(&y, "c2", &[("a", &a)]);
        let _ = m.instance(&format!("{y}_u"), "c1", &[("a", &a)]);
    });
    let z = "z".repeat(120);
    for d in 1..6 {
        let prev = format!("w{}", d - 1);
        b.define_module(&format!("w{d}"), |m| {
            let a = m.input("a", 1);
            let _ = m.instance(&z, &prev, &[("a", &a)]);
        });
    }
    let a = b.input("a", 1);
    let pfx = "p".repeat(110);
    for i in 0..towers {
        let _ = b.instance(&format!("{pfx}{i}"), "w5", &[("a", &a)]);
    }
}

/// What the storage ledger had charged when the last `fill_*` shape was
/// finished (printed as `stored=`; 0 for every other shape).
static STORED: AtomicU64 = AtomicU64::new(0);

/// Fill the storage ledger to within 64 KiB of its limit with `kind`, in
/// modules nobody instantiates (so the flat ledger stays empty and the
/// high-water mark is the storage alone), then finish.
///
/// These are the shapes with the most allocator overhead per charged
/// byte.  `tests/hostile_release.rs` asserts that the process high-water
/// mark does not exceed what was charged: the cost model is an upper bound
/// of real memory, not an average.
fn fill_to_the_brim(kind: &str) -> String {
    let mut b = NetlistBuilder::new("top");
    let limit = b.limits().max_stored_bytes as u64;
    let room = |m: &NetlistBuilder| m.usage().stored_bytes + (64 << 10) < limit;
    let long = "n".repeat(100);
    let ports: Vec<String> = (0..10).map(|i| format!("{}{i}", "q".repeat(100))).collect();
    b.define_module("e1", |m| {
        let _ = m.input("a", 1);
    });
    b.define_module("ep", |m| {
        for p in &ports {
            let _ = m.input(p, 1);
        }
    });
    let mut k = 0;
    while room(&b) && k < 4000 {
        b.define_module(&format!("fill{k}"), |m| {
            let a = m.input("a", 1);
            let conns: Vec<(&str, &Bus)> = ports.iter().map(|p| (p.as_str(), &a)).collect();
            if kind == "fill_tiny_modules" {
                // 4 000 modules of 20 ports: the module and port records
                for p in 0..20 {
                    let _ = m.input(&format!("p{p}"), 1);
                }
                return;
            }
            for i in 0..90_000 {
                if !room(m) {
                    break;
                }
                match kind {
                    // one connection: a 320-byte table and five 32-byte blocks
                    "fill_one_port" => {
                        let _ = m.instance("u", "e1", &[("a", &a)]);
                    }
                    // ten connections with 100-byte pin names
                    "fill_long_ports" => {
                        let _ = m.instance(&format!("u{i}"), "ep", &conns);
                    }
                    // a wire and a cell with 100-byte names
                    "fill_long_names" => {
                        let w = m.wire(&long);
                        m.cell_into("CONST_0", &[], w);
                    }
                    // one-pin cells all driving one net (refused by
                    // `validate()`, after it has looked at all of them)
                    _ => m.cell_into("CONST_0", &[], a[0]),
                }
            }
        });
        k += 1;
    }
    let a = b.input_bit("a");
    b.output_sig("y", a);
    STORED.store(b.usage().stored_bytes, Ordering::Relaxed);
    verdict(b.finish())
}

/// A module of 100 chained MUX2 cells whose wires are named `{hint}_{n}`.
/// (MUX2 has four pins: per cell it is the most expensive thing to flatten
/// that a real datapath is full of.)
fn small_module(b: &mut NetlistBuilder, name: &str, hint: &str) {
    b.define_module(name, |m| {
        let a = m.input_bit("a");
        let mut x = a;
        for _ in 0..100 {
            let w = m.wire(hint);
            m.cell_into("MUX2", &[a, x, a], w);
            x = w;
        }
        m.output_sig("y", x);
    });
}

/// Run `shape`.  `n` and `m` override the shape's main size and second
/// size (see the constants above); the tests and the README use neither.
fn run(shape: &str, n: Option<usize>, m: Option<usize>) -> String {
    match shape {
        "wires_250k" | "wires_raised" => {
            // `wires_raised` lifts every limit to its hard ceiling; the most
            // one-bit wires the storage ledger then holds is 374 487 (a
            // wire is charged 320 bytes: its record and name, and what
            // `validate()` keeps for it).
            let (mut left, mut b) = if shape == "wires_250k" {
                (n.unwrap_or(249_000), NetlistBuilder::new("top"))
            } else {
                (
                    n.unwrap_or(WIRES_RAISED_MAX),
                    NetlistBuilder::with_limits("top", raised()),
                )
            };
            while left > 0 {
                let w = left.min(4096);
                let _ = b.wires("w", w);
                left -= w;
            }
            verdict(b.finish())
        }
        "cells_100k" => {
            let mut b = NetlistBuilder::new("top");
            let a = b.input_bit("a");
            let mut x = a;
            for _ in 0..99_990 {
                x = b.not(x);
            }
            b.output_sig("y", x);
            verdict(b.finish())
        }
        "regfile_512x32" => {
            let mut b = NetlistBuilder::new("top");
            let clk = b.input("clk", 1)[0];
            let rst = b.input("rst", 1)[0];
            let cfg = RegFileCfg {
                regs: 512,
                width: 32,
                read_ports: 2,
                write_ports: 1,
            };
            let aw = clog2(cfg.regs);
            let we = b.input("we", 1)[0];
            let wa = b.input("wa", aw);
            let wd = b.input("wd", cfg.width);
            let ra0 = b.input("ra0", aw);
            let ra1 = b.input("ra1", aw);
            let outs = regfile(
                &mut b,
                cfg,
                clk,
                rst,
                &[WritePort {
                    we,
                    addr: wa,
                    data: wd,
                }],
                &[ra0, ra1],
            );
            for (i, o) in outs.iter().enumerate() {
                b.output_bus(&format!("rd{i}"), o);
            }
            verdict(b.finish())
        }
        "ports_61x4096" => {
            let mut b = NetlistBuilder::new("top");
            for p in 0..61 {
                let _ = b.input(&format!("i{p}"), 4096);
            }
            verdict(b.finish())
        }
        "modules_4096" => {
            let mut b = NetlistBuilder::new("top");
            for k in 0..4095 {
                b.define_module(&format!("m{k}"), |m| {
                    let a = m.input_bit("a");
                    let y = m.not(a);
                    m.output_sig("y", y);
                });
            }
            verdict(b.finish())
        }
        "ports_99k_instance" | "ports_max_instance" => {
            // One instance with as many one-bit ports as the storage ledger
            // allows (each port is a record in three tables and a
            // connection of three heap blocks).
            let k = if shape == "ports_99k_instance" {
                99_000
            } else {
                n.unwrap_or(PORTS_MAX)
            };
            let mut b = NetlistBuilder::new("top");
            b.define_module("wide", |m| {
                for p in 0..k {
                    m.input(&format!("i{p}"), 1);
                }
            });
            let x = b.input("x", 1);
            let names: Vec<String> = (0..k).map(|p| format!("i{p}")).collect();
            let conns: Vec<(&str, &Bus)> = names.iter().map(|n| (n.as_str(), &x)).collect();
            let _ = b.instance("u", "wide", &conns);
            verdict(b.finish())
        }
        "fanout_outputs" => {
            let mut b = NetlistBuilder::new("top");
            let a = b.input("a", 1);
            for i in 0..200_000 {
                b.output_bus(&format!("o{i}"), &a);
            }
            verdict(b.finish())
        }
        "empty_instances" => {
            let mut b = NetlistBuilder::new("top");
            b.define_module("e", |_| {});
            for _ in 0..2_000_000 {
                let _ = b.instance("u", "e", &[]);
            }
            verdict(b.finish())
        }
        "gather_instances" => {
            let mut b = NetlistBuilder::new("top");
            b.define_module("sink", |m| {
                let _ = m.input("d", 4096);
            });
            let a = b.input("a", 4096);
            let src = b.not_bus(&a);
            for i in 0..300 {
                let _ = b.instance(&format!("u{i}"), "sink", &[("d", &src)]);
            }
            verdict(b.finish())
        }
        "wide_instance_outputs" => {
            let mut b = NetlistBuilder::new("top");
            b.define_module("e", |m| {
                for p in 0..60 {
                    m.output(&format!("o{p}"), 4096);
                }
            });
            for i in 0..100_000 {
                let _ = b.instance(&format!("u{i}"), "e", &[]);
            }
            verdict(b.finish())
        }
        "hier_doubling" => {
            let mut b = NetlistBuilder::new("top");
            b.define_module("m0", |m| {
                let a = m.input("a", 1);
                m.output_bus("y0", &a);
                m.output_bus("y1", &a);
            });
            for i in 1..=30usize {
                let prev = format!("m{}", i - 1);
                b.define_module(&format!("m{i}"), |m| {
                    let a = m.input("a", 1);
                    let o1 = m.instance("u1", &prev, &[("a", &a)]);
                    let o2 = m.instance("u2", &prev, &[("a", &a)]);
                    let y0 = m.out_bus(&o1, "y0");
                    let y1 = m.out_bus(&o2, "y1");
                    m.output_bus("y0", &y0);
                    m.output_bus("y1", &y1);
                });
            }
            verdict(b.finish())
        }
        "total_bits" => {
            let mut b = NetlistBuilder::new("top");
            for k in 0..20 {
                b.define_module(&format!("m{k}"), |m| {
                    for p in 0..60 {
                        m.output(&format!("o{p}"), 4096);
                    }
                });
            }
            verdict(b.finish())
        }
        "long_names" => {
            let mut b = NetlistBuilder::new("top");
            for i in 0..5_000 {
                let n = format!("{}{i}", "n".repeat(100));
                let _ = b.input(&n, 8);
            }
            verdict(b.finish())
        }
        // ---- shapes added after review round 2 ----
        "mux_flat_max" | "cells_raised" => {
            // The largest flat design of 4-pin cells: flattening a MUX2 and
            // its output net really allocates about 1 750 bytes, so the
            // flat-byte limit, not the cell limit, is what stops it (and,
            // with every limit raised, the storage ledger).
            let (n, mut b) = if shape == "mux_flat_max" {
                (n.unwrap_or(MUX_FLAT_MAX), NetlistBuilder::new("top"))
            } else {
                (
                    n.unwrap_or(MUX_RAISED_MAX),
                    NetlistBuilder::with_limits("top", raised()),
                )
            };
            let x = b.input_bit("a");
            let mut y = x;
            for _ in 0..n {
                y = b.mux(x, y, x);
            }
            b.output_sig("y", y);
            verdict(b.finish())
        }
        "and4_100k" => {
            // 5-pin cells: refused by the storage ledger at about 62 000.
            let mut b = NetlistBuilder::new("top");
            let x = b.input_bit("a");
            let mut y = x;
            for _ in 0..99_990 {
                y = b.cell("AND4", &[x, y, x, y]);
            }
            b.output_sig("y", y);
            verdict(b.finish())
        }
        "deep_chain_63" | "deep_chain_100" => {
            // m0 <- m1 <- ... : each module instantiates the previous one.
            // 63 modules below the top make 64 levels, the format's limit.
            let k = if shape == "deep_chain_63" { 63 } else { 100 };
            let mut b = NetlistBuilder::new("top");
            b.define_module("m0", |m| {
                let a = m.input_bit("a");
                let y = m.not(a);
                m.output_sig("y", y);
            });
            for i in 1..k {
                let prev = format!("m{}", i - 1);
                b.define_module(&format!("m{i}"), |m| {
                    let a = m.input("a", 1);
                    let o = m.instance("u", &prev, &[("a", &a)]);
                    let y = m.out_bus(&o, "y");
                    m.output_bus("y", &y);
                });
            }
            let a = b.input("a", 1);
            let o = b.instance("u", &format!("m{}", k - 1), &[("a", &a)]);
            let y = b.out_bus(&o, "y");
            b.output_bus("y", &y);
            verdict(b.finish())
        }
        "pins_mem_100" | "pins_mem_4096" => {
            // A module with k one-bit inputs with 100-byte names, instantiated
            // until 4.9 million pins are connected (review round 2, HIGH 1:
            // 1.5 to 2.5 GB before pins were charged to the storage ledger).
            let k = if shape == "pins_mem_100" { 100 } else { 4096 };
            let pad = "p".repeat(100);
            let mut b = NetlistBuilder::new("top");
            b.define_module("wide", |m| {
                for p in 0..k {
                    m.input(&format!("{pad}{p}"), 1);
                }
            });
            let x = b.input("x", 1);
            let names: Vec<String> = (0..k).map(|p| format!("{pad}{p}")).collect();
            let conns: Vec<(&str, &Bus)> = names.iter().map(|n| (n.as_str(), &x)).collect();
            for i in 0..4_900_000 / k {
                let _ = b.instance(&format!("u{i}"), "wide", &conns);
            }
            verdict(b.finish())
        }
        "output_pins_mem" => {
            // The same with OUTPUT pins, which used not to be charged at all.
            let pad = "p".repeat(100);
            let mut b = NetlistBuilder::new("top");
            b.define_module("wide", |m| {
                for p in 0..100 {
                    m.output(&format!("{pad}{p}"), 1);
                }
            });
            for i in 0..49_000 {
                let _ = b.instance(&format!("u{i}"), "wide", &[]);
            }
            verdict(b.finish())
        }
        "multi_cells" => {
            // 12 sibling modules of 99 990 cells each (HIGH 2: 963 MB when
            // each module had a budget of its own).
            let mut b = NetlistBuilder::new("top");
            for i in 0..12 {
                b.define_module(&format!("m{i}"), |m| {
                    let mut x = m.input_bit("a");
                    for _ in 0..99_990 {
                        x = m.not(x);
                    }
                    m.output_sig("y", x);
                });
            }
            verdict(b.finish())
        }
        "multi_empty_inst" => {
            // 40 sibling modules of 99 990 empty instances each (HIGH 2:
            // 890 MB; an empty instance has no bits, so nothing counted it).
            let mut b = NetlistBuilder::new("top");
            b.define_module("e", |_| {});
            for i in 0..40 {
                b.define_module(&format!("m{i}"), |m| {
                    for _ in 0..99_990 {
                        let _ = m.instance("u", "e", &[]);
                    }
                });
            }
            verdict(b.finish())
        }
        "multi_wires" => {
            // 16 sibling modules of 249 000 one-bit wires each (HIGH 2:
            // 319 MB, inside the old 4M total-bit cap).
            let mut b = NetlistBuilder::new("top");
            for i in 0..16 {
                b.define_module(&format!("m{i}"), |m| {
                    let mut left = 249_000usize;
                    while left > 0 {
                        let w = left.min(4096);
                        let _ = m.wires("w", w);
                        left -= w;
                    }
                });
            }
            verdict(b.finish())
        }
        "bits_amp" => {
            // A leaf of 245 000 undriven wires instantiated 50 times
            // (MEDIUM: used to be `Ok`, then `flatten()` refused it).
            let mut b = NetlistBuilder::new("top");
            b.define_module("leaf", |m| {
                let mut left = 245_000usize;
                while left > 0 {
                    let w = left.min(4096);
                    let _ = m.wires("w", w);
                    left -= w;
                }
            });
            for i in 0..50 {
                let _ = b.instance(&format!("u{i}"), "leaf", &[]);
            }
            verdict(b.finish())
        }
        "long_name_wires" => {
            // 249 000 wires with 120-byte names: names are charged too.
            let hint = "n".repeat(120);
            let mut b = NetlistBuilder::new("top");
            let mut left = 249_000usize;
            while left > 0 {
                let w = left.min(4096);
                let _ = b.wires(&hint, w);
                left -= w;
            }
            verdict(b.finish())
        }
        "work_max" | "work_amp" => {
            // Instances binding 4 096 bits each cost flatten 8 194 steps:
            // 600 of them fit the format's 5 million, 2 000 do not.
            let mut b = NetlistBuilder::new("top");
            b.define_module("m", |m| {
                let _ = m.input("d", 4096);
            });
            let x = b.input("x", 4096);
            let k = if shape == "work_max" { 600 } else { 2000 };
            for i in 0..n.unwrap_or(k) {
                let _ = b.instance(&format!("u{i}"), "m", &[("d", &x)]);
            }
            verdict(b.finish())
        }
        "mods_4097" => {
            // 4 096 child modules plus the top is one module too many.
            let mut b = NetlistBuilder::new("top");
            for k in 0..4096 {
                b.define_module(&format!("m{k}"), |_| {});
            }
            verdict(b.finish())
        }
        "builder_ids_1m" => {
            // A million builders: identities never repeat and cost nothing.
            let mut n = 0usize;
            for _ in 0..1_000_000 {
                n += NetlistBuilder::new("t").name().len();
            }
            if n == 1_000_000 {
                "ok".to_string()
            } else {
                "refused:count".to_string()
            }
        }
        "unused_plus_amplified" | "raised_both_ledgers" => {
            // Both ledgers at once: modules nobody instantiates fill the
            // storage ledger, and a small module instantiated many times
            // fills the flat ledger of the top.  (`raised_both_ledgers`:
            // the same with every limit at its ceiling.)
            let raise = shape == "raised_both_ledgers";
            let mut b = if raise {
                NetlistBuilder::with_limits("top", raised())
            } else {
                NetlistBuilder::new("top")
            };
            let (unused, amplified) = if raise {
                (RAISED_UNUSED_CELLS, RAISED_AMPLIFIED)
            } else {
                (UNUSED_CELLS, AMPLIFIED)
            };
            let mut left = n.unwrap_or(unused);
            let mut k = 0;
            while left > 0 {
                // at most 90 000 cells per module (the flat cell limit)
                let cells = left.min(90_000);
                left -= cells;
                b.define_module(&format!("unused{k}"), |m| {
                    let mut x = m.input_bit("a");
                    for _ in 0..cells {
                        x = m.not(x);
                    }
                    m.output_sig("y", x);
                });
                k += 1;
            }
            small_module(&mut b, "c", "w");
            let a = b.input("a", 1);
            for i in 0..m.unwrap_or(amplified) {
                let _ = b.instance(&format!("u{i}"), "c", &[("a", &a)]);
            }
            verdict(b.finish())
        }
        "name_clash_amplified" => {
            // As above, but every other instance flattens to names that
            // collide with its neighbour's (`x7` + `u_w_0` and `x7_u` +
            // `w_0`), which the format charges for; the builder's flat
            // ledger charges every prefixed name as if it collided.
            let mut b = NetlistBuilder::new("top");
            b.define_module("unused", |m| {
                let mut x = m.input_bit("a");
                for _ in 0..n.unwrap_or(UNUSED_CELLS) {
                    x = m.not(x);
                }
                m.output_sig("y", x);
            });
            small_module(&mut b, "c1", "w");
            small_module(&mut b, "c2", "u_w");
            let a = b.input("a", 1);
            for i in 0..m.unwrap_or(CLASH_PAIRS) {
                let _ = b.instance(&format!("x{i}"), "c2", &[("a", &a)]);
                let _ = b.instance(&format!("x{i}_u"), "c1", &[("a", &a)]);
            }
            verdict(b.finish())
        }
        "long_prefix_amplified" => {
            // A 60-level tower with 120-byte instance names: the flattened
            // names are 7 KB each, so names dominate the flat bytes.
            let name = "i".repeat(120);
            let mut b = NetlistBuilder::new("top");
            small_module(&mut b, "t0", "w");
            for i in 1..60 {
                let prev = format!("t{}", i - 1);
                b.define_module(&format!("t{i}"), |m| {
                    let a = m.input("a", 1);
                    let o = m.instance(&name, &prev, &[("a", &a)]);
                    let y = m.out_bus(&o, "y");
                    m.output_bus("y", &y);
                });
            }
            let a = b.input("a", 1);
            for _ in 0..n.unwrap_or(LONG_PREFIX_TOWERS) {
                let _ = b.instance(&name, "t59", &[("a", &a)]);
            }
            verdict(b.finish())
        }
        "fill_one_port" | "fill_long_ports" | "fill_long_names" | "fill_tiny_modules"
        | "fill_const_same" => fill_to_the_brim(shape),
        "review3_combined" | "review3_combined_raised" => {
            // The reviewer's round-3 probe, verbatim: a storage ledger
            // filled with one-port instances (then under-charged by 11%)
            // next to a flat ledger filled with colliding names (then
            // under-charged by 21%).  Accepted at 259 MB with the default
            // limits and at 318 MB with every limit raised; now the filler
            // alone runs out of storage two thirds of the way.
            let raise = shape == "review3_combined_raised";
            let mut b = if raise {
                NetlistBuilder::with_limits("top", raised())
            } else {
                NetlistBuilder::new("top")
            };
            let (fill, towers) = if raise {
                (284_500, 258)
            } else {
                (199_030, 246)
            };
            fill_one_port_instances(&mut b, n.unwrap_or(fill));
            colliding_towers(&mut b, m.unwrap_or(towers));
            verdict(b.finish())
        }
        "combined_worst" | "combined_worst_raised" => {
            // Both ledgers full at once, each with the load whose real
            // memory is closest to what it is charged: the long-port
            // filler in storage, the colliding towers in the flat ledger.
            // The sizes are the accept boundary of each ledger.
            let raise = shape == "combined_worst_raised";
            let mut b = if raise {
                NetlistBuilder::with_limits("top", raised())
            } else {
                NetlistBuilder::new("top")
            };
            let (fill, towers) = if raise {
                (COMBINED_RAISED_FILL, COMBINED_RAISED_TOWERS)
            } else {
                (COMBINED_FILL, COMBINED_TOWERS)
            };
            fill_long_port_instances(&mut b, n.unwrap_or(fill));
            colliding_towers(&mut b, m.unwrap_or(towers));
            verdict(b.finish())
        }
        other => format!("unknown_shape:{other}"),
    }
}

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_else(|| "all".to_string());
    if arg == "list" {
        for s in SHAPES {
            println!("{s}");
        }
        return;
    }
    if arg == "all" {
        let me = std::env::current_exe().expect("current exe");
        for s in SHAPES {
            let out = Command::new(&me).arg(s).output().expect("spawn");
            print!("{}", String::from_utf8_lossy(&out.stdout));
        }
        return;
    }
    let t = Instant::now();
    let size = |i: usize| std::env::args().nth(i).and_then(|s| s.parse().ok());
    let v = run(&arg, size(2), size(3));
    println!(
        "shape={arg} verdict={v} secs={:.3} hwm_kb={} stored={}",
        t.elapsed().as_secs_f64(),
        hwm_kb(),
        STORED.load(Ordering::Relaxed)
    );
}
