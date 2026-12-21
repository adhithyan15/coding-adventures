//! The mutation hook: the plan, the edits, the restore, the sweep and what it can see.

mod common;

use common::*;
use ingotg1_lockstep::classify::{classify_with, decode_probe, timing_probe, Explanation, Probe};
use ingotg1_lockstep::corpus;
use ingotg1_lockstep::mutation::{
    all_indices, apply, dead_names, first_divergence, live_cells, plan, sweep, with_mutation,
    Fault, KillCounts, Mutation, SweepReport,
};
use ingotg1_lockstep::{Layout, LockstepError, Reference};

#[test]
fn the_plan_has_every_fault_kind_in_instance_order() {
    let flat = flat();
    let p = plan(&flat);
    assert!(p.len() > 5000, "{} mutants", p.len());
    assert!(
        p.windows(2).all(|w| w[0].cell <= w[1].cell),
        "instance order"
    );
    let has = |f: &dyn Fn(&Fault) -> bool| p.iter().any(|m| f(&m.fault));
    assert!(has(&|f| matches!(f, Fault::Dual(_))));
    assert!(has(&|f| matches!(f, Fault::Invert(_))));
    assert!(has(&|f| matches!(f, Fault::Stuck(true))));
    assert!(has(&|f| matches!(f, Fault::Stuck(false))));
    assert!(has(&|f| matches!(f, Fault::SwapInputs)));
    assert!(has(&|f| matches!(f, Fault::DropReset)));
    // one DropReset per flop, and a flop gets no combinational fault
    let flops = p.iter().filter(|m| m.fault == Fault::DropReset).count();
    assert_eq!(flops, Layout::FLOPS);
    assert!(p
        .iter()
        .all(|m| !(m.kind == "DFF_R" && m.fault != Fault::DropReset)));
}

#[test]
fn a_plan_with_no_top_module_is_empty() {
    let mut nl = flat();
    nl.top = "nothing".into();
    assert!(plan(&nl).is_empty());
    assert!(live_cells(&nl).is_empty());
    assert!(dead_names(&nl).is_empty());
    assert!(all_indices(&nl).is_empty());
}

#[test]
fn labels_say_what_was_done_to_which_cell() {
    let m = |fault| Mutation {
        cell: 1,
        name: "u".into(),
        kind: "AND2".into(),
        fault,
    };
    assert_eq!(m(Fault::Dual("OR2")).label(), "u: AND2 -> OR2");
    assert_eq!(m(Fault::Invert("NAND2")).label(), "u: AND2 -> NAND2");
    assert_eq!(m(Fault::Stuck(true)).label(), "u: AND2 output stuck-at-1");
    assert_eq!(m(Fault::Stuck(false)).label(), "u: AND2 output stuck-at-0");
    assert_eq!(m(Fault::SwapInputs).label(), "u: AND2 data inputs swapped");
    assert_eq!(m(Fault::DropReset).label(), "u: AND2 reset dropped");
}

fn instance(flat: &gate_netlist_format::Netlist, kind: &str) -> gate_netlist_format::Instance {
    flat.modules[&flat.top]
        .instances
        .iter()
        .find(|i| i.cell_type == kind)
        .unwrap_or_else(|| panic!("no {kind} cell"))
        .clone()
}

#[test]
fn apply_edits_one_cell_and_refuses_what_does_not_fit() {
    let flat = flat();
    let mut and2 = instance(&flat, "AND2");
    assert!(apply(&mut and2, Fault::Dual("OR2")));
    assert_eq!(and2.cell_type, "OR2");
    let mut and2 = instance(&flat, "AND2");
    assert!(apply(&mut and2, Fault::Invert("NAND2")));
    assert_eq!(and2.cell_type, "NAND2");
    let mut and2 = instance(&flat, "AND2");
    assert!(apply(&mut and2, Fault::Stuck(true)));
    assert_eq!(and2.cell_type, "CONST_1");
    assert_eq!(and2.connections.keys().collect::<Vec<_>>(), ["Y"]);
    let mut c = instance(&flat, "AND2");
    assert!(apply(&mut c, Fault::Stuck(false)));
    assert_eq!(c.cell_type, "CONST_0");
    let mut mux = instance(&flat, "MUX2");
    let (a, b) = (mux.connections["A"].clone(), mux.connections["B"].clone());
    assert!(apply(&mut mux, Fault::SwapInputs));
    assert_eq!((&mux.connections["A"], &mux.connections["B"]), (&b, &a));
    let mut ff = instance(&flat, "DFF_R");
    assert!(apply(&mut ff, Fault::DropReset));
    assert_eq!(ff.cell_type, "DFF");
    assert!(!ff.connections.contains_key("R"));
    // misfits
    let mut not = instance(&flat, "NOT");
    let before = not.clone();
    assert!(
        !apply(&mut not, Fault::SwapInputs),
        "a NOT has no A/B data pair"
    );
    assert_eq!(not, before, "a refused edit changes nothing");
    let mut no_reset = instance(&flat, "DFF_R");
    no_reset.connections.remove("R");
    let before = no_reset.clone();
    assert!(!apply(&mut no_reset, Fault::DropReset));
    assert_eq!(no_reset, before);
}

#[test]
fn with_mutation_puts_the_cell_back_whatever_the_body_does() {
    let mut flat = flat();
    let before = flat.modules[&flat.top].instances.clone();
    let m = plan(&flat)[100].clone();
    let seen = with_mutation(&mut flat, &m, |net| {
        Ok(net.modules[&net.top].instances[m.cell].cell_type.clone())
    })
    .unwrap();
    assert_ne!(seen, m.kind, "the body saw the edited cell");
    assert_eq!(
        flat.modules[&flat.top].instances, before,
        "restored after success"
    );
    let err = with_mutation::<()>(&mut flat, &m, |_| Err(LockstepError::Sim("boom".into())));
    assert_eq!(err, Err(LockstepError::Sim("boom".into())));
    assert_eq!(
        flat.modules[&flat.top].instances, before,
        "restored after failure"
    );
}

#[test]
fn with_mutation_refuses_a_stale_or_misfitting_plan_entry() {
    let mut flat = flat();
    let before = flat.modules[&flat.top].instances.clone();
    let good = plan(&flat)[100].clone();
    let body = |_: &gate_netlist_format::Netlist| Ok(());
    let mut off = good.clone();
    off.cell = 1_000_000;
    assert!(matches!(
        with_mutation(&mut flat, &off, body),
        Err(LockstepError::Mutation(m)) if m.contains("no instance")
    ));
    let mut renamed = good.clone();
    renamed.name = "someone_else".into();
    assert!(matches!(
        with_mutation(&mut flat, &renamed, body),
        Err(LockstepError::Mutation(m)) if m.contains("does not match")
    ));
    // a plan entry whose fault cannot be applied to its (correctly named) cell
    let not = plan(&flat).into_iter().find(|m| m.kind == "NOT").unwrap();
    let wrong = Mutation {
        fault: Fault::SwapInputs,
        ..not
    };
    assert!(matches!(
        with_mutation(&mut flat, &wrong, body),
        Err(LockstepError::Mutation(m)) if m.contains("does not fit")
    ));
    assert_eq!(
        flat.modules[&flat.top].instances, before,
        "nothing was left edited"
    );
}

#[test]
fn a_mutant_the_stimulus_cannot_see_is_a_survivor_and_one_it_can_is_killed() {
    let chip = chip();
    let flat = flat();
    let refs = small_refs();
    // dead logic: nothing reads the output of the decoder's unused AND4
    let dead = index_of(&flat, "u_front_u_and4_0", Fault::Stuck(true));
    assert_eq!(first_divergence(&chip, &refs, dead).unwrap(), None);
    // a live cell
    let live = index_of(&flat, "u_lane3_u_c_q_5", Fault::DropReset);
    assert!(first_divergence(&chip, &refs, live).unwrap().is_some());
    assert!(matches!(
        first_divergence(&chip, &refs, usize::MAX),
        Err(LockstepError::Mutation(m)) if m.contains("out of range")
    ));
}

#[test]
fn the_sweep_counts_kills_and_lists_survivors_with_dead_logic_marked() {
    let chip = chip();
    let flat = flat();
    let refs = small_refs();
    let picks = [
        index_of(&flat, "u_front_u_and4_0", Fault::Stuck(false)), // dead
        index_of(&flat, "u_front_u_and4_1", Fault::Dual("OR4")),  // dead
        index_of(&flat, "u_lane3_u_c_q_5", Fault::DropReset),     // reset check
        index_of(&flat, "u_lane1_u_moff_0", Fault::DropReset),    // reset check
    ];
    let hsync = driver_of_port(&flat, "uo_out", 7);
    let pin_only = index_of(&flat, &hsync, Fault::Dual("BUF"));
    let state = index_of(
        &flat,
        &driver_of(&flat, "u_lane1_u_c_q_3", "D"),
        Fault::Stuck(false),
    );
    let mut all: Vec<usize> = picks.to_vec();
    all.push(pin_only);
    all.push(state);
    let r = sweep(&chip, &refs, all.iter().copied()).unwrap();
    assert_eq!(r.total, 6);
    assert_eq!(r.killed, 4);
    assert_eq!(r.survivors.len(), 2);
    assert!(r.survivors.iter().all(|s| s.dead));
    assert!(r.live_survivors().is_empty());
    // the pin fault is caught in the reset phase (pins are compared there), the cut resets too
    assert_eq!(
        r.by,
        KillCounts {
            reset: 3,
            state: 1,
            pin: 0
        }
    );
    assert!((r.percent_killed() - 100.0 * 4.0 / 6.0).abs() < 1e-9);
    let text = r.to_string();
    assert!(text.contains("mutants 6  killed 4"), "{text}");
    assert!(text.contains("[dead logic]"), "{text}");
    assert!(
        text.contains("killed by: reset check 3, flip-flop 1, pin only 0"),
        "{text}"
    );
    // an empty sweep has nothing to survive
    let empty = SweepReport {
        total: 0,
        killed: 0,
        by: KillCounts::default(),
        survivors: vec![],
    };
    assert_eq!(empty.percent_killed(), 100.0);
}

#[test]
fn the_sweep_refuses_a_healthy_netlist_that_already_diverges_and_a_bad_index() {
    let flat = flat();
    let refs = small_refs();
    // hand the sweep a netlist with a fault already in it: killed would mean nothing
    let mut sick = flat.clone();
    let m = mutation(&flat, index_of(&flat, "u_lane3_u_c_q_5", Fault::DropReset));
    let top = sick.top.clone();
    assert!(apply(
        &mut sick.modules.get_mut(&top).unwrap().instances[m.cell],
        m.fault
    ));
    let err = sweep(&sick, &refs, [0]).unwrap_err();
    assert!(
        matches!(&err, LockstepError::Mutation(t) if t.contains("already diverges")),
        "{err:?}"
    );
    let err = sweep(&chip(), &refs, [usize::MAX]).unwrap_err();
    assert!(
        matches!(&err, LockstepError::Mutation(t) if t.contains("out of range")),
        "{err:?}"
    );
}

#[test]
fn a_sample_of_the_plan_is_killed_or_explained() {
    let chip = chip();
    let flat = flat();
    let small = small_refs();
    let n = plan(&flat).len();
    let sample: Vec<usize> = (0..n).step_by(37).collect();
    let r = sweep(&chip, &small, sample.iter().copied()).unwrap();
    assert_eq!(r.total, sample.len());
    assert!(r.percent_killed() > 90.0, "{r}");
    // every survivor of the sample is dead logic, a constant no-op, or equivalent on small probes
    let layout = Layout::chip().unwrap();
    let mut t = timing_probe(&layout);
    t.states.truncate(400);
    let probes = [t, decode_probe(&layout)];
    // The small reference set is small on purpose, so a survivor the probes cannot explain must
    // be one that a richer stimulus kills: a gap of this test's stimulus, not of the harness.
    let rich = refs(vec![
        corpus::mixed(2, 1700).unwrap(),
        corpus::mixed(3, 1700).unwrap(),
    ]);
    for (s, why) in classify_with(&chip, &r.survivors, &probes).unwrap() {
        if matches!(why, Explanation::Unexplained(_)) {
            assert!(
                first_divergence(&chip, &rich, s.index).unwrap().is_some(),
                "{} survived both stimuli and is unexplained: {why:?}",
                s.mutation.label()
            );
        }
    }
}

#[test]
fn a_dirty_start_and_live_code_after_end_each_kill_mutants_the_plain_runs_miss() {
    let chip = chip();
    let flat = flat();
    let mut acceptance = corpus::acceptance().unwrap();
    // batches 0..3 are the clean starts, 3..6 the scrambled ones (see `corpus::acceptance`)
    let clean = refs(vec![acceptance.remove(0)]);
    let dirty = refs(vec![acceptance.remove(2)]);
    assert!(clean[0].batch().scenarios.iter().all(|s| s.dirty.is_none()));
    assert!(dirty[0].batch().scenarios.iter().all(|s| s.dirty.is_some()));
    let past_end = refs(vec![corpus::past_end(3).unwrap().remove(0)]);
    let survives = |r: &[Reference], name: &str, fault| {
        let i = index_of(&flat, name, fault);
        first_divergence(&chip, r, i).unwrap().is_none()
    };
    // From the all-zero reset image these faults are invisible (a register that is 0 anyway
    // cannot show a stuck-at-0 or a swapped pair); from a scrambled state they are not.
    for (name, fault) in [
        ("u_front_u_not_1", Fault::Stuck(true)),
        ("u_lane0_u_mux2_44", Fault::SwapInputs),
        ("u_lane0_u_or2_9", Fault::Dual("AND2")),
    ] {
        assert!(
            survives(&clean, name, fault),
            "{name} {fault:?}: clean start"
        );
        assert!(
            !survives(&dirty, name, fault),
            "{name} {fault:?}: dirty start"
        );
    }
    // The goldens end in END and are zero-padded after it, so a lane that kept executing after
    // END would run harmless MOV r0,r0s. With live code after END it does not get away.
    for k in 2..=9 {
        let name = format!("u_lane0_u_not_{k}");
        assert!(
            survives(&dirty, &name, Fault::Stuck(true)),
            "{name}: zero-padded goldens"
        );
        assert!(
            !survives(&past_end, &name, Fault::Stuck(true)),
            "{name}: live code after END"
        );
    }
}

#[test]
fn probes_have_the_documented_shapes() {
    let layout = Layout::chip().unwrap();
    let t = timing_probe(&layout);
    assert_eq!(t.states.len(), 3 * (800 * 525usize).div_ceil(64));
    assert!(t.states.iter().all(|s| s.len() == Layout::FLOPS));
    let d = decode_probe(&layout);
    assert_eq!(d.states.len(), 256 * 2 * 2 * 2 * 4 / 64);
    let _: &Probe = &d;
}
