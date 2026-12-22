//! P5 and P5s on the real chip, and the controls of GPU00 section 7.2's rows: a wire between two
//! lanes, a lane feeding the shared side, and a display select that reads the wrong bits must
//! each be rejected, the SAT ones with a counterexample that replays on **two runs of the
//! concrete faulty chip** (the product netlist is not the object the claim is about; the chip is).

mod common;

use common::{blocks, step_at};
use hnl_flat::FlatNetlist;
use hw_proof::{prove, Claim, Counterexample, Failure};
use ingotg1_proofs::blocks::LANES;
use ingotg1_proofs::limits;
use ingotg1_proofs::noninterference::{
    check_structure, miter, ni_id, NiMiter, NiSpec, Role, Roles, StateAt,
};
use ingotg1_proofs::sabotage::{top_flat_with, top_wiring_with, NiFault, WiringFault};

/// The four products of a chip, from the chip itself.
fn products(top: &FlatNetlist) -> Vec<NiMiter> {
    let roles = Roles::of(top).expect("roles");
    (0..LANES)
        .map(|k| miter(top, &roles, k).expect("miter"))
        .collect()
}

/// Run lane `k`'s miter: `None` is UNSAT (passes), `Some` the counterexample.
fn verdict(m: &NiMiter) -> Option<Counterexample> {
    let spec = NiSpec {
        width: m.compared.len(),
    };
    let verdict = prove(&Claim::comb(&ni_id(m.lane), "t", &spec), &m.net, &limits());
    match verdict {
        Ok(_) => None,
        Err(Failure::Counterexample(c)) => Some(*c),
        Err(other) => panic!("lane {}: {other:?}", m.lane),
    }
}

/// Replay `c` on two runs of the concrete chip `top`: the two copies agree on the shared state
/// and lane `i`'s state, and at least one compared next-state bit differs. Returns the flops
/// that differ.
fn replay(top: &FlatNetlist, m: &NiMiter, c: &Counterexample) -> Vec<usize> {
    let (pins, a, b) = m.split(&c.i).expect("split");
    let roles = Roles::of(top).unwrap();
    for k in 0..a.len() {
        if !matches!(roles.of[k], Role::Colour(_))
            && !matches!(roles.of[k], Role::Lane(j) if j != m.lane)
        {
            assert_eq!(
                a[k], b[k],
                "the copies differ on flop {k}, which is held equal"
            );
        }
    }
    let (_, na) = step_at(top, &pins, &a);
    let (_, nb) = step_at(top, &pins, &b);
    let differing: Vec<usize> = m
        .compared
        .iter()
        .copied()
        .filter(|&k| na[k] != nb[k])
        .collect();
    assert!(
        !differing.is_empty(),
        "the counterexample does not replay: the two runs of the chip agree"
    );
    differing
}

#[test]
fn the_real_chip_passes_the_structural_check_with_the_facts_the_receipt_prints() {
    let s = check_structure(&blocks().top).expect("the chip has the shape");
    assert_eq!(s.violations, Vec::<String>::new());
    assert!(s.passes());
    // Four lane facts, the closure, the display, the reader count.
    assert_eq!(s.facts.len(), 7, "{:#?}", s.facts);
    assert!(s.facts[0].contains("45 own flops and 37 shared flops"));
    assert!(s.facts[4].contains("holds 43 flops"));
}

#[test]
fn the_roles_of_the_real_chip_are_45_per_lane_6_colour_2_sync_41_shared() {
    let r = &blocks().roles;
    for lane in 0..LANES {
        assert_eq!(r.flops(Role::Lane(lane)).len(), 45);
    }
    assert_eq!(r.flops(Role::Sync).len(), 2);
    assert_eq!(r.flops(Role::Shared).len(), 41);
    for bit in 0..6 {
        assert_eq!(r.flops(Role::Colour(bit)).len(), 1);
    }
}

#[test]
fn the_product_holds_shared_and_own_state_equal_and_frees_the_other_lanes_and_the_colour_flops() {
    for m in &blocks().ni {
        // 18 pins (the clock is not a variable), 88 ports for the 43 non-display shared flops and
        // the 45 of lane i, and two ports for each of the 135 flops of the other three lanes and
        // each of the six colour flops.
        assert_eq!(m.net.input_bits(), 18 + 88 + 2 * 141, "lane {}", m.lane);
        assert_eq!(m.compared.len(), 45 + 43, "lane {}", m.lane);
        assert!(m.net.flops.is_empty());
        let split = m
            .state_at
            .iter()
            .filter(|s| matches!(s, StateAt::Split { .. }))
            .count();
        assert_eq!(split, 141);
        assert_eq!(m.net.outputs.len(), 1);
    }
}

#[test]
fn the_four_miters_of_the_real_chip_are_unsat() {
    for m in &blocks().ni {
        assert!(verdict(m).is_none(), "lane {} interferes", m.lane);
    }
}

#[test]
fn split_refuses_a_vector_of_the_wrong_length() {
    assert!(blocks().ni[0].split(&[true; 3]).is_err());
}

// --------------------------------------------------------------- the controls --

/// A chip with a wire between lanes 0 and 1: lane 1's `rs` mux reads lane 0's `r1`.
#[test]
fn lane_1_reading_lane_0s_r1_is_rejected_by_p5_p5s_and_replays() {
    let bad = top_flat_with(NiFault::Lane1RsReadsLane0R1).unwrap();
    let s = check_structure(&bad).expect("the shape is the chip's");
    assert!(
        s.violations
            .iter()
            .any(|v| v.starts_with("(a) lane 1 reads u_lane0_r1_q_") && v.contains("Lane(0)")),
        "{:#?}",
        s.violations
    );
    for m in products(&bad) {
        match (m.lane, verdict(&m)) {
            (1, Some(c)) => {
                let roles = Roles::of(&bad).unwrap();
                let differing = replay(&bad, &m, &c);
                assert!(
                    differing.iter().all(|&k| roles.of[k] == Role::Lane(1)),
                    "only lane 1's own flops differ"
                );
            }
            (1, None) => panic!("the miter of lane 1 accepted a lane that reads lane 0"),
            (k, Some(_)) => panic!("lane {k} is not the one that was wired wrongly"),
            (_, None) => {}
        }
    }
}

/// The other control of the P5 row: "feed lane 2's `moff` into lane 3's write enable".
#[test]
fn lane_2s_moff_feeding_lane_3s_write_enable_is_rejected_by_p5_p5s_and_replays() {
    let bad = top_wiring_with(Some((WiringFault::WriteEnableFromPreviousLaneMoff, 3))).unwrap();
    let s = check_structure(&bad).expect("the shape is the chip's");
    assert!(
        s.violations
            .iter()
            .any(|v| v.starts_with("(a) lane 3 reads u_lane2_moff_0")),
        "{:#?}",
        s.violations
    );
    for m in products(&bad) {
        match (m.lane, verdict(&m)) {
            (3, Some(c)) => {
                let roles = Roles::of(&bad).unwrap();
                let differing = replay(&bad, &m, &c);
                assert!(differing.iter().all(|&k| roles.of[k] == Role::Lane(3)));
            }
            (3, None) => panic!("the miter of lane 3 accepted a lane that reads lane 2"),
            (k, Some(_)) => panic!("lane {k} is not the one that was wired wrongly"),
            (_, None) => {}
        }
    }
}

/// A lane feeding the shared side: caught by P5s (b), and by every miter of ANOTHER lane (the
/// shared flops are among the compared bits). The miter of the lane that does the feeding holds
/// that lane's state equal, so it cannot see its own influence: the structural check does.
#[test]
fn a_lane_feeding_done_or_grp_is_rejected_structurally_and_by_the_other_lanes_miters() {
    for (fault, flop_name) in [
        (NiFault::MoffIntoDone(1), "u_front_done_0"),
        (NiFault::DIntoGrp(1), "uio_out"),
    ] {
        let bad = top_flat_with(fault).unwrap();
        let s = check_structure(&bad).expect("the shape is the chip's");
        assert!(
            s.violations
                .iter()
                .any(|v| v.starts_with("(b) the shared side depends on u_lane1_")),
            "{fault:?}: {:#?}",
            s.violations
        );
        let roles = Roles::of(&bad).unwrap();
        for m in products(&bad) {
            let v = verdict(&m);
            if m.lane == 1 {
                assert!(v.is_none(), "{fault:?}: lane 1's miter holds lane 1 equal");
            } else {
                let c = v.unwrap_or_else(|| panic!("{fault:?}: lane {}'s miter missed it", m.lane));
                let differing = replay(&bad, &m, &c);
                assert!(
                    differing.iter().all(|&k| roles.of[k] == Role::Shared),
                    "{fault:?} ({flop_name}): the flops that differ are shared ones"
                );
            }
        }
    }
}

/// A shared flop that reads a colour flop: the colour flops are free per copy, so every miter
/// sees the two copies of `done` differ. Lane 0's flops are not read by it, but the 43 shared
/// flops are compared in every miter.
#[test]
fn done_reading_a_colour_flop_is_sat_on_all_four_miters_and_replays() {
    let bad = top_flat_with(NiFault::ColourIntoDone).unwrap();
    let roles = Roles::of(&bad).unwrap();
    let s = check_structure(&bad).expect("the shape is the chip's");
    assert!(
        s.violations
            .iter()
            .any(|v| v.starts_with("(b) the shared side depends on") && v.contains("Colour")),
        "{:#?}",
        s.violations
    );
    for m in products(&bad) {
        let c = verdict(&m).unwrap_or_else(|| panic!("lane {}'s miter missed it", m.lane));
        let differing = replay(&bad, &m, &c);
        assert!(differing.iter().all(|&k| roles.of[k] == Role::Shared));
    }
}

/// A lane-0 flop that reads a colour flop: only lane 0's miter compares lane 0's flops.
#[test]
fn lane_0_reading_a_colour_flop_is_sat_on_lane_0_only_and_replays() {
    let bad = top_flat_with(NiFault::ColourIntoLane0).unwrap();
    let roles = Roles::of(&bad).unwrap();
    for m in products(&bad) {
        match (m.lane, verdict(&m)) {
            (0, Some(c)) => {
                let differing = replay(&bad, &m, &c);
                assert!(differing.iter().all(|&k| roles.of[k] == Role::Lane(0)));
            }
            (0, None) => panic!("lane 0's miter missed a colour read"),
            (k, Some(_)) => panic!("lane {k} does not compare lane 0's flops"),
            (_, None) => {}
        }
    }
}

#[test]
fn every_lane_can_be_the_one_that_feeds_the_shared_side() {
    for lane in 0..LANES {
        for fault in [NiFault::MoffIntoDone(lane), NiFault::DIntoGrp(lane)] {
            let s = check_structure(&top_flat_with(fault).unwrap()).unwrap();
            assert!(!s.passes(), "{fault:?}");
        }
    }
}

// ------------------------------------------------------------ the display --

#[test]
fn the_structural_check_refuses_a_display_select_on_the_wrong_counter_bits() {
    use ingotg1_proofs::sabotage::{top_plan_netlist, Select, TopPlan};
    let nl = top_plan_netlist(&TopPlan {
        select: Select::LowBits,
        ..TopPlan::real()
    })
    .unwrap();
    let bad = hnl_flat::from_netlist(&nl).unwrap();
    let s = check_structure(&bad).unwrap();
    // (c): `shown` reads h[1] and h[0] besides, and lacks h[2] and h[3].
    let c: Vec<&String> = s
        .violations
        .iter()
        .filter(|v| v.starts_with("(c)"))
        .collect();
    assert_eq!(c.len(), 6, "one per colour bit: {:#?}", s.violations);
    assert!(
        c[0].contains("u_vga_h_0[0]") && c[0].contains("u_vga_h_0[1]"),
        "{}",
        c[0]
    );
    assert!(
        c[0].contains("lacks") && c[0].contains("u_vga_h_0[2]"),
        "{}",
        c[0]
    );
}

#[test]
fn a_reversed_select_has_the_same_graph_and_is_caught_by_the_display_function_rows() {
    use ingotg1_proofs::display::{display_cut, display_id, DisplaySpec};
    use ingotg1_proofs::sabotage::{top_plan_netlist, Select, TopPlan};
    let nl = top_plan_netlist(&TopPlan {
        select: Select::Reversed,
        ..TopPlan::real()
    })
    .unwrap();
    let bad = hnl_flat::from_netlist(&nl).unwrap();
    // The graph is the same set of flops: the structural check cannot tell h[3:2] from {h[2], h[3]}.
    assert!(check_structure(&bad).unwrap().passes());
    // The function row can.
    for b in 0..6 {
        let good = display_cut(&blocks().top, b).unwrap();
        let cut = display_cut(&bad, b).unwrap();
        let spec = DisplaySpec::new(&cut.net).unwrap();
        let claim = Claim::comb(&display_id(b), "t", &spec);
        let c = common::rejected(&claim, &cut.net);
        common::replays(&cut.net, &good.net, &c);
    }
}

#[test]
fn the_low_bits_select_is_refused_by_the_cut_itself() {
    use ingotg1_proofs::display::display_cut;
    use ingotg1_proofs::sabotage::{top_plan_netlist, Select, TopPlan};
    let nl = top_plan_netlist(&TopPlan {
        select: Select::LowBits,
        ..TopPlan::real()
    })
    .unwrap();
    let bad = hnl_flat::from_netlist(&nl).unwrap();
    let e = display_cut(&bad, 0).unwrap_err();
    assert!(e.contains("neither kept, cut nor tied"), "{e}");
}
