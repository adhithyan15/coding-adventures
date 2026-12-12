//! Hostile values: one test per refusal of VER18 section 3.1, each on a
//! `FlatNetlist` built by hand that the HNLF reader (and `validate`) would
//! refuse, plus the resource limits. The importer must not trust the reader:
//! none of these values has been near it.
//!
//! The base design is the 2-bit counter of HNLF section 2.2:
//!
//! ```text
//!   ids:   0 const0   1 const1   2 clk   3 rst   4 en
//!          5 q0 (flop 0)   6 q1 (flop 1)
//!          7 XOR2(5,4)   8 AND2(5,4)   9 XOR2(6,8)        T = 10
//!   flop 0: DFF_R D=7 CLK=2 R=3        flop 1: DFF_R D=9 CLK=2 R=3
//!   output q = [5, 6]    symbols (5, q, 0) (6, q, 1)
//! ```

mod common;
use common::*;
use hnl_aig::{
    import, import_with, state_index, ClockSite, ControlPin, ImportError, ImportLimits, ShapeError,
    StateSymbols,
};
use hnl_flat::{
    read, Cell, CellKind, ErrorKind, FlatNetlist, Flop, FlopKind, InputPort, Limits, OutputPort,
    Symbol,
};

const COUNTER: &[u8] = b"hnlf 1 counter2 3 3 1 2 2 3 2\n\
i clk 1\n\
i rst 1\n\
i en 1\n\
o q 2 5 6\n\
f DFF_R 7 2 3\n\
f DFF_R 9 2 3\n\
c XOR2 5 4\n\
c AND2 5 4\n\
c XOR2 6 8\n\
n 5 q 0\n\
n 6 q 1\n\
end\n";

fn base() -> FlatNetlist {
    read(COUNTER, &Limits::default()).unwrap()
}

/// Import and require a refusal; the same value must also be refused by the
/// HNLF validator when `also_invalid` (it is a value the reader would refuse).
fn refused(net: &FlatNetlist, also_invalid: bool) -> ImportError {
    if also_invalid {
        assert!(
            net.validate().is_err(),
            "the reader's validator must refuse it too"
        );
    }
    let e = import(net).expect_err("must be refused");
    // Every message is one short line of printable ASCII.
    let m = e.to_string();
    assert!(m.is_ascii() && !m.contains('\n') && m.len() <= 160, "{m:?}");
    assert!(m.chars().all(|c| (' '..='~').contains(&c)), "{m:?}");
    e
}

fn invalid(net: &FlatNetlist) -> ImportError {
    refused(net, true)
}

#[test]
fn the_base_design_imports() {
    let cut = import(&base()).unwrap();
    assert_eq!((cut.i.len(), cut.s.len()), (2, 2));
}

// ---------------------------------------------------------------- cells --

#[test]
fn a_cell_reading_its_own_id_is_a_cycle() {
    let mut n = base();
    n.cells[0].ins[0] = 7; // cell 0 *is* id 7
    assert_eq!(invalid(&n), ImportError::ForwardRead { cell: 0, id: 7 });
}

#[test]
fn a_cell_reading_a_later_cell_is_refused() {
    let mut n = base();
    n.cells[0].ins[1] = 8; // the AND that comes after it
    assert_eq!(invalid(&n), ImportError::ForwardRead { cell: 0, id: 8 });
}

#[test]
fn a_two_cell_loop_is_refused() {
    // c0 reads c1 and c1 reads c0: whichever is first reads forward.
    let mut n = base();
    n.cells[0].ins = vec![8, 4];
    n.cells[1].ins = vec![7, 4];
    assert_eq!(invalid(&n), ImportError::ForwardRead { cell: 0, id: 8 });
}

#[test]
fn a_cell_reading_past_the_last_id_is_refused() {
    for id in [10, 11, 1 << 22, u32::MAX] {
        let mut n = base();
        n.cells[2].ins[0] = id;
        assert_eq!(invalid(&n), ImportError::ForwardRead { cell: 2, id });
    }
}

#[test]
fn a_cell_with_the_wrong_pin_count_is_refused() {
    let mut n = base();
    n.cells[0].ins.push(3); // XOR2 with three pins
    assert_eq!(invalid(&n), ImportError::CellArity { cell: 0 });
    let mut n = base();
    n.cells[1].ins.pop(); // AND2 with one pin
    assert_eq!(invalid(&n), ImportError::CellArity { cell: 1 });
    let mut n = base();
    n.cells[2].ins.clear();
    assert_eq!(invalid(&n), ImportError::CellArity { cell: 2 });
    let mut n = base();
    n.cells[0].kind = CellKind::Mux2; // kind changed, pins not
    assert_eq!(invalid(&n), ImportError::CellArity { cell: 0 });
}

// ---------------------------------------------------------------- clock --

#[test]
fn the_clock_must_be_an_input_id() {
    for (clk, name) in [
        (0u32, "const0"),
        (1, "const1"),
        (5, "a flop"),
        (9, "a cell"),
        (99, "past T"),
        (u32::MAX, "max"),
    ] {
        let mut n = base();
        for f in &mut n.flops {
            f.clk = clk;
        }
        assert_eq!(
            invalid(&n),
            ImportError::ClockNotAnInput { flop: 0, id: clk },
            "{name}"
        );
    }
}

#[test]
fn two_clocks_are_refused() {
    let mut n = base();
    n.flops[1].clk = 3; // rst used as a second clock
    assert_eq!(invalid(&n), ImportError::SecondClock { flop: 1, id: 3 });
}

#[test]
fn the_clock_must_not_feed_any_other_pin() {
    // a cell pin
    let mut n = base();
    n.cells[1].ins[1] = 2;
    assert_eq!(
        invalid(&n),
        ImportError::ClockUsedAsData {
            site: ClockSite::CellPin { cell: 1 }
        }
    );
    // a D pin
    let mut n = base();
    n.flops[0].d = 2;
    assert_eq!(
        invalid(&n),
        ImportError::ClockUsedAsData {
            site: ClockSite::FlopD { flop: 0 }
        }
    );
    // an R pin
    let mut n = base();
    n.flops[1].r = Some(2);
    assert_eq!(
        invalid(&n),
        ImportError::ClockUsedAsData {
            site: ClockSite::FlopR { flop: 1 }
        }
    );
    // an S pin
    let mut n = base();
    n.flops[1].kind = FlopKind::DffRs;
    n.flops[1].s = Some(2);
    assert_eq!(
        invalid(&n),
        ImportError::ClockUsedAsData {
            site: ClockSite::FlopS { flop: 1 }
        }
    );
    // an output
    let mut n = base();
    n.outputs[0].bits[1] = 2;
    assert_eq!(
        invalid(&n),
        ImportError::ClockUsedAsData {
            site: ClockSite::Output { port: "q".into() }
        }
    );
}

// ------------------------------------------------- reset / set cones ------

#[test]
fn r_and_s_must_not_depend_on_a_flop() {
    // R straight from a flop output
    let mut n = base();
    n.flops[0].r = Some(5);
    assert_eq!(
        invalid(&n),
        ImportError::ControlNotStateIndependent {
            flop: 0,
            pin: ControlPin::R,
            id: 5
        }
    );
    // R from a cell over a flop
    let mut n = base();
    n.flops[1].r = Some(8);
    assert_eq!(
        invalid(&n),
        ImportError::ControlNotStateIndependent {
            flop: 1,
            pin: ControlPin::R,
            id: 8
        }
    );
    // S through a deeper cone: NOT(XOR(q1, AND(q0, en))) = NOT(cell 9)
    let mut n = base();
    n.cells.push(Cell {
        kind: CellKind::Not,
        ins: vec![9],
    });
    n.flops[0].kind = FlopKind::DffS;
    n.flops[0].r = None;
    n.flops[0].s = Some(10);
    assert_eq!(
        invalid(&n),
        ImportError::ControlNotStateIndependent {
            flop: 0,
            pin: ControlPin::S,
            id: 10
        }
    );
    // a cone that is independent in one branch and dependent in the other
    let mut n = base();
    n.cells.push(Cell {
        kind: CellKind::And2,
        ins: vec![3, 8],
    }); // rst & (q0&en)
    n.flops[1].r = Some(10);
    assert_eq!(
        invalid(&n),
        ImportError::ControlNotStateIndependent {
            flop: 1,
            pin: ControlPin::R,
            id: 10
        }
    );
}

#[test]
fn state_independent_cones_are_accepted_at_any_depth() {
    // R = NOT(AND(rst, en)): a cone of two cells over inputs only, defined
    // *after* the cells that read the flops (the two-pass build).
    let mut n = base();
    n.cells.push(Cell {
        kind: CellKind::And2,
        ins: vec![3, 4],
    }); // id 10
    n.cells.push(Cell {
        kind: CellKind::Not,
        ins: vec![10],
    }); // id 11
    n.flops[1].r = Some(11);
    let cut = import(&n).unwrap();
    assert!(cut.flops[1].r.is_some());
    let mut rng = Rng::new(5);
    let probs = vec![4, 4];
    diff_machine(&n, &cut, &mut rng, 100, 64, &probs);
}

// ------------------------------------------------------- flops, ports ----

#[test]
fn flop_pins_must_match_the_kind() {
    let mut n = base();
    n.flops[0].r = None; // DFF_R without R
    assert_eq!(
        invalid(&n),
        ImportError::FlopPinsDisagreeWithKind { flop: 0 }
    );
    let mut n = base();
    n.flops[1].kind = FlopKind::Dff; // DFF with an R
    assert_eq!(
        invalid(&n),
        ImportError::FlopPinsDisagreeWithKind { flop: 1 }
    );
    let mut n = base();
    n.flops[1].kind = FlopKind::DffS; // DFF_S without S
    assert_eq!(
        invalid(&n),
        ImportError::FlopPinsDisagreeWithKind { flop: 1 }
    );
    let mut n = base();
    n.flops[0].s = Some(3); // DFF_R with an S
    assert_eq!(
        invalid(&n),
        ImportError::FlopPinsDisagreeWithKind { flop: 0 }
    );
}

#[test]
fn flop_pins_must_exist() {
    for id in [10u32, 1 << 22, u32::MAX] {
        let mut n = base();
        n.flops[0].d = id;
        assert_eq!(invalid(&n), ImportError::FlopPinOutOfRange { flop: 0, id });
        let mut n = base();
        n.flops[1].r = Some(id);
        assert_eq!(invalid(&n), ImportError::FlopPinOutOfRange { flop: 1, id });
        let mut n = base();
        n.flops[1].kind = FlopKind::DffRs;
        n.flops[1].s = Some(id);
        assert_eq!(invalid(&n), ImportError::FlopPinOutOfRange { flop: 1, id });
    }
}

#[test]
fn a_forward_d_pin_is_legal() {
    // D reading a *later* cell is how state feeds back; it must NOT be refused.
    let n = base();
    assert!(n.flops[0].d > n.first_flop_id() as u32);
    import(&n).unwrap();
}

#[test]
fn outputs_must_exist() {
    for id in [10u32, u32::MAX] {
        let mut n = base();
        n.outputs[0].bits.push(id);
        assert_eq!(
            invalid(&n),
            ImportError::OutputIdOutOfRange {
                port: "q".into(),
                id
            }
        );
    }
}

#[test]
fn zero_width_ports_are_refused() {
    let mut n = base();
    n.inputs[1].width = 0;
    assert_eq!(
        invalid(&n),
        ImportError::PortWidthZero { port: "rst".into() }
    );
    let mut n = base();
    n.outputs[0].bits.clear();
    assert_eq!(invalid(&n), ImportError::PortWidthZero { port: "q".into() });
}

#[test]
fn port_names_are_unique_across_inputs_and_outputs() {
    let mut n = base();
    n.inputs[1].name = "clk".into();
    assert_eq!(
        invalid(&n),
        ImportError::DuplicatePortName { name: "clk".into() }
    );
    let mut n = base();
    n.outputs[0].name = "en".into();
    assert_eq!(
        invalid(&n),
        ImportError::DuplicatePortName { name: "en".into() }
    );
}

/// `import` does not read symbols; symbols are resolved by `StateSymbols`,
/// which checks HNLF 1.7 itself and fails closed.
#[test]
fn import_ignores_symbols_and_does_not_copy_them() {
    let mut n = base();
    n.symbols = vec![
        Symbol {
            id: 9,
            name: "".into(),
            bit: u32::MAX,
        },
        Symbol {
            id: 5,
            name: "\n".into(),
            bit: 0,
        },
    ];
    import(&n).unwrap(); // garbage symbols are not the cut's business
}

fn sym(id: u32, name: &str, bit: u32) -> Symbol {
    Symbol {
        id,
        name: name.into(),
        bit,
    }
}

fn sym_err(n: &FlatNetlist) -> ImportError {
    StateSymbols::new(n, &ImportLimits::default()).unwrap_err()
}

#[test]
fn symbols_resolve_state_and_fail_closed() {
    let n = base();
    let t = StateSymbols::new(&n, &ImportLimits::default()).unwrap();
    assert_eq!(t.get("q", 0), Ok(0));
    assert_eq!(t.get("q", 1), Ok(1));
    assert_eq!(state_index(&n, "q", 1), Ok(1));
    assert_eq!(
        t.get("q", 2),
        Err(ImportError::SymbolNotFound {
            name: "q".into(),
            bit: 2
        })
    );
    assert_eq!(
        state_index(&n, "zz", 0),
        Err(ImportError::SymbolNotFound {
            name: "zz".into(),
            bit: 0
        })
    );
    // the one-shot form fails closed on a bad table too
    let mut bad = base();
    bad.symbols = vec![sym(5, "", 0)];
    assert_eq!(
        state_index(&bad, "q", 0),
        Err(ImportError::BadSymbolName { id: 5 })
    );
    // a symbol on a cell is a wire, not state
    let mut n = base();
    n.symbols.push(sym(8, "t", 0));
    let t = StateSymbols::new(&n, &ImportLimits::default()).unwrap();
    assert_eq!(t.get("t", 0), Err(ImportError::SymbolNotState { id: 8 }));
    assert_eq!(t.get("q", 1), Ok(1));
}

#[test]
fn a_repeated_name_and_bit_is_refused_across_flops_and_cells() {
    // two flops
    let mut n = base();
    n.symbols = vec![sym(5, "q", 0), sym(6, "q", 0)];
    assert_eq!(
        sym_err(&n),
        ImportError::DuplicateSymbol {
            name: "q".into(),
            bit: 0
        }
    );
    // a flop and a cell
    let mut n = base();
    n.symbols = vec![sym(5, "q", 0), sym(8, "q", 0)];
    assert_eq!(
        sym_err(&n),
        ImportError::DuplicateSymbol {
            name: "q".into(),
            bit: 0
        }
    );
    // not adjacent in id order: sorting finds it
    let mut n = base();
    n.symbols = vec![sym(5, "q", 0), sym(6, "r", 0), sym(7, "q", 0)];
    assert_eq!(
        sym_err(&n),
        ImportError::DuplicateSymbol {
            name: "q".into(),
            bit: 0
        }
    );
    // same name, different bit: fine
    let mut n = base();
    n.symbols = vec![sym(5, "q", 0), sym(6, "q", 1), sym(7, "q", 2)];
    StateSymbols::new(&n, &ImportLimits::default()).unwrap();
}

#[test]
fn symbols_out_of_order_or_twice_on_one_id_are_refused() {
    let mut n = base();
    n.symbols = vec![sym(6, "a", 0), sym(5, "b", 0)];
    assert_eq!(sym_err(&n), ImportError::SymbolOrder { id: 5 });
    let mut n = base();
    n.symbols = vec![sym(5, "a", 0), sym(5, "b", 0)]; // two on one flop
    assert_eq!(sym_err(&n), ImportError::SymbolOrder { id: 5 });
}

#[test]
fn symbol_ids_must_be_flops_or_cells() {
    for id in [0u32, 1, 4, 10, u32::MAX] {
        let mut n = base();
        n.symbols = vec![sym(id, "x", 0)];
        assert_eq!(sym_err(&n), ImportError::SymbolIdOutOfRange { id });
    }
}

#[test]
fn symbol_names_and_bits_are_checked() {
    for bad in ["", "1a", "a b", "a\n", "a-b", "\u{e9}"] {
        let mut n = base();
        n.symbols = vec![sym(5, bad, 0)];
        assert_eq!(sym_err(&n), ImportError::BadSymbolName { id: 5 }, "{bad:?}");
    }
    let mut n = base();
    n.symbols = vec![sym(5, &"x".repeat(257), 0)];
    assert_eq!(sym_err(&n), ImportError::SymbolNameTooLong { id: 5 });
    n.symbols = vec![sym(5, &"x".repeat(256), 0)];
    StateSymbols::new(&n, &ImportLimits::default()).unwrap();
    for bit in [4096u32, u32::MAX] {
        n.symbols = vec![sym(5, "x", bit)];
        assert_eq!(sym_err(&n), ImportError::SymbolBitOutOfRange { id: 5, bit });
    }
    n.symbols = vec![sym(5, "x", 4095), sym(6, "_a.$9", 0)];
    StateSymbols::new(&n, &ImportLimits::default()).unwrap();
}

#[test]
fn symbol_counts_and_input_ports_are_limited_before_use() {
    let n = base();
    let l = ImportLimits {
        max_symbols: 1,
        ..ImportLimits::default()
    };
    assert!(matches!(
        StateSymbols::new(&n, &l),
        Err(ImportError::TooLarge {
            what: "symbols",
            ..
        })
    ));
    let l = ImportLimits {
        max_ports: 2,
        ..ImportLimits::default()
    };
    assert!(matches!(
        StateSymbols::new(&n, &l),
        Err(ImportError::TooLarge {
            what: "input ports",
            ..
        })
    ));
    let l = ImportLimits {
        max_name_len: 0,
        ..ImportLimits::default()
    };
    assert_eq!(
        StateSymbols::new(&n, &l).unwrap_err(),
        ImportError::SymbolNameTooLong { id: 5 }
    );
    let l = ImportLimits {
        max_ports: u64::MAX,
        ..ImportLimits::default()
    };
    assert!(matches!(
        StateSymbols::new(&n, &l),
        Err(ImportError::LimitAboveCeiling { .. })
    ));
}

/// Port names are limited before they are copied or sorted.
#[test]
fn port_names_are_length_limited() {
    let long = "p".repeat(257);
    let mut n = base();
    n.inputs[0].name = long.clone();
    too_large(&n, &lim(), "port name length");
    let mut n = base();
    n.outputs[0].name = long;
    too_large(&n, &lim(), "port name length");
    let mut n = base();
    n.outputs[0].name = "p".repeat(256);
    import(&n).unwrap();
    too_large(
        &n,
        &ImportLimits {
            max_name_len: 255,
            ..lim()
        },
        "port name length",
    );
}

/// The lookups find every port by name and never confuse the namespaces.
#[test]
fn ports_are_found_by_name() {
    let cut = import(&base()).unwrap();
    for (k, p) in cut.input_ports.iter().enumerate() {
        assert_eq!(cut.input_port(&p.name), Some(&cut.input_ports[k]));
        assert!(cut.output_port(&p.name).is_none());
    }
    assert_eq!(cut.output_port("q"), Some(&cut.output_ports[0]));
    assert!(cut.input_port("q").is_none());
    assert!(cut.input_port("").is_none() && cut.output_port("zzzz").is_none());
}

// -------------------------------------------------------------- limits ---

#[test]
fn limits_above_the_ceiling_are_refused() {
    let c = ImportLimits::CEILING;
    let fields: [(&str, ImportLimits); 8] = [
        (
            "max_name_len",
            ImportLimits {
                max_name_len: c.max_name_len + 1,
                ..c
            },
        ),
        (
            "max_ports",
            ImportLimits {
                max_ports: c.max_ports + 1,
                ..c
            },
        ),
        (
            "max_port_width",
            ImportLimits {
                max_port_width: c.max_port_width + 1,
                ..c
            },
        ),
        (
            "max_bits",
            ImportLimits {
                max_bits: c.max_bits + 1,
                ..c
            },
        ),
        (
            "max_flops",
            ImportLimits {
                max_flops: c.max_flops + 1,
                ..c
            },
        ),
        (
            "max_cells",
            ImportLimits {
                max_cells: c.max_cells + 1,
                ..c
            },
        ),
        (
            "max_symbols",
            ImportLimits {
                max_symbols: c.max_symbols + 1,
                ..c
            },
        ),
        (
            "max_ands",
            ImportLimits {
                max_ands: c.max_ands + 1,
                ..c
            },
        ),
    ];
    for (field, l) in fields {
        assert_eq!(l.validate(), Err(ImportError::LimitAboveCeiling { field }));
        assert_eq!(
            import_with(&base(), &l).unwrap_err(),
            ImportError::LimitAboveCeiling { field }
        );
    }
    assert!(ImportLimits::new(1, 1, 1, 1, 1, 1, 1, 1).is_ok());
    assert!(ImportLimits::new(c.max_ports + 1, 1, 1, 1, 1, 1, 1, 1).is_err());
    assert_eq!(ImportLimits::default().validate(), Ok(()));
    assert_eq!(ImportLimits::CEILING.validate(), Ok(()));
}

#[test]
fn the_default_limits_are_the_reader_policy() {
    let (d, r) = (ImportLimits::default(), Limits::default());
    assert_eq!(
        (
            d.max_ports,
            d.max_port_width,
            d.max_bits,
            d.max_flops,
            d.max_cells,
            d.max_symbols
        ),
        (
            r.max_ports,
            r.max_port_width,
            r.max_bits,
            r.max_flops,
            r.max_cells,
            r.max_symbols
        )
    );
    let (c, rc) = (ImportLimits::CEILING, Limits::CEILING);
    assert_eq!(
        (
            c.max_ports,
            c.max_port_width,
            c.max_bits,
            c.max_flops,
            c.max_cells,
            c.max_symbols
        ),
        (
            rc.max_ports,
            rc.max_port_width,
            rc.max_bits,
            rc.max_flops,
            rc.max_cells,
            rc.max_symbols
        )
    );
}

fn lim() -> ImportLimits {
    ImportLimits::default()
}

fn too_large(n: &FlatNetlist, l: &ImportLimits, what: &str) {
    match import_with(n, l) {
        Err(ImportError::TooLarge { what: w, got, max }) => {
            assert_eq!(w, what);
            assert!(got > max, "{what}: {got} > {max}");
        }
        other => panic!("expected TooLarge({what}), got {other:?}"),
    }
}

#[test]
fn every_count_is_checked_against_its_limit() {
    let n = base(); // 3 input ports, 1 output port, 3 input bits, 2 flops, 3 cells, 2 symbols
    too_large(
        &n,
        &ImportLimits {
            max_ports: 2,
            ..lim()
        },
        "input ports",
    );
    let mut two_out = n.clone();
    for k in 0..3 {
        two_out.outputs.push(OutputPort {
            name: format!("r{k}"),
            bits: vec![5],
        });
    }
    too_large(
        &two_out,
        &ImportLimits {
            max_ports: 3,
            ..lim()
        },
        "output ports",
    );
    too_large(
        &n,
        &ImportLimits {
            max_port_width: 0,
            ..lim()
        },
        "input port width",
    );
    let mut wide_out = n.clone();
    wide_out.outputs[0].bits = vec![5; 9];
    too_large(
        &wide_out,
        &ImportLimits {
            max_port_width: 8,
            ..lim()
        },
        "output port width",
    );
    too_large(
        &n,
        &ImportLimits {
            max_bits: 2,
            ..lim()
        },
        "input bits",
    );
    let mut many_out = n.clone();
    many_out.outputs = (0..2)
        .map(|k| OutputPort {
            name: format!("o{k}"),
            bits: vec![5; 5],
        })
        .collect();
    too_large(
        &many_out,
        &ImportLimits {
            max_bits: 8,
            max_port_width: 8,
            ..lim()
        },
        "output bits",
    );
    too_large(
        &n,
        &ImportLimits {
            max_flops: 1,
            ..lim()
        },
        "flops",
    );
    too_large(
        &n,
        &ImportLimits {
            max_cells: 2,
            ..lim()
        },
        "cells",
    );
    too_large(
        &n,
        &ImportLimits {
            max_symbols: 1,
            ..lim()
        },
        "symbols",
    );
    too_large(
        &n,
        &ImportLimits {
            max_ands: 2,
            ..lim()
        },
        "AND nodes",
    );
    // exactly at the limit is fine
    import_with(
        &n,
        &ImportLimits {
            max_ports: 3,
            max_flops: 2,
            max_cells: 3,
            max_symbols: 2,
            ..lim()
        },
    )
    .unwrap();
}

/// Hostile widths and counts that would overflow 32-bit arithmetic are
/// refused before anything is allocated that scales with them.
#[test]
fn absurd_sizes_are_refused_without_allocating() {
    let mut n = base();
    n.inputs[0].width = u32::MAX;
    too_large(&n, &lim(), "input port width");
    let mut n = base();
    n.inputs = (0..1025)
        .map(|k| InputPort {
            name: format!("p{k}"),
            width: 1,
        })
        .collect();
    too_large(&n, &lim(), "input ports");
    // 1,024 ports of 4,096 bits: 4 Mi bits, above max_bits (65,536)
    let mut n = base();
    n.inputs = (0..1024)
        .map(|k| InputPort {
            name: format!("p{k}"),
            width: 4096,
        })
        .collect();
    too_large(&n, &lim(), "input bits");
}

#[test]
fn the_and_budget_stops_a_design_that_explodes() {
    // 3000 XOR3 cells, each over fresh combinations: 6 ANDs each.
    let ib = 40u32;
    let mut cells = Vec::new();
    for j in 0..3000u32 {
        let own = 2 + ib + j;
        let a = 2 + (j * 7) % ib;
        let b = 2 + (j * 11 + 3) % ib;
        let c = if j > 2 { own - 1 - (j % 3) } else { 2 };
        cells.push(Cell {
            kind: CellKind::Xor3,
            ins: vec![a, b, c],
        });
    }
    let n = FlatNetlist {
        top: "boom".into(),
        inputs: vec![InputPort {
            name: "x".into(),
            width: ib,
        }],
        outputs: vec![OutputPort {
            name: "y".into(),
            bits: vec![2 + ib + 2999],
        }],
        flops: vec![],
        cells,
        symbols: vec![],
    };
    n.validate().unwrap();
    too_large(
        &n,
        &ImportLimits {
            max_ands: 1000,
            ..lim()
        },
        "AND nodes",
    );
    // the overshoot is bounded by one cell (at most 6 ANDs for an XOR3)
    let ok = import_with(
        &n,
        &ImportLimits {
            max_ands: 1 << 20,
            ..lim()
        },
    )
    .unwrap();
    assert!(ok.aig.num_ands() > 1000);
    let used = ok.aig.num_ands() as u64;
    import_with(
        &n,
        &ImportLimits {
            max_ands: used,
            ..lim()
        },
    )
    .unwrap();
    too_large(
        &n,
        &ImportLimits {
            max_ands: used - 1,
            ..lim()
        },
        "AND nodes",
    );
}

#[test]
fn the_and_budget_also_covers_the_flop_logic() {
    // 50 DFF_RS flops over inputs: each costs a few ANDs for q_eff and for d.
    let ib = 4u32;
    let f = 50u32;
    let n = FlatNetlist {
        top: "ffs".into(),
        inputs: vec![InputPort {
            name: "x".into(),
            width: ib,
        }],
        outputs: vec![OutputPort {
            name: "y".into(),
            bits: vec![2 + ib],
        }],
        flops: (0..f)
            .map(|k| Flop {
                kind: FlopKind::DffRs,
                d: 2 + (k % 3) + 1,
                clk: 2,
                r: Some(3),
                s: Some(4 + (k % 2)),
            })
            .collect(),
        cells: vec![],
        symbols: vec![],
    };
    n.validate().unwrap();
    too_large(
        &n,
        &ImportLimits {
            max_ands: 5,
            ..lim()
        },
        "AND nodes",
    );
    too_large(
        &n,
        &ImportLimits {
            max_ands: 12,
            ..lim()
        },
        "AND nodes",
    );
    let total = import_with(&n, &lim()).unwrap().aig.num_ands() as u64;
    // Every smaller budget is refused, whichever phase (cells, q_eff, next
    // state) it runs out in; exactly the total is accepted.
    for budget in 0..total {
        too_large(
            &n,
            &ImportLimits {
                max_ands: budget,
                ..lim()
            },
            "AND nodes",
        );
    }
    import_with(
        &n,
        &ImportLimits {
            max_ands: total,
            ..lim()
        },
    )
    .unwrap();
}

// ------------------------------------------------------------- echoing ---

#[test]
fn hostile_names_are_escaped_and_cut_in_messages() {
    let mut n = base();
    n.inputs[1].name = "clk".into();
    n.outputs[0].name = "x".repeat(300);
    n.inputs[2].name = n.outputs[0].name.clone();
    let m = import(&n).unwrap_err().to_string();
    assert!(m.len() < 120, "{m}");
    let mut n = base();
    n.inputs[0].width = 0;
    n.inputs[0].name = "a\nb\u{0}\u{ff}\\".into();
    let m = import(&n).unwrap_err().to_string();
    assert!(m.is_ascii() && !m.contains('\n'), "{m:?}");
    assert!(m.contains("\\x0a") && m.contains("\\x00"), "{m:?}");
}

#[test]
fn every_error_has_a_distinct_one_line_ascii_message() {
    use std::collections::BTreeSet;
    let all = [
        ImportError::LimitAboveCeiling { field: "max_cells" },
        ImportError::TooLarge {
            what: "cells",
            got: 2,
            max: 1,
        },
        ImportError::PortWidthZero { port: "p".into() },
        ImportError::DuplicatePortName { name: "p".into() },
        ImportError::OutputIdOutOfRange {
            port: "p".into(),
            id: 9,
        },
        ImportError::FlopPinsDisagreeWithKind { flop: 1 },
        ImportError::FlopPinOutOfRange { flop: 1, id: 9 },
        ImportError::ClockNotAnInput { flop: 1, id: 9 },
        ImportError::SecondClock { flop: 1, id: 9 },
        ImportError::ClockUsedAsData {
            site: ClockSite::CellPin { cell: 1 },
        },
        ImportError::ClockUsedAsData {
            site: ClockSite::FlopD { flop: 1 },
        },
        ImportError::ClockUsedAsData {
            site: ClockSite::FlopR { flop: 1 },
        },
        ImportError::ClockUsedAsData {
            site: ClockSite::FlopS { flop: 1 },
        },
        ImportError::ClockUsedAsData {
            site: ClockSite::Output { port: "p".into() },
        },
        ImportError::CellArity { cell: 1 },
        ImportError::ForwardRead { cell: 1, id: 9 },
        ImportError::ControlNotStateIndependent {
            flop: 1,
            pin: ControlPin::R,
            id: 9,
        },
        ImportError::ControlNotStateIndependent {
            flop: 1,
            pin: ControlPin::S,
            id: 9,
        },
        ImportError::SymbolIdOutOfRange { id: 9 },
        ImportError::DuplicateSymbol {
            name: "q".into(),
            bit: 0,
        },
        ImportError::SymbolOrder { id: 9 },
        ImportError::SymbolNameTooLong { id: 9 },
        ImportError::BadSymbolName { id: 9 },
        ImportError::SymbolBitOutOfRange { id: 9, bit: 7 },
        ImportError::SymbolNotFound {
            name: "q".into(),
            bit: 0,
        },
        ImportError::SymbolNotState { id: 9 },
        ImportError::BadPortName { port: "p".into() },
        ImportError::BadTopName,
        ImportError::NetlistMismatch {
            symbols_flops: 1,
            cut_flops: 2,
        },
    ];
    let msgs: BTreeSet<String> = all.iter().map(|e| e.to_string()).collect();
    assert_eq!(msgs.len(), all.len(), "every refusal reads differently");
    for e in &all {
        let m = e.to_string();
        assert!(m.is_ascii() && !m.contains('\n') && !m.is_empty(), "{m:?}");
        let _: &dyn std::error::Error = e;
    }
    let s = [
        ShapeError::InputLength {
            expected: 1,
            got: 2,
        },
        ShapeError::StateLength {
            expected: 1,
            got: 2,
        },
    ];
    assert_ne!(s[0].to_string(), s[1].to_string());
    let _: &dyn std::error::Error = &s[0];
}

#[test]
fn step64_checks_its_shapes() {
    let cut = import(&base()).unwrap();
    assert_eq!(
        cut.step64(&[0], &[0, 0]).unwrap_err(),
        ShapeError::InputLength {
            expected: 2,
            got: 1
        }
    );
    assert_eq!(
        cut.step64(&[0, 0], &[0]).unwrap_err(),
        ShapeError::StateLength {
            expected: 2,
            got: 1
        }
    );
    assert!(cut.step64(&[0, 0], &[0, 0]).is_ok());
}

/// The reader is *not* needed and not called: the same refusals hold for the
/// value whether or not its bytes could ever have been read. And what the
/// reader refuses, the importer refuses with the matching kind.
#[test]
fn the_importer_refuses_what_the_reader_refuses() {
    let table: [(&[u8], ErrorKind); 3] = [
        (
            b"hnlf 1 t 1 3 0 0 0 1 0\ni a 3\nc BUF 5\nend\n",
            ErrorKind::ForwardRead,
        ),
        (
            b"hnlf 1 t 2 2 0 0 1 1 0\ni clk 1\ni d 1\nf DFF 3 2\nc NOT 2\nend\n",
            ErrorKind::ClockUsedAsData,
        ),
        (
            b"hnlf 1 t 2 2 0 0 1 0 0\ni clk 1\ni d 1\nf DFF_R 3 2 4\nend\n",
            ErrorKind::ResetNotStateIndependent,
        ),
    ];
    for (bytes, kind) in table {
        let e = read(bytes, &Limits::default()).unwrap_err();
        assert_eq!(e.kind, kind, "{}", String::from_utf8_lossy(bytes));
    }
}

// ---- review round 3 -------------------------------------------------------

/// The boundary between flops and cells: base has Q0 = 5, C0 = 7, F = 2.
#[test]
fn a_symbol_exactly_on_the_first_cell_is_not_state() {
    let n = base();
    assert_eq!(n.first_cell_id(), 7);
    let mut n = n;
    n.symbols = vec![sym(6, "last_flop", 0), sym(7, "first_cell", 0)];
    let t = StateSymbols::new(&n, &ImportLimits::default()).unwrap();
    assert_eq!(t.get("last_flop", 0), Ok(1)); // C0 - 1 is flop F - 1
    assert_eq!(
        t.get("first_cell", 0),
        Err(ImportError::SymbolNotState { id: 7 })
    );
    n.symbols = vec![sym(5, "first_flop", 0)];
    assert_eq!(state_index(&n, "first_flop", 0), Ok(0));
}

#[test]
fn the_design_name_and_port_names_follow_the_grammar() {
    for bad in ["", "1a", "a b", "a\nb", "a-b", "\u{e9}", "a\u{0}"] {
        let mut n = base();
        n.top = bad.into();
        assert_eq!(invalid(&n), ImportError::BadTopName, "top {bad:?}");
        let mut n = base();
        n.inputs[1].name = bad.into();
        assert!(
            matches!(invalid(&n), ImportError::BadPortName { .. }),
            "input {bad:?}"
        );
        let mut n = base();
        n.outputs[0].name = bad.into();
        assert!(
            matches!(invalid(&n), ImportError::BadPortName { .. }),
            "output {bad:?}"
        );
    }
    let mut n = base();
    n.top = "_a.$9".into();
    n.inputs[1].name = "R$.x_9".into();
    import(&n).unwrap();
    n.top = "t".repeat(257);
    too_large(&n, &lim(), "top name length");
    n.top = "t".repeat(256);
    import(&n).unwrap();
}

/// A symbol lookup is tied to its CPU model: the flop counts must agree.
#[test]
fn state_edges_tie_a_symbol_to_its_cut() {
    let n = base();
    let cut = import(&n).unwrap();
    let t = StateSymbols::new(&n, &ImportLimits::default()).unwrap();
    assert_eq!(cut.state_edges(&t, "q", 1).unwrap(), (cut.s[1], cut.d[1]));
    assert_eq!(cut.state_edges(&t, "q", 0).unwrap(), (cut.s[0], cut.d[0]));
    assert_eq!(
        cut.state_edges(&t, "nope", 0).unwrap_err(),
        ImportError::SymbolNotFound {
            name: "nope".into(),
            bit: 0
        }
    );
    let mut with_cell = n.clone();
    with_cell.symbols.push(sym(8, "w", 0));
    let t2 = StateSymbols::new(&with_cell, &ImportLimits::default()).unwrap();
    assert_eq!(
        cut.state_edges(&t2, "w", 0).unwrap_err(),
        ImportError::SymbolNotState { id: 8 }
    );
    let mut other = n.clone();
    other.flops.push(other.flops[0].clone());
    let t3 = StateSymbols::new(&other, &ImportLimits::default()).unwrap();
    assert_eq!(
        cut.state_edges(&t3, "q", 0).unwrap_err(),
        ImportError::NetlistMismatch {
            symbols_flops: 3,
            cut_flops: 2
        }
    );
}

/// The fingerprint is only a sort key: symbols sharing a long prefix are told
/// apart by their bytes, and equal symbols are found as duplicates.
#[test]
fn lookups_are_exact_for_symbols_sharing_long_prefixes() {
    let mut n = base();
    let prefix = "p".repeat(240);
    n.symbols = (0..5u32)
        .map(|k| sym(5 + k, &format!("{prefix}{:08}", k * 7), k % 3))
        .collect();
    let t = StateSymbols::new(&n, &ImportLimits::default()).unwrap();
    for (k, s) in n.symbols.iter().enumerate() {
        let r = t.get(&s.name, s.bit);
        if k < 2 {
            assert_eq!(r, Ok(k));
        } else {
            assert_eq!(r, Err(ImportError::SymbolNotState { id: s.id }));
        }
    }
    assert!(t.get(&format!("{prefix}00000001"), 0).is_err());
    n.symbols = vec![sym(5, &prefix, 0), sym(6, &prefix, 1), sym(7, &prefix, 0)];
    assert!(matches!(sym_err(&n), ImportError::DuplicateSymbol { .. }));
}
