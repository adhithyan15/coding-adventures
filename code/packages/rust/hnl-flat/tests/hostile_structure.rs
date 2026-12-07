//! Weakness class: structural / semantic invariants (CWE-20, CWE-129 index
//! validation, CWE-835 loops by construction).
//!
//! Counter file line map: 1 header; 2-4 `i`; 5 `o`; 6-7 `f`; 8-10 `c`;
//! 11-12 `n`; 13 `end`. Ids: 0,1 constants; 2 clk, 3 rst, 4 en; 5,6 flops;
//! 7,8,9 cells; T = 10.

mod common;
use common::*;
use hnl_flat::ErrorKind::*;

// ---------------------------------------------------------- rejections --

/// The counter with its header counts replaced: PI IB PO OB F C N.
fn counter_header(counts: &str) -> Vec<u8> {
    counter_with("3 3 1 2 2 3 2\n", &format!("{counts}\n"))
}

#[test]
fn wrong_counts() {
    // N too large: the third `n` line is really `end`.
    expect(&counter_header("3 3 1 2 2 3 3"), CountMismatch, 13);
    // N too small: an `n` line where `end` should be.
    expect(&counter_header("3 3 1 2 2 3 1"), CountMismatch, 12);
    // C too large / too small.
    expect(&counter_header("3 3 1 2 2 4 2"), CountMismatch, 11);
    // (T shrinks to 9, so flop 2's D = 9 is already out of range.)
    expect(&counter_header("3 3 1 2 2 2 2"), IdOutOfRange, 7);
    // F too large / too small.
    expect(&counter_header("3 3 1 2 3 3 2"), CountMismatch, 8);
    expect(&counter_header("3 3 1 2 1 3 2"), CountMismatch, 7);
    // PO too large / too small.
    expect(&counter_header("3 3 2 2 2 3 2"), CountMismatch, 6);
    expect(&counter_header("3 3 0 0 2 3 2"), CountMismatch, 5);
    // PI too large / too small.
    // (PI = 4 > IB = 3 is a header lie, caught before the body.)
    expect(&counter_header("4 3 1 2 2 3 2"), HeaderInconsistent, 1);
    expect(&counter_header("4 4 1 2 2 3 2"), CountMismatch, 5);
    // (PI = 2: the widths of two ports cannot reach IB = 3.)
    expect(&counter_header("2 3 1 2 2 3 2"), WidthSumMismatch, 3);
    // Header says 4 input bits but the widths add up to 3.
    expect(&counter_header("3 4 1 2 2 3 2"), WidthSumMismatch, 4);
    // Header says 3 output bits but the width is 2.
    expect(&counter_header("3 3 1 3 2 3 2"), WidthSumMismatch, 5);
}

#[test]
fn out_of_order_and_repeated_symbol_ids() {
    expect(
        &counter_with("n 5 q 0\nn 6 q 1", "n 6 q 1\nn 5 q 0"),
        SymbolOrder,
        12,
    );
    // Same id twice: not *strictly* increasing.
    expect(&counter_with("n 6 q 1", "n 5 q 1"), SymbolOrder, 12);
}

#[test]
fn duplicate_port_names() {
    // input / input
    expect(&counter_with("i rst 1", "i clk 1"), DuplicatePortName, 3);
    // input / output share one namespace
    expect(&counter_with("o q 2", "o en 2"), DuplicatePortName, 5);
    // The case is significant: `Q` is not `q`.
    ok(&counter_with("o q 2", "o Q 2"));
}

#[test]
fn duplicate_symbol_name_bit() {
    expect(&counter_with("n 6 q 1", "n 6 q 0"), DuplicateSymbol, 12);
}

#[test]
fn symbol_outside_the_flop_and_cell_range() {
    for id in ["0", "1", "2", "4"] {
        expect(
            &counter_with("n 5 q 0\nn 6 q 1", &format!("n {id} q 0\nn 6 q 1")),
            SymbolIdRange,
            11,
        );
    }
    // id == T and beyond
    expect(&counter_with("n 6 q 1", "n 10 q 1"), SymbolIdRange, 12);
    expect(&counter_with("n 6 q 1", "n 99 q 1"), SymbolIdRange, 12);
}

#[test]
fn symbol_bit_bound() {
    // bit < max_port_width (4096 by default).
    ok(&counter_with("n 6 q 1", "n 6 q 4095"));
    expect(&counter_with("n 6 q 1", "n 6 q 4096"), BitOutOfRange, 12);
}

#[test]
fn zero_and_oversized_widths() {
    expect(&counter_with("i clk 1", "i clk 0"), WidthZero, 2);
    expect(&counter_with("o q 2 5 6", "o q 0"), WidthZero, 5);
    // 4097 > max_port_width.
    expect(&counter_with("i clk 1", "i clk 4097"), WidthTooLarge, 2);
    expect(&counter_with("o q 2 5 6", "o q 4097 5"), WidthTooLarge, 5);
}

#[test]
fn width_sums_must_equal_ib_and_ob() {
    // Wider than the header allows (sum 4 > IB 3), caught on the line.
    expect(&counter_with("i en 1", "i en 2"), WidthSumMismatch, 4);
    // Narrower: caught after the last `i` line.
    expect(&counter_header("3 4 1 2 2 3 2"), WidthSumMismatch, 4);
    // Output port wider than OB.
    expect(
        &counter_with("o q 2 5 6", "o q 3 5 6 6"),
        WidthSumMismatch,
        5,
    );
    // Width says 2 but only one id follows.
    expect(&counter_with("o q 2 5 6", "o q 2 5"), MissingToken, 5);
    // Width says 2 but three ids follow.
    expect(&counter_with("o q 2 5 6", "o q 2 5 6 6"), TrailingToken, 5);
}

#[test]
fn forward_reading_and_self_reading_cells() {
    // Cell 7 reads 8 (a later cell).
    expect(&counter_with("c XOR2 5 4", "c XOR2 5 8"), ForwardRead, 8);
    // Cell 7 reads itself: a one-cell combinational loop.
    expect(&counter_with("c XOR2 5 4", "c XOR2 7 4"), ForwardRead, 8);
    // A two-cell loop (8 reads 9, 9 reads 8) needs a forward read.
    expect(&counter_with("c AND2 5 4", "c AND2 5 9"), ForwardRead, 9);
    // Cell 9 reads T and beyond.
    expect(&counter_with("c XOR2 6 8", "c XOR2 6 10"), ForwardRead, 10);
}

#[test]
fn out_of_range_ids() {
    expect(&counter_with("o q 2 5 6", "o q 2 5 10"), IdOutOfRange, 5);
    expect(
        &counter_with("f DFF_R 7 2 3", "f DFF_R 10 2 3"),
        IdOutOfRange,
        6,
    );
    expect(
        &counter_with("f DFF_R 7 2 3", "f DFF_R 7 2 10"),
        IdOutOfRange,
        6,
    );
}

#[test]
fn two_clock_ids() {
    // Second flop clocked by `en`.
    let e = expect(
        &counter_with("f DFF_R 9 2 3", "f DFF_R 9 4 3"),
        ClockMismatch,
        7,
    );
    assert_eq!(e.token, "4");
}

#[test]
fn clock_must_be_a_primary_input() {
    for clk in ["0", "1", "5", "6", "7", "9"] {
        expect(
            &counter_with("f DFF_R 7 2 3", &format!("f DFF_R 7 {clk} 3")),
            ClockNotInput,
            6,
        );
    }
}

#[test]
fn clock_read_by_a_cell() {
    expect(
        &counter_with("c XOR2 5 4", "c XOR2 5 2"),
        ClockUsedAsData,
        8,
    );
    expect(
        &counter_with("c AND2 5 4", "c AND2 2 4"),
        ClockUsedAsData,
        9,
    );
}

#[test]
fn clock_in_an_output() {
    let b = counter_with("o q 2 5 6", "o q 2 5 2");
    let e = expect(&b, ClockUsedAsData, 5);
    // The offset is recovered for the deferred check.
    let line5_start: usize = b
        .split_inclusive(|&c| c == b'\n')
        .take(4)
        .map(|l| l.len())
        .sum();
    assert_eq!(e.offset, line5_start);
    assert_eq!(e.token, "2");
}

#[test]
fn clock_on_d_r_or_s() {
    expect(
        &counter_with("f DFF_R 7 2 3", "f DFF_R 2 2 3"),
        ClockUsedAsData,
        6,
    );
    expect(
        &counter_with("f DFF_R 9 2 3", "f DFF_R 9 2 2"),
        ClockUsedAsData,
        7,
    );
    expect(
        &counter_with("f DFF_R 9 2 3", "f DFF_S 9 2 2"),
        ClockUsedAsData,
        7,
    );
    expect(
        &counter_with("f DFF_R 9 2 3", "f DFF_RS 9 2 3 2"),
        ClockUsedAsData,
        7,
    );
}

#[test]
fn reset_reading_a_flop_or_a_cell_that_reads_a_flop() {
    // R = flop output 5.
    expect(
        &counter_with("f DFF_R 7 2 3", "f DFF_R 7 2 5"),
        ResetNotStateIndependent,
        6,
    );
    // R = cell 8 = AND2(5, 4), which reads flop 5.
    expect(
        &counter_with("f DFF_R 7 2 3", "f DFF_R 7 2 8"),
        ResetNotStateIndependent,
        6,
    );
    // Same for S and for the S of a DFF_RS.
    expect(
        &counter_with("f DFF_R 7 2 3", "f DFF_S 7 2 6"),
        ResetNotStateIndependent,
        6,
    );
    expect(
        &counter_with("f DFF_R 7 2 3", "f DFF_RS 7 2 3 7"),
        ResetNotStateIndependent,
        6,
    );
    // Two cells deep: 9 reads 8 reads 5.
    expect(
        &counter_with("f DFF_R 9 2 3", "f DFF_R 9 2 9"),
        ResetNotStateIndependent,
        7,
    );
}

#[test]
fn flop_arity_is_fixed_by_the_kind() {
    expect(
        &counter_with("f DFF_R 7 2 3", "f DFF 7 2 3"),
        TrailingToken,
        6,
    );
    expect(
        &counter_with("f DFF_R 7 2 3", "f DFF_RS 7 2 3"),
        MissingToken,
        6,
    );
    expect(
        &counter_with("f DFF_R 7 2 3", "f DFF_R 7 2"),
        MissingToken,
        6,
    );
    expect(
        &counter_with("f DFF_R 7 2 3", "f DFF_S 7 2 3 3"),
        TrailingToken,
        6,
    );
}

#[test]
fn cell_arity_is_fixed_by_the_kind() {
    expect(&counter_with("c XOR2 5 4", "c XOR2 5"), MissingToken, 8);
    expect(
        &counter_with("c XOR2 5 4", "c XOR2 5 4 4"),
        TrailingToken,
        8,
    );
    expect(&counter_with("c XOR2 5 4", "c BUF 5 4"), TrailingToken, 8);
    expect(&counter_with("c XOR2 5 4", "c XOR2"), MissingToken, 8);
}

#[test]
fn a_cell_before_its_inputs_exist_is_rejected_not_wrapped() {
    // 4294967296 = 2^32 would wrap to 0 in a u32; it must be a forward read.
    expect(
        &counter_with("c XOR2 5 4", "c XOR2 4294967296 4"),
        ForwardRead,
        8,
    );
    expect(
        &counter_with("o q 2 5 6", "o q 2 4294967296 6"),
        IdOutOfRange,
        5,
    );
    expect(
        &counter_with("f DFF_R 7 2 3", "f DFF_R 7 4294967298 3"),
        ClockNotInput,
        6,
    );
    expect(
        &counter_with("n 6 q 1", "n 4294967302 q 1"),
        SymbolIdRange,
        12,
    );
}

#[test]
fn counts_of_each_line_kind_must_match_the_header() {
    // Missing `end`.
    expect(&counter_with("end\n", ""), UnexpectedEof, 13);
    // Lines in the wrong order.
    expect(
        &counter_with("o q 2 5 6\nf DFF_R 7 2 3", "f DFF_R 7 2 3\no q 2 5 6"),
        CountMismatch,
        5,
    );
}

#[test]
fn a_clock_with_no_input_bits_is_rejected() {
    // F = 1 and IB = 0: no id in [2, Q0) can be a clock.
    let b = b"hnlf 1 t 0 0 0 0 1 0 0\nf DFF 0 2\nend\n";
    expect(b, ClockNotInput, 2);
}

// --------------------------------------------------------- acceptances --

#[test]
fn reset_driven_by_not_of_an_input() {
    // The Tiny Tapeout shape: active-low rst_n reaches R through one NOT.
    // ids: 2 clk, 3 rst_n, 4 d; flop Q=5; cell 6 = NOT 3.
    let b = b"hnlf 1 tt 3 3 1 1 1 1 0\ni clk 1\ni rst_n 1\ni d 1\no q 1 5\nf DFF_R 4 2 6\nc NOT 3\nend\n";
    let n = ok(b);
    assert_eq!(n.flops[0].r, Some(6));
    assert_eq!(hnl_flat::write(&n).unwrap(), b);
}

#[test]
fn reset_tied_to_constants() {
    // R tied to 0 (never resets) and S tied to 1 (always set).
    let b =
        b"hnlf 1 t 2 2 1 2 2 0 0\ni clk 1\ni d 1\no q 2 3 4\nf DFF_R 1 2 0\nf DFF_S 0 2 1\nend\n";
    ok(b);
}

#[test]
fn reset_through_a_chain_of_independent_cells() {
    // cell 4 = AND(rst, 1), cell 5 = NOT(4): R reads cell 5.
    let b = b"hnlf 1 t 2 2 1 1 1 2 0\ni clk 1\ni rst 1\no q 1 4\nf DFF_R 0 2 6\nc AND2 3 1\nc NOT 5\nend\n";
    ok(b);
}

#[test]
fn a_cell_that_reads_an_input_and_state_is_not_independent_but_may_feed_d() {
    // D may read any id but the clock, state-dependent or not.
    let b = b"hnlf 1 t 2 2 1 1 1 1 0\ni clk 1\ni a 1\no y 1 4\nf DFF 5 2\nc XOR2 4 3\nend\n";
    ok(b);
}

#[test]
fn symbol_name_equal_to_a_port_name() {
    // Already true of the counter (`q` is both). Check the reverse case too.
    let n = ok(&counter_with("n 5 q 0", "n 5 en 0"));
    assert_eq!(n.symbols[0].name, "en");
}

#[test]
fn symbols_on_cells_are_allowed_by_the_format() {
    // (Consumers that resolve state through symbols must check the flop
    // range themselves; see spec 1.7.)
    ok(&counter_with("n 6 q 1", "n 8 q 1"));
}

#[test]
fn output_reading_a_constant_or_an_input() {
    let b = b"hnlf 1 t 1 2 1 4 0 0 0\ni a 2\no y 4 0 1 2 3\nend\n";
    let n = ok(b);
    assert_eq!(n.outputs[0].bits, [0, 1, 2, 3]);
}

#[test]
fn no_flops_and_no_clock() {
    // F = 0: the format has no clock id, and any input may be read freely.
    let b = b"hnlf 1 comb 2 2 1 1 0 1 0\ni a 1\ni b 1\no y 1 4\nc AND2 2 3\nend\n";
    let n = ok(b);
    assert_eq!(n.clock_id(), None);
    assert_eq!(hnl_flat::write(&n).unwrap(), b);
}

#[test]
fn the_smallest_design_and_zero_ports() {
    let n = ok(b"hnlf 1 e 0 0 0 0 0 0 0\nend\n");
    assert_eq!(n.id_count(), 2);
    ok(b"hnlf 1 e 1 1 0 0 0 0 0\ni a 1\nend\n");
    ok(b"hnlf 1 e 0 0 1 1 0 0 0\no y 1 1\nend\n");
}

#[test]
fn every_cell_and_flop_kind_parses() {
    use hnl_flat::{CellKind, FlopKind};
    for k in CellKind::ALL {
        let ins: String = (0..k.arity()).map(|_| " 2").collect();
        let b = format!(
            "hnlf 1 t 1 1 1 1 0 1 0\ni a 1\no y 1 3\nc {}{}\nend\n",
            k.name(),
            ins
        );
        let n = ok(b.as_bytes());
        assert_eq!(n.cells[0].kind, k);
        assert_eq!(n.cells[0].ins.len(), k.arity());
        assert_eq!(hnl_flat::write(&n).unwrap(), b.as_bytes());
    }
    for k in FlopKind::ALL {
        let pins: String = (0..k.arity() - 2).map(|_| " 3").collect();
        let b = format!(
            "hnlf 1 t 2 2 1 1 1 0 0\ni clk 1\ni r 1\no y 1 4\nf {} 0 2{}\nend\n",
            k.name(),
            pins
        );
        let n = ok(b.as_bytes());
        assert_eq!(n.flops[0].kind, k);
        assert_eq!(hnl_flat::write(&n).unwrap(), b.as_bytes());
    }
}

#[test]
fn widths_up_to_the_default_limit() {
    // One 4096-bit input and a 4096-bit output reading it.
    let mut s = String::from("hnlf 1 wide 1 4096 1 4096 0 0 0\ni a 4096\no y 4096");
    for i in 0..4096 {
        s.push_str(&format!(" {}", 2 + i));
    }
    s.push_str("\nend\n");
    let n = ok(s.as_bytes());
    assert_eq!(n.outputs[0].bits.len(), 4096);
    assert_eq!(hnl_flat::write(&n).unwrap(), s.as_bytes());
}

#[test]
fn same_unit_in_both_namespaces_but_distinct_case() {
    ok(&counter_with("o q 2", "o QQ 2"));
}

#[test]
fn raising_limits_is_honoured_and_lowering_rejects() {
    use hnl_flat::{read, Limits};
    // A lower cell limit rejects the counter's third cell count.
    let lim = Limits {
        max_cells: 2,
        ..Limits::default()
    };
    assert_eq!(read(COUNTER, &lim).unwrap_err().kind, CountAboveLimit);
    let lim = Limits {
        max_port_width: 2,
        ..Limits::default()
    };
    assert!(read(COUNTER, &lim).is_ok());
    let lim = Limits {
        max_port_width: 1,
        ..Limits::default()
    };
    // OB = 2 cannot fit one output port of width <= 1.
    assert_eq!(read(COUNTER, &lim).unwrap_err().kind, HeaderInconsistent);
    let lim = Limits {
        max_ports: 2,
        ..Limits::default()
    };
    assert_eq!(read(COUNTER, &lim).unwrap_err().kind, CountAboveLimit);
    let lim = Limits {
        max_bits: 2,
        ..Limits::default()
    };
    assert_eq!(read(COUNTER, &lim).unwrap_err().kind, CountAboveLimit);
    let lim = Limits {
        max_flops: 1,
        ..Limits::default()
    };
    assert_eq!(read(COUNTER, &lim).unwrap_err().kind, CountAboveLimit);
    let lim = Limits {
        max_symbols: 1,
        ..Limits::default()
    };
    assert_eq!(read(COUNTER, &lim).unwrap_err().kind, CountAboveLimit);
    let lim = Limits {
        max_bytes: COUNTER.len() as u64 - 1,
        ..Limits::default()
    };
    assert_eq!(read(COUNTER, &lim).unwrap_err().kind, InputTooLarge);
    let lim = Limits {
        max_bytes: COUNTER.len() as u64,
        ..Limits::default()
    };
    assert!(read(COUNTER, &lim).is_ok());
    let lim = Limits {
        max_name_len: 3,
        ..Limits::default()
    };
    assert_eq!(read(COUNTER, &lim).unwrap_err().kind, NameTooLong);
}
