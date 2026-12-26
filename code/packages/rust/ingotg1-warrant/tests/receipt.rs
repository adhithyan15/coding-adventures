//! The committed receipt: regenerated (solve, DRAT check, controls, replay) and compared byte
//! for byte, and what its rows say.

use hw_proof::{rungs, Code, Failure, RowKind, Rung};
use ingotg1_warrant::{check, document, prove_machine, CLAIM_ID, RECEIPT};

#[test]
fn the_committed_receipt_is_current() {
    check(RECEIPT).expect("cargo run -p ingotg1-warrant -- gen > receipts/machine.txt");
}

#[test]
fn a_tampered_receipt_is_stale() {
    let tampered = RECEIPT.replacen("verdict unsat", "verdict sat", 1);
    assert_ne!(tampered, RECEIPT);
    match check(&tampered) {
        Err(Failure::Finding { code, .. }) => assert_eq!(code, Code::Hw09),
        other => panic!("expected a stale receipt, got {other:?}"),
    }
}

#[test]
fn both_rows_are_checked_and_every_control_fired() {
    let report = prove_machine(document::DOCUMENT).expect("both obligations hold");
    let ids: Vec<&str> = report.rows.iter().map(|r| r.id.as_str()).collect();
    let (init, refine) = (format!("{CLAIM_ID}/init"), format!("{CLAIM_ID}/refine"));
    assert_eq!(ids, [init.as_str(), refine.as_str()]);
    assert_eq!(report.rows[0].kind, Some(RowKind::Init));
    assert_eq!(report.rows[1].kind, Some(RowKind::Refine));
    assert_eq!(report.rows[1].cites, [init]);
    // A refine row is read with the init row it cites; alone it would rank `tested`.
    assert_eq!(rungs(&report.rows), [Rung::Checked, Rung::Checked]);
    for row in &report.rows {
        assert!(row.netlist.starts_with("warrant:"));
        // The label must not let a reader take this for a netlist result.
        assert!(
            row.label.contains("not a statement about any netlist"),
            "{}",
            row.label
        );
    }
    for r in &report.uncommitted.rows {
        assert!(!r.control.is_empty(), "{}", r.id);
    }
}

#[test]
fn the_receipt_never_overclaims() {
    for word in ["proved", "verified", "certified", "silicon"] {
        assert!(!RECEIPT.contains(word), "{word}");
    }
}
