//! The `reset` claim (VER18 5.3, first form).

mod common;
use common::*;
use hw_proof::{rung_of, Claim, Failure, Limits, Rung};

#[test]
fn the_sticky_halted_reset_bug_is_found_where_a_zero_powerup_simulator_sees_nothing() {
    let net = sticky(false);
    // The simulator view: power up at 0, hold reset for a clock: it looks reset.
    let mut m = hnl_flat::Machine::new(&net).unwrap();
    assert_eq!(m.state(), &[false]);
    m.step(&[false, true, false]).unwrap();
    assert_eq!(
        m.state(),
        &[false],
        "the design looks reset from the power-up state"
    );
    // The claim quantifies over ALL states.
    let rst = RstInput;
    let claim = Claim::reset("gate/t/reset", "sticky reset", &rst, &[false]);
    let Failure::Counterexample(c) = prove(&claim, &net, &Limits::default()).unwrap_err() else {
        panic!("expected a counterexample")
    };
    assert_eq!(c.s, vec![true], "halted = 1 before the reset clock");
    assert_eq!(c.i, vec![true, false], "rst = 1, hlt = 0");
    assert!(c.groups[0].contains("state bit 0"), "{:?}", c.groups);
    // The same one-clock run on the cycle model: halted stays 1.
    let mut m = hnl_flat::Machine::new(&net).unwrap();
    m.set_state(&[true]).unwrap();
    m.step(&[false, true, false]).unwrap();
    assert_eq!(m.state(), &[true]);
}

#[test]
fn a_reset_that_reaches_init_has_a_row_with_controls_and_witnesses() {
    let rst = RstInput;
    for net in [sticky(true), counter()] {
        let init = vec![false; net.flops.len()];
        let claim = Claim::reset("gate/t/reset", "reset spec", &rst, &init);
        let r = prove(&claim, &net, &Limits::default()).unwrap();
        assert_eq!(r.rows.len(), 1);
        let row = &r.rows[0];
        assert_eq!(row.id, "gate/t/reset");
        assert_eq!(row.kind, Some(hw_proof::RowKind::Reset));
        assert!(row.witness);
        assert_eq!(row.conj_controls, Some((init.len(), init.len())));
        assert_eq!(rung_of(row), Rung::Checked);
        let iface = row.iface.as_deref().unwrap();
        assert!(iface.starts_with("K=1,rst="), "{iface}");
        let line = row.render().unwrap();
        assert!(line.ends_with(" kind reset bounded - cites -"), "{line}");
        assert!(line.contains(" method sat-drat "));
    }
}

#[test]
fn a_flop_whose_reset_path_is_removed_is_a_control_that_replays() {
    // The first-kill control on the counter's reset is a netlist edit that breaks reset.
    let rst = RstInput;
    let claim = Claim::reset("gate/t/reset", "reset spec", &rst, &[false, false]);
    let r = prove(&claim, &counter(), &Limits::default()).unwrap();
    assert!(!r.uncommitted.rows[0].control.is_empty());
}
