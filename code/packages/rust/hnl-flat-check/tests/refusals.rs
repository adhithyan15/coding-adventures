//! The other refusals: ports, symbols, an unreadable file, and every way the source can fail to
//! have a flattening.  Each message is asserted, because the message is the product.

mod common;

use common::*;
use gate_netlist_format::{NetSlice, Netlist};
use hnl_flat::FlatNetlist;
use hnl_flat_check::{check, check_bytes, elaborate, number, Refusal, SourceDefect};

fn reference() -> (Netlist, FlatNetlist) {
    let nl = design();
    let flat = flat_of(&nl);
    (nl, flat)
}

fn one(m: gate_netlist_format::Module) -> Netlist {
    netlist("t", vec![m])
}

fn source_defect(nl: &Netlist) -> SourceDefect {
    match check(nl, &FlatNetlist::default()) {
        Err(Refusal::Source(d)) => d,
        other => panic!("expected a source defect, got {other:?}"),
    }
}

// ---- the flat side --------------------------------------------------------------------------

#[test]
fn an_input_port_that_differs_is_refused() {
    let (nl, mut flat) = reference();
    flat.inputs[0].name = "aa".to_string();
    let r = check(&nl, &flat).unwrap_err();
    assert!(matches!(
        r,
        Refusal::Ports {
            direction: "input",
            ..
        }
    ));
    let text = r.to_string();
    assert!(
        text.contains("input ports differ")
            && text.contains("\"a\"[1]")
            && text.contains("\"aa\"[1]")
    );
}

#[test]
fn an_output_port_that_differs_is_refused() {
    let (nl, mut flat) = reference();
    flat.outputs.pop();
    let r = check(&nl, &flat).unwrap_err();
    assert!(matches!(
        r,
        Refusal::Ports {
            direction: "output",
            ..
        }
    ));
}

#[test]
fn a_symbol_with_another_id_bit_or_count_is_refused() {
    let (nl, flat) = reference();
    let mut f = flat.clone();
    f.symbols.pop();
    let r = check(&nl, &f).unwrap_err();
    assert!(matches!(r, Refusal::SymbolCount { .. }));
    assert!(r.to_string().contains("one per flip-flop"));

    // A symbol that sits on a cell id is a valid HNLF value (symbols only have to lie at or above
    // Q0 and ascend), but it is not where the flip-flop is.
    let mut f = flat.clone();
    let last = f.first_cell_id() as u32 + f.cells.len() as u32 - 1;
    f.symbols.last_mut().unwrap().id = last;
    assert!(f.validate().is_ok());
    assert!(matches!(
        check(&nl, &f),
        Err(Refusal::Symbol { field: "id", .. })
    ));

    let mut f = flat.clone();
    f.symbols[0].id += 1;
    assert!(matches!(
        check(&nl, &f),
        Err(Refusal::Symbol { field: "id", .. })
    ));

    let mut f = flat.clone();
    let k = f
        .symbols
        .iter()
        .position(|s| s.name == "st" && s.bit == 1)
        .unwrap();
    f.symbols[k].bit = 7;
    let r = check(&nl, &f).unwrap_err();
    assert!(matches!(r, Refusal::Symbol { field: "bit", .. }));
    assert!(r.to_string().contains("bit must be 1"));
}

#[test]
fn a_flop_of_the_wrong_kind_in_place_is_refused() {
    // `R` and `S` flops have the same shape, so turning one into the other is a *valid* value that
    // reads the same id: only the kind says it is wrong.
    let (nl, mut flat) = reference();
    let a = flat
        .flops
        .iter()
        .position(|f| f.r.is_some() && f.s.is_none())
        .unwrap();
    let b = flat
        .flops
        .iter()
        .position(|f| f.s.is_some() && f.r.is_none())
        .unwrap();
    flat.flops[a].kind = hnl_flat::FlopKind::DffS;
    flat.flops[a].s = flat.flops[a].r.take();
    flat.flops[b].kind = hnl_flat::FlopKind::DffR;
    flat.flops[b].r = flat.flops[b].s.take();
    assert!(flat.validate().is_ok());
    let r = check(&nl, &flat).unwrap_err();
    assert!(matches!(r, Refusal::KindAt { what: "flop", .. }));
    assert!(r.to_string().contains("must be"));
}

#[test]
fn primitives_of_the_wrong_shape_are_refused_before_any_comparison() {
    // A flop that lost its reset pin, a cell with a pin missing, a cell with a trailing id and a
    // plain flip-flop with a reset pin have no shape that HNLF allows.
    let (nl, flat) = reference();
    let refused = |f: &FlatNetlist| matches!(check(&nl, f), Err(Refusal::Invalid(_)));

    let mut f = flat.clone();
    let k = f.flops.iter().position(|f| f.r.is_some()).unwrap();
    f.flops[k].r = None;
    assert!(refused(&f));

    let mut f = flat.clone();
    let j = f.cells.iter().position(|c| c.ins.len() == 2).unwrap();
    f.cells[j].ins.pop();
    assert!(refused(&f));

    let mut f = flat.clone();
    f.cells[j].ins.push(0);
    assert!(refused(&f));

    let mut f = flat.clone();
    let k = f
        .flops
        .iter()
        .position(|f| f.r.is_none() && f.s.is_none())
        .unwrap();
    f.flops[k].r = Some(0);
    let r = check(&nl, &f).unwrap_err();
    assert!(matches!(r, Refusal::Invalid(_)));
    assert!(r.to_string().contains("the flat value is malformed"));

    // An id outside the design is a wrong pin, not a malformed shape.
    let mut f = flat.clone();
    f.cells[0].ins[0] = 9_999;
    let r = check(&nl, &f).unwrap_err();
    assert!(r.to_string().contains("no such id in the source"), "{r}");
}

#[test]
fn an_id_outside_the_design_is_described_as_such() {
    let (nl, _) = reference();
    let e = elaborate(&nl).unwrap();
    let num = number(&e).unwrap();
    assert!(num.describe(&e, 9_999).contains("no such id in the source"));
}

#[test]
fn the_ids_of_a_refusal_are_described_by_what_drives_them() {
    let (nl, flat) = reference();
    // Point a cell at a flop and at another cell, and read the sentences.
    let q = flat.first_flop_id() as u32;
    let c = flat.first_cell_id() as u32;
    let j = flat.cells.len() - 1;
    for (id, needle) in [
        (q, "(flop `"),
        (c, "(output of cell `"),
        (2, "(input "),
        (0, "(constant 0)"),
    ] {
        let mut f = flat.clone();
        f.cells[j].ins[0] = id;
        let text = check(&nl, &f)
            .map(|_| String::new())
            .unwrap_or_else(|e| e.to_string());
        // The cell may already read this id; then the edit is not an edit.
        if flat.cells[j].ins[0] != id {
            assert!(text.contains(needle), "{needle} not in {text}");
        }
    }
}

#[test]
fn a_file_that_does_not_read_is_refused() {
    let (nl, _) = reference();
    let r = check_bytes(&nl, b"not an hnlf file").unwrap_err();
    assert!(matches!(r, Refusal::Unreadable(_)));
    assert!(r.to_string().starts_with("the flat file does not read"));
}

#[test]
fn every_refusal_prints() {
    // Display is part of the interface: build one of each variant and require a non-empty line
    // that names the thing.
    let all = [
        Refusal::Source(SourceDefect::NoTop("x".into())),
        Refusal::Unreadable("e".into()),
        Refusal::TopName {
            expected: "a".into(),
            found: "b".into(),
        },
        Refusal::Ports {
            direction: "input",
            expected: "a[1]".into(),
            found: "b[1]".into(),
        },
        Refusal::CellMissing {
            kind: "AND2",
            expected: 2,
            found: 1,
        },
        Refusal::CellExtra {
            kind: "AND2",
            expected: 1,
            found: 2,
        },
        Refusal::FlopMissing {
            kind: "DFF",
            expected: 2,
            found: 1,
        },
        Refusal::FlopExtra {
            kind: "DFF",
            expected: 1,
            found: 2,
        },
        Refusal::KindAt {
            what: "cell",
            id: 7,
            instance: "u".into(),
            expected: "AND2",
            found: "OR2",
        },
        Refusal::CrossedNet {
            instance: "u".into(),
            kind: "AND2",
            pin: "A",
            expected: "id 2".into(),
            found: "id 3".into(),
        },
        Refusal::SwappedPins {
            instance: "u".into(),
            kind: "AND2",
            pin_a: "A",
            pin_b: "B",
        },
        Refusal::OutputBit {
            port: "y".into(),
            bit: 0,
            expected: "id 2".into(),
            found: "id 3".into(),
        },
        Refusal::SymbolCount {
            expected: 1,
            found: 2,
        },
        Refusal::Symbol {
            id: 4,
            instance: "u".into(),
            field: "name",
            expected: "`a`".into(),
            found: "`b`".into(),
        },
    ];
    for r in all {
        let text = r.to_string();
        assert!(text.len() > 10, "{r:?}");
        let _: &dyn std::error::Error = &r;
    }
}

// ---- the source side ------------------------------------------------------------------------

#[test]
fn a_missing_top_is_a_source_defect() {
    let mut nl = netlist("t", vec![]);
    nl.top = "t".to_string();
    assert_eq!(source_defect(&nl), SourceDefect::NoTop("t".to_string()));
}

#[test]
fn an_unknown_type_is_a_source_defect() {
    let nl = one(module(
        "t",
        &[("a", IN, 1), ("y", OUT, 1)],
        &[],
        vec![inst("u", "FROB", &[("A", "a", 0), ("Y", "y", 0)])],
    ));
    let d = source_defect(&nl);
    assert!(matches!(d, SourceDefect::UnknownType { .. }));
    assert!(d.to_string().contains("unknown type `FROB`"));
}

#[test]
fn a_latch_and_a_tristate_have_no_form() {
    for ty in ["DLATCH", "TBUF"] {
        let nl = one(module(
            "t",
            &[("a", IN, 1), ("y", OUT, 1)],
            &[],
            vec![inst("u", ty, &[("D", "a", 0), ("Q", "y", 0)])],
        ));
        let d = source_defect(&nl);
        assert!(matches!(d, SourceDefect::Unsupported(_)));
        assert!(d.to_string().contains("no HNLF form"));
    }
}

#[test]
fn an_inout_port_has_no_form() {
    use gate_netlist_format::Direction;
    let top_inout = one(module("t", &[("a", Direction::Inout, 1)], &[], vec![]));
    assert!(matches!(
        source_defect(&top_inout),
        SourceDefect::Unsupported(_)
    ));
    let child = module("c", &[("a", Direction::Inout, 1)], &[], vec![]);
    let top = module(
        "t",
        &[("x", IN, 1)],
        &[],
        vec![sub("i", "c", &[("a", "x", &[0])])],
    );
    assert!(matches!(
        source_defect(&netlist("t", vec![top, child])),
        SourceDefect::Unsupported(_)
    ));
}

#[test]
fn recursion_and_depth_are_refused() {
    let me = module(
        "t",
        &[("a", IN, 1)],
        &[],
        vec![sub("i", "t", &[("a", "a", &[0])])],
    );
    let d = source_defect(&netlist("t", vec![me]));
    assert_eq!(d, SourceDefect::Recursive("t".to_string()));
    assert!(d.to_string().contains("instantiates itself"));

    // A chain m0 -> m1 -> ... deeper than the bound.
    let n = hnl_flat_check::elab_limits::MAX_DEPTH + 2;
    let mut mods = Vec::new();
    for i in 0..n {
        let insts = if i + 1 < n {
            vec![sub("n", &format!("m{}", i + 1), &[("a", "a", &[0])])]
        } else {
            vec![]
        };
        mods.push(module(&format!("m{i}"), &[("a", IN, 1)], &[], insts));
    }
    let d = source_defect(&netlist("m0", mods));
    assert!(matches!(d, SourceDefect::TooDeep(_)), "{d:?}");
    assert!(d.to_string().contains("deeper than"));
}

#[test]
fn a_bad_connection_is_refused() {
    // An undeclared net.
    let nl = one(module(
        "t",
        &[("a", IN, 1), ("y", OUT, 1)],
        &[],
        vec![inst("u", "NOT", &[("A", "ghost", 0), ("Y", "y", 0)])],
    ));
    let d = source_defect(&nl);
    assert!(matches!(d, SourceDefect::BadConnection { .. }));
    assert!(d.to_string().contains("not declared"));
    // A bit outside the net.
    let nl = one(module(
        "t",
        &[("a", IN, 1), ("y", OUT, 1)],
        &[],
        vec![inst("u", "NOT", &[("A", "a", 4), ("Y", "y", 0)])],
    ));
    assert!(source_defect(&nl).to_string().contains("outside `a`"));
}

#[test]
fn a_pin_the_type_does_not_have_is_refused() {
    let nl = one(module(
        "t",
        &[("a", IN, 1), ("y", OUT, 1)],
        &[],
        vec![inst(
            "u",
            "NOT",
            &[("A", "a", 0), ("Z", "a", 0), ("Y", "y", 0)],
        )],
    ));
    let d = source_defect(&nl);
    assert!(matches!(d, SourceDefect::UnknownPin { .. }));
    assert!(d.to_string().contains("does not have"));
    // The same on a module instance.
    let child = module("c", &[("a", IN, 1)], &[], vec![]);
    let top = module(
        "t",
        &[("x", IN, 1)],
        &[],
        vec![sub("i", "c", &[("zz", "x", &[0])])],
    );
    assert!(matches!(
        source_defect(&netlist("t", vec![top, child])),
        SourceDefect::UnknownPin { .. }
    ));
}

#[test]
fn a_width_mismatch_is_refused() {
    // A primitive pin of two bits.
    let mut u = inst("u", "NOT", &[("A", "a", 0), ("Y", "y", 0)]);
    u.connections.insert(
        "A".to_string(),
        NetSlice {
            net: "a".to_string(),
            bits: vec![0, 1],
        },
    );
    let nl = one(module("t", &[("a", IN, 2), ("y", OUT, 1)], &[], vec![u]));
    let d = source_defect(&nl);
    assert!(matches!(
        d,
        SourceDefect::WidthMismatch {
            expected: 1,
            found: 2,
            ..
        }
    ));
    assert!(d.to_string().contains("1 bits wide, its connection 2"));
    // A module port of two bits connected to one.
    let child = module("c", &[("v", IN, 2)], &[], vec![]);
    let top = module(
        "t",
        &[("x", IN, 2)],
        &[],
        vec![sub("i", "c", &[("v", "x", &[0])])],
    );
    assert!(matches!(
        source_defect(&netlist("t", vec![top, child])),
        SourceDefect::WidthMismatch {
            expected: 2,
            found: 1,
            ..
        }
    ));
}

#[test]
fn two_drivers_an_undriven_read_and_an_undriven_output_are_refused() {
    let two = one(module(
        "t",
        &[("a", IN, 1), ("y", OUT, 1)],
        &[],
        vec![
            inst("u", "NOT", &[("A", "a", 0), ("Y", "y", 0)]),
            inst("v", "BUF", &[("A", "a", 0), ("Y", "y", 0)]),
        ],
    ));
    let d = source_defect(&two);
    assert!(matches!(d, SourceDefect::MultipleDrivers { .. }));
    assert!(d.to_string().contains("more than one driver"));

    let undriven = one(module(
        "t",
        &[("a", IN, 1), ("y", OUT, 1)],
        &[("n", 1)],
        vec![inst("u", "NOT", &[("A", "n", 0), ("Y", "y", 0)])],
    ));
    let d = source_defect(&undriven);
    assert!(matches!(d, SourceDefect::Undriven { .. }));
    assert!(d.to_string().contains("nothing drives"));

    let floating = one(module("t", &[("a", IN, 1), ("y", OUT, 2)], &[], vec![]));
    let d = source_defect(&floating);
    assert!(matches!(d, SourceDefect::UndrivenOutput { bit: 0, .. }));
    assert!(d.to_string().contains("driven by nothing"));

    // An input port driven by a cell as well.
    let both = one(module(
        "t",
        &[("a", IN, 1), ("y", OUT, 1)],
        &[],
        vec![inst("u", "NOT", &[("A", "a", 0), ("Y", "a", 0)])],
    ));
    assert!(matches!(
        source_defect(&both),
        SourceDefect::MultipleDrivers { .. }
    ));
}

#[test]
fn an_unconnected_required_pin_is_refused() {
    let nl = one(module(
        "t",
        &[("a", IN, 1), ("y", OUT, 1)],
        &[],
        vec![inst("u", "AND2", &[("A", "a", 0), ("Y", "y", 0)])],
    ));
    let d = source_defect(&nl);
    assert!(matches!(d, SourceDefect::Unconnected { .. }));
    assert!(d.to_string().contains("is not connected"));
}

#[test]
fn a_combinational_loop_and_a_duplicate_name_are_refused() {
    let looped = one(module(
        "t",
        &[("a", IN, 1), ("y", OUT, 1)],
        &[("p", 1)],
        vec![
            inst("u", "AND2", &[("A", "a", 0), ("B", "y", 0), ("Y", "p", 0)]),
            inst("v", "NOT", &[("A", "p", 0), ("Y", "y", 0)]),
        ],
    ));
    let d = source_defect(&looped);
    assert_eq!(d, SourceDefect::Loop("u".to_string()));
    assert!(d.to_string().contains("combinational loop"));

    let dup = one(module(
        "t",
        &[("a", IN, 1), ("y", OUT, 1), ("z", OUT, 1)],
        &[],
        vec![
            inst("u", "NOT", &[("A", "a", 0), ("Y", "y", 0)]),
            inst("u", "NOT", &[("A", "a", 0), ("Y", "z", 0)]),
        ],
    ));
    let d = source_defect(&dup);
    assert_eq!(d, SourceDefect::DuplicateName("u".to_string()));
    assert!(d.to_string().contains("two flat instances"));
}

#[test]
fn a_flop_with_no_q_net_is_refused() {
    let nl = one(module(
        "t",
        &[("a", IN, 1), ("c", IN, 1), ("y", OUT, 1)],
        &[],
        vec![
            inst("f", "DFF", &[("D", "a", 0), ("CLK", "c", 0)]),
            inst("u", "NOT", &[("A", "a", 0), ("Y", "y", 0)]),
        ],
    ));
    let flat = hnl_flat::FlatNetlist {
        top: "t".into(),
        inputs: vec![
            hnl_flat::InputPort {
                name: "a".into(),
                width: 1,
            },
            hnl_flat::InputPort {
                name: "c".into(),
                width: 1,
            },
        ],
        outputs: vec![hnl_flat::OutputPort {
            name: "y".into(),
            bits: vec![5],
        }],
        flops: vec![hnl_flat::Flop {
            kind: hnl_flat::FlopKind::Dff,
            d: 2,
            clk: 3,
            r: None,
            s: None,
        }],
        cells: vec![hnl_flat::Cell {
            kind: hnl_flat::CellKind::Not,
            ins: vec![2],
        }],
        symbols: vec![hnl_flat::Symbol {
            id: 4,
            name: "q".into(),
            bit: 0,
        }],
    };
    match check(&nl, &flat) {
        Err(Refusal::Source(SourceDefect::Unconnected { pin, .. })) => assert_eq!(pin, "Q"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_size_bounds_are_enforced() {
    // More net bits than the bound: one wide net per module instance would be slow; one wide
    // top net is enough.
    let nl = one(module(
        "t",
        &[("a", IN, 1)],
        &[("big", 4_096)],
        (0..300).map(|i| sub(&format!("m{i}"), "w", &[])).collect(),
    ));
    let w = module("w", &[], &[("n", 4_096)], vec![]);
    let nl = {
        let mut n = nl;
        n.modules.insert("w".to_string(), w);
        n
    };
    assert_eq!(source_defect(&nl), SourceDefect::TooBig("net bits"));
    assert!(source_defect(&nl).to_string().contains("too many net bits"));
}

#[test]
fn too_many_primitives_are_refused() {
    let insts = (0..=hnl_flat_check::elab_limits::MAX_LEAVES)
        .map(|i| inst(&format!("u{i}"), "CONST_0", &[]))
        .collect();
    let nl = one(module("t", &[("a", IN, 1)], &[], insts));
    assert_eq!(
        source_defect(&nl),
        SourceDefect::TooBig("primitive instances")
    );
}

#[test]
fn numbering_and_elaboration_are_public_for_other_checkers() {
    let nl = design();
    let e = elaborate(&nl).unwrap();
    let n = number(&e).unwrap();
    assert_eq!(n.flops.len(), flat_of(&nl).flops.len());
    assert_eq!(n.cells.len(), flat_of(&nl).cells.len());
}
