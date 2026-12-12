//! Sabotage controls: the checks have teeth.
//!
//! Each block's check is re-run on a netlist with ONE cell mutated (an XOR
//! swapped for an XNOR, an AND for an OR, a dropped reset, swapped mux inputs)
//! and must fail.  For the two combinational blocks with exhaustive checks (ALU
//! and decoder) *every* mutable cell is mutated in turn and *none* may survive;
//! for the sequential blocks a representative mutant of each kind is used.

mod common;

use common::blocks::*;
use common::oracle::{alu_check, expected_table};
use common::*;
use gate_netlist_format::Netlist;

#[test]
fn alu_every_single_cell_mutation_is_caught() {
    let table = expected_table();
    let nl = alu_nl(Form::Inline);
    alu_check(&nl, table).expect("the unmutated ALU passes");
    let (total, alive) = survivors(&nl, &|m| alu_check(m, table));
    assert!(total > 80, "swept {total} mutants");
    assert!(alive.is_empty(), "ALU mutants that survived: {alive:?}");
}

#[test]
fn alu_named_sabotage_xor_to_xnor() {
    let table = expected_table();
    let nl = alu_nl(Form::Inline);
    let bad = retype_cell(&nl, "XOR2", "XNOR2", 0).expect("an XOR2 exists");
    assert!(alu_check(&bad, table).is_err());
}

#[test]
fn decoder_every_single_cell_mutation_is_caught() {
    let nl = decoder_nl(Form::Inline);
    decoder_check(&nl).expect("the unmutated decoder passes");
    let (total, alive) = survivors(&nl, &decoder_check);
    assert!(total > 60, "swept {total} mutants");
    assert!(alive.is_empty(), "decoder mutants that survived: {alive:?}");
}

#[test]
fn decoder_named_sabotage_and_to_or() {
    let nl = decoder_nl(Form::Inline);
    let bad = retype_cell(&nl, "AND4", "OR4", 3).expect("an AND4 exists");
    assert!(decoder_check(&bad).is_err());
}

#[test]
fn acc_cy_dropped_reset_is_caught() {
    let nl = acc_nl(Form::Inline);
    acc_check(&nl, 2_000).expect("baseline");
    // flop 0..3 = ACC bits, 4 = CY
    for n in 0..5 {
        let bad = drop_reset(&nl, n).unwrap();
        assert!(acc_check(&bad, 2_000).is_err(), "flop {n}");
    }
    let (total, alive) = survivors(&nl, &|m| acc_check(m, 2_000));
    assert!(total >= 10);
    assert!(alive.is_empty(), "{alive:?}");
}

#[test]
fn regfile_sabotage_is_caught() {
    let nl = rf_nl(Form::Inline);
    rf_check(&nl, 2_000).expect("baseline");
    // one forgotten reset among the 64 flops
    let bad = drop_reset(&nl, 37).unwrap();
    assert!(rf_check(&bad, 3_000).is_err(), "dropped reset");
    // a wrong write-decode term
    let bad = retype_cell(&nl, "AND4", "OR4", 5).unwrap();
    assert!(rf_check(&bad, 3_000).is_err(), "wrong decode");
    // swapped inputs of a read-mux cell
    let (_, alive_sample) = survivors_sample(&nl, |m| rf_check(m, 1_500), 7);
    assert!(alive_sample.is_empty(), "{alive_sample:?}");
}

#[test]
fn pc_sabotage_is_caught_at_both_widths() {
    for w in [8usize, 12] {
        let nl = pc_nl(Form::Inline, w);
        pc_check(&nl, w as u32, 2, 2_000).expect("baseline");
        let bad = retype_cell(&nl, "XOR2", "XNOR2", 2).unwrap();
        assert!(pc_check(&bad, w as u32, 2, 2_000).is_err(), "xor w={w}");
        let bad = drop_reset(&nl, w - 1).unwrap();
        assert!(pc_check(&bad, w as u32, 2, 2_000).is_err(), "reset w={w}");
    }
}

#[test]
fn stack_sabotage_is_caught_at_both_widths() {
    for w in [8usize, 12] {
        let nl = stack_nl(Form::Inline, w);
        stack_check(&nl, w as u32, 2, 2_000).expect("baseline");
        let bad = drop_reset(&nl, 0).unwrap();
        assert!(
            stack_check(&bad, w as u32, 2, 3_000).is_err(),
            "reset w={w}"
        );
        let bad = retype_cell(&nl, "XOR2", "XNOR2", 0).unwrap();
        assert!(stack_check(&bad, w as u32, 2, 3_000).is_err(), "xor w={w}");
    }
}

/// Run `check` on every `step`-th mutant (cheap smoke sweep for big blocks).
fn survivors_sample(
    nl: &Netlist,
    check: impl Fn(&Netlist) -> Result<(), String>,
    step: usize,
) -> (usize, Vec<String>) {
    let all = mutants(nl);
    let mut alive = Vec::new();
    let mut n = 0;
    for (desc, m) in all.into_iter().step_by(step) {
        n += 1;
        if check(&m).is_ok() {
            alive.push(desc);
        }
    }
    (n, alive)
}

#[test]
fn pc_every_single_cell_mutation_is_caught() {
    for w in [8usize, 12] {
        let nl = pc_nl(Form::Inline, w);
        assert!(dead_cells(&nl).is_empty(), "the PC has no dead logic");
        let (total, alive) = survivors(&nl, &|m| pc_check(m, w as u32, 2, 2_500));
        assert!(total >= 3 * w, "swept {total}");
        assert!(alive.is_empty(), "pc w={w} survivors: {alive:?}");
    }
}

/// The kit's stack computes a few carries nobody reads.  Every LIVE cell's
/// mutation must be caught; survivors must be exactly dead cells.
#[test]
fn stack_every_live_cell_mutation_is_caught() {
    let w = 4usize; // narrow entries keep the sweep fast; the logic is width-independent
    let nl = stack_nl(Form::Inline, w);
    let dead = dead_cells(&nl);
    let (total, alive) = survivors(&nl, &|m| {
        stack_check(m, w as u32, 2, 2_500).and_then(|_| stack_check(m, w as u32, 0, 2_500))
    });
    assert!(total >= 40, "swept {total}");
    for s in &alive {
        let cell = s.split(':').next().unwrap();
        assert!(
            dead.iter().any(|d| d == cell),
            "live survivor {s}; dead={dead:?}"
        );
    }
    eprintln!(
        "stack: {total} mutants, {} dead-cell survivors {alive:?}",
        alive.len()
    );
}
