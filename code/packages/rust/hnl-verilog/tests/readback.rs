//! # Read-back: write, parse, import, compare identities
//!
//! The text is parsed by the repository's own Verilog parser, and a separate
//! importer (`tests/common/mod.rs`, written from the spec and sharing no code
//! with the writer) rebuilds a `FlatNetlist` from the syntax tree. The check
//! is `identity(readback) == identity(original)`: ports, ids, kinds, pins and
//! symbols all survived. Two more properties come with it:
//!
//! * **one spelling**: writing the read-back value again gives the same bytes;
//! * **determinism**: writing the same value twice gives the same bytes.

mod common;

use common::{
    all_cells, all_flops, ident, ingot4_top, net_from, random_net, read_back, HOSTILE_NAMES,
};
use hnl_flat::{Cell, CellKind, FlatNetlist, Flop, FlopKind, InputPort, OutputPort, Symbol};
use hnl_verilog::write_verilog;

/// Write, read back, and check identity, re-emission and determinism.
fn round_trip(net: &FlatNetlist) -> FlatNetlist {
    let text = write_verilog(net).expect("writes");
    assert_eq!(
        text,
        write_verilog(net).unwrap(),
        "the writer is deterministic"
    );
    let back = match read_back(&text) {
        Ok(b) => b,
        Err(e) => panic!("read-back failed: {e}\n{text}"),
    };
    assert_eq!(ident(&back), ident(net), "identity differs\n{text}");
    assert_eq!(&back, net, "value differs");
    assert_eq!(write_verilog(&back).unwrap(), text, "one spelling");
    back
}

#[test]
fn every_cell_kind_reads_back() {
    round_trip(&all_cells());
}

#[test]
fn every_flop_kind_reads_back_including_tied_off_and_shared_pins() {
    round_trip(&all_flops());
}

#[test]
fn the_spec_counter_reads_back() {
    round_trip(&net_from(
        "hnlf 1 counter2 3 3 1 2 2 3 2\ni clk 1\ni rst 1\ni en 1\no q 2 5 6\n\
         f DFF_R 7 2 3\nf DFF_R 9 2 3\nc XOR2 5 4\nc AND2 5 4\nc XOR2 6 8\n\
         n 5 q 0\nn 6 q 1\nend\n",
    ));
}

#[test]
fn degenerate_shapes_read_back() {
    for text in [
        // nothing at all
        "hnlf 1 nothing 0 0 0 0 0 0 0\nend\n",
        // only an output, tied to constants
        "hnlf 1 c 0 0 1 2 0 0 0\no y 2 1 0\nend\n",
        // only an input
        "hnlf 1 s 1 1 0 0 0 0 0\ni a 1\nend\n",
        // an input wired straight to an output
        "hnlf 1 w 1 3 1 3 0 0 0\ni a 3\no y 3 4 3 2\nend\n",
        // a design with cells and no flops: no clock id exists
        "hnlf 1 g 2 2 1 1 0 1 0\ni a 1\ni b 1\no y 1 4\nc NAND2 2 3\nend\n",
        // flops with no cells: a 1-bit register chain
        "hnlf 1 sh 2 2 1 2 2 0 2\ni clk 1\ni d 1\no q 2 4 5\nf DFF 3 2\nf DFF 4 2\nn 4 r 0\nn 5 r 1\nend\n",
    ] {
        round_trip(&net_from(text));
    }
}

#[test]
fn multi_bit_ports_read_back_with_the_right_bit_order() {
    // A 3-bit input `a` and a 3-bit output that reverses it: o = {a0, a1, a2}.
    let net = net_from("hnlf 1 rev 1 3 1 3 0 0 0\ni a 3\no o 3 4 3 2\nend\n");
    let text = write_verilog(&net).unwrap();
    // o[0] = a[2], o[1] = a[1], o[2] = a[0]; MSB first: {a0, a1, a2}.
    assert!(
        text.contains("  assign \\o = {\\a@0 , \\a@1 , \\a@2 };\n"),
        "{text}"
    );
    assert_eq!(round_trip(&net), net);
}

#[test]
fn a_symbol_may_share_a_name_with_a_port() {
    // Spec 1.7: symbol names are a separate namespace from port names. The
    // output `q` and the flop symbol (q, 0) coexist as `\q ` and `\q#0 `.
    let net = net_from(
        "hnlf 1 t 2 2 1 1 1 1 1\ni clk 1\ni d 1\no q 1 4\nf DFF 3 2\nc NOT 4\nn 4 q 0\nend\n",
    );
    let text = write_verilog(&net).unwrap();
    assert!(text.contains("\\q "), "{text}");
    assert!(text.contains("\\q#0 "), "{text}");
    round_trip(&net);
}

#[test]
fn every_hostile_name_is_a_port_a_symbol_and_the_module() {
    // For each name N: a design whose module, one input, one output port and
    // the symbol of a flop are all called N (legal: ports are unique among
    // ports, symbols are a separate namespace, the module is a third).
    for n in HOSTILE_NAMES {
        let net = FlatNetlist {
            top: n.to_string(),
            inputs: vec![
                InputPort {
                    name: "clk".into(),
                    width: 1,
                },
                InputPort {
                    name: n.to_string(),
                    width: 2,
                },
            ],
            outputs: vec![OutputPort {
                name: format!("{n}_o"),
                bits: vec![5],
            }],
            flops: vec![Flop {
                kind: FlopKind::DffR,
                d: 3,
                clk: 2,
                r: Some(4),
                s: None,
            }],
            cells: vec![],
            symbols: vec![Symbol {
                id: 5,
                name: n.to_string(),
                bit: 0,
            }],
        };
        // `clk` could be hostile only when n == "clk"; the list has no such name.
        let text = write_verilog(&net).unwrap();
        assert!(text.contains(&format!("module \\{n} ")), "{n}");
        assert!(text.contains(&format!("\\{n}@1 ")), "{n}");
        assert!(text.contains(&format!("\\{n}#0 ")), "{n}");
        round_trip(&net);
    }
}

#[test]
fn a_name_that_looks_like_a_generated_wire_cannot_collide() {
    // Ports and symbols named like every shape of generated spelling the
    // writer could have used if it were naive: `n12`, `_12`, `hnlf_12`,
    // `hnlf_n12`, `s`, `h12`. Generated names contain `#` or `@`, which no
    // HNLF name can.
    let names = [
        "n12", "_12", "hnlf_12", "hnlf_n12", "s", "h12", "q12", "e12", "w12",
    ];
    let mut inputs = vec![InputPort {
        name: "clk".into(),
        width: 1,
    }];
    let mut cells = Vec::new();
    let mut symbols = Vec::new();
    let mut outputs = Vec::new();
    for (i, n) in names.iter().enumerate() {
        inputs.push(InputPort {
            name: n.to_string(),
            width: 2,
        });
        outputs.push(OutputPort {
            name: format!("{n}_out"),
            bits: vec![],
        });
        let _ = i;
    }
    outputs.clear();
    // One flop and one buffer cell per name, each carrying a symbol named
    // like the port.
    let ib = 1 + 2 * names.len() as u32;
    let q0 = 2 + ib;
    let c0 = q0 + names.len() as u32;
    let mut flops = Vec::new();
    for (i, n) in names.iter().enumerate() {
        flops.push(Flop {
            kind: FlopKind::Dff,
            d: c0 + i as u32,
            clk: 2,
            r: None,
            s: None,
        });
        cells.push(Cell {
            kind: CellKind::Buf,
            ins: vec![3 + 2 * i as u32],
        });
        symbols.push(Symbol {
            id: q0 + i as u32,
            name: n.to_string(),
            bit: 12,
        });
    }
    for (i, n) in names.iter().enumerate() {
        symbols.push(Symbol {
            id: c0 + i as u32,
            name: n.to_string(),
            bit: 0,
        });
    }
    outputs.push(OutputPort {
        name: "obs".into(),
        bits: (q0..q0 + names.len() as u32).collect(),
    });
    let net = FlatNetlist {
        top: "collide".into(),
        inputs,
        outputs,
        flops,
        cells,
        symbols,
    };
    net.validate().unwrap();
    let text = write_verilog(&net).unwrap();
    // The port `n12` and the symbol (n12, 12) and the input bit n12@0 are
    // three different identifiers.
    for n in names {
        for spelling in [
            format!("\\{n} "),
            format!("\\{n}@0 "),
            format!("\\{n}#12 "),
            format!("\\{n}#0 "),
        ] {
            assert!(text.contains(&spelling), "{spelling:?}");
        }
    }
    round_trip(&net);
}

#[test]
fn the_longest_names_read_back() {
    let long = |c: char| c.to_string().repeat(256);
    let net = FlatNetlist {
        top: long('t'),
        inputs: vec![
            InputPort {
                name: long('c'),
                width: 1,
            },
            InputPort {
                name: long('i'),
                width: 3,
            },
        ],
        outputs: vec![OutputPort {
            name: long('o'),
            bits: vec![5, 4],
        }],
        flops: vec![Flop {
            kind: FlopKind::Dff,
            d: 4,
            clk: 2,
            r: None,
            s: None,
        }],
        cells: vec![],
        symbols: vec![Symbol {
            id: 6,
            name: long('s'),
            bit: 4_095,
        }],
    };
    net.validate().unwrap();
    round_trip(&net);
}

#[test]
fn symbols_on_cells_read_back_and_unsymboled_ids_are_generated_wires() {
    let mut net = all_cells();
    // Name every third cell.
    net.symbols = (0..19)
        .filter(|j| j % 3 == 0)
        .map(|j| Symbol {
            id: 8 + j,
            name: "n.x$".into(),
            bit: j,
        })
        .collect();
    let text = write_verilog(&net).unwrap();
    assert!(text.contains("wire \\n.x$#0 ;"), "{text}");
    assert!(text.contains("wire \\#9 ;"), "{text}");
    round_trip(&net);
}

#[test]
fn a_wide_port_reads_back() {
    // 64-bit input and output: the unpack line is one long assignment.
    let w = 64u32;
    let net = FlatNetlist {
        top: "wide".into(),
        inputs: vec![InputPort {
            name: "bus".into(),
            width: w,
        }],
        outputs: vec![OutputPort {
            name: "inv".into(),
            bits: (2..2 + w).rev().collect(),
        }],
        flops: vec![],
        cells: vec![],
        symbols: vec![],
    };
    round_trip(&net);
}

#[test]
fn seeded_random_netlists_read_back() {
    for seed in 0..300u64 {
        let net = random_net(seed);
        let text = write_verilog(&net).unwrap();
        let back = match read_back(&text) {
            Ok(b) => b,
            Err(e) => panic!("seed {seed}: {e}\n{text}"),
        };
        assert_eq!(back, net, "seed {seed}\n{text}");
        assert_eq!(ident(&back), ident(&net), "seed {seed}");
        assert_eq!(write_verilog(&back).unwrap(), text, "seed {seed}");
    }
}

#[test]
fn both_ingot4_tops_read_back() {
    for w in [8usize, 12] {
        let net = ingot4_top(w);
        let text = write_verilog(&net).unwrap();
        let back = read_back(&text).unwrap_or_else(|e| panic!("W={w}: {e}"));
        assert_eq!(ident(&back), ident(&net), "W={w}");
        assert_eq!(back, net, "W={w}");
        assert_eq!(write_verilog(&back).unwrap(), text, "W={w}");
    }
}

// ---------------------------------------------------------------- fail-closed

/// A small writer output with every shape the importer must police: a
/// vector input (unpack line), a `DFF_RS` (strobe), a cell and an output.
fn base_text() -> String {
    // Inputs: clk 2, v 3..=4 (v@0, v@1), s 5; flop (DFF_RS d=3 clk=2 r=4
    // s=5) id 6; cell NOT of the flop, id 7.
    let net = net_from(
        "hnlf 1 h 3 4 1 1 1 1 0\ni clk 1\ni v 2\ni s 1\no y 1 7\nf DFF_RS 3 2 4 5\nc NOT 6\nend\n",
    );
    write_verilog(&net).unwrap()
}

/// Apply one textual edit and require that it changed something (so a typo
/// in the test cannot turn a hostile case into a pass).
fn edited(from: &str, to: &str) -> String {
    let t = base_text();
    assert!(t.contains(from), "the edit target {from:?} is not in\n{t}");
    t.replacen(from, to, 1)
}

fn must_refuse(text: &str, needle: &str) {
    match read_back(text) {
        Ok(_) => panic!("the importer accepted:\n{text}"),
        Err(e) => assert!(e.contains(needle), "{e:?} lacks {needle:?}\n{text}"),
    }
}

#[test]
fn the_importer_accepts_the_unedited_base() {
    read_back(&base_text()).unwrap();
}

#[test]
fn the_importer_refuses_an_assign_to_an_unknown_name() {
    // An extra line driving a name nobody declared.
    let t = edited("  // outputs\n", "  assign \\ghost = 1'b0;\n  // outputs\n");
    must_refuse(&t, "unknown name");
}

#[test]
fn the_importer_refuses_an_assign_to_an_input_bit() {
    // A scalar input and a vector bit on the left-hand side.
    must_refuse(
        &edited("  // outputs\n", "  assign \\s = 1'b0;\n  // outputs\n"),
        "input bit",
    );
    must_refuse(
        &edited("  // outputs\n", "  assign \\v@0 = 1'b0;\n  // outputs\n"),
        "input bit",
    );
}

#[test]
fn the_importer_refuses_an_assign_to_a_reg() {
    must_refuse(
        &edited("  // outputs\n", "  assign \\#6 = 1'b0;\n  // outputs\n"),
        "reg",
    );
}

#[test]
fn the_importer_refuses_an_unrecognised_left_concatenation() {
    // The unpack of a vector port is the only concatenation on a left-hand
    // side; one driven by a literal (or by an unknown port) is refused.
    must_refuse(
        &edited(
            "  // outputs\n",
            "  assign {\\v@1 , \\v@0 } = 1'b0;\n  // outputs\n",
        ),
        "concatenation",
    );
    must_refuse(
        &edited(
            "  // outputs\n",
            "  assign {\\v@1 , \\v@0 } = \\nosuch ;\n  // outputs\n",
        ),
        "unknown port",
    );
}

#[test]
fn the_importer_requires_the_strobe_number_to_be_the_flops_q_id() {
    // The strobe wire and its uses are renamed together to `#7s`, which is
    // the Q id of nothing: the importer must notice the flop is `#6`.
    let t = base_text().replace("#6s", "#7s");
    assert!(t.contains("#7s") && !t.contains("#6s"));
    must_refuse(&t, "strobe");
}

#[test]
fn the_importer_refuses_a_strobe_defined_twice() {
    let t = base_text();
    let line = t
        .lines()
        .find(|l| l.starts_with("  assign \\#6s "))
        .expect("the strobe definition")
        .to_string();
    let twice = t.replacen(&line, &format!("{line}\n{line}"), 1);
    must_refuse(&twice, "twice");
}

#[test]
fn the_importer_refuses_an_output_assigned_twice() {
    let t = base_text();
    let line = t
        .lines()
        .find(|l| l.starts_with("  assign \\y "))
        .expect("the output assign")
        .to_string();
    must_refuse(&t.replacen(&line, &format!("{line}\n{line}"), 1), "twice");
}

#[test]
fn the_importer_refuses_a_second_unpack_of_the_same_port() {
    let t = base_text();
    let line = t
        .lines()
        .find(|l| l.starts_with("  assign {"))
        .expect("the unpack line")
        .to_string();
    must_refuse(
        &t.replacen(&line, &format!("{line}\n{line}"), 1),
        "already named",
    );
}
