//! Tests for `hw_proof::boundary`: the structural claims `gate.single-clock-domain` and
//! `gate.reset.async-controls-state-independent`.
//!
//! The netlists here are built as in-memory values, not read from HNLF text, because the HNLF
//! reader already refuses some of the shapes under test; the point is that this checker refuses
//! them on its own and says why.  Each refusal test is a **sabotage control**: the good netlist
//! beside it passes, and a one-edit change makes it fail with a specific reason.

use hnl_flat::{Cell, CellKind, FlatNetlist, Flop, FlopKind, InputPort, OutputPort};
use hw_proof::boundary::{Pin, Source};
use hw_proof::{
    check_async_controls, check_boundary, check_single_clock, BoundaryRefusal, BoundaryReport,
};

fn input(name: &str, width: u32) -> InputPort {
    InputPort {
        name: name.to_string(),
        width,
    }
}

fn flop(kind: FlopKind, d: u32, clk: u32, r: Option<u32>, s: Option<u32>) -> Flop {
    Flop { kind, d, clk, r, s }
}

fn cell(kind: CellKind, ins: &[u32]) -> Cell {
    Cell {
        kind,
        ins: ins.to_vec(),
    }
}

/// Inputs `clk` (id 2), `rst` (id 3), `d` (id 4); one flop (id 5) `DFF_R`: D = d, CLK = clk,
/// R = rst. Output q reads the flop.
fn good() -> FlatNetlist {
    FlatNetlist {
        top: "good".to_string(),
        inputs: vec![input("clk", 1), input("rst", 1), input("d", 1)],
        outputs: vec![OutputPort {
            name: "q".to_string(),
            bits: vec![5],
        }],
        flops: vec![flop(FlopKind::DffR, 4, 2, Some(3), None)],
        cells: vec![],
        symbols: vec![],
    }
}

#[test]
fn a_clean_netlist_passes_both_checks() {
    let n = good();
    assert_eq!(
        check_single_clock(&n, "clk"),
        Ok(BoundaryReport {
            flops: 1,
            async_pins: 0
        })
    );
    assert_eq!(
        check_async_controls(&n, "rst"),
        Ok(BoundaryReport {
            flops: 1,
            async_pins: 1
        })
    );
    let (a, b) = check_boundary(&n, "clk", "rst").unwrap();
    assert!(!a.single_clock_vacuous() && !b.async_vacuous());
}

#[test]
fn a_reset_through_combinational_logic_of_the_reset_alone_passes() {
    // R = BUF(NOT(rst)) and a set tied to a constant.
    let mut n = good();
    n.flops[0] = flop(FlopKind::DffRs, 4, 2, Some(7), Some(1));
    n.cells = vec![cell(CellKind::Not, &[3]), cell(CellKind::Buf, &[6])];
    assert_eq!(check_async_controls(&n, "rst").unwrap().async_pins, 2);
}

#[test]
fn a_netlist_without_flops_passes_vacuously_and_needs_no_ports() {
    let n = FlatNetlist {
        top: "comb".to_string(),
        inputs: vec![input("a", 1)],
        outputs: vec![OutputPort {
            name: "y".to_string(),
            bits: vec![2],
        }],
        ..FlatNetlist::default()
    };
    let (a, b) = check_boundary(&n, "clk", "rst").unwrap();
    assert!(a.single_clock_vacuous() && b.async_vacuous());
}

#[test]
fn flops_without_asynchronous_pins_need_no_reset_port() {
    let mut n = good();
    n.inputs.remove(1); // no rst: d is now id 3, flop id 4
    n.flops = vec![flop(FlopKind::Dff, 3, 2, None, None)];
    n.outputs[0].bits = vec![4];
    let a = check_async_controls(&n, "rst").unwrap();
    assert_eq!(a.async_pins, 0);
    // The single-clock claim has a flop to look at; the async claim has nothing: vacuous per claim.
    assert!(!check_single_clock(&n, "clk")
        .unwrap()
        .single_clock_vacuous());
    assert!(a.async_vacuous());
}

// ---- sabotage controls for gate.single-clock-domain -------------------------------------

#[test]
fn control_a_gated_clock_is_refused() {
    // CLK = AND(clk, d): an AND on the clock.
    let mut n = good();
    n.cells = vec![cell(CellKind::And2, &[2, 4])];
    n.flops[0].clk = 6;
    let e = check_single_clock(&n, "clk").unwrap_err();
    assert_eq!(
        e,
        BoundaryRefusal::ClockNotTheInput {
            flop: 0,
            found: Source::Cell(0)
        }
    );
    assert!(e.to_string().contains("output of cell 0"));
}

#[test]
fn control_a_second_clock_input_is_refused() {
    let mut n = good();
    n.inputs.push(input("clk2", 1)); // id 5; the flop moves to id 6
    n.outputs[0].bits = vec![6];
    n.flops.push(flop(FlopKind::Dff, 4, 5, None, None));
    let e = check_single_clock(&n, "clk").unwrap_err();
    assert_eq!(
        e,
        BoundaryRefusal::ClockNotTheInput {
            flop: 1,
            found: Source::Input("clk2".to_string())
        }
    );
    assert!(e.to_string().contains("input clk2"));
}

#[test]
fn control_a_flop_clocked_from_another_flops_q_is_refused() {
    let mut n = good();
    n.flops.push(flop(FlopKind::Dff, 4, 5, None, None)); // CLK = flop 0's Q (id 5)
    let e = check_single_clock(&n, "clk").unwrap_err();
    assert_eq!(
        e,
        BoundaryRefusal::ClockNotTheInput {
            flop: 1,
            found: Source::Flop(0)
        }
    );
}

#[test]
fn a_constant_clock_is_refused() {
    let mut n = good();
    n.flops[0].clk = 0;
    assert_eq!(
        check_single_clock(&n, "clk"),
        Err(BoundaryRefusal::ClockNotTheInput {
            flop: 0,
            found: Source::Constant
        })
    );
}

#[test]
fn the_clock_may_not_be_read_as_data() {
    // By a cell (even one that drives nothing a flop uses).
    let mut n = good();
    n.cells = vec![cell(CellKind::Not, &[2])];
    assert_eq!(
        check_single_clock(&n, "clk"),
        Err(BoundaryRefusal::ClockUsedAsData {
            site: "cell",
            index: 0
        })
    );
    // By a flop's D pin.
    let mut n = good();
    n.flops[0].d = 2;
    assert!(matches!(
        check_single_clock(&n, "clk"),
        Err(BoundaryRefusal::ClockUsedAsData { index: 0, .. })
    ));
    // By a flop's asynchronous pin.
    let mut n = good();
    n.flops[0].r = Some(2);
    assert!(matches!(
        check_single_clock(&n, "clk"),
        Err(BoundaryRefusal::ClockUsedAsData { .. })
    ));
    // By an output.
    let mut n = good();
    n.outputs.push(OutputPort {
        name: "c".to_string(),
        bits: vec![2],
    });
    let e = check_single_clock(&n, "clk").unwrap_err();
    assert_eq!(
        e,
        BoundaryRefusal::ClockUsedAsData {
            site: "output",
            index: 1
        }
    );
    assert!(e.to_string().contains("read by output 1"));
}

#[test]
fn the_clock_port_must_exist_and_be_one_bit() {
    let n = good();
    assert!(matches!(
        check_single_clock(&n, "nope"),
        Err(BoundaryRefusal::PortMissing { role: "clock", .. })
    ));
    let mut wide = good();
    wide.inputs[0].width = 2; // clk[0], clk[1]; everything after shifts by one
    wide.flops[0] = flop(FlopKind::DffR, 5, 2, Some(4), None);
    wide.outputs[0].bits = vec![6];
    let e = check_single_clock(&wide, "clk").unwrap_err();
    assert!(matches!(e, BoundaryRefusal::PortNotOneBit { .. }));
    assert!(e.to_string().contains("not one bit wide"));
}

// ---- sabotage controls for gate.reset.async-controls-state-independent ------------------

#[test]
fn control_an_async_reset_driven_from_a_flop_is_refused() {
    // Flop 1's reset is flop 0's Q.
    let mut n = good();
    n.flops.push(flop(FlopKind::DffR, 4, 2, Some(5), None));
    let e = check_async_controls(&n, "rst").unwrap_err();
    assert_eq!(
        e,
        BoundaryRefusal::AsyncFromFlop {
            flop: 1,
            pin: Pin::R,
            source: Source::Flop(0)
        }
    );
    assert!(e.to_string().contains("a flop is in its cone"));
}

#[test]
fn control_a_flop_hidden_in_the_reset_cone_is_refused() {
    // R = OR(rst, Q0): combinational, but state-dependent.
    let mut n = good();
    n.flops.push(flop(FlopKind::DffR, 4, 2, Some(7), None));
    n.cells = vec![cell(CellKind::Or2, &[3, 5])];
    assert!(matches!(
        check_async_controls(&n, "rst"),
        Err(BoundaryRefusal::AsyncFromFlop { flop: 1, .. })
    ));
}

#[test]
fn control_an_async_reset_driven_from_a_data_input_is_refused() {
    // R = d.
    let mut n = good();
    n.flops[0].r = Some(4);
    let e = check_async_controls(&n, "rst").unwrap_err();
    assert_eq!(
        e,
        BoundaryRefusal::AsyncFromOtherInput {
            flop: 0,
            pin: Pin::R,
            source: Source::Input("d".to_string())
        }
    );
    assert!(e.to_string().contains("not the reset input"));
}

#[test]
fn a_data_input_mixed_into_the_reset_cone_is_refused() {
    // R = AND(rst, d): reaches the reset, but also a data input.
    let mut n = good();
    n.cells = vec![cell(CellKind::And2, &[3, 4])];
    n.flops[0].r = Some(6);
    assert!(matches!(
        check_async_controls(&n, "rst"),
        Err(BoundaryRefusal::AsyncFromOtherInput { .. })
    ));
}

#[test]
fn a_reset_derived_from_the_clock_is_refused() {
    let mut n = good();
    n.flops[0].r = Some(2);
    assert!(matches!(
        check_async_controls(&n, "rst"),
        Err(BoundaryRefusal::AsyncFromOtherInput { .. })
    ));
}

#[test]
fn the_set_pin_is_held_to_the_same_rule() {
    let mut n = good();
    n.flops[0] = flop(FlopKind::DffS, 4, 2, None, Some(4));
    let e = check_async_controls(&n, "rst").unwrap_err();
    assert!(matches!(
        e,
        BoundaryRefusal::AsyncFromOtherInput { pin: Pin::S, .. }
    ));
    assert!(e.to_string().contains("S pin"));
}

#[test]
fn a_multi_bit_input_is_named_with_its_bit() {
    let mut n = good();
    n.inputs[2].width = 2; // d[0] id 4, d[1] id 5; the flop is id 6
    n.outputs[0].bits = vec![6];
    n.flops[0].r = Some(5);
    let e = check_async_controls(&n, "rst").unwrap_err();
    assert_eq!(
        e,
        BoundaryRefusal::AsyncFromOtherInput {
            flop: 0,
            pin: Pin::R,
            source: Source::Input("d[1]".to_string())
        }
    );
}

#[test]
fn the_reset_port_must_exist_and_be_one_bit() {
    let n = good();
    assert!(matches!(
        check_async_controls(&n, "nope"),
        Err(BoundaryRefusal::PortMissing { role: "reset", .. })
    ));
    let mut wide = good();
    wide.inputs[1].width = 2;
    wide.flops[0] = flop(FlopKind::DffR, 5, 2, Some(3), None);
    wide.outputs[0].bits = vec![6];
    assert!(matches!(
        check_async_controls(&wide, "rst"),
        Err(BoundaryRefusal::PortNotOneBit { role: "reset", .. })
    ));
}

#[test]
fn check_boundary_reports_the_clock_refusal_first() {
    let mut n = good();
    n.flops[0].clk = 4;
    n.flops[0].r = Some(4);
    assert!(matches!(
        check_boundary(&n, "clk", "rst"),
        Err(BoundaryRefusal::ClockNotTheInput { .. })
    ));
}

// ---- malformed values are refused, never walked -----------------------------------------

#[test]
fn malformed_netlists_are_refused_not_walked() {
    let mut forward = good();
    forward.cells = vec![cell(CellKind::Not, &[6])]; // reads its own id
    let mut flop_pin = good();
    flop_pin.flops[0].d = 99;
    let mut out_bit = good();
    out_bit.outputs[0].bits = vec![99];
    for n in [forward, flop_pin, out_bit] {
        assert!(matches!(
            check_single_clock(&n, "clk"),
            Err(BoundaryRefusal::Malformed(_))
        ));
        assert!(matches!(
            check_async_controls(&n, "rst"),
            Err(BoundaryRefusal::Malformed(_))
        ));
    }
    assert!(BoundaryRefusal::Malformed("x")
        .to_string()
        .starts_with("malformed netlist"));
}

#[test]
fn every_message_is_one_line_of_printable_ascii() {
    let mut n = good();
    n.inputs[2].name = "d\u{1}\\".to_string();
    n.flops[0].r = Some(4);
    let msg = check_async_controls(&n, "rst").unwrap_err().to_string();
    assert!(msg.bytes().all(|b| (0x20..0x7f).contains(&b)), "{msg}");
    assert!(msg.contains("\\x01") && msg.contains("\\\\"));
}

#[test]
fn a_shared_cell_is_walked_once_and_a_clean_cone_is_remembered() {
    // Two flops share R = NOT(rst); a third cell reads both the shared cell and a constant.
    let mut n = good();
    n.flops.push(flop(FlopKind::DffR, 4, 2, Some(8), None));
    n.flops[0].r = Some(8);
    n.cells = vec![
        cell(CellKind::Not, &[3]),
        cell(CellKind::Buf, &[7]),
        cell(CellKind::And2, &[8, 1]),
    ];
    // ids: flops 5, 6; cells 7, 8, 9.
    assert_eq!(check_async_controls(&n, "rst").unwrap().async_pins, 2);
}

// ---- the tightened rule: a chain of BUF/NOT, nothing else ---------------------------------

#[test]
fn control_a_reconvergent_function_of_the_reset_is_refused() {
    // R = AND(rst, NOT rst): a function of the reset input alone (constant 0, but a glitch
    // generator in silicon), and not a BUF/NOT chain.
    let mut n = good();
    n.cells = vec![cell(CellKind::Not, &[3]), cell(CellKind::And2, &[3, 6])];
    n.flops[0].r = Some(7);
    let e = check_async_controls(&n, "rst").unwrap_err();
    assert_eq!(
        e,
        BoundaryRefusal::AsyncNotAChain {
            flop: 0,
            pin: Pin::R,
            cell: 1
        }
    );
    assert!(e.to_string().contains("not a single-input BUF or NOT"));
    assert!(e.to_string().contains("BUF/NOT chain"));
}

#[test]
fn control_a_two_input_cell_of_the_reset_and_a_constant_is_refused() {
    // OR(rst, 0) is logically rst, but it is not a chain: refused (the rule is structural).
    let mut n = good();
    n.cells = vec![cell(CellKind::Or2, &[3, 0])];
    n.flops[0].r = Some(6);
    assert!(matches!(
        check_async_controls(&n, "rst"),
        Err(BoundaryRefusal::AsyncNotAChain { cell: 0, .. })
    ));
    // The refusal is carried through a following chain.
    n.cells.push(cell(CellKind::Not, &[6]));
    n.flops[0].r = Some(7);
    assert!(matches!(
        check_async_controls(&n, "rst"),
        Err(BoundaryRefusal::AsyncNotAChain { cell: 0, .. })
    ));
}

#[test]
fn the_worse_reason_wins_when_a_cone_has_several() {
    // R = AND(AND(rst, NOT rst), d): a non-chain cell and a data input; the input is reported.
    let mut n = good();
    n.cells = vec![
        cell(CellKind::Not, &[3]),
        cell(CellKind::And2, &[3, 6]),
        cell(CellKind::And2, &[7, 4]),
    ];
    n.flops[0].r = Some(8);
    assert!(matches!(
        check_async_controls(&n, "rst"),
        Err(BoundaryRefusal::AsyncFromOtherInput { .. })
    ));
}

#[test]
fn a_constant_through_a_chain_and_a_long_inverting_chain_pass() {
    let mut n = good();
    n.flops[0] = flop(FlopKind::DffRs, 4, 2, Some(8), Some(7));
    n.cells = vec![
        cell(CellKind::Not, &[1]), // 6: constant
        cell(CellKind::Buf, &[6]), // 7: constant
        cell(CellKind::Not, &[3]), // 8: ~rst
        cell(CellKind::Buf, &[8]), // 9
        cell(CellKind::Not, &[9]), // 10: rst again
    ];
    n.flops[0].r = Some(10);
    assert_eq!(check_async_controls(&n, "rst").unwrap().async_pins, 2);
}

// ---- the same port cannot be both clock and reset ----------------------------------------

#[test]
fn control_one_port_as_clock_and_reset_is_refused() {
    let n = good();
    let e = check_boundary(&n, "clk", "clk").unwrap_err();
    assert_eq!(
        e,
        BoundaryRefusal::ClockIsReset {
            name: "clk".to_string()
        }
    );
    assert!(e.to_string().contains("same port clk"));
    // check_async_controls alone does not know the clock; documented: it treats the named port
    // as the reset input, so R = clk passes there (and check_single_clock refuses it instead).
    let mut m = good();
    m.flops[0].r = Some(2);
    assert!(check_async_controls(&m, "clk").is_ok());
    assert!(matches!(
        check_single_clock(&m, "clk"),
        Err(BoundaryRefusal::ClockUsedAsData { .. })
    ));
}

// ---- kind and arity mismatches are malformed ---------------------------------------------

#[test]
fn a_pin_that_does_not_match_the_flop_kind_is_malformed() {
    // DFF_R with no R; DFF with an R; DFF_R with a stray S.
    let mut missing = good();
    missing.flops[0].r = None;
    let mut stray_r = good();
    stray_r.flops[0] = flop(FlopKind::Dff, 4, 2, Some(3), None);
    let mut stray_s = good();
    stray_s.flops[0].s = Some(1);
    for n in [missing, stray_r, stray_s] {
        assert!(matches!(
            check_single_clock(&n, "clk"),
            Err(BoundaryRefusal::Malformed(_))
        ));
        assert!(matches!(
            check_async_controls(&n, "rst"),
            Err(BoundaryRefusal::Malformed(_))
        ));
    }
}

#[test]
fn a_cell_with_the_wrong_arity_is_malformed() {
    let mut n = good();
    n.cells = vec![cell(CellKind::And2, &[3])];
    assert!(matches!(
        check_single_clock(&n, "clk"),
        Err(BoundaryRefusal::Malformed(m)) if m.contains("number of inputs")
    ));
    n.cells = vec![cell(CellKind::Not, &[3, 3])];
    assert!(matches!(
        check_async_controls(&n, "rst"),
        Err(BoundaryRefusal::Malformed(_))
    ));
}
