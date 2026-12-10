//! The writer's refusals (spec 4) and the limit tables (spec 3.1).
//!
//! `write` re-checks every invariant the reader checks, at the hard
//! ceilings. Each test breaks one invariant of a valid value and expects the
//! precise refusal; the differential fuzzer in `roundtrip_fuzz.rs` covers the
//! rest by comparing the writer against the reader on thousands of mutants.

mod common;
use common::*;
use hnl_flat::ErrorKind::*;
use hnl_flat::*;

fn counter() -> FlatNetlist {
    ok(COUNTER)
}

/// Mutate the counter and expect `write` (and `validate`) to refuse.
fn refuse(f: impl FnOnce(&mut FlatNetlist), kind: ErrorKind) -> HnlfError {
    let mut n = counter();
    f(&mut n);
    let e = write(&n).unwrap_err();
    assert_eq!(e.kind, kind, "{e}");
    assert_eq!(n.validate().unwrap_err().kind, kind);
    assert!(e.token.len() <= 4 * MAX_ECHO);
    e
}

// ------------------------------------------------------------ limits ---

#[test]
fn default_limits_are_the_spec_column() {
    let d = Limits::default();
    assert_eq!(d.max_bytes, 4 * 1024 * 1024);
    assert_eq!(d.max_ports, 1_024);
    assert_eq!(d.max_port_width, 4_096);
    assert_eq!(d.max_bits, 65_536);
    assert_eq!(d.max_flops, 100_000);
    assert_eq!(d.max_cells, 100_000);
    assert_eq!(d.max_symbols, d.max_flops + d.max_cells);
    assert_eq!(d.max_name_len, 256);
}

#[test]
fn ceilings_are_the_spec_column() {
    let c = Limits::CEILING;
    assert_eq!(c.max_bytes, 64 * 1024 * 1024);
    assert_eq!(c.max_ports, 65_536);
    assert_eq!(c.max_port_width, 65_536);
    assert_eq!(c.max_bits, 1_048_576);
    assert_eq!(c.max_flops, 1_048_576);
    assert_eq!(c.max_cells, 4_194_304);
    assert_eq!(c.max_symbols, c.max_flops + c.max_cells);
    assert_eq!(c.max_name_len, 256);
    // At the ceilings every id fits a u32 (T < 2^23).
    assert!(2 + c.max_bits + c.max_flops + c.max_cells < 1 << 23);
    // Defaults are within ceilings.
    Limits::default().validate().unwrap();
    c.validate().unwrap();
}

#[test]
fn limits_above_a_ceiling_are_refused_everywhere() {
    let c = Limits::CEILING;
    let raised: [(&str, Limits); 8] = [
        (
            "max_bytes",
            Limits {
                max_bytes: c.max_bytes + 1,
                ..c
            },
        ),
        (
            "max_ports",
            Limits {
                max_ports: c.max_ports + 1,
                ..c
            },
        ),
        (
            "max_port_width",
            Limits {
                max_port_width: c.max_port_width + 1,
                ..c
            },
        ),
        (
            "max_bits",
            Limits {
                max_bits: c.max_bits + 1,
                ..c
            },
        ),
        (
            "max_flops",
            Limits {
                max_flops: c.max_flops + 1,
                ..c
            },
        ),
        (
            "max_cells",
            Limits {
                max_cells: c.max_cells + 1,
                ..c
            },
        ),
        (
            "max_symbols",
            Limits {
                max_symbols: c.max_symbols + 1,
                ..c
            },
        ),
        (
            "max_name_len",
            Limits {
                max_name_len: c.max_name_len + 1,
                ..c
            },
        ),
    ];
    for (field, l) in raised {
        let e = l.validate().unwrap_err();
        assert_eq!(
            (e.kind, e.token.as_str(), e.line),
            (LimitAboveCeiling, field, 0)
        );
        assert_eq!(read(COUNTER, &l).unwrap_err().kind, LimitAboveCeiling);
        assert_eq!(
            counter().validate_with(&l).unwrap_err().kind,
            LimitAboveCeiling
        );
    }
    // Limits::new refuses the same, and accepts the ceiling and smaller.
    assert_eq!(
        Limits::new(c.max_bytes + 1, 1, 1, 1, 1, 1, 1, 1)
            .unwrap_err()
            .kind,
        LimitAboveCeiling
    );
    assert_eq!(
        Limits::new(1, 1, 1, 1, 1, 1, 1, 257).unwrap_err().kind,
        LimitAboveCeiling
    );
    let l = Limits::new(
        c.max_bytes,
        c.max_ports,
        c.max_port_width,
        c.max_bits,
        c.max_flops,
        c.max_cells,
        c.max_symbols,
        c.max_name_len,
    )
    .unwrap();
    assert_eq!(l, c);
    // Zero limits are legal (they just reject everything non-trivial).
    let z = Limits::new(0, 0, 0, 0, 0, 0, 0, 0).unwrap();
    assert_eq!(read(COUNTER, &z).unwrap_err().kind, InputTooLarge);
}

#[test]
fn validate_with_small_limits_checks_every_count() {
    let d = Limits::default();
    let cases: [(Limits, bool); 8] = [
        (Limits { max_ports: 2, ..d }, true),
        (Limits { max_bits: 2, ..d }, true),
        (Limits { max_flops: 1, ..d }, true),
        (Limits { max_cells: 2, ..d }, true),
        (
            Limits {
                max_symbols: 1,
                ..d
            },
            true,
        ),
        (
            Limits {
                max_port_width: 1,
                ..d
            },
            true,
        ), // width-2 output
        (
            Limits {
                max_name_len: 2,
                ..d
            },
            true,
        ),
        (Limits { max_bytes: 1, ..d }, false), // size is checked by write, not validate
    ];
    for (l, must_fail) in cases {
        assert_eq!(counter().validate_with(&l).is_err(), must_fail, "{l:?}");
    }
}

// ------------------------------------------------ valid values pass ----

#[test]
fn a_valid_value_writes_and_reads_back() {
    let n = counter();
    let b = write(&n).unwrap();
    assert_eq!(b, COUNTER);
    assert_eq!(read(&b, &Limits::default()).unwrap(), n);
    assert_eq!(FlatNetlist::default().validate().unwrap_err().kind, BadName);
}

#[test]
fn the_empty_design_round_trips() {
    let n = FlatNetlist {
        top: "e".into(),
        ..Default::default()
    };
    let b = write(&n).unwrap();
    assert_eq!(b, b"hnlf 1 e 0 0 0 0 0 0 0\nend\n");
    assert_eq!(ok(&b), n);
}

// -------------------------------------------------------- refusals -----

#[test]
fn refuses_bad_names() {
    for bad in ["", "1a", "a b", "a\nb", "é", "a-b"] {
        let e = refuse(|n| n.top = bad.into(), BadName);
        assert_eq!(e.line, 1);
        refuse(|n| n.inputs[1].name = bad.into(), BadName);
        refuse(|n| n.outputs[0].name = bad.into(), BadName);
        refuse(|n| n.symbols[0].name = bad.into(), BadName);
    }
    refuse(|n| n.top = "a".repeat(257), NameTooLong);
    let e = refuse(|n| n.inputs[0].name = "a".repeat(257), NameTooLong);
    assert_eq!(e.line, 2);
    refuse(|n| n.symbols[1].name = "a".repeat(300), NameTooLong);
    // 256 is fine.
    let mut n = counter();
    n.top = "a".repeat(256);
    n.inputs[0].name = "b".repeat(256);
    assert_eq!(ok(&write(&n).unwrap()), n);
}

#[test]
fn refuses_bad_widths_and_counts() {
    refuse(|n| n.inputs[0].width = 0, WidthZero);
    refuse(|n| n.inputs[0].width = 65_537, WidthTooLarge);
    refuse(|n| n.outputs[0].bits.clear(), WidthZero);
    let e = refuse(|n| n.outputs[0].bits = vec![0; 65_537], WidthTooLarge);
    assert_eq!(e.line, 5);
    // IB above the ceiling: 17 ports of width 65536.
    refuse(
        |n| {
            n.inputs = (0..17)
                .map(|i| InputPort {
                    name: format!("p{i}"),
                    width: 65_536,
                })
                .collect();
            n.flops.clear();
            n.cells.clear();
            n.symbols.clear();
            n.outputs.clear();
        },
        CountAboveLimit,
    );
    // Too many ports: 65537 inputs.
    refuse(
        |n| {
            n.inputs = (0..65_537)
                .map(|i| InputPort {
                    name: format!("p{i}"),
                    width: 1,
                })
                .collect();
        },
        CountAboveLimit,
    );
    // OB above the ceiling: 17 ports of 65536 bits.
    refuse(
        |n| {
            n.outputs = (0..17)
                .map(|i| OutputPort {
                    name: format!("o{i}"),
                    bits: vec![0; 65_536],
                })
                .collect();
        },
        CountAboveLimit,
    );
    // F above the ceiling.
    refuse(
        |n| {
            let f = n.flops[0].clone();
            n.flops = vec![f; (1 << 20) + 1];
        },
        CountAboveLimit,
    );
}

#[test]
fn refuses_arity_mismatches() {
    refuse(|n| n.flops[0].r = None, ValueArity); // DFF_R without R
    refuse(|n| n.flops[0].s = Some(3), ValueArity); // DFF_R with S
    refuse(|n| n.flops[0].kind = FlopKind::Dff, ValueArity); // DFF with R
    refuse(|n| n.flops[0].kind = FlopKind::DffRs, ValueArity); // DFF_RS without S
    refuse(|n| n.cells[0].ins.pop().map(drop).unwrap(), ValueArity);
    refuse(|n| n.cells[0].ins.push(2), ValueArity);
    refuse(|n| n.cells[1].kind = CellKind::Buf, ValueArity);
}

#[test]
fn refuses_out_of_range_ids() {
    refuse(|n| n.outputs[0].bits[0] = 10, IdOutOfRange);
    refuse(|n| n.flops[0].d = 10, IdOutOfRange);
    refuse(|n| n.flops[0].r = Some(10), IdOutOfRange);
    refuse(|n| n.flops[0].r = Some(u32::MAX), IdOutOfRange);
}

#[test]
fn refuses_structural_violations() {
    refuse(|n| n.cells[0].ins[1] = 7, ForwardRead); // self-read
    refuse(|n| n.cells[0].ins[1] = 9, ForwardRead);
    refuse(|n| n.cells[2].ins[1] = u32::MAX, ForwardRead);
    refuse(|n| n.flops[0].clk = 4, ClockMismatch); // flop 0 clk 4, flop 1 clk 2
    refuse(|n| n.flops[1].clk = 4, ClockMismatch);
    refuse(
        |n| {
            n.flops[0].clk = 5;
            n.flops[1].clk = 5
        },
        ClockNotInput,
    );
    refuse(
        |n| {
            n.flops[0].clk = 0;
            n.flops[1].clk = 0
        },
        ClockNotInput,
    );
    refuse(
        |n| {
            n.flops[0].clk = 1;
            n.flops[1].clk = 1
        },
        ClockNotInput,
    );
    refuse(|n| n.cells[0].ins[1] = 2, ClockUsedAsData);
    refuse(|n| n.outputs[0].bits[1] = 2, ClockUsedAsData);
    refuse(|n| n.flops[0].d = 2, ClockUsedAsData);
    refuse(|n| n.flops[1].r = Some(2), ClockUsedAsData);
    refuse(|n| n.flops[0].r = Some(5), ResetNotStateIndependent);
    refuse(|n| n.flops[0].r = Some(8), ResetNotStateIndependent);
}

#[test]
fn refuses_bad_symbols() {
    refuse(|n| n.symbols[0].id = 4, SymbolIdRange);
    refuse(|n| n.symbols[0].id = 0, SymbolIdRange);
    refuse(|n| n.symbols[1].id = 10, SymbolIdRange);
    refuse(|n| n.symbols.swap(0, 1), SymbolOrder);
    refuse(|n| n.symbols[1].id = 5, SymbolOrder);
    refuse(|n| n.symbols[1].bit = 65_536, BitOutOfRange);
    refuse(|n| n.symbols[1].bit = 0, DuplicateSymbol);
    // The *default* policy bound on a bit (4096) is a reader policy; the
    // writer accepts bits up to the ceiling.
    let mut n = counter();
    n.symbols[1].bit = 65_535;
    let b = write(&n).unwrap();
    assert_eq!(
        read(&b, &Limits::default()).unwrap_err().kind,
        BitOutOfRange
    );
    assert_eq!(read(&b, &Limits::CEILING).unwrap(), n);
}

#[test]
fn refuses_duplicate_port_names() {
    let e = refuse(|n| n.inputs[1].name = "clk".into(), DuplicatePortName);
    assert_eq!(e.line, 3);
    refuse(|n| n.outputs[0].name = "en".into(), DuplicatePortName);
}

#[test]
fn a_symbol_may_share_a_port_name() {
    let mut n = counter();
    n.symbols[0].name = "rst".into();
    assert_eq!(ok(&write(&n).unwrap()), n);
}

#[test]
fn eq_is_field_wise() {
    let a = counter();
    let mut b = counter();
    assert_eq!(a, b);
    b.cells[0].ins.swap(0, 1);
    assert_ne!(a, b);
    let mut c = counter();
    c.symbols.pop();
    assert_ne!(a, c);
    let mut d = counter();
    d.top.push('x');
    assert_ne!(a, d);
}
