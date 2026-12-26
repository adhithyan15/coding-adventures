//! G1-06: the glue `ig1_lead` on its own, against the formulas of spec section 4.6.
//!
//! The combinational outputs (`nstart`, `start`, `dload`, `x0..`, `y`) are functions of the
//! brick's `(h', v')` only, so they are enumerated over **every reachable position**, all
//! 800 x 525 = 420,000 of them (the unreachable `h >= 800`, `v >= 525` are not claimed by that
//! sweep: the brick never produces them; the sabotage sweep below adds a few unreachable `v`). The sequential outputs (`f`, `grp`, `frm`, the `hold`
//! synchroniser) are checked through the whole chip in `test_top.rs`.
//!
//! ```text
//!   t = h mod 16     nstart = (t != 0)   start = (t == 0)   dload = (t == 15)
//!   g = ((h >> 4) + 1) mod 50            x_k = ((g << log2 lanes) | k) mod 2^W
//!   y = (((h >= 784) ? (v + 1) mod 525 : v) >> 1) mod 2^W
//! ```
//!
//! Sabotage: every single-cell mutant of the glue (AND <-> OR, NOT <-> BUF, ...) is run against
//! a thinned check (every `h` of 30 chosen `v`, plus three unreachable ones), and each must be
//! caught unless it sits in a cell no combinational output can see. That is the **combinational
//! cone** only: the `f` counter, `frm`, `grp` and the `hold` synchroniser are sequential and are
//! not outputs of this netlist, so their cells are covered by the top-level tests of
//! `test_top.rs` (hold, the strobes, the natural frame-boundary crossing and the full-frame run).

mod common;

use common::*;
use gate_netlist_format::Netlist;
use hardware_vm::hnl::HnlSimulator64;
use hnl_builder::NetlistBuilder;
use ingotg1_netlist::{lead, lead_module, LeadCfg};

fn lead_nl(cfg: LeadCfg, module: bool) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let h = b.input("h", 10);
    let v = b.input("v", 10);
    let hold = b.input_bit("hold");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    if module {
        let name = lead_module(&mut b, &cfg);
        let o = b.instance(
            "u",
            &name,
            &[
                ("h", &h),
                ("v", &v),
                ("hold", &vec![hold]),
                ("clk", &vec![clk]),
                ("rst", &vec![rst]),
            ],
        );
        for p in ["nstart", "start", "dload"] {
            let s = b.out_sig(&o, p);
            b.output_sig(p, s);
        }
        for k in 0..cfg.lanes {
            let x = b.out_bus(&o, &format!("x{k}"));
            b.output_bus(&format!("x{k}"), &x);
        }
        let y = b.out_bus(&o, "y");
        b.output_bus("y", &y);
    } else {
        let l = lead(&mut b, &cfg, &h, &v, hold, clk, rst).expect("builds");
        b.output_sig("nstart", l.nstart);
        b.output_sig("start", l.start);
        b.output_sig("dload", l.dload);
        for (k, x) in l.x.iter().enumerate() {
            b.output_bus(&format!("x{k}"), x);
        }
        b.output_bus("y", &l.y);
    }
    b.finish().expect("build")
}

fn names(cfg: &LeadCfg) -> Vec<String> {
    let mut n: Vec<String> = ["nstart", "start", "dload"].map(String::from).to_vec();
    n.extend((0..cfg.lanes).map(|k| format!("x{k}")));
    n.push("y".into());
    n
}

/// The spec's formulas: the expected value of each output in [`names`] order.
fn spec(cfg: &LeadCfg, h: usize, v: usize) -> Vec<u64> {
    let mask = (1u64 << cfg.width) - 1;
    let t = h % 16;
    let g = (((h >> 4) + 1) % 50) as u64;
    let lg = cfg.lane_bits();
    let pre = h >= 784;
    // The brick never counts past 524, so for v <= 524 this is `(v + 1) mod 525`; the compare
    // is exact, so the same formula holds on the unreachable v too (it only wraps at 524).
    let vv = match (pre, v) {
        (true, 524) => 0,
        (true, _) => v + 1,
        _ => v,
    };
    let mut out = vec![u64::from(t != 0), u64::from(t == 0), u64::from(t == 15)];
    out.extend((0..cfg.lanes).map(|k| ((g << lg) | k as u64) & mask));
    out.push(((vv >> 1) as u64) & mask);
    out
}

/// Check the points `(h, v)` for the given `v` values and every `h` in 0..800; the first
/// mismatch is an `Err("mismatch: ...")`, else the number of points.
fn check(nl: &Netlist, cfg: &LeadCfg, vs: &[usize]) -> Result<usize, String> {
    let mut sim = HnlSimulator64::new(nl).map_err(|e| format!("simulator: {e:?}"))?;
    let outs = names(cfg);
    let mut points = Vec::new();
    for &v in vs {
        for h in 0..800 {
            points.push((h, v));
        }
    }
    for chunk in points.chunks(64) {
        let lanes_of = |f: &dyn Fn(&(usize, usize)) -> u64, w: u32| -> Vec<u64> {
            (0..w)
                .map(|bit| {
                    chunk
                        .iter()
                        .enumerate()
                        .fold(0u64, |a, (l, p)| a | (((f(p) >> bit) & 1) << l))
                })
                .collect()
        };
        sim.set_input_lanes("h", &lanes_of(&|p| p.0 as u64, 10))
            .map_err(|e| format!("{e:?}"))?;
        sim.set_input_lanes("v", &lanes_of(&|p| p.1 as u64, 10))
            .map_err(|e| format!("{e:?}"))?;
        for (l, &(h, v)) in chunk.iter().enumerate() {
            let want = spec(cfg, h, v);
            for (name, w) in outs.iter().zip(want) {
                let got = sim.read_lane(name, l).map_err(|e| format!("{e:?}"))?;
                if got != w {
                    return Err(format!(
                        "mismatch: {name} at h={h} v={v}: got {got:#x}, want {w:#x}"
                    ));
                }
            }
        }
    }
    Ok(points.len())
}

const CFGS: [LeadCfg; 4] = [
    LeadCfg { lanes: 4, width: 8 },
    LeadCfg { lanes: 2, width: 8 },
    LeadCfg { lanes: 4, width: 4 },
    LeadCfg { lanes: 2, width: 6 },
];

#[test]
fn every_reachable_position_matches_the_spec_formulas() {
    for cfg in CFGS {
        for module in [false, true] {
            let nl = lead_nl(cfg, module);
            assert_valid(&nl);
            let all: Vec<usize> = (0..525).collect();
            let n = check(&nl, &cfg, &all).unwrap_or_else(|e| panic!("{cfg:?}: {e}"));
            assert_eq!(n, 800 * 525, "every reachable (h, v) was enumerated");
        }
    }
}

#[test]
fn the_group_wraps_and_the_next_line_leads_by_construction() {
    // The three facts of section 4.2 that the formulas hide, spelled out on one cfg.
    let cfg = LeadCfg::G1;
    // group 0 of the next line is computed in the pre-roll h' = 784..799
    assert_eq!(spec(&cfg, 784, 7)[3], 0, "x0 = 0 in the pre-roll");
    // ... with the next line's y: line 7 (y = 3) pre-rolls line 8 (y = 4)
    assert_eq!(spec(&cfg, 784, 7)[7], 4);
    assert_eq!(spec(&cfg, 783, 7)[7], 3);
    // the last line pre-rolls line 0
    assert_eq!(spec(&cfg, 790, 524)[7], 0);
    // group 1 is computed at h' = 0..15
    assert_eq!(spec(&cfg, 5, 7)[3], 4, "x0 = 4 * 1");
}

#[test]
fn bad_shapes_are_build_errors() {
    for (lanes, width) in [(3, 8), (4, 2), (4, 5), (4, 10), (1, 8), (8, 8)] {
        let cfg = LeadCfg { lanes, width };
        let mut b = NetlistBuilder::new("t");
        let h = b.input("h", 10);
        let v = b.input("v", 10);
        let (hold, clk, rst) = (b.input_bit("hold"), b.input_bit("clk"), b.input_bit("rst"));
        assert!(lead(&mut b, &cfg, &h, &v, hold, clk, rst).is_none());
        assert!(b.finish().is_err(), "{lanes}x{width}");
        let mut b = NetlistBuilder::new("t");
        let _ = lead_module(&mut b, &cfg);
        assert!(b.finish().is_err(), "module {lanes}x{width}");
    }
    // wrong bus widths
    let mut b = NetlistBuilder::new("t");
    let h = b.input("h", 9);
    let v = b.input("v", 10);
    let (hold, clk, rst) = (b.input_bit("hold"), b.input_bit("clk"), b.input_bit("rst"));
    assert!(lead(&mut b, &LeadCfg::G1, &h, &v, hold, clk, rst).is_none());
    assert!(b.finish().is_err());
}

#[test]
fn every_single_cell_fault_in_the_combinational_glue_is_caught() {
    let cfg = LeadCfg::G1;
    let nl = lead_nl(cfg, false);
    // thinned `v` set: the edges of the frame, the wrap and a few in the middle
    let vs = [
        0usize, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 15, 16, 31, 32, 100, 127, 128, 239, 240, 255, 256,
        478, 479, 480, 511, 512, 522, 523, 524,
        // unreachable v that differ from 524 in a bit the reachable ones never set or clear
        540, 780, 1023,
    ];
    let (total, alive) = survivors(&nl, &|m| check(m, &cfg, &vs));
    assert!(total > 100, "{total} mutants");
    // With the unreachable v in the thinned set the exact compare `v == 524` is fully observed. A mutant that survives must be one no combinational output can see: the flops and the
    // cells of f / frm / grp / hold, which this netlist does not expose.
    let outs = ["nstart", "start", "dload", "x0", "x1", "x2", "x3", "y"];
    let live = cone(&nl, Some(&outs));
    let dead = dead_cells(&nl);
    let bad: Vec<&String> = alive
        .iter()
        .filter(|d| {
            let cell = d.split(':').next().unwrap_or("");
            live.contains(cell) && !dead.contains(cell)
        })
        .collect();
    assert!(
        bad.is_empty(),
        "surviving mutants in the output cones: {bad:?}"
    );
}
