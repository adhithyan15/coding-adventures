//! `vga-timing` against an arithmetic reference written in this file: the simulator runs the
//! netlist from reset and every pin is compared with what division and remainder of the clock
//! number say, on every clock of whole frames.
//!
//! This is a *unit* check of the builder crate.  The brick's real evidence (the SAT miters, the
//! exhaustive twin, the controls) is in `brick-proofs`, against the models of `brick-models`;
//! this file does not import them (the builder crates must not depend on `brick-models`).

use gate_netlist_format::Netlist;
use hardware_vm::hnl::HnlSimulator64;
use hnl_bricks_io::{
    vga_timing, vga_timing_inst, vga_timing_module, VgaAxis, VgaTimingCfg, VGA_MAX_TOTAL,
};
use hnl_builder::{BuildError, NetlistBuilder};

fn axis(visible: usize, front: usize, sync: usize, back: usize) -> VgaAxis {
    VgaAxis {
        visible,
        front,
        sync,
        back,
    }
}

fn cfg(h: VgaAxis, v: VgaAxis, h_high: bool, v_high: bool) -> VgaTimingCfg {
    VgaTimingCfg {
        h,
        v,
        h_sync_high: h_high,
        v_sync_high: v_high,
    }
}

/// The inline form as a top module with the seven outputs.
fn inline_netlist(c: &VgaTimingCfg) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let o = vga_timing(&mut b, c, clk, rst).expect("valid parameters");
    b.output_bus("h", &o.h);
    b.output_bus("v", &o.v);
    b.output_sig("hsync", o.hsync);
    b.output_sig("vsync", o.vsync);
    b.output_sig("active", o.active);
    b.output_sig("line_end", o.line_end);
    b.output_sig("frame_end", o.frame_end);
    b.finish().expect("builds")
}

/// The instance form, same ports.
fn instance_netlist(c: &VgaTimingCfg) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let o = vga_timing_inst(&mut b, "u_vga", c, clk, rst).expect("valid parameters");
    b.output_bus("h", &o.h);
    b.output_bus("v", &o.v);
    b.output_sig("hsync", o.hsync);
    b.output_sig("vsync", o.vsync);
    b.output_sig("active", o.active);
    b.output_sig("line_end", o.line_end);
    b.output_sig("frame_end", o.frame_end);
    b.finish().expect("builds")
}

/// What the pins must show `t` clocks after reset: arithmetic, no counter.
fn expected(c: &VgaTimingCfg, t: usize) -> [u64; 7] {
    let ht = c.h.total().unwrap();
    let vt = c.v.total().unwrap();
    let (x, y) = (t % ht, (t / ht) % vt);
    let h_pulse = x.wrapping_sub(c.h.visible + c.h.front) < c.h.sync;
    let v_pulse = y.wrapping_sub(c.v.visible + c.v.front) < c.v.sync;
    [
        x as u64,
        y as u64,
        u64::from(h_pulse == c.h_sync_high),
        u64::from(v_pulse == c.v_sync_high),
        u64::from(x < c.h.visible && y < c.v.visible),
        u64::from(x == ht - 1),
        u64::from(x == ht - 1 && y == vt - 1),
    ]
}

const PINS: [&str; 7] = [
    "h",
    "v",
    "hsync",
    "vsync",
    "active",
    "line_end",
    "frame_end",
];

fn read(sim: &HnlSimulator64) -> [u64; 7] {
    let mut out = [0u64; 7];
    for (o, name) in out.iter_mut().zip(PINS) {
        *o = sim.read_lane(name, 0).unwrap();
    }
    out
}

/// Reset with the asynchronous pin, release it, and compare `clocks` clocks.
fn run_from_reset(nl: &Netlist, c: &VgaTimingCfg, clocks: usize) {
    let mut sim = HnlSimulator64::new(nl).expect("simulator");
    sim.set_input_lanes("rst", &[u64::MAX]).unwrap();
    // While reset is held the pins show the reset state at once (asynchronous reset).
    assert_eq!(read(&sim), expected(c, 0), "pins while reset is held");
    sim.set_input_lanes("rst", &[0]).unwrap();
    for t in 0..clocks {
        assert_eq!(read(&sim), expected(c, t), "clock {t}");
        sim.tick("clk").unwrap();
    }
}

#[test]
fn small_configurations_match_arithmetic_for_two_frames_in_both_forms() {
    let configs = [
        // totals 8 x 4, a positive h pulse and a negative v pulse, porches of different lengths
        cfg(axis(3, 1, 2, 2), axis(1, 0, 2, 1), true, false),
        // totals 5 x 5: not powers of two, so the registers hold values above the totals
        cfg(axis(1, 0, 2, 2), axis(2, 0, 2, 1), false, true),
        // a pulse that ends exactly at the end of the line (back porch 0, total 8 = 2^3)
        cfg(axis(4, 2, 2, 0), axis(2, 1, 1, 0), true, true),
        // the 8 x 5 twin of brick-proofs: the sync window ends at 2^3 (`at_least_const` with
        // k = 2^w, the constant 0), the terminal count 7 is all ones, and the frame is 5 lines
        cfg(axis(3, 1, 4, 0), axis(2, 1, 1, 1), false, true),
        // the smallest legal axis: one visible clock, one sync clock
        cfg(axis(1, 0, 1, 0), axis(1, 0, 1, 0), false, false),
        // the widest pulse: nothing but sync after one visible clock
        cfg(axis(1, 0, 6, 0), axis(1, 0, 2, 0), false, false),
    ];
    for c in &configs {
        let frame = c.h.total().unwrap() * c.v.total().unwrap();
        run_from_reset(&inline_netlist(c), c, 2 * frame + 3);
        run_from_reset(&instance_netlist(c), c, 2 * frame + 3);
    }
}

#[test]
fn the_default_640x480_frame_matches_arithmetic_on_every_clock() {
    let c = VgaTimingCfg::vga_640x480();
    assert_eq!(c.h.total(), Some(800));
    assert_eq!(c.v.total(), Some(525));
    assert_eq!((c.h_bits(), c.v_bits()), (Some(10), Some(10)));
    // One whole frame, 420 000 clocks, and the first line of the next.
    run_from_reset(&instance_netlist(&c), &c, 800 * 525 + 800);
}

#[test]
fn reset_in_the_middle_of_a_frame_returns_to_the_start() {
    let c = cfg(axis(3, 1, 2, 2), axis(1, 0, 2, 1), true, false);
    let nl = inline_netlist(&c);
    let mut sim = HnlSimulator64::new(&nl).unwrap();
    sim.set_input_lanes("rst", &[0]).unwrap();
    for _ in 0..13 {
        sim.tick("clk").unwrap();
    }
    assert_ne!(read(&sim), expected(&c, 0));
    sim.set_input_lanes("rst", &[u64::MAX]).unwrap();
    assert_eq!(read(&sim), expected(&c, 0));
    sim.tick("clk").unwrap();
    sim.set_input_lanes("rst", &[0]).unwrap();
    for t in 0..40 {
        assert_eq!(
            read(&sim),
            expected(&c, t),
            "clock {t} after the second reset"
        );
        sim.tick("clk").unwrap();
    }
}

#[test]
fn the_module_name_carries_every_parameter() {
    let a = cfg(axis(3, 1, 2, 2), axis(1, 0, 2, 1), true, false);
    let mut names = Vec::new();
    let mut variants = vec![a];
    let mut v = a;
    v.h.visible += 1;
    variants.push(v);
    v = a;
    v.h.front += 1;
    variants.push(v);
    v = a;
    v.h.sync += 1;
    variants.push(v);
    v = a;
    v.h.back += 1;
    variants.push(v);
    v = a;
    v.v.visible += 1;
    variants.push(v);
    v = a;
    v.v.front += 1;
    variants.push(v);
    v = a;
    v.v.sync += 1;
    variants.push(v);
    v = a;
    v.v.back += 1;
    variants.push(v);
    v = a;
    v.h_sync_high = !v.h_sync_high;
    variants.push(v);
    v = a;
    v.v_sync_high = !v.v_sync_high;
    variants.push(v);
    for c in &variants {
        let mut b = NetlistBuilder::new("top");
        names.push(vga_timing_module(&mut b, c));
        assert!(b.finish().is_ok());
    }
    let mut sorted = names.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), names.len(), "names {names:?}");
    // Asking twice for the same configuration shares one module.
    let mut b = NetlistBuilder::new("top");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let first = vga_timing_inst(&mut b, "u0", &a, clk, rst).unwrap();
    let second = vga_timing_inst(&mut b, "u1", &a, clk, rst).unwrap();
    b.output_bus("h0", &first.h);
    b.output_bus("h1", &second.h);
    assert!(b.finish().is_ok());
}

fn fails(c: &VgaTimingCfg) -> BuildError {
    let mut b = NetlistBuilder::new("top");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    assert!(vga_timing(&mut b, c, clk, rst).is_none());
    b.finish().unwrap_err()
}

#[test]
fn out_of_range_parameters_are_typed_errors_not_panics() {
    let ok = axis(3, 1, 2, 2);
    let bad_axes = [
        axis(0, 1, 2, 2),
        axis(3, 1, 0, 2),
        axis(VGA_MAX_TOTAL, 1, 1, 0),
        axis(usize::MAX, 1, 1, 1),
        axis(1, usize::MAX, 1, 1),
        axis(1, 1, usize::MAX, 1),
        axis(1, 1, 1, usize::MAX),
        axis(usize::MAX, usize::MAX, usize::MAX, usize::MAX),
    ];
    for a in bad_axes {
        assert!(!a.is_valid(), "{a:?}");
        for c in [cfg(a, ok, false, false), cfg(ok, a, false, false)] {
            assert!(!c.is_valid());
            assert_eq!(
                (c.h_bits().is_some(), c.v_bits().is_some()),
                (c.h.is_valid(), c.v.is_valid())
            );
            assert!(matches!(fails(&c), BuildError::BadParameter(_)));
            // the module and instance forms refuse too
            let mut b = NetlistBuilder::new("top");
            let clk = b.input_bit("clk");
            let rst = b.input_bit("rst");
            let _ = vga_timing_module(&mut b, &c);
            assert!(vga_timing_inst(&mut b, "u", &c, clk, rst).is_none());
            assert!(matches!(
                b.finish().unwrap_err(),
                BuildError::BadParameter(_)
            ));
        }
    }
    // the largest legal axis builds
    let big = axis(VGA_MAX_TOTAL - 3, 1, 1, 1);
    assert!(big.is_valid());
    let c = cfg(big, big, false, false);
    let mut b = NetlistBuilder::new("top");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let o = vga_timing(&mut b, &c, clk, rst).unwrap();
    assert_eq!((o.h.len(), o.v.len()), (12, 12));
    b.output_bus("h", &o.h);
    assert!(b.finish().is_ok());
}

#[test]
fn a_failed_builder_stays_failed() {
    let mut b = NetlistBuilder::new("top");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let bad = cfg(axis(0, 0, 0, 0), axis(0, 0, 0, 0), false, false);
    assert!(vga_timing(&mut b, &bad, clk, rst).is_none());
    // a valid request on a builder that already failed gives nothing and does not panic
    let good = VgaTimingCfg::vga_640x480();
    let _ = vga_timing_module(&mut b, &good);
    assert!(vga_timing_inst(&mut b, "u", &good, clk, rst).is_none());
    assert!(b.finish().is_err());
}
