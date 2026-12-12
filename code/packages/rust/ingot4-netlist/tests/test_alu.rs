//! ALU: exhaustive over (op, a, b, cy) against the `intel4004-gatelevel` CPU.

mod common;

use common::blocks::*;
use common::oracle::{alu_check, expected_table};
use common::*;
use ingot4_netlist::alu_op;

#[test]
fn alu_matches_the_oracle_exhaustively() {
    let table = expected_table();
    for f in FORMS {
        let nl = alu_nl(f);
        assert_valid(&nl);
        alu_check(&nl, table).unwrap_or_else(|e| panic!("{f:?}: {e}"));
    }
}

#[test]
fn reserved_ops_exact() {
    let nl = alu_nl(Form::Inline);
    let table = expected_table();
    for op in alu_op::COUNT..16 {
        for (idx, &entry) in table.iter().enumerate() {
            if (idx & 15) as u8 == op {
                let (a, cy) = (((idx >> 4) & 15) as u8, (idx >> 12) & 1 == 1);
                assert_eq!(entry, (a, cy));
            }
        }
    }
    alu_check(&nl, table).unwrap();
}

#[test]
fn alu_cell_count_is_stable() {
    // Regression guard for the README table.
    let n = cell_count(&alu_nl(Form::Inline));
    assert_eq!(n, cell_count(&alu_nl(Form::Module)));
    assert!(n < 160, "ALU grew to {n} cells");
}
