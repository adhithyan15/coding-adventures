//! P6d: the chip from reset against the timing spec at the pins, two frames and two lines, every
//! pin every clock. A simulation, rung `tested`.
//!
//! The full run is 841,600 clocks: it takes about 15 seconds in release and minutes in debug, so
//! the tests that run the whole of it are `#[ignore]`d in the debug profile and BUILD runs them in
//! release. The controls that the first few hundred clocks already reject run in every profile.

use hnl_bricks_io::VgaTimingCfg;
use ingotg1_proofs::sabotage::{top_plan_netlist, Select, TopPlan};
use ingotg1_proofs::timing_spec::{
    f_of_frame, hsync_low, run, visible, vsync_low, CLOCKS, FRAME, LINE,
};

fn plan_run(plan: &TopPlan) -> Result<ingotg1_proofs::timing_spec::Run, String> {
    let nl = top_plan_netlist(plan).expect("the rebuild");
    run(&nl).map_err(|m| m.to_string())
}

fn brick(edit: impl FnOnce(&mut VgaTimingCfg)) -> TopPlan {
    let mut cfg = VgaTimingCfg::vga_640x480();
    edit(&mut cfg);
    TopPlan {
        brick: cfg,
        ..TopPlan::real()
    }
}

#[test]
fn the_unfaulted_rebuild_of_the_plan_is_the_real_chip() {
    let real = ingotg1_netlist::build_top(4, 8).unwrap();
    assert_eq!(top_plan_netlist(&TopPlan::real()).unwrap(), real);
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "841,600 clocks: run in release (BUILD does)"
)]
fn the_real_chip_matches_the_spec_at_every_pin_for_two_frames_and_two_lines() {
    let nl = ingotg1_netlist::build_top(4, 8).unwrap();
    let r = run(&nl).expect("the chip matches the timing spec");
    assert_eq!(r.clocks, CLOCKS);
    assert_eq!(CLOCKS, 841_600);
    assert_eq!((r.shaders, r.frm_high), (8, 2));
    // 96 clocks per line for 1,052 lines (two frames and two lines), 2 x 800 per vsync pulse.
    assert_eq!(r.hsync_low, 96 * (2 * 525 + 2));
    assert_eq!(r.vsync_low, 2 * 2 * LINE);
    assert_eq!(r.colours, 8 * (CLOCKS - 32));
    // Deterministic: the trace is a function of the chip and the spec.
    assert_eq!(r.trace.len(), 64);
}

/// T-c: the spec itself encodes the VGA numbers, independently of the netlist.
#[test]
fn the_spec_has_the_vga_run_lengths_and_porches() {
    let runs = |f: &dyn Fn(u64) -> bool, n: u64| -> Vec<(bool, u64)> {
        let mut out: Vec<(bool, u64)> = Vec::new();
        for i in 0..n {
            let b = f(i);
            match out.last_mut() {
                Some((v, len)) if *v == b => *len += 1,
                _ => out.push((b, 1)),
            }
        }
        out
    };
    // Per line: 640 visible, 16 front, 96 sync, 48 back.
    let h = runs(&|c| hsync_low(c % LINE), LINE);
    assert_eq!(h, [(false, 656), (true, 96), (false, 48)]);
    let w = runs(&|c| visible(c % LINE, 0), LINE);
    assert_eq!(w, [(true, 640), (false, 160)]);
    // Per frame: 480 visible lines, 10 front, 2 sync, 33 back.
    let v = runs(&|l| vsync_low(l), 525);
    assert_eq!(v, [(false, 490), (true, 2), (false, 33)]);
    let rows = runs(&|l| visible(0, l), 525);
    assert_eq!(rows, [(true, 480), (false, 45)]);
    // Two lines of vsync are 2 x 800 clocks, every 420,000.
    let low: u64 = (0..FRAME).filter(|c| vsync_low(c / LINE)).count() as u64;
    assert_eq!(low, 2 * LINE);
    assert_eq!(FRAME, 800 * 525);
    // f: 0 in frame 0, 1 afterwards (hold from frame 1).
    assert_eq!((f_of_frame(0), f_of_frame(1), f_of_frame(2)), (0, 1, 1));
}

// ------------------------------------------------------ the sabotage controls --

/// Controls that the first clocks already reject.
#[test]
fn early_pin_faults_are_rejected_in_every_profile() {
    let cases: Vec<(&str, TopPlan, &str)> = vec![
        (
            "display select h[1:0]",
            TopPlan {
                select: Select::LowBits,
                ..TopPlan::real()
            },
            "colour",
        ),
        (
            "display select {h[2], h[3]}",
            TopPlan {
                select: Select::Reversed,
                ..TopPlan::real()
            },
            "colour",
        ),
        (
            "hs stored active-low (pin low in reset)",
            TopPlan {
                hs_stored_active_low: true,
                ..TopPlan::real()
            },
            "reset image",
        ),
        (
            "hsync 95 clocks",
            brick(|c| {
                c.h.sync = 95;
                c.h.back = 49;
            }),
            "hsync_n",
        ),
        ("h wraps at 798", brick(|c| c.h.back = 46), "uio_out"),
        ("h wraps at 800", brick(|c| c.h.back = 49), "colour"),
        ("vsync polarity", brick(|c| c.v_sync_high = true), "vsync_n"),
        ("hsync polarity", brick(|c| c.h_sync_high = true), "hsync_n"),
        (
            "active window one clock too long",
            brick(|c| {
                c.h.visible = 641;
                c.h.front = 15;
            }),
            "colour",
        ),
    ];
    for (name, plan, word) in cases {
        let e = plan_run(&plan).expect_err(name);
        assert!(e.contains(word), "{name}: {e}");
    }
}

/// `v` wraps at 524: seen at the end of the frame, 419,200 clocks in.
#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "420,000 clocks: run in release (BUILD does)"
)]
fn v_wrapping_at_524_is_rejected_at_the_end_of_the_first_frame() {
    let e = plan_run(&brick(|c| c.v.back = 32)).expect_err("v wraps at 524");
    assert!(e.starts_with("clock 419200"), "{e}");
}

/// The review finding: the `hold` pin read from the wrong `uio_in` bit. It changes only `f`, and
/// `f` is visible only through a shader that reads it: the hold schedule of the run (low in frame
/// 0, high from frame 1) shows it in the first lines of frame 2.
#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "841,600 clocks: run in release (BUILD does)"
)]
fn hold_read_from_another_uio_in_bit_is_rejected_in_the_third_frame() {
    // One wrong pin: each run is 841,600 clocks (the coverage run has a timeout to respect).
    let pin = 5usize;
    let e = plan_run(&TopPlan {
        hold_pin: pin,
        ..TopPlan::real()
    })
    .expect_err("a wrong hold pin");
    assert!(e.starts_with("clock 84"), "hold pin {pin}: {e}");
    // Caught by the frame counter read off the flops at the start of frame 2 (the wrong pin lets
    // `f` run on), before the colour of the first lines shows it.
    assert!(e.contains("f is 2 at the start of frame 2"), "{e}");
}
