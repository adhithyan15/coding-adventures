//! # `WriteOptions::strict_async` (spec 2.2)
//!
//! The strict option refuses any asynchronous pin that is not provably
//! glitch-free. The default accepts everything HNLF accepts, so the goldens
//! are unchanged.

mod common;

use common::{all_cells, all_flops, ingot4_top, net_from};
use hnl_flat::FlatNetlist;
use hnl_verilog::{write_verilog, write_verilog_with, Hazard, VerilogError, WriteOptions};

fn strict() -> WriteOptions {
    WriteOptions {
        strict_async: true,
        ..WriteOptions::default()
    }
}

fn refused(net: &FlatNetlist) -> VerilogError {
    write_verilog_with(net, &strict()).expect_err("strict must refuse")
}

fn accepted(net: &FlatNetlist) {
    let strict_text = write_verilog_with(net, &strict()).expect("strict accepts");
    // Strict only refuses; it never changes the text.
    assert_eq!(strict_text, write_verilog(net).unwrap());
}

#[test]
fn the_reviewers_glitch_example_is_refused_only_under_strict() {
    // R = AND2(NOT clk, x): constantly 0 in zero-delay HNLF terms only if
    // the inputs agree, but in an event simulator `x` and `clk` can race.
    // Ids: clk 2, x 3, d 4, flop 5, NOT 6, AND2 7.
    let net = net_from("hnlf 1 g 3 3 1 1 1 2 0\ni clk 1\ni x 1\ni d 1\no q 1 5\nf DFF_R 4 2 7\nc NOT 3\nc AND2 3 6\nend\n");
    assert!(write_verilog(&net).is_ok(), "the default accepts it");
    assert_eq!(
        refused(&net),
        VerilogError::AsyncNotHazardFree {
            flop: 5,
            pin: "R",
            why: Hazard::Cone
        }
    );
}

#[test]
fn an_input_a_not_of_an_input_a_buf_chain_and_ties_are_accepted() {
    // Q0 = 5 (inputs: clk 2, r 3, d 4).
    for (cells, r_id, n_cells) in [
        ("", 3, 0),                                    // a bare input
        ("c NOT 3\n", 5 + 1, 1),                       // NOT of an input
        ("c NOT 3\nc BUF 6\nc NOT 7\n", 5 + 1 + 2, 3), // a chain
        ("", 0, 0),                                    // tie to 0
        ("", 1, 0),                                    // tie to 1
        ("c NOT 1\n", 5 + 1, 1),                       // an inverted tie
    ] {
        let text = format!(
            "hnlf 1 t 3 3 1 1 1 {n_cells} 0\ni clk 1\ni r 1\ni d 1\no q 1 5\nf DFF_R 4 2 {r_id}\n{cells}end\n"
        );
        accepted(&net_from(&text));
    }
}

#[test]
fn a_wide_cell_on_a_pin_is_refused_and_names_the_pin() {
    // (HNLF itself refuses a flop output on R or S, spec 1.4, so the only
    // way to a hazard is a cell.)
    // An unused AND cell elsewhere does not matter: only the pins are walked.
    let net = net_from("hnlf 1 t 4 4 1 1 1 1 0\ni clk 1\ni r 1\ni s 1\ni d 1\no q 1 6\nf DFF_RS 5 2 3 4\nc AND2 3 4\nend\n");
    accepted(&net);
    // DFF_RS whose S is an AND of two inputs: the pin named is S, and R
    // (a plain input) is not blamed.
    let net = net_from("hnlf 1 t 4 4 1 1 1 1 0\ni clk 1\ni r 1\ni s 1\ni d 1\no q 1 6\nf DFF_RS 5 2 3 7\nc AND2 3 4\nend\n");
    match refused(&net) {
        VerilogError::AsyncNotHazardFree {
            flop: 6, pin: "S", ..
        } => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_cell_with_a_cycle_free_but_deep_chain_is_followed_to_its_input() {
    // 300 NOTs in a row from one input: still hazard-free, and the walk is
    // bounded by the cell count.
    let n = 300;
    let mut cells = String::new();
    for j in 0..n {
        let src = if j == 0 { 3 } else { 5 + j };
        cells.push_str(&format!("c NOT {src}\n"));
    }
    let text = format!(
        "hnlf 1 t 3 3 1 1 1 {n} 0\ni clk 1\ni r 1\ni d 1\no q 1 5\nf DFF_R 4 2 {}\n{cells}end\n",
        5 + n
    );
    accepted(&net_from(&text));
}

#[test]
fn dff_rs_with_r_and_s_from_the_same_input_bit_is_refused() {
    // Same id directly (the all_flops netlist has such a flop).
    let net =
        net_from("hnlf 1 t 3 3 1 1 1 0 0\ni clk 1\ni r 1\ni d 1\no q 1 5\nf DFF_RS 4 2 3 3\nend\n");
    assert_eq!(
        refused(&net),
        VerilogError::AsyncNotHazardFree {
            flop: 5,
            pin: "S",
            why: Hazard::SharedSource
        }
    );
    // Same input bit through an inverter: still one input change releases
    // both.
    let net = net_from(
        "hnlf 1 t 3 3 1 1 1 1 0\ni clk 1\ni r 1\ni d 1\no q 1 5\nf DFF_RS 4 2 3 6\nc NOT 3\nend\n",
    );
    assert!(matches!(
        refused(&net),
        VerilogError::AsyncNotHazardFree {
            why: Hazard::SharedSource,
            ..
        }
    ));
    // Two different inputs, or a tie and an input, are fine.
    accepted(&net_from(
        "hnlf 1 t 4 4 1 1 1 0 0\ni clk 1\ni r 1\ni s 1\ni d 1\no q 1 6\nf DFF_RS 5 2 3 4\nend\n",
    ));
    accepted(&net_from(
        "hnlf 1 t 3 3 1 1 1 0 0\ni clk 1\ni r 1\ni d 1\no q 1 5\nf DFF_RS 4 2 3 0\nend\n",
    ));
    accepted(&net_from(
        "hnlf 1 t 3 3 1 1 1 0 0\ni clk 1\ni r 1\ni d 1\no q 1 5\nf DFF_RS 4 2 0 1\nend\n",
    ));
}

#[test]
fn the_default_leaves_every_corpus_netlist_accepted() {
    assert!(!WriteOptions::default().strict_async);
    for net in [all_flops(), all_cells()] {
        write_verilog(&net).unwrap();
    }
    // `all_flops` has a DFF_RS with R = S = the same id and a reset from a
    // cell that is a NOT of an input; the first is what strict refuses.
    assert!(matches!(
        refused(&all_flops()),
        VerilogError::AsyncNotHazardFree { .. }
    ));
    // `all_cells` has no flops, so there is nothing to refuse.
    accepted(&all_cells());
}

#[test]
fn the_ingot4_tops_pass_strict_mode() {
    for w in [8usize, 12] {
        accepted(&ingot4_top(w));
    }
}
