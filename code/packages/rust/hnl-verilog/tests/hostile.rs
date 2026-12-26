//! # Hostile input: every refusal, the limits, and names that fight back
//!
//! The writer takes a `FlatNetlist` that may be hand-built, so every way it
//! can say no is exercised here, and each refusal is checked to produce **no
//! output at all** (the result is an `Err`, never a partial string).

mod common;

use common::{all_cells, all_flops, ident, net_from, read_back};
use hnl_flat::{
    Cell, CellKind, ErrorKind, FlatNetlist, Flop, FlopKind, InputPort, Limits, OutputPort, Symbol,
};
use hnl_verilog::{
    write_verilog, write_verilog_with, VerilogError, WriteOptions, MAX_BYTES_CEILING,
    MAX_BYTES_DEFAULT,
};

fn opts() -> WriteOptions {
    WriteOptions::default()
}

fn one_input(name: &str) -> FlatNetlist {
    FlatNetlist {
        top: "t".into(),
        inputs: vec![InputPort {
            name: name.into(),
            width: 1,
        }],
        outputs: vec![],
        flops: vec![],
        cells: vec![],
        symbols: vec![],
    }
}

// ------------------------------------------------------------- the options

#[test]
fn the_defaults_are_the_documented_ones() {
    let o = WriteOptions::default();
    assert_eq!(o.limits, Limits::default());
    assert_eq!(o.max_bytes, MAX_BYTES_DEFAULT);
    assert_eq!(MAX_BYTES_DEFAULT, 64 << 20);
    assert_eq!(MAX_BYTES_CEILING, 1 << 30);
    assert_eq!(o.module_name, None);
}

#[test]
fn limits_above_the_hard_ceiling_are_refused() {
    let mut o = opts();
    o.limits.max_cells = Limits::CEILING.max_cells + 1;
    match write_verilog_with(&all_cells(), &o) {
        Err(VerilogError::BadLimits(e)) => assert_eq!(e.kind, ErrorKind::LimitAboveCeiling),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_budget_above_the_ceiling_is_refused() {
    let mut o = opts();
    o.max_bytes = MAX_BYTES_CEILING + 1;
    assert_eq!(
        write_verilog_with(&all_cells(), &o),
        Err(VerilogError::MaxBytesAboveCeiling {
            max_bytes: MAX_BYTES_CEILING + 1
        })
    );
    o.max_bytes = MAX_BYTES_CEILING;
    assert!(write_verilog_with(&all_cells(), &o).is_ok());
}

#[test]
fn module_name_overrides_must_follow_the_name_grammar() {
    let net = all_cells();
    let long = "m".repeat(257);
    for bad in [
        "",
        "1a",
        "a b",
        "a\nb",
        "a\\b",
        "a;b",
        "é",
        "a#1",
        "a@1",
        "-",
        long.as_str(),
    ] {
        let mut o = opts();
        o.module_name = Some(bad.to_string());
        match write_verilog_with(&net, &o) {
            Err(VerilogError::BadModuleName { token }) => {
                assert!(token.len() <= 4 * 32, "echo is capped");
                assert!(token.is_ascii() && !token.contains('\n'));
            }
            other => panic!("{bad:?}: {other:?}"),
        }
    }
    for good in [
        "tt_um_adhithyan15_ingot4",
        "a.b$c",
        "_",
        "wire",
        &"m".repeat(256),
    ] {
        let mut o = opts();
        o.module_name = Some(good.to_string());
        let text = write_verilog_with(&net, &o).unwrap();
        assert!(text.contains(&format!("module \\{good} (\n")), "{good}");
        assert!(!text.contains("\\all_cells"));
        // The design identity is unchanged by the module name.
        assert_eq!(
            text.lines().nth(1),
            write_verilog(&net).unwrap().lines().nth(1)
        );
    }
}

#[test]
fn the_module_name_limit_follows_the_limits_option() {
    let mut o = opts();
    o.limits.max_name_len = 8;
    o.module_name = Some("123456789".into());
    // The name is checked first, so the failure is the override, not the
    // (longer) names of the netlist.
    assert!(matches!(
        write_verilog_with(&all_flops(), &o),
        Err(VerilogError::BadModuleName { .. })
    ));
}

// ------------------------------------------------------------ the netlist

#[test]
fn an_invalid_netlist_is_refused_before_any_output() {
    // A cell reading its own id (a combinational loop).
    let mut net = all_cells();
    net.cells[0].ins[0] = 8;
    match write_verilog(&net) {
        Err(VerilogError::Invalid(e)) => assert_eq!(e.kind, ErrorKind::ForwardRead),
        other => panic!("{other:?}"),
    }
    // A cell with the wrong arity.
    let mut net = all_cells();
    net.cells[0] = Cell {
        kind: CellKind::And2,
        ins: vec![4],
    };
    assert!(matches!(write_verilog(&net), Err(VerilogError::Invalid(_))));
    // R driven by a flop (not state-independent).
    let mut net = all_flops();
    net.flops[1].r = Some(6);
    match write_verilog(&net) {
        Err(VerilogError::Invalid(e)) => assert_eq!(e.kind, ErrorKind::ResetNotStateIndependent),
        other => panic!("{other:?}"),
    }
    // The clock read as data.
    let mut net = all_flops();
    net.flops[0].d = 2;
    assert!(matches!(write_verilog(&net), Err(VerilogError::Invalid(_))));
    // R present on a DFF.
    let mut net = all_flops();
    net.flops[0].r = Some(3);
    assert!(matches!(write_verilog(&net), Err(VerilogError::Invalid(_))));
}

#[test]
fn a_netlist_over_the_callers_limits_is_refused() {
    let mut o = opts();
    o.limits = Limits {
        max_cells: 10,
        ..Limits::default()
    };
    match write_verilog_with(&all_cells(), &o) {
        Err(VerilogError::Invalid(e)) => assert_eq!(e.kind, ErrorKind::CountAboveLimit),
        other => panic!("{other:?}"),
    }
    let mut o = opts();
    o.limits = Limits {
        max_flops: 3,
        ..Limits::default()
    };
    assert!(matches!(
        write_verilog_with(&all_flops(), &o),
        Err(VerilogError::Invalid(_))
    ));
    let mut o = opts();
    o.limits = Limits {
        max_port_width: 2,
        ..Limits::default()
    };
    assert!(matches!(
        write_verilog_with(&all_cells(), &o),
        Err(VerilogError::Invalid(_))
    ));
    let mut o = opts();
    o.limits = Limits {
        max_name_len: 3,
        ..Limits::default()
    };
    assert!(matches!(
        write_verilog_with(&all_cells(), &o),
        Err(VerilogError::Invalid(_))
    ));
}

// -------------------------------------------- names that fight back

/// Every name here must be refused, by the HNLF validator or the writer's own
/// check, and never printed. Spaces and newlines end an escaped identifier;
/// a backslash, `;`, `)` and the like look like syntax; NUL and non-ASCII
/// bytes are not allowed in an escaped identifier at all.
const BREAKOUTS: &[&str] = &[
    "a b",
    "a\tb",
    "a\nb",
    "a\r\nb",
    "a\u{0}b",
    "a\\b",
    "\\",
    "a;b",
    "a);b",
    "a ; assign x = 1'b1 ; wire b",
    "a // c",
    "a/*",
    "a(b)",
    "a{b}",
    "a[0]",
    "a#1",
    "a@1",
    "#1",
    "a,b",
    "é",
    "a\u{7f}",
    "a\u{a0}b",
    "a\u{2028}b",
    "",
    "1a",
    "a`b",
    "a\"b",
    "a'b",
];

#[test]
fn names_that_would_break_out_of_an_escaped_identifier_are_refused() {
    for bad in BREAKOUTS {
        // As an input port, an output port, a top and a symbol.
        let mut nets = vec![one_input(bad)];
        let mut t = one_input("a");
        t.top = bad.to_string();
        nets.push(t);
        let mut o = one_input("a");
        o.outputs.push(OutputPort {
            name: bad.to_string(),
            bits: vec![2],
        });
        nets.push(o);
        let mut s = one_input("a");
        s.flops.push(Flop {
            kind: FlopKind::Dff,
            d: 1,
            clk: 2,
            r: None,
            s: None,
        });
        s.symbols.push(Symbol {
            id: 3,
            name: bad.to_string(),
            bit: 0,
        });
        nets.push(s);
        for net in nets {
            match write_verilog(&net) {
                Err(VerilogError::Invalid(_)) | Err(VerilogError::NameNotEscapable { .. }) => {}
                other => panic!("{bad:?} was accepted: {other:?}"),
            }
        }
    }
}

#[test]
fn the_error_never_echoes_raw_bytes_or_more_than_a_prefix() {
    let nasty = format!("a\nb\u{1b}[31m{}", "x".repeat(300));
    let net = one_input(&nasty);
    let err = write_verilog(&net).unwrap_err();
    let shown = err.to_string();
    assert!(shown.is_ascii());
    assert!(!shown.contains('\n') && !shown.contains('\u{1b}'));
    assert!(shown.len() < 400, "{shown}");
}

// ------------------------------------------------------------- the budget

#[test]
fn the_output_budget_is_exact() {
    let net = all_flops();
    let text = write_verilog(&net).unwrap();
    let mut o = opts();
    o.max_bytes = text.len() as u64;
    assert_eq!(write_verilog_with(&net, &o).unwrap(), text);
    o.max_bytes = text.len() as u64 - 1;
    assert_eq!(
        write_verilog_with(&net, &o),
        Err(VerilogError::OutputTooLarge {
            limit: text.len() as u64 - 1
        })
    );
    // A budget smaller than the header fails at the first line.
    o.max_bytes = 10;
    assert!(matches!(
        write_verilog_with(&net, &o),
        Err(VerilogError::OutputTooLarge { limit: 10 })
    ));
    o.max_bytes = 0;
    assert!(matches!(
        write_verilog_with(&net, &o),
        Err(VerilogError::OutputTooLarge { limit: 0 })
    ));
}

#[test]
fn every_budget_below_the_exact_size_fails_cleanly() {
    // For EVERY budget below the exact size, the writer returns the budget
    // error and never panics, whichever `put` (a name, a number, a bracket,
    // a terminator) crosses the line. Two netlists cover all five spellings,
    // the tied-off wires, the strobes and the output concatenations.
    for net in [all_flops(), all_cells()] {
        let text = write_verilog(&net).unwrap();
        for limit in 0..text.len() as u64 {
            let mut o = opts();
            o.max_bytes = limit;
            assert_eq!(
                write_verilog_with(&net, &o),
                Err(VerilogError::OutputTooLarge { limit }),
                "limit {limit}"
            );
        }
    }
}

#[test]
fn long_names_make_the_output_several_times_larger_than_the_input_and_the_budget_holds() {
    // 2,000 cells, each with a 256-byte symbol name: the HNLF file is smaller,
    // the Verilog is not.
    let n = 2_000u32;
    let name = "s".repeat(256);
    let net = FlatNetlist {
        top: "big".into(),
        inputs: vec![InputPort {
            name: "a".into(),
            width: 1,
        }],
        outputs: vec![OutputPort {
            name: "y".into(),
            bits: vec![2 + n],
        }],
        flops: vec![],
        cells: (0..n)
            .map(|j| Cell {
                kind: CellKind::And4,
                // Every pin reads the previous cell, whose name is 256 bytes.
                ins: vec![if j == 0 { 2 } else { 2 + j }; 4],
            })
            .collect(),
        symbols: (0..n)
            .map(|j| Symbol {
                id: 3 + j,
                name: name.clone(),
                bit: j,
            })
            .collect(),
    };
    net.validate().unwrap();
    let hnlf = hnl_flat::write(&net).unwrap().len();
    let text = write_verilog(&net).unwrap();
    assert!(text.len() > 4 * hnlf, "{} vs {hnlf}", text.len());
    let mut o = opts();
    o.max_bytes = 100_000;
    assert_eq!(
        write_verilog_with(&net, &o),
        Err(VerilogError::OutputTooLarge { limit: 100_000 })
    );
}

// --------------------------------------------------------- at the limits

/// A netlist at the **default limits**: 65,536 input bits, 100,000 flops,
/// 100,000 cells, one output of 4,096 bits... and names.
fn at_default_limits() -> FlatNetlist {
    let lim = Limits::default();
    let ib = lim.max_bits as u32; // 65,536 input bits in 16 ports of 4,096
    let ports = 16u32;
    let w = ib / ports;
    let f = lim.max_flops as u32;
    let c = lim.max_cells as u32;
    let q0 = 2 + ib;
    let c0 = q0 + f;
    // Port 0 bit 0 is the clock (id 2); every other input bit is data.
    let flops = (0..f)
        .map(|k| Flop {
            kind: FlopKind::DffR,
            d: c0 + k % c,
            clk: 2,
            r: Some(3),
            s: None,
        })
        .collect();
    let cells = (0..c)
        .map(|j| Cell {
            kind: CellKind::Nand2,
            ins: vec![4 + j % (ib - 2), if j == 0 { 4 } else { c0 + j - 1 }],
        })
        .collect();
    FlatNetlist {
        top: "limits".into(),
        inputs: (0..ports)
            .map(|i| InputPort {
                name: format!("in{i}"),
                width: w,
            })
            .collect(),
        outputs: vec![OutputPort {
            name: "out".into(),
            bits: (0..lim.max_port_width as u32).map(|i| q0 + i % f).collect(),
        }],
        flops,
        cells,
        symbols: vec![],
    }
}

#[test]
fn a_netlist_at_the_default_limits_is_written() {
    let net = at_default_limits();
    net.validate_with(&Limits::default()).unwrap();
    let text = write_verilog(&net).unwrap();
    assert!(text.len() < MAX_BYTES_DEFAULT as usize, "{}", text.len());
    assert_eq!(text.matches("always @").count(), 100_000);
    assert_eq!(text.matches("assign \\#").count(), 100_000);
    // One more cell or flop than the limit is refused, not written.
    let mut over = net.clone();
    over.cells.push(Cell {
        kind: CellKind::Buf,
        ins: vec![4],
    });
    assert!(matches!(
        write_verilog(&over),
        Err(VerilogError::Invalid(_))
    ));
}

#[test]
fn a_port_at_the_default_width_limit_is_one_unpack_line() {
    let w = Limits::default().max_port_width as u32;
    let net = FlatNetlist {
        top: "w".into(),
        inputs: vec![InputPort {
            name: "bus".into(),
            width: w,
        }],
        outputs: vec![OutputPort {
            name: "o".into(),
            bits: vec![2 + w - 1, 2],
        }],
        flops: vec![],
        cells: vec![],
        symbols: vec![],
    };
    let text = write_verilog(&net).unwrap();
    assert_eq!(text.matches("  wire \\bus@").count(), w as usize);
    assert!(text.contains(&format!("input wire [{}:0] \\bus ", w - 1)));
    assert!(
        text.contains("assign \\o = {\\bus@0 , \\bus@4095 };\n"),
        "{}",
        &text[text.len() - 200..]
    );
}

/// At the **hard ceiling** the writer still fails closed: with a small budget
/// it refuses once the budget is spent, long before the output would be
/// large. Heavy (about a million cells), so it runs with `--ignored` in the
/// release line of `BUILD`.
#[test]
#[ignore = "heavy: one million cells; run with --release -- --ignored"]
fn at_the_ceiling_the_budget_stops_the_writer_early() {
    let c = 1_000_000u32;
    let net = FlatNetlist {
        top: "c".into(),
        inputs: vec![InputPort {
            name: "a".into(),
            width: 2,
        }],
        outputs: vec![OutputPort {
            name: "y".into(),
            bits: vec![2 + 2 + c - 1],
        }],
        flops: vec![],
        cells: (0..c)
            .map(|j| Cell {
                kind: CellKind::Xor2,
                ins: vec![2, if j == 0 { 3 } else { 3 + j }],
            })
            .collect(),
        symbols: vec![],
    };
    let mut o = opts();
    o.limits = Limits::CEILING;
    o.max_bytes = 1 << 20;
    assert_eq!(
        write_verilog_with(&net, &o),
        Err(VerilogError::OutputTooLarge { limit: 1 << 20 })
    );
    // With the ceiling budget the same netlist is written and is well formed.
    o.max_bytes = MAX_BYTES_CEILING;
    let text = write_verilog_with(&net, &o).unwrap();
    assert_eq!(text.matches("  assign \\#").count() as u32, c);
}

// ------------------------------------------------- a refusal is total

#[test]
fn a_refused_netlist_never_changes_a_later_result() {
    // The writer has no state, so a refusal cannot poison the next call.
    let good = all_flops();
    let before = write_verilog(&good).unwrap();
    let mut bad = good.clone();
    bad.flops[0].d = 999;
    assert!(write_verilog(&bad).is_err());
    assert_eq!(write_verilog(&good).unwrap(), before);
}

#[test]
fn the_writer_and_the_reader_agree_on_what_is_valid() {
    // Everything the HNLF reader accepts, the writer writes; and the Verilog
    // reads back to the same identity.
    let net = net_from(
        "hnlf 1 t 2 2 1 1 1 1 1\ni clk 1\ni d 1\no q 1 4\nf DFF 3 2\nc NOT 4\nn 4 q 0\nend\n",
    );
    let text = write_verilog(&net).unwrap();
    assert_eq!(ident(&read_back(&text).unwrap()), ident(&net));
}
