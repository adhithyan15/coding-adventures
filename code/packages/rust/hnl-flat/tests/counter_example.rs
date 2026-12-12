//! The spec's worked example (section 2.2): byte-exact, identity pinned.

mod common;
use common::*;
use hnl_flat::*;

#[test]
fn counter_reads_to_the_expected_value() {
    let n = ok(COUNTER);
    assert_eq!(n.top, "counter2");
    assert_eq!(
        n.inputs
            .iter()
            .map(|p| (p.name.as_str(), p.width))
            .collect::<Vec<_>>(),
        [("clk", 1), ("rst", 1), ("en", 1)]
    );
    assert_eq!(
        n.outputs,
        [OutputPort {
            name: "q".into(),
            bits: vec![5, 6]
        }]
    );
    assert_eq!(n.input_bits(), 3);
    assert_eq!(n.first_flop_id(), 5); // Q0
    assert_eq!(n.first_cell_id(), 7); // C0
    assert_eq!(n.id_count(), 10); // T
    assert_eq!(n.clock_id(), Some(2));
    assert_eq!(
        n.flops,
        [
            Flop {
                kind: FlopKind::DffR,
                d: 7,
                clk: 2,
                r: Some(3),
                s: None
            },
            Flop {
                kind: FlopKind::DffR,
                d: 9,
                clk: 2,
                r: Some(3),
                s: None
            },
        ]
    );
    assert_eq!(
        n.cells,
        [
            Cell {
                kind: CellKind::Xor2,
                ins: vec![5, 4]
            },
            Cell {
                kind: CellKind::And2,
                ins: vec![5, 4]
            },
            Cell {
                kind: CellKind::Xor2,
                ins: vec![6, 8]
            },
        ]
    );
    assert_eq!(
        n.symbols,
        [
            Symbol {
                id: 5,
                name: "q".into(),
                bit: 0
            },
            Symbol {
                id: 6,
                name: "q".into(),
                bit: 1
            },
        ]
    );
}

#[test]
fn counter_writes_byte_exact() {
    let n = ok(COUNTER);
    assert_eq!(write(&n).unwrap(), COUNTER);
}

#[test]
fn counter_identity_is_pinned() {
    // If this changes, the format's identity changed: that is a breaking
    // change to every receipt that cites hnlf-sha256.
    assert_eq!(identity(COUNTER), COUNTER_IDENTITY);
    assert_eq!(identity(&write(&ok(COUNTER)).unwrap()), COUNTER_IDENTITY);
}

#[test]
fn identity_of_known_vectors() {
    assert_eq!(
        identity(b""),
        "hnlf-sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn counter_value_is_valid_and_default_limits_accept_it() {
    let n = ok(COUNTER);
    n.validate().unwrap();
    n.validate_with(&Limits::default()).unwrap();
    assert_eq!(read(COUNTER, &Limits::CEILING).unwrap(), n);
}
