//! P3 and P4 are claims about the REAL chip's wiring: a fault planted in the instance wiring of
//! `build_top` (the `mset` and `mnot` lines crossed, lane `k` given another lane's `x`, a wrong
//! `lane_id` constant) must be rejected by the lane cut of the chip, with a counterexample that
//! replays. The first version of these claims ran on a hand-wired harness and accepted all three.
//!
//! The faults are planted in a rebuild of `build_top` (`sabotage::top_wiring_with`), not in
//! `ingotg1-netlist`.

mod common;

use common::{blocks, replays, specs};
use hw_proof::{prove, Claim, Failure};
use ingotg1_proofs::blocks::{lane_cut, LaneCut, LANES};
use ingotg1_proofs::mask_spec::MaskSpec;
use ingotg1_proofs::pipe_spec::LaneStepSpec;
use ingotg1_proofs::sabotage::{top_wiring_with, WiringFault};
use ingotg1_proofs::top_spec::LaneOnTop;
use ingotg1_proofs::{lane_mask_id, lane_step_id, limits};

const FAULTS: [WiringFault; 3] = [
    WiringFault::CrossedMaskLines,
    WiringFault::LaneGetsAnotherX,
    WiringFault::LaneIdOffByOne,
];

fn specs_of(lc: &LaneCut) -> (LaneOnTop<LaneStepSpec>, LaneOnTop<MaskSpec>) {
    let n = lc.cut.net.flops.len();
    (
        LaneOnTop::new(LaneStepSpec::new(lc.layout.clone(), n), lc.k, &lc.cut.net).unwrap(),
        LaneOnTop::new(MaskSpec::new(lc.layout.clone(), n), lc.k, &lc.cut.net).unwrap(),
    )
}

/// The cut of lane `k` of a rebuild, which carries `fault` at lane `at` (or none).
fn cut_of(fault: Option<(WiringFault, usize)>, k: usize) -> LaneCut {
    lane_cut(&top_wiring_with(fault).unwrap(), k).unwrap()
}

#[test]
fn the_unfaulted_wiring_rebuild_is_the_real_chip() {
    assert_eq!(top_wiring_with(None).unwrap(), blocks().top);
    let real = &blocks().lanes;
    assert_eq!(real.len(), LANES);
    for (k, lane) in real.iter().enumerate() {
        assert_eq!(cut_of(None, k).cut.net, lane.cut.net, "lane {k}");
    }
}

#[test]
fn the_real_chips_four_lane_cuts_pass_both_claims() {
    let s = specs();
    for (k, lc) in blocks().lanes.iter().enumerate() {
        let net = &lc.cut.net;
        assert_eq!(net.flops.len(), 54, "lane {k}");
        prove(
            &Claim::step(&lane_step_id(k), "t", &s.lane[k]),
            net,
            &limits(),
        )
        .expect("step");
        prove(
            &Claim::step(&lane_mask_id(k), "t", &s.mask[k]),
            net,
            &limits(),
        )
        .expect("mask");
    }
}

#[test]
fn a_wiring_fault_in_lane_k_is_rejected_by_both_claims_on_lane_k_and_replays() {
    for fault in FAULTS {
        for k in 0..LANES {
            let bad = cut_of(Some((fault, k)), k);
            let good = cut_of(None, k);
            let (step, mask) = specs_of(&bad);
            for (id, claim) in [
                (lane_step_id(k), Claim::step("t", "t", &step)),
                (lane_mask_id(k), Claim::step("t", "t", &mask)),
            ] {
                let c = match prove(&claim, &bad.cut.net, &limits()) {
                    Err(Failure::Counterexample(c)) => *c,
                    other => panic!("{fault:?} at lane {k}, {id}: expected SAT, got {other:?}"),
                };
                replays(&bad.cut.net, &good.cut.net, &c);
            }
        }
    }
}

/// The cuts are per lane: the same faulty chip, cut at a lane that is wired correctly, passes.
/// That is what makes the four rows four statements and not one.
#[test]
fn the_other_lanes_of_a_chip_with_one_faulty_lane_still_pass() {
    for fault in FAULTS {
        let other = cut_of(Some((fault, 1)), 2);
        let (step, mask) = specs_of(&other);
        prove(&Claim::step("t", "t", &step), &other.cut.net, &limits()).expect("step");
        prove(&Claim::step("t", "t", &mask), &other.cut.net, &limits()).expect("mask");
    }
}
