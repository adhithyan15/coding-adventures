//! Explaining survivors: constant folding, dead logic, and the two probes.

mod common;

use common::*;
use hnl_builder::NetlistBuilder;
use ingotg1_lockstep::classify::{
    classify_with, constant_outputs, decode_probe, equivalent_on, noop_indices, timing_probe,
    Explanation, Probe,
};
use ingotg1_lockstep::mutation::{live_cells, Fault, Survivor};
use ingotg1_lockstep::Layout;

/// A toy netlist: constants through every foldable gate, one gate nobody reads, one live gate.
fn toy() -> gate_netlist_format::Netlist {
    let mut b = NetlistBuilder::new("toy");
    let a = b.input_bit("a");
    let one = b.konst(true);
    let zero = b.konst(false);
    let k1 = b.buf(one); // 1
    let k0 = b.not(k1); // 0
    let gates: [(&str, Vec<_>); 12] = [
        ("AND2", vec![k1, k0]),         // 0
        ("AND3", vec![k1, k1, k1]),     // 1
        ("AND4", vec![k1, k1, k1, k0]), // 0
        ("OR2", vec![k0, k0]),          // 0
        ("OR3", vec![k0, k1, k0]),      // 1
        ("OR4", vec![k0, k0, k0, k0]),  // 0
        ("NAND2", vec![k1, k1]),        // 0
        ("NAND3", vec![k1, k0, k1]),    // 1
        ("NOR2", vec![k0, k0]),         // 1
        ("NOR4", vec![k0, k1, k0, k0]), // 0
        ("XOR2", vec![k1, k0]),         // 1
        ("XNOR2", vec![k1, k0]),        // 0
    ];
    let mut outs = Vec::new();
    for (kind, ins) in &gates {
        outs.push(b.cell(kind, ins));
    }
    let live = b.and(a, k1); // depends on an input: not constant
    let _dead = b.or(a, zero); // read by nothing
    let mut bus = outs.clone();
    bus.push(live);
    b.output_bus("y", &bus);
    b.finish().expect("toy builds").flatten().expect("flattens")
}

#[test]
fn constant_folding_follows_every_gate_and_stops_at_inputs() {
    let nl = toy();
    let top = &nl.modules[&nl.top];
    let consts = constant_outputs(&nl);
    let by_kind = |kind: &str| -> Vec<Option<bool>> {
        top.instances
            .iter()
            .zip(&consts)
            .filter(|(i, _)| i.cell_type == kind)
            .map(|(_, c)| *c)
            .collect()
    };
    assert_eq!(by_kind("CONST_1"), [Some(true)]);
    assert_eq!(by_kind("CONST_0"), [Some(false)]);
    assert_eq!(by_kind("BUF"), [Some(true)]);
    assert_eq!(by_kind("NOT"), [Some(false)]);
    assert_eq!(by_kind("AND3"), [Some(true)]);
    assert_eq!(by_kind("AND4"), [Some(false)]);
    assert_eq!(by_kind("OR3"), [Some(true)]);
    assert_eq!(by_kind("OR4"), [Some(false)]);
    assert_eq!(by_kind("NAND2"), [Some(false)]);
    assert_eq!(by_kind("NAND3"), [Some(true)]);
    assert_eq!(by_kind("NOR2"), [Some(true)]);
    assert_eq!(by_kind("NOR4"), [Some(false)]);
    assert_eq!(by_kind("XOR2"), [Some(true)]);
    assert_eq!(by_kind("XNOR2"), [Some(false)]);
    // the two-input ANDs: one of constants (0) and the live one on the input `a` (unknown);
    // the OR2s: one of constants (0), one with the input (unknown)
    let mut ands = by_kind("AND2");
    ands.sort();
    assert_eq!(ands, [None, Some(false)]);
    let mut ors = by_kind("OR2");
    ors.sort();
    assert_eq!(ors, [None, Some(false)]);
}

#[test]
fn liveness_marks_the_gate_nobody_reads() {
    let nl = toy();
    let top = &nl.modules[&nl.top];
    let live = live_cells(&nl);
    let dead: Vec<&str> = top
        .instances
        .iter()
        .zip(&live)
        .filter(|(_, &l)| !l)
        .map(|(i, _)| i.cell_type.as_str())
        .collect();
    assert_eq!(
        dead,
        ["CONST_0", "OR2"],
        "the unread OR and the constant only it reads"
    );
}

#[test]
fn a_netlist_without_a_top_has_no_constants() {
    let mut nl = toy();
    nl.top = "missing".into();
    assert!(constant_outputs(&nl).is_empty());
}

fn survivor(flat: &gate_netlist_format::Netlist, name: &str, fault: Fault) -> Survivor {
    let index = index_of(flat, name, fault);
    Survivor {
        index,
        mutation: mutation(flat, index),
        dead: false,
    }
}

#[test]
fn each_kind_of_survivor_gets_its_own_explanation() {
    let chip = chip();
    let flat = flat();
    let layout = Layout::chip().unwrap();
    // The full decode probe is small; the timing probe is cut to the first 12,800 positions
    // (16 lines): the full one runs in the ignored sweep.
    let mut t = timing_probe(&layout);
    t.states.truncate(200);
    let probes = [t, decode_probe(&layout)];
    let lane_cell = driver_of(&flat, "u_lane0_u_c_q_0", "D");
    let ss = vec![
        survivor(&flat, "u_gather_0", Fault::Stuck(true)), // BUF of a CONST_1
        survivor(&flat, "u_front_u_and4_0", Fault::Stuck(false)), // output read by nothing
        survivor(&flat, "u_lead_u_not_1", Fault::Stuck(true)), // h = 783 ignoring bit 5
        survivor(&flat, &lane_cell, Fault::Stuck(false)),  // a real fault, claimed as a survivor
    ];
    let out = classify_with(&chip, &ss, &probes).unwrap();
    assert_eq!(out[0].1, Explanation::ConstantNoOp);
    assert_eq!(out[1].1, Explanation::DeadLogic);
    let Explanation::Equivalent(names) = &out[2].1 else {
        panic!("{:?}", out[2].1)
    };
    assert_eq!(names.len(), 2);
    let Explanation::Unexplained(why) = &out[3].1 else {
        panic!("{:?}", out[3].1)
    };
    assert!(
        why.contains("shows a difference on a state of the probe"),
        "{why}"
    );
    // a stuck-at the OTHER value on a constant cell is not a no-op: it is found by the probes
    let other = survivor(&flat, "u_gather_0", Fault::Stuck(false));
    let out = classify_with(&chip, &[other], &probes).unwrap();
    assert!(
        matches!(out[0].1, Explanation::Unexplained(_)),
        "{:?}",
        out[0].1
    );
    // an index off the plan is an error
    let mut bad = ss[0].clone();
    bad.index = usize::MAX;
    assert!(classify_with(&chip, &[bad], &probes).is_err());
}

#[test]
fn a_healthy_chip_is_equivalent_to_itself_and_a_faulty_one_is_not() {
    let chip = chip();
    let flat = flat();
    let layout = Layout::chip().unwrap();
    let d = decode_probe(&layout);
    assert!(equivalent_on(&chip, &chip, &d).unwrap());
    let i = index_of(
        &flat,
        &driver_of(&flat, "u_lane2_u_r1_q_4", "D"),
        Fault::Stuck(true),
    );
    let m = mutation(&flat, i);
    let mut f = flat.clone();
    let top = f.top.clone();
    assert!(ingotg1_lockstep::mutation::apply(
        &mut f.modules.get_mut(&top).unwrap().instances[m.cell],
        m.fault
    ));
    assert!(!equivalent_on(&chip, &f, &d).unwrap());
    // a probe with no states is trivially satisfied
    let none = Probe {
        name: "empty",
        states: vec![],
    };
    assert!(equivalent_on(&chip, &f, &none).unwrap());
}

#[test]
fn the_timing_probe_visits_every_canonical_position_in_three_variants() {
    let layout = Layout::chip().unwrap();
    let t = timing_probe(&layout);
    assert_eq!(t.states.len(), 3 * 6563);
    // the first state: positions (0..63, 0): h bits are the lane index, v = 0
    let names = layout.names();
    let h0 = names.iter().position(|n| n == "u_vga_u_h_0").unwrap();
    let h5 = names.iter().position(|n| n == "u_vga_u_h_5").unwrap();
    assert_eq!(t.states[0][h0], 0xAAAA_AAAA_AAAA_AAAA);
    assert_eq!(t.states[0][h5], 0xFFFF_FFFF_0000_0000);
}

#[test]
fn no_op_edits_are_found_over_the_whole_plan_and_are_all_stuck_at_their_constant() {
    let chip = chip();
    let flat = flat();
    let full = ingotg1_lockstep::mutation::plan(&flat);
    let consts = constant_outputs(&flat);
    let noops = noop_indices(&chip).unwrap();
    assert_eq!(noops.len(), 38);
    for i in noops {
        let m = &full[i];
        assert!(
            matches!(m.fault, Fault::Stuck(v) if consts[m.cell] == Some(v)),
            "{}",
            m.label()
        );
    }
}

#[test]
fn a_chip_that_does_not_flatten_has_no_no_op_list() {
    use gate_netlist_format::Netlist;
    let nl = Netlist::new("missing");
    assert!(noop_indices(&nl).is_err());
}
