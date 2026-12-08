//! `from_netlist` and `to_netlist` on designs whose result is known exactly:
//! the spec's worked example byte for byte, the ordering rules of spec 5.1
//! one at a time, and the naming rules of spec 5.2.
#![cfg(feature = "hnl")]

mod common;
mod hnl_common;

use common::{ok, COUNTER, COUNTER_IDENTITY};
use gate_netlist_format::Direction;
use hnl_common::*;
use hnl_flat::{
    from_netlist, from_netlist_with, identity, read, to_netlist, write, CellKind, ConvertError,
    FlopKind, Limits,
};

fn bytes(nl: &gate_netlist_format::Netlist) -> Vec<u8> {
    write(&from_netlist(nl).expect("converts")).expect("writes")
}

// --------------------------------------------------------- the spec 2.2 file

#[test]
fn the_spec_example_converts_to_exactly_the_bytes_in_the_spec() {
    let flat = from_netlist(&spec_counter_hnl()).unwrap();
    let out = write(&flat).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out),
        String::from_utf8_lossy(COUNTER)
    );
    assert_eq!(identity(&out), COUNTER_IDENTITY);
    // ... and the value equals what the reader makes of those bytes.
    assert_eq!(flat, ok(COUNTER));
}

#[test]
fn the_result_passes_the_crates_own_validator_and_rereads_identically() {
    for nl in [
        spec_counter_hnl(),
        designs::counter(),
        designs::hierarchy(),
        designs::register_file(),
        designs::constants_and_bufs(),
    ] {
        let flat = from_netlist(&nl).unwrap();
        flat.validate().unwrap();
        let out = write(&flat).unwrap();
        assert_eq!(read(&out, &Limits::CEILING).unwrap(), flat);
        assert_eq!(write(&read(&out, &Limits::CEILING).unwrap()).unwrap(), out);
    }
}

#[test]
fn from_netlist_is_deterministic_on_the_same_value() {
    let nl = designs::hierarchy();
    assert_eq!(bytes(&nl), bytes(&nl));
    assert_eq!(bytes(&nl), bytes(&nl.clone()));
}

// ------------------------------------------------------------ step 2: ports

#[test]
fn inputs_and_outputs_keep_the_order_of_the_ports_list_skipping_the_other_direction() {
    let nl = one_module(
        "p",
        vec![output("y", 1), input("b", 1), input("a", 2), output("z", 2)],
        vec![],
        vec![
            inst("g0", "NOT", &[("A", "b", 0), ("Y", "y", 0)]),
            inst("g1", "AND2", &[("A", "a", 0), ("B", "a", 1), ("Y", "z", 0)]),
            inst("g2", "OR2", &[("A", "a", 0), ("B", "a", 1), ("Y", "z", 1)]),
        ],
    );
    let flat = from_netlist(&nl).unwrap();
    let names = |v: Vec<&str>| v.into_iter().map(str::to_string).collect::<Vec<_>>();
    assert_eq!(
        flat.inputs
            .iter()
            .map(|p| p.name.clone())
            .collect::<Vec<_>>(),
        names(vec!["b", "a"])
    );
    assert_eq!(
        flat.outputs
            .iter()
            .map(|p| p.name.clone())
            .collect::<Vec<_>>(),
        names(vec!["y", "z"])
    );
    assert_eq!(flat.inputs[1].width, 2);
    // ids: 0 1 | b=2 a0=3 a1=4 | cells g0=5 g1=6 g2=7
    assert_eq!(flat.outputs[0].bits, vec![5]);
    assert_eq!(flat.outputs[1].bits, vec![6, 7]);
}

// ----------------------------------------------------------- step 3: constants

#[test]
fn constants_are_removed_and_reads_use_ids_0_and_1() {
    let nl = one_module(
        "k",
        vec![input("a", 1), output("y", 2)],
        vec![net("one", 1), net("zero", 1)],
        vec![
            inst("k1", "CONST_1", &[("Y", "one", 0)]),
            inst("k0", "CONST_0", &[("Y", "zero", 0)]),
            inst(
                "g0",
                "AND2",
                &[("A", "a", 0), ("B", "one", 0), ("Y", "y", 0)],
            ),
            inst(
                "g1",
                "OR2",
                &[("A", "a", 0), ("B", "zero", 0), ("Y", "y", 1)],
            ),
        ],
    );
    let flat = from_netlist(&nl).unwrap();
    assert_eq!(flat.cells.len(), 2, "no constant cells");
    // sorted: g0 (id 3), g1 (id 4); g0 reads a (2) and constant 1; g1 reads a and 0
    assert_eq!(flat.cells[0].kind, CellKind::And2);
    assert_eq!(flat.cells[0].ins, vec![2, 1]);
    assert_eq!(flat.cells[1].kind, CellKind::Or2);
    assert_eq!(flat.cells[1].ins, vec![2, 0]);
}

#[test]
fn an_unconnected_constant_is_dropped_and_an_output_may_read_a_constant() {
    let nl = one_module(
        "k",
        vec![output("y", 1)],
        vec![],
        vec![
            inst("k1", "CONST_1", &[("Y", "y", 0)]),
            inst("spare", "CONST_0", &[]),
        ],
    );
    let flat = from_netlist(&nl).unwrap();
    assert_eq!(flat.cells.len(), 0);
    assert_eq!(flat.outputs[0].bits, vec![1]);
}

// ------------------------------------------------------------- step 4: flops

#[test]
fn flops_are_sorted_bytewise_by_flattened_name_and_get_one_symbol_each() {
    // Names "b" < "ba" < "c" < "z" in the *byte* order ("B" < "a" too).
    let mut insts = vec![];
    for (name, d) in [("z", "d0"), ("B", "d1"), ("ba", "d2"), ("c", "d3")] {
        insts.push(inst(
            name,
            "DFF",
            &[
                ("D", d, 0),
                ("CLK", "clk", 0),
                ("Q", &format!("q_{name}"), 0),
            ],
        ));
    }
    let nets: Vec<_> = ["d0", "d1", "d2", "d3", "q_z", "q_B", "q_ba", "q_c"]
        .iter()
        .map(|n| net(n, 1))
        .collect();
    let mut all = insts;
    all.push(inst("n0", "NOT", &[("A", "q_z", 0), ("Y", "d0", 0)]));
    all.push(inst("n1", "NOT", &[("A", "q_B", 0), ("Y", "d1", 0)]));
    all.push(inst("n2", "NOT", &[("A", "q_ba", 0), ("Y", "d2", 0)]));
    all.push(inst("n3", "NOT", &[("A", "q_c", 0), ("Y", "d3", 0)]));
    let nl = one_module("f", vec![input("clk", 1), output("o", 1)], nets, {
        all.push(inst("ob", "BUF", &[("A", "q_z", 0), ("Y", "o", 0)]));
        all
    });
    let flat = from_netlist(&nl).unwrap();
    let syms: Vec<(&str, u32, u32)> = flat
        .symbols
        .iter()
        .map(|s| (s.name.as_str(), s.bit, s.id))
        .collect();
    // flop order: B, ba, c, z  (bytewise), ids 3..=6
    assert_eq!(
        syms,
        vec![("q_B", 0, 3), ("q_ba", 0, 4), ("q_c", 0, 5), ("q_z", 0, 6)]
    );
    assert_eq!(flat.flops.len(), 4);
}

#[test]
fn every_flop_kind_keeps_its_pins() {
    let nl = one_module(
        "k",
        vec![
            input("clk", 1),
            input("r", 1),
            input("s", 1),
            input("d", 1),
            output("o", 4),
        ],
        vec![],
        vec![
            inst(
                "f0",
                "DFF",
                &[("D", "d", 0), ("CLK", "clk", 0), ("Q", "o", 0)],
            ),
            inst(
                "f1",
                "DFF_R",
                &[
                    ("D", "d", 0),
                    ("CLK", "clk", 0),
                    ("R", "r", 0),
                    ("Q", "o", 1),
                ],
            ),
            inst(
                "f2",
                "DFF_S",
                &[
                    ("D", "d", 0),
                    ("CLK", "clk", 0),
                    ("S", "s", 0),
                    ("Q", "o", 2),
                ],
            ),
            inst(
                "f3",
                "DFF_RS",
                &[
                    ("D", "d", 0),
                    ("CLK", "clk", 0),
                    ("R", "r", 0),
                    ("S", "s", 0),
                    ("Q", "o", 3),
                ],
            ),
        ],
    );
    let flat = from_netlist(&nl).unwrap();
    let kinds: Vec<_> = flat.flops.iter().map(|f| f.kind).collect();
    assert_eq!(
        kinds,
        vec![
            FlopKind::Dff,
            FlopKind::DffR,
            FlopKind::DffS,
            FlopKind::DffRs
        ]
    );
    // ids: clk 2, r 3, s 4, d 5
    assert_eq!(flat.flops[3].d, 5);
    assert_eq!(flat.flops[3].clk, 2);
    assert_eq!(flat.flops[3].r, Some(3));
    assert_eq!(flat.flops[3].s, Some(4));
    assert_eq!(flat.flops[0].r, None);
    assert_eq!(flat.flops[2].s, Some(4));
}

// -------------------------------------------------------------- step 5: cells

#[test]
fn among_ready_cells_the_smallest_name_goes_next() {
    // b reads an input, a reads b, c reads an input. Ready {b, c}: b first;
    // then ready {a, c}: a first; then c. So the order is b, a, c even
    // though a < b < c bytewise and a cannot go first.
    let nl = one_module(
        "o",
        vec![input("x", 1), output("y", 3)],
        vec![net("nb", 1)],
        vec![
            inst("c", "AND2", &[("A", "x", 0), ("B", "x", 0), ("Y", "y", 2)]),
            inst("a", "BUF", &[("A", "nb", 0), ("Y", "y", 1)]),
            inst("b", "NOT", &[("A", "x", 0), ("Y", "nb", 0)]),
            // keep `nb` also visible on y[0] through a BUF named last
            inst("z", "BUF", &[("A", "nb", 0), ("Y", "y", 0)]),
        ],
    );
    let flat = from_netlist(&nl).unwrap();
    let kinds: Vec<_> = flat.cells.iter().map(|c| c.kind).collect();
    // ready {b, c}: b. ready {a, c, z}: a. ready {c, z}: c. then z.
    assert_eq!(
        kinds,
        vec![CellKind::Not, CellKind::Buf, CellKind::And2, CellKind::Buf]
    );
    assert_eq!(flat.cells[1].ins, vec![3]); // a reads b's output (id 3)
    assert_eq!(flat.cells[3].ins, vec![3]); // z reads b's output too
}

#[test]
fn buf_chains_and_unused_cells_are_kept() {
    let nl = designs::constants_and_bufs();
    let src = nl.flatten().unwrap();
    let m = &src.modules["consts"];
    let bufs = m.instances.iter().filter(|i| i.cell_type == "BUF").count();
    let consts = m
        .instances
        .iter()
        .filter(|i| i.cell_type.starts_with("CONST"))
        .count();
    let flat = from_netlist(&nl).unwrap();
    assert_eq!(
        flat.cells.len() + flat.flops.len(),
        m.instances.len() - consts,
        "only the constants disappear"
    );
    assert_eq!(
        flat.cells
            .iter()
            .filter(|c| c.kind == CellKind::Buf)
            .count(),
        bufs
    );

    // A cell nothing reads, with its output unconnected, is still numbered.
    let nl = one_module(
        "u",
        vec![input("a", 1), output("y", 1)],
        vec![],
        vec![
            inst("keep", "BUF", &[("A", "a", 0), ("Y", "y", 0)]),
            inst("dead", "NOT", &[("A", "a", 0)]),
        ],
    );
    let flat = from_netlist(&nl).unwrap();
    assert_eq!(flat.cells.len(), 2);
}

// ------------------------------------------------------------- step 6: symbols

#[test]
fn symbols_name_the_flattened_q_net_and_the_bit() {
    let flat = from_netlist(&designs::hierarchy()).unwrap();
    // Every flop has exactly one symbol, in increasing flop-id order, and
    // cells have none.
    assert_eq!(flat.symbols.len(), flat.flops.len());
    let q0 = flat.first_flop_id() as u32;
    for (k, s) in flat.symbols.iter().enumerate() {
        assert_eq!(s.id, q0 + k as u32);
    }
    // Hierarchy is joined with `_` (flatten's naming).
    assert!(flat.symbols.iter().any(|s| s.name.starts_with("u_r0_")));
    // A Q net that is a top output port is named by the port (and its bit).
    assert!(flat.symbols.iter().any(|s| s.name == "c1" && s.bit == 2));
}

// ------------------------------------------------------------- the limits arg

#[test]
fn from_netlist_with_only_ever_refuses_never_changes_the_result() {
    let nl = designs::counter();
    let a = from_netlist(&nl).unwrap();
    assert_eq!(from_netlist_with(&nl, &Limits::default()).unwrap(), a);
    let tight = Limits {
        max_cells: 1,
        ..Limits::default()
    };
    assert!(matches!(
        from_netlist_with(&nl, &tight),
        Err(ConvertError::LimitExceeded { what: "cells", .. })
    ));
    let above = Limits {
        max_flops: u64::MAX,
        ..Limits::default()
    };
    assert!(matches!(
        from_netlist_with(&nl, &above),
        Err(ConvertError::Hnlf(_))
    ));
}

// ----------------------------------------------------------------- to_netlist

#[test]
fn to_netlist_names_every_generated_net_hnlf_id() {
    let flat = ok(COUNTER);
    let nl = to_netlist(&flat).unwrap();
    assert_eq!(nl.top, "counter2");
    assert_eq!(nl.modules.len(), 1);
    let m = &nl.modules["counter2"];
    // ports: inputs then outputs, names and widths kept
    let ports: Vec<(&str, Direction, u32)> = m
        .ports
        .iter()
        .map(|p| (p.name.as_str(), p.direction, p.width))
        .collect();
    assert_eq!(
        ports,
        vec![
            ("clk", Direction::Input, 1),
            ("rst", Direction::Input, 1),
            ("en", Direction::Input, 1),
            ("q", Direction::Output, 2),
        ]
    );
    // generated nets: 2 flops + 3 cells, named hnlf_<id>
    let mut names: Vec<&str> = m.nets.iter().map(|n| n.name.as_str()).collect();
    names.sort();
    assert_eq!(
        names,
        vec!["hnlf_5", "hnlf_6", "hnlf_7", "hnlf_8", "hnlf_9"]
    );
    // 2 flops + 3 cells + 2 output BUFs
    assert_eq!(m.instances.len(), 7);
    assert!(nl.validate().ok(), "{:?}", nl.validate().errors);
    // The flop reads its D from the generated net and its clock from the port.
    let ff = m
        .instances
        .iter()
        .find(|i| i.name == "hnlf_u0000005")
        .unwrap();
    assert_eq!(ff.cell_type, "DFF_R");
    assert_eq!(ff.connections["D"].net, "hnlf_7");
    assert_eq!(ff.connections["CLK"].net, "clk");
    assert_eq!(ff.connections["R"].net, "rst");
    assert_eq!(ff.connections["Q"].net, "hnlf_5");
}

#[test]
fn to_netlist_creates_a_constant_cell_only_when_something_reads_it() {
    let flat = read(
        b"hnlf 1 k 1 1 1 2 0 1 0\ni a 1\no y 2 1 3\nc AND2 2 0\nend\n",
        &Limits::default(),
    )
    .unwrap();
    let nl = to_netlist(&flat).unwrap();
    let m = &nl.modules["k"];
    let types: Vec<&str> = m.instances.iter().map(|i| i.cell_type.as_str()).collect();
    assert!(types.contains(&"CONST_0"));
    assert!(types.contains(&"CONST_1"));
    assert!(nl.validate().ok(), "{:?}", nl.validate().errors);

    let flat = read(
        b"hnlf 1 k 1 1 1 1 0 0 0\ni a 1\no y 1 2\nend\n",
        &Limits::default(),
    )
    .unwrap();
    let nl = to_netlist(&flat).unwrap();
    let m = &nl.modules["k"];
    assert!(m.instances.iter().all(|i| i.cell_type == "BUF"));
    assert!(m.nets.is_empty());
}

#[test]
fn from_netlist_of_to_netlist_keeps_the_flop_order_because_ids_are_padded() {
    // Eleven flops: unpadded names would sort hnlf_u10 before hnlf_u2.
    let mut s = String::from("hnlf 1 many 2 2 1 1 11 0 0\ni clk 1\ni d 1\no q 1 13\n");
    // 11 flops with DFF pins D=3, CLK=2
    for _ in 0..11 {
        s.push_str("f DFF 3 2\n");
    }
    s.push_str("end\n");
    let flat = read(s.as_bytes(), &Limits::default()).unwrap();
    let back = from_netlist(&to_netlist(&flat).unwrap()).unwrap();
    assert_eq!(back.flops, flat.flops);
    // The output reads flop #11 (id 13); after the round trip the output is
    // driven by the output BUF, which reads that flop's net.
    assert_eq!(back.cells.len(), 1);
    assert_eq!(back.cells[0].ins, vec![13]);
}

#[test]
fn a_net_that_shadows_a_port_resolves_to_the_port_as_the_validator_does() {
    // `a` is declared as an input port and again as a 2-bit net. Every
    // connection named `a` means the port (first declaration wins), so the
    // extra net is dead weight and the result equals the design without it.
    let plain = one_module(
        "s",
        vec![input("a", 1), output("y", 1)],
        vec![],
        vec![inst("g", "NOT", &[("A", "a", 0), ("Y", "y", 0)])],
    );
    let shadowed = one_module(
        "s",
        vec![input("a", 1), output("y", 1)],
        vec![net("a", 2)],
        vec![inst("g", "NOT", &[("A", "a", 0), ("Y", "y", 0)])],
    );
    assert_eq!(bytes(&plain), bytes(&shadowed));
}
