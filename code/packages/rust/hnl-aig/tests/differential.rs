//! VER18 section 4.1: the differential test. Two (really three) independent
//! readings of the cycle semantics must agree on every output every cycle
//! and every state bit after every edge:
//!
//! ```text
//!   E2  hnl-aig + Aig::simulate (64 lanes per call)       <- under test
//!   E0  hnl_flat::Machine        (HNLF 1.5, one lane)     <- the reference model
//!   E1  hardware-vm HnlSimulator64 (the HNL cycle kernel, 64 lanes)
//! ```

mod common;
use common::*;
use hnl_flat::to_netlist;

/// Random designs against `Machine` on all 64 lanes.
#[test]
fn random_designs_against_the_reference_machine() {
    let mut rng = Rng::new(0x1A2B_3C4D_5E6F_7081);
    for _ in 0..300 {
        let flat = random_flat(&mut rng, Cfg::SMALL);
        let cut = imp(&flat);
        let probs = probs_mixed(&cut);
        diff_machine(&flat, &cut, &mut rng, 48, 64, &probs);
    }
    report("random vs Machine");
}

/// Larger random designs, fewer of them.
#[test]
fn larger_random_designs_against_the_reference_machine() {
    let cfg = Cfg {
        max_in_ports: 6,
        max_width: 8,
        max_flops: 40,
        max_cells: 300,
        single_port_controls: false,
    };
    let mut rng = Rng::new(0xFEED_0001);
    for _ in 0..40 {
        let flat = random_flat(&mut rng, cfg);
        let cut = imp(&flat);
        let probs = probs_mixed(&cut);
        diff_machine(&flat, &cut, &mut rng, 40, 16, &probs);
    }
    report("larger random vs Machine");
}

/// Random designs, through `to_netlist`, against the HNL simulator on all 64
/// lanes. The R and S cones of each flop read one input port (issue #21060:
/// the simulator writes ports one at a time).
#[test]
fn random_designs_against_the_hnl_simulator() {
    let mut rng = Rng::new(0xC0FF_EE00_1234_5678);
    for _ in 0..150 {
        let flat = random_flat(&mut rng, Cfg::SAFE);
        let nl = to_netlist(&flat).expect("to_netlist");
        let cut = imp(&flat);
        let probs = probs_mixed(&cut);
        diff_hnl(&nl, &flat, &cut, &mut rng, 48, &probs);
    }
    report("random vs HnlSimulator64");
}
