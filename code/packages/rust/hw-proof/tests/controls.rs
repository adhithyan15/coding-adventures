//! Controls (VER18 section 7): a control must be SAT and replay; anything else fails the run.

mod common;
use common::*;
use hnl_aig::import;
use hw_proof::mutate::{apply, catalogue, cone_cells};
use hw_proof::{Claim, Code, Limits, Mutation};

fn setup() -> (hnl_flat::FlatNetlist, AdderSpec) {
    (adder(4), AdderSpec { w: 4, bug: false })
}

#[test]
fn an_identity_mutation_comes_back_unsat_and_fails_the_control_with_hw06() {
    let (net, spec) = setup();
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    let cut = import(&net).unwrap();
    let e = first_kill(
        &claim,
        &net,
        &cut,
        &[Mutation::Identity],
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw06));
    assert!(e.to_string().contains("no control"), "{e}");
}

#[test]
fn a_survivor_before_the_kill_is_recorded_and_moves_the_index() {
    let (net, spec) = setup();
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    let cut = import(&net).unwrap();
    let real = catalogue(&net, 256).remove(0);
    let out = first_kill(
        &claim,
        &net,
        &cut,
        &[Mutation::Identity, Mutation::Identity, real.clone()],
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(out.index, 2);
    assert_eq!(out.mutation, real);
    assert_eq!(out.survivors.len(), 2);
    // The model is a point the mutant gets wrong.
    assert_eq!((out.i.len(), out.s.len()), (9, 0));
    // It stops at max_candidates: with only 2 tried the real one is never reached.
    let two = Limits {
        max_candidates: 2,
        ..Limits::default()
    };
    let e = first_kill(
        &claim,
        &net,
        &cut,
        &[Mutation::Identity, Mutation::Identity, real],
        &two,
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw06));
}

#[test]
fn no_candidates_at_all_is_no_control() {
    let (net, spec) = setup();
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    let cut = import(&net).unwrap();
    let e = first_kill(&claim, &net, &cut, &[], &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw06));
}

#[test]
fn a_spec_side_mutation_is_not_a_netlist_control() {
    let (net, spec) = setup();
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    let cut = import(&net).unwrap();
    let e = first_kill(
        &claim,
        &net,
        &cut,
        &[Mutation::SpecFlip { group: 0 }],
        &Limits::default(),
    )
    .unwrap_err();
    assert!(e.to_string().contains("not a netlist edit"), "{e}");
}

#[test]
fn a_mutation_that_breaks_the_netlist_is_reported_not_skipped() {
    let (net, spec) = setup();
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    let cut = import(&net).unwrap();
    // XOR3 -> OR2 changes the arity: not a valid netlist.
    let x = net
        .cells
        .iter()
        .position(|c| c.kind == hnl_flat::CellKind::Xor3)
        .unwrap();
    let e = first_kill(
        &claim,
        &net,
        &cut,
        &[Mutation::Sibling {
            cell: x,
            to: hnl_flat::CellKind::Or2,
        }],
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw06));
    assert!(e.to_string().contains("not a valid netlist"), "{e}");
}

#[test]
fn a_mutation_that_changes_the_interface_is_refused() {
    let (net, spec) = setup();
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    let cut = import(&net).unwrap();
    // Compare against the cut of a different netlist: the interface differs.
    let other = import(&adder(3)).unwrap();
    let real = catalogue(&net, 256).remove(0);
    let r = reference(&claim, &cut);
    let l = Limits::default();
    let e = clean(hw_proof::control::first_kill(
        &claim,
        &net,
        &other,
        &[real],
        &r,
        &l,
    ))
    .unwrap_err();
    assert!(e.to_string().contains("changed the interface"), "{e}");
}

#[test]
fn a_vacuous_miter_has_unsat_controls_so_it_cannot_pass() {
    // The contradictory environment makes every miter UNSAT, controls included. `prove` refuses
    // earlier (HW07); here the controls are run directly to show they would not rescue it.
    let net = counter();
    let (spec, bad) = (CounterSpec, Contradiction);
    let claim = Claim::step("gate/t/counter", "s", &spec).with_env("gate/t/env", &bad);
    let cut = import(&net).unwrap();
    let cands = catalogue(&net, 256);
    assert_eq!(
        first_kill(&claim, &net, &cut, &cands, &Limits::default())
            .unwrap_err()
            .code(),
        Some(Code::Hw06)
    );
    let e = conj_controls(&claim, &net, &cut, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw06));
    assert!(e.to_string().contains("UNSAT"), "{e}");
}

#[test]
fn per_group_controls_kill_every_compared_group() {
    let (net, spec) = setup();
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    let cut = import(&net).unwrap();
    let c = conj_controls(&claim, &net, &cut, &Limits::default()).unwrap();
    assert_eq!((c.killed, c.total), (2, 2), "sum and cout");
}

#[test]
fn a_replay_that_does_not_reproduce_fails_the_control_with_hw06() {
    // Symbolic form wrong, concrete form right: every SAT model fails to replay on the mutant.
    let net = adder(4);
    let wrong = AdderSpec { w: 4, bug: true };
    let right = AdderSpec { w: 4, bug: false };
    let claim = Claim::from_parts(
        hw_proof::Kind::Comb,
        "gate/t/adder",
        "s",
        |d, io| hw_proof::Spec::eval(&wrong, d, io),
        |d, io| hw_proof::Spec::eval(&right, d, io),
    );
    let cut = import(&net).unwrap();
    // An equivalent mutant (the identity) agrees with the right spec everywhere, yet the miter
    // against the wrong symbolic spec is SAT: the model cannot replay.
    let e = first_kill(
        &claim,
        &net,
        &cut,
        &[Mutation::Identity],
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw06));
    assert!(e.to_string().contains("does not replay"), "{e}");
}

#[test]
fn if_the_unmutated_netlist_also_disagrees_the_mutation_is_not_the_cause() {
    // The "original" is itself wrong (a mutant of the adder); a second mutation then fails
    // rule 4(d): the unmutated netlist disagrees at the control's model too.
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let claim = Claim::comb("gate/t/adder", "s", &spec);
    let broken = apply(
        &net,
        &Mutation::Stuck {
            cell: 0,
            value: true,
        },
    )
    .unwrap();
    let cut = import(&broken).unwrap();
    let second = Mutation::Stuck {
        cell: 1,
        value: true,
    };
    let e = first_kill(&claim, &broken, &cut, &[second], &Limits::default()).unwrap_err();
    // Mutant (stuck at 1) differs from the spec somewhere; "original" is `broken`, wrong too.
    assert_eq!(e.code(), Some(Code::Hw06));
    assert!(
        e.to_string().contains("also disagrees") || e.to_string().contains("does not"),
        "{e}"
    );
}

#[test]
fn a_mutation_only_changes_what_it_names() {
    let net = counter();
    let c0 = net.cells.len();
    for m in catalogue(&net, 256) {
        let out = apply(&net, &m).unwrap();
        assert_eq!(out.cells.len(), c0);
        assert_eq!(out.inputs, net.inputs);
        assert_eq!(out.outputs, net.outputs);
        assert_ne!(out, net, "{m:?} must change something");
        assert!(import(&out).is_ok(), "{m:?} stays a valid netlist");
    }
}

#[test]
fn candidates_are_restricted_to_the_cone_and_deterministic() {
    // A cell that nothing reads (not in any output's cone) is never a candidate.
    let mut net = mux(2);
    let before = catalogue(&net, 256);
    let dead = hnl_flat::Cell {
        kind: hnl_flat::CellKind::And2,
        ins: vec![2, 3],
    };
    net.cells.push(dead);
    let after = catalogue(&net, 256);
    assert_eq!(before, after, "an unread cell adds no candidates");
    assert_eq!(cone_cells(&net).last(), Some(&false));
    assert_eq!(catalogue(&net, 256), after, "same netlist, same list");
    assert!(catalogue(&net, 3).len() <= 3);
    // The same sabotage run twice gives the same control index.
    let (n, s) = setup();
    let claim = Claim::comb("gate/t/adder", "s", &s);
    let a = prove(&claim, &n, &Limits::default()).unwrap();
    let b = prove(&claim, &n, &Limits::default()).unwrap();
    assert_eq!(a.rows[0].control_index, b.rows[0].control_index);
}

#[test]
fn every_mutation_kind_of_the_catalogue_is_exercised() {
    // A netlist with one cell of each family so the catalogue yields every id.
    let net = counter(); // NOR2, BUF, DFF_R x2
    let ids: Vec<&str> = catalogue(&net, 256).iter().map(|m| m.id()).collect();
    for id in ["M-sibling", "M-invert", "M-stuck"] {
        assert!(ids.contains(&id), "{id}");
    }
    assert_eq!(Mutation::Identity.id(), "identity");
    assert_eq!(Mutation::SpecFlip { group: 0 }.id(), "M-spec");
}
