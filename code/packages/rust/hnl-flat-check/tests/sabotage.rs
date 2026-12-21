//! Sabotage controls: each class of flattening error must be refused, by its own test.
//!
//! The check is only worth having if it fails when the flattening is wrong.  Each test starts
//! from a flat netlist the converter produced for the reference design (which verifies, see
//! `agree.rs`), makes **one** edit of the kind a faulty flattener would make, and requires the
//! checker to refuse with the reason for that class.  The classes:
//!
//! ```text
//!   dropped cell        a primitive of the source has no cell in the flat file
//!   extra cell          the flat file has a cell the source does not
//!   swapped port bind.  two pins of one cell (or two ports of one instance) exchange their nets
//!   renamed path        an instance path in a flat name differs from the source's
//!   crossed net         a pin reads the wire of another net
//! ```
//!
//! Each class is tried on the flat side (the file is edited) and, where it can mean something
//! there, on the source side (the hierarchical design is edited and the file is kept).  An edit
//! must never leave the checker silent: the last test runs every single-id edit of every cell.

mod common;

use common::*;
use hnl_flat::{CellKind, FlatNetlist};
use hnl_flat_check::{check, Refusal};

fn reference() -> (gate_netlist_format::Netlist, FlatNetlist) {
    let nl = design();
    let flat = flat_of(&nl);
    assert!(
        check(&nl, &flat).is_ok(),
        "the unedited fixture must verify"
    );
    (nl, flat)
}

// ---- dropped cell ---------------------------------------------------------------------------

#[test]
fn a_dropped_cell_is_refused_as_missing() {
    let (nl, mut flat) = reference();
    let gone = flat.cells.remove(0);
    match check(&nl, &flat) {
        Err(Refusal::CellMissing {
            kind,
            expected,
            found,
        }) => {
            assert_eq!(kind, gone.kind.name());
            assert_eq!(expected, found + 1);
        }
        other => panic!(
            "a dropped {:?} cell was not refused as missing: {other:?}",
            gone.kind
        ),
    }
}

#[test]
fn a_dropped_cell_of_every_kind_present_is_refused() {
    let (nl, flat) = reference();
    let mut kinds: Vec<CellKind> = flat.cells.iter().map(|c| c.kind).collect();
    kinds.dedup();
    assert!(kinds.len() >= 4, "the fixture must exercise several kinds");
    for i in 0..flat.cells.len() {
        let mut f = flat.clone();
        f.cells.remove(i);
        assert!(
            matches!(check(&nl, &f), Err(Refusal::CellMissing { .. })),
            "dropping cell {i} was not refused as missing"
        );
    }
}

#[test]
fn a_dropped_flop_is_refused() {
    let (nl, mut flat) = reference();
    flat.flops.pop();
    assert!(matches!(
        check(&nl, &flat),
        Err(Refusal::FlopMissing { .. })
    ));
}

#[test]
fn a_source_primitive_with_no_cell_in_the_file_is_refused() {
    // The source side of "dropped": the source has one more cell than the file it is held against.
    let (mut nl, flat) = reference();
    let top = nl.modules.get_mut("top").unwrap();
    top.nets.push(gate_netlist_format::Net::new("extra_n", 1));
    top.instances
        .push(inst("extra", "NOT", &[("A", "a", 0), ("Y", "extra_n", 0)]));
    assert!(matches!(
        check(&nl, &flat),
        Err(Refusal::CellMissing { kind: "NOT", .. })
    ));
}

// ---- extra cell -----------------------------------------------------------------------------

#[test]
fn an_extra_cell_is_refused() {
    let (nl, mut flat) = reference();
    let dup = flat.cells.last().unwrap().clone();
    flat.cells.push(dup.clone());
    match check(&nl, &flat) {
        Err(Refusal::CellExtra {
            kind,
            expected,
            found,
        }) => {
            assert_eq!(kind, dup.kind.name());
            assert_eq!(found, expected + 1);
        }
        other => panic!("an extra cell was not refused as extra: {other:?}"),
    }
}

#[test]
fn an_extra_flop_is_refused() {
    let (nl, mut flat) = reference();
    let dup = flat.flops[0].clone();
    flat.flops.push(dup);
    assert!(matches!(check(&nl, &flat), Err(Refusal::FlopExtra { .. })));
}

#[test]
fn a_source_cell_removed_leaves_an_extra_cell_in_the_file() {
    let (mut nl, flat) = reference();
    let top = nl.modules.get_mut("top").unwrap();
    top.instances.retain(|i| i.name != "mx");
    // `m` now has no driver; a constant drives it (a constant is not a cell), so the source
    // stays well formed and has exactly one MUX2 fewer than the file.
    top.instances
        .push(inst("mx_k", "CONST_1", &[("Y", "m", 0)]));
    assert!(matches!(
        check(&nl, &flat),
        Err(Refusal::CellExtra { kind: "MUX2", .. })
    ));
}

#[test]
fn a_cell_of_the_wrong_kind_in_place_is_refused() {
    // Same counts per kind, wrong place: swap the kinds of two cells of different kinds.
    let (nl, mut flat) = reference();
    let a = 0;
    let b = flat
        .cells
        .iter()
        .position(|c| c.kind != flat.cells[a].kind && c.ins.len() == flat.cells[a].ins.len())
        .expect("two cells of different kinds and equal arity");
    let (ka, kb) = (flat.cells[a].kind, flat.cells[b].kind);
    flat.cells[a].kind = kb;
    flat.cells[b].kind = ka;
    // The per-kind counts are unchanged, so only the placement can say it.
    assert!(matches!(
        check(&nl, &flat),
        Err(Refusal::KindAt { what: "cell", .. })
    ));
}

// ---- swapped port binding -------------------------------------------------------------------

#[test]
fn two_pins_of_a_cell_swapped_are_refused() {
    let (nl, flat) = reference();
    let mut tried = 0;
    for j in 0..flat.cells.len() {
        let c = &flat.cells[j];
        if c.ins.len() >= 2 && c.ins[0] != c.ins[1] {
            let mut f = flat.clone();
            f.cells[j].ins.swap(0, 1);
            match check(&nl, &f) {
                Err(Refusal::SwappedPins { pin_a, pin_b, .. }) => {
                    assert_eq!((pin_a, pin_b), ("A", "B"));
                    tried += 1;
                }
                other => panic!("cell {j}: a swapped A/B was not refused as swapped: {other:?}"),
            }
        }
    }
    assert!(tried >= 4, "the fixture must have several two-input cells");
}

#[test]
fn two_flop_pins_swapped_are_refused() {
    let (nl, mut flat) = reference();
    let k = flat.flops.iter().position(|f| f.r.is_some()).unwrap();
    let f = &mut flat.flops[k];
    std::mem::swap(&mut f.d, &mut f.clk);
    assert!(matches!(
        check(&nl, &flat),
        Err(Refusal::SwappedPins {
            pin_a: "D",
            pin_b: "CLK",
            ..
        })
    ));
}

#[test]
fn a_swapped_binding_of_a_module_instance_in_the_source_is_refused() {
    // The source side: instance h1 of `half` inside `full` has its `a` and `b` bindings
    // exchanged, while the flat file is the flattening of the original.
    let (mut nl, flat) = reference();
    let full = nl.modules.get_mut("full").unwrap();
    let h1 = full.instances.iter_mut().find(|i| i.name == "h1").unwrap();
    let (a, b) = (h1.connections["a"].clone(), h1.connections["b"].clone());
    h1.connections.insert("a".to_string(), b);
    h1.connections.insert("b".to_string(), a);
    // XOR2 and AND2 are symmetric in function but not in binding: the file differs.
    match check(&nl, &flat) {
        Err(Refusal::SwappedPins { instance, .. }) => assert!(instance.starts_with("f_h1_")),
        other => panic!("a swapped module binding was not refused as swapped: {other:?}"),
    }
}

// ---- renamed instance path ------------------------------------------------------------------

#[test]
fn a_renamed_path_in_a_symbol_is_refused() {
    let (nl, mut flat) = reference();
    let s = flat
        .symbols
        .iter_mut()
        .find(|s| s.name == "u_r0_qi")
        .unwrap();
    s.name = "u_r9_qi".to_string();
    match check(&nl, &flat) {
        Err(Refusal::Symbol {
            field: "name",
            expected,
            found,
            instance,
            ..
        }) => {
            assert_eq!(expected, "`u_r0_qi`");
            assert_eq!(found, "`u_r9_qi`");
            assert_eq!(instance, "u_r0_ff");
        }
        other => panic!("a renamed path was not refused as a symbol name: {other:?}"),
    }
}

#[test]
fn a_renamed_instance_in_the_source_is_refused() {
    // The source side: `u_r0` is called `u_q0` (which still sorts before `u_r1`, so only the names change), so every name below it changes, and the file's
    // symbol (`u_r0_qi`) is no longer the flattening of this source.
    let (mut nl, flat) = reference();
    let top = nl.modules.get_mut("top").unwrap();
    top.instances
        .iter_mut()
        .find(|i| i.name == "u_r0")
        .unwrap()
        .name = "u_q0".to_string();
    match check(&nl, &flat) {
        Err(Refusal::Symbol {
            field: "name",
            expected,
            found,
            ..
        }) => {
            assert_eq!(expected, "`u_q0_qi`");
            assert_eq!(found, "`u_r0_qi`");
        }
        other => panic!("a renamed instance was not refused: {other:?}"),
    }
}

#[test]
fn a_rename_that_reorders_the_flops_is_refused() {
    // Flop order is the bytewise order of the flat names.  Rename the DFF `r_dff` so it sorts
    // last: the flops of the file are then in the wrong order for this source.
    let (mut nl, flat) = reference();
    let top = nl.modules.get_mut("top").unwrap();
    top.instances
        .iter_mut()
        .find(|i| i.name == "r_dff")
        .unwrap()
        .name = "zz_dff".to_string();
    let r = check(&nl, &flat).unwrap_err();
    assert!(matches!(r, Refusal::KindAt { what: "flop", .. }), "{r:?}");
}

#[test]
fn a_clash_suffix_that_is_wrong_is_refused() {
    // The two leaves called `a_b_c`: the file orders the first-visited as the plain name.  Visit
    // them the other way round (swap the two instances) and the suffix lands on the other cell.
    let (mut nl, flat) = reference();
    let top = nl.modules.get_mut("top").unwrap();
    let ia = top.instances.iter().position(|i| i.name == "a").unwrap();
    let ib = top.instances.iter().position(|i| i.name == "a_b").unwrap();
    top.instances.swap(ia, ib);
    // Both leaves are NOT cells fed by `a`; the flat file cannot tell which of y1, y2 each drives
    // unless the outputs differ, and they do.
    let r = check(&nl, &flat).unwrap_err();
    assert!(
        matches!(r, Refusal::OutputBit { ref port, .. } if port == "y1"),
        "{r:?}"
    );
}

#[test]
fn the_design_name_is_checked() {
    let (nl, mut flat) = reference();
    flat.top = "other".to_string();
    assert!(matches!(check(&nl, &flat), Err(Refusal::TopName { .. })));
}

// ---- crossed net ----------------------------------------------------------------------------

#[test]
fn a_cell_input_on_another_net_is_refused() {
    let (nl, flat) = reference();
    let mut crossed = 0;
    for j in 0..flat.cells.len() {
        let other = flat.cells[(j + 1) % flat.cells.len()].ins[0];
        let mut f = flat.clone();
        if f.cells[j].ins[0] == other {
            continue;
        }
        f.cells[j].ins[0] = other;
        match check(&nl, &f) {
            Err(Refusal::CrossedNet { pin: "A", .. }) | Err(Refusal::SwappedPins { .. }) => {
                crossed += 1
            }
            other => panic!("cell {j}: a crossed net was not refused: {other:?}"),
        }
    }
    assert!(crossed > 0);
}

#[test]
fn a_flop_input_on_another_net_is_refused() {
    let (nl, mut flat) = reference();
    let k = flat.flops.len() - 1;
    flat.flops[k].d = if flat.flops[k].d == 2 { 3 } else { 2 };
    assert!(matches!(
        check(&nl, &flat),
        Err(Refusal::CrossedNet { pin: "D", .. })
    ));
}

#[test]
fn an_output_bit_on_another_net_is_refused() {
    let (nl, mut flat) = reference();
    let p = flat.outputs.iter().position(|o| o.name == "sum").unwrap();
    flat.outputs[p].bits[0] = 2; // input `a`
    match check(&nl, &flat) {
        Err(Refusal::OutputBit {
            port, bit, found, ..
        }) => {
            assert_eq!((port.as_str(), bit), ("sum", 0));
            assert!(found.contains("input a[0]"), "{found}");
        }
        other => panic!("a crossed output was not refused: {other:?}"),
    }
}

#[test]
fn a_net_crossed_in_the_source_is_refused() {
    // The source side: the carry-in of `h2` is taken from `a` instead of `ci`.
    let (mut nl, flat) = reference();
    let full = nl.modules.get_mut("full").unwrap();
    let h2 = full.instances.iter_mut().find(|i| i.name == "h2").unwrap();
    h2.connections.insert(
        "b".to_string(),
        gate_netlist_format::NetSlice::single("a", 0),
    );
    assert!(matches!(
        check(&nl, &flat),
        Err(Refusal::CrossedNet { .. }) | Err(Refusal::SwappedPins { .. })
    ));
}

#[test]
fn a_constant_read_where_a_wire_belongs_is_refused() {
    let (nl, mut flat) = reference();
    // Tie the first cell's first input to constant 0.
    let was = flat.cells[0].ins[0];
    flat.cells[0].ins[0] = if was == 0 { 1 } else { 0 };
    assert!(matches!(
        check(&nl, &flat),
        Err(Refusal::CrossedNet { .. } | Refusal::SwappedPins { .. })
    ));
}

// ---- no silent single edit ------------------------------------------------------------------

#[test]
fn no_single_id_edit_of_any_cell_pin_goes_unnoticed() {
    let (nl, flat) = reference();
    let ids = flat.id_count() as u32;
    let mut edits = 0usize;
    for j in 0..flat.cells.len() {
        for p in 0..flat.cells[j].ins.len() {
            for id in 0..ids {
                // Only ids a well-formed file may hold: not the clock, not forward-referencing
                // beyond the cells (the checker does not need that filter, the file reader does).
                if id == flat.cells[j].ins[p] {
                    continue;
                }
                let mut f = flat.clone();
                f.cells[j].ins[p] = id;
                assert!(
                    check(&nl, &f).is_err(),
                    "cell {j} pin {p} set to id {id} went unnoticed"
                );
                edits += 1;
            }
        }
    }
    assert!(edits > 500, "the sweep must be large, was {edits}");
}

#[test]
fn no_single_id_edit_of_any_flop_or_output_goes_unnoticed() {
    let (nl, flat) = reference();
    let ids = flat.id_count() as u32;
    let mut swept_rs = 0;
    for k in 0..flat.flops.len() {
        for id in 0..ids {
            let mut f = flat.clone();
            if f.flops[k].d != id {
                f.flops[k].d = id;
                assert!(check(&nl, &f).is_err(), "flop {k} D := {id}");
            }
            let mut f = flat.clone();
            if f.flops[k].clk != id {
                f.flops[k].clk = id;
                assert!(check(&nl, &f).is_err(), "flop {k} CLK := {id}");
            }
            for pin in ["R", "S"] {
                let mut f = flat.clone();
                let slot = if pin == "R" {
                    &mut f.flops[k].r
                } else {
                    &mut f.flops[k].s
                };
                if let Some(old) = *slot {
                    if old != id {
                        *slot = Some(id);
                        assert!(check(&nl, &f).is_err(), "flop {k} {pin} := {id}");
                        swept_rs += 1;
                    }
                }
            }
        }
    }
    assert!(swept_rs > 50, "R and S must be swept too, was {swept_rs}");
    for o in 0..flat.outputs.len() {
        for b in 0..flat.outputs[o].bits.len() {
            for id in 0..ids {
                let mut f = flat.clone();
                if f.outputs[o].bits[b] != id {
                    f.outputs[o].bits[b] = id;
                    assert!(check(&nl, &f).is_err(), "output {o}[{b}] := {id}");
                }
            }
        }
    }
}
