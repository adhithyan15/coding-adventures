//! # The spec's tables, line by line
//!
//! Each expectation below is written from `code/specs/hnl-verilog.md`
//! section 2 and 4, **not** copied from the writer's output, so a template
//! that drifts from the spec fails here with the exact line that differs.

mod common;

use common::{all_cells, all_flops, net_from};
use hnl_flat::CellKind;
use hnl_verilog::write_verilog;

/// The right-hand side of `assign` in spec 2.1, for the inputs `x@0..x@3`
/// (A, B, C, D) of the `all_cells` netlist.
fn expected_rhs(kind: CellKind) -> &'static str {
    use CellKind::*;
    match kind {
        Buf => "\\x@0 ",
        Not => "~\\x@0 ",
        And2 => "\\x@0 & \\x@1 ",
        And3 => "\\x@0 & \\x@1 & \\x@2 ",
        And4 => "\\x@0 & \\x@1 & \\x@2 & \\x@3 ",
        Or2 => "\\x@0 | \\x@1 ",
        Or3 => "\\x@0 | \\x@1 | \\x@2 ",
        Or4 => "\\x@0 | \\x@1 | \\x@2 | \\x@3 ",
        Nand2 => "~(\\x@0 & \\x@1 )",
        Nand3 => "~(\\x@0 & \\x@1 & \\x@2 )",
        Nand4 => "~(\\x@0 & \\x@1 & \\x@2 & \\x@3 )",
        Nor2 => "~(\\x@0 | \\x@1 )",
        Nor3 => "~(\\x@0 | \\x@1 | \\x@2 )",
        Nor4 => "~(\\x@0 | \\x@1 | \\x@2 | \\x@3 )",
        Xor2 => "\\x@0 ^ \\x@1 ",
        Xor3 => "\\x@0 ^ \\x@1 ^ \\x@2 ",
        Xnor2 => "~(\\x@0 ^ \\x@1 )",
        Xnor3 => "~(\\x@0 ^ \\x@1 ^ \\x@2 )",
        // Pins are A B S: the select is the THIRD id.
        Mux2 => "\\x@2 ? \\x@1 : \\x@0 ",
    }
}

#[test]
fn every_cell_kind_has_exactly_its_spec_line() {
    let text = write_verilog(&all_cells()).unwrap();
    for (j, &kind) in CellKind::ALL.iter().enumerate() {
        let line = format!("  assign \\#{} = {};\n", 8 + j, expected_rhs(kind));
        assert!(
            text.contains(&line),
            "{kind:?}: missing {line:?} in\n{text}"
        );
    }
}

#[test]
fn the_all_cells_file_is_exactly_this() {
    let text = write_verilog(&all_cells()).unwrap();
    // Drop the identity line: it is checked in the golden tests.
    let body: String = text.lines().skip(2).map(|l| format!("{l}\n")).collect();
    let mut want = String::new();
    want.push_str(concat!(
        "module \\all_cells (\n",
        "  input wire \\clk ,\n",
        "  input wire \\rst ,\n",
        "  input wire [3:0] \\x ,\n",
        "  output wire [9:0] \\y ,\n",
        "  output wire [8:0] \\z\n",
        ");\n",
        "  // input bits\n",
        "  wire \\x@0 ;\n",
        "  wire \\x@1 ;\n",
        "  wire \\x@2 ;\n",
        "  wire \\x@3 ;\n",
        "  assign {\\x@3 , \\x@2 , \\x@1 , \\x@0 } = \\x ;\n",
        "  // cell wires\n",
    ));
    for j in 0..19 {
        want.push_str(&format!("  wire \\#{} ;\n", 8 + j));
    }
    want.push_str("  // cells\n");
    for (j, &kind) in CellKind::ALL.iter().enumerate() {
        want.push_str(&format!(
            "  assign \\#{} = {};\n",
            8 + j,
            expected_rhs(kind)
        ));
    }
    want.push_str("  // outputs\n");
    // y = ids 8..=17 (bit 9 first), z = ids 18..=26.
    let list = |ids: std::ops::RangeInclusive<u32>| {
        ids.rev()
            .map(|i| format!("\\#{i} "))
            .collect::<Vec<_>>()
            .join(", ")
    };
    want.push_str(&format!("  assign \\y = {{{}}};\n", list(8..=17)));
    want.push_str(&format!("  assign \\z = {{{}}};\n", list(18..=26)));
    want.push_str("endmodule\n");
    assert_eq!(body, want);
}

#[test]
fn every_flop_kind_has_exactly_its_spec_block() {
    let text = write_verilog(&all_flops()).unwrap();
    let want = concat!(
        // DFF (6)
        "  always @(posedge \\clk )\n",
        "    \\q#0 <= \\d ;\n",
        // DFF_R (7), R = rst
        "  always @(posedge \\clk or posedge \\rst )\n",
        "    if (\\rst )\n",
        "      \\q#1 <= 1'b0;\n",
        "    else\n",
        "      \\q#1 <= \\d ;\n",
        // DFF_S (8), S = set
        "  always @(posedge \\clk or posedge \\set )\n",
        "    if (\\set )\n",
        "      \\q#2 <= 1'b1;\n",
        "    else\n",
        "      \\q#2 <= \\d ;\n",
        // DFF_RS (9): the strobe #9s is "set and not reset"
        "  always @(posedge \\clk or posedge \\rst or posedge \\#9s )\n",
        "    if (\\rst )\n",
        "      \\q#3 <= 1'b0;\n",
        "    else if (\\#9s )\n",
        "      \\q#3 <= 1'b1;\n",
        "    else\n",
        "      \\q#3 <= \\d ;\n",
        // DFF_R (10), R is the NOT cell, D is flop 6
        "  always @(posedge \\clk or posedge \\#16 )\n",
        "    if (\\#16 )\n",
        "      \\q#4 <= 1'b0;\n",
        "    else\n",
        "      \\q#4 <= \\q#0 ;\n",
        // DFF_RS (11): R tied to 0 -> the named constant, D is the literal 1
        "  always @(posedge \\clk or posedge \\#0 or posedge \\#11s )\n",
        "    if (\\#0 )\n",
        "      \\q#5 <= 1'b0;\n",
        "    else if (\\#11s )\n",
        "      \\q#5 <= 1'b1;\n",
        "    else\n",
        "      \\q#5 <= 1'b1;\n",
        // DFF_R (12): R tied to 1, D is the literal 0
        "  always @(posedge \\clk or posedge \\#1 )\n",
        "    if (\\#1 )\n",
        "      \\q#6 <= 1'b0;\n",
        "    else\n",
        "      \\q#6 <= 1'b0;\n",
        // DFF_S (13): S tied to 0
        "  always @(posedge \\clk or posedge \\#0 )\n",
        "    if (\\#0 )\n",
        "      \\q#7 <= 1'b1;\n",
        "    else\n",
        "      \\q#7 <= 1'b0;\n",
        // DFF_S (14): S tied to 1, D is flop 7
        "  always @(posedge \\clk or posedge \\#1 )\n",
        "    if (\\#1 )\n",
        "      \\q#8 <= 1'b1;\n",
        "    else\n",
        "      \\q#8 <= \\q#1 ;\n",
        // DFF_RS (15): R and S are the same id
        "  always @(posedge \\clk or posedge \\rst or posedge \\#15s )\n",
        "    if (\\rst )\n",
        "      \\q#9 <= 1'b0;\n",
        "    else if (\\#15s )\n",
        "      \\q#9 <= 1'b1;\n",
        "    else\n",
        "      \\q#9 <= \\q#2 ;\n",
    );
    assert!(text.contains(want), "flop blocks differ in\n{text}");
}

#[test]
fn tied_off_pins_and_strobes_are_declared_before_use() {
    let text = write_verilog(&all_flops()).unwrap();
    let want = concat!(
        "  // tied-off asynchronous pins\n",
        "  wire \\#0 ;\n",
        "  assign \\#0 = 1'b0;\n",
        "  wire \\#1 ;\n",
        "  assign \\#1 = 1'b1;\n",
        "  // flip-flop state\n",
        "  reg \\q#0 ;\n",
        "  reg \\q#1 ;\n",
        "  reg \\q#2 ;\n",
        "  reg \\q#3 ;\n",
        "  wire \\#9s ;\n",
        "  reg \\q#4 ;\n",
        "  reg \\q#5 ;\n",
        "  wire \\#11s ;\n",
        "  reg \\q#6 ;\n",
        "  reg \\q#7 ;\n",
        "  reg \\q#8 ;\n",
        "  reg \\q#9 ;\n",
        "  wire \\#15s ;\n",
        "  // cell wires\n",
        "  wire \\#16 ;\n",
        "  // cells\n",
        "  assign \\#16 = ~\\rst ;\n",
        "  // set strobes\n",
        "  assign \\#9s = \\set & ~\\rst ;\n",
        "  assign \\#11s = \\#16 & ~\\#0 ;\n",
        "  assign \\#15s = \\rst & ~\\rst ;\n",
        "  // flip-flops\n",
    );
    assert!(text.contains(want), "state sections differ in\n{text}");
    // Declared before use: the first `always` comes after every declaration.
    let first_always = text.find("always").unwrap();
    for needle in [
        "wire \\#0 ",
        "wire \\#1 ",
        "reg \\q#9 ",
        "wire \\#16 ",
        "wire \\#15s ",
    ] {
        assert!(text.find(needle).unwrap() < first_always, "{needle}");
    }
}

#[test]
fn the_header_names_the_hnlf_identity() {
    let net = all_flops();
    let text = write_verilog(&net).unwrap();
    let id = hnl_flat::identity(&hnl_flat::write(&net).unwrap());
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("// hnl-verilog 1"));
    assert_eq!(lines.next(), Some(format!("// source {id}").as_str()));
    assert_eq!(lines.next(), Some("module \\all_flops ("));
}

#[test]
fn the_spec_counter_example() {
    let net = net_from(
        "hnlf 1 counter2 3 3 1 2 2 3 2\ni clk 1\ni rst 1\ni en 1\no q 2 5 6\n\
         f DFF_R 7 2 3\nf DFF_R 9 2 3\nc XOR2 5 4\nc AND2 5 4\nc XOR2 6 8\n\
         n 5 q 0\nn 6 q 1\nend\n",
    );
    let text = write_verilog(&net).unwrap();
    let body: String = text.lines().skip(2).map(|l| format!("{l}\n")).collect();
    assert_eq!(
        body,
        concat!(
            "module \\counter2 (\n",
            "  input wire \\clk ,\n",
            "  input wire \\rst ,\n",
            "  input wire \\en ,\n",
            "  output wire [1:0] \\q\n",
            ");\n",
            "  // flip-flop state\n",
            "  reg \\q#0 ;\n",
            "  reg \\q#1 ;\n",
            "  // cell wires\n",
            "  wire \\#7 ;\n",
            "  wire \\#8 ;\n",
            "  wire \\#9 ;\n",
            "  // cells\n",
            "  assign \\#7 = \\q#0 ^ \\en ;\n",
            "  assign \\#8 = \\q#0 & \\en ;\n",
            "  assign \\#9 = \\q#1 ^ \\#8 ;\n",
            "  // flip-flops\n",
            "  always @(posedge \\clk or posedge \\rst )\n",
            "    if (\\rst )\n",
            "      \\q#0 <= 1'b0;\n",
            "    else\n",
            "      \\q#0 <= \\#7 ;\n",
            "  always @(posedge \\clk or posedge \\rst )\n",
            "    if (\\rst )\n",
            "      \\q#1 <= 1'b0;\n",
            "    else\n",
            "      \\q#1 <= \\#9 ;\n",
            "  // outputs\n",
            "  assign \\q = {\\q#1 , \\q#0 };\n",
            "endmodule\n",
        )
    );
}

#[test]
fn literals_in_data_positions_and_outputs() {
    // y0 = BUF 0, y1 = NOT 1, y2 = AND2 (1, 0); outputs read ids 0, 1 and a cell.
    let net = net_from(
        "hnlf 1 lit 1 1 1 4 0 3 0\ni a 1\no o 4 0 1 2 5\nc BUF 0\nc NOT 1\nc AND2 1 0\nend\n",
    );
    let text = write_verilog(&net).unwrap();
    assert!(text.contains("  assign \\#3 = 1'b0;\n"), "{text}");
    assert!(text.contains("  assign \\#4 = ~1'b1;\n"), "{text}");
    assert!(text.contains("  assign \\#5 = 1'b1 & 1'b0;\n"), "{text}");
    assert!(
        text.contains("  assign \\o = {\\#5 , \\a , 1'b1, 1'b0};\n"),
        "{text}"
    );
    // A constant `?` select and a literal first operand take a space.
    let net = net_from("hnlf 1 m 1 1 1 1 0 1 0\ni a 1\no o 1 3\nc MUX2 0 2 1\nend\n");
    let text = write_verilog(&net).unwrap();
    assert!(
        text.contains("  assign \\#3 = 1'b1 ? \\a : 1'b0;\n"),
        "{text}"
    );
}

#[test]
fn a_design_with_no_ports_is_one_module_line() {
    let net = net_from("hnlf 1 nothing 0 0 0 0 0 0 0\nend\n");
    let text = write_verilog(&net).unwrap();
    assert!(text.ends_with("module \\nothing ;\nendmodule\n"), "{text}");
}

#[test]
fn only_outputs_and_only_inputs() {
    let net = net_from("hnlf 1 c 0 0 1 2 0 0 0\no y 2 1 0\nend\n");
    let text = write_verilog(&net).unwrap();
    assert!(
        text.ends_with(
            "module \\c (\n  output wire [1:0] \\y\n);\n  // outputs\n  assign \\y = {1'b0, 1'b1};\nendmodule\n"
        ),
        "{text}"
    );
    let net = net_from("hnlf 1 s 1 1 0 0 0 0 0\ni a 1\nend\n");
    let text = write_verilog(&net).unwrap();
    assert!(
        text.ends_with("module \\s (\n  input wire \\a\n);\nendmodule\n"),
        "{text}"
    );
}

#[test]
fn the_output_has_no_trailing_whitespace_tabs_or_blank_lines() {
    for net in [all_cells(), all_flops(), common::ingot4_top(8)] {
        let text = write_verilog(&net).unwrap();
        assert!(text.is_ascii());
        assert!(text.ends_with('\n') && !text.ends_with("\n\n"));
        assert!(!text.contains('\t') && !text.contains('\r'));
        for (n, line) in text.lines().enumerate() {
            assert!(!line.is_empty(), "blank line {}", n + 1);
            assert!(
                !line.ends_with(' '),
                "trailing space on line {}: {line:?}",
                n + 1
            );
        }
    }
}
