//! CWE-20 (improper input validation) for the HNL simulator.
//!
//! Two untrusted surfaces: the netlist (structure, cell types, clocking) and
//! the caller's arguments (names, widths, values, lane indices).  Every test
//! asserts a clean `Err` or a documented result: never a panic.  Tests whose
//! name starts `observed_` pin surprising-but-harmless behaviour; the README
//! lists them as `OBSERVED:`.

mod common;

use common::*;
use gate_netlist_format::{Direction, Net, NetSlice, Netlist, Port};
use hardware_vm::hnl::{HnlError, HnlSimulator, HnlSimulator64};

fn build(nl: &Netlist) -> Result<HnlSimulator, HnlError> {
    HnlSimulator::new(nl)
}

// ---------------------------------------------------------------------------
// Unknown names
// ---------------------------------------------------------------------------

#[test]
fn cwe20_unknown_port_and_net_names_are_clean_errors() {
    let mut sim = build(&counter()).unwrap();
    assert!(matches!(
        sim.set_input("nope", 1),
        Err(HnlError::UnknownSignal(_))
    ));
    assert!(matches!(
        sim.set_input("", 1),
        Err(HnlError::UnknownSignal(_))
    ));
    assert!(matches!(
        sim.set_input_lanes("nope", &[false]),
        Err(HnlError::UnknownSignal(_))
    ));
    assert!(matches!(sim.tick("nope"), Err(HnlError::UnknownSignal(_))));
    assert!(matches!(sim.read("nope"), Err(HnlError::UnknownSignal(_))));
    assert!(matches!(
        sim.read_lanes("nope"),
        Err(HnlError::UnknownSignal(_))
    ));
    assert!(matches!(
        sim.read_lane("nope", 0),
        Err(HnlError::UnknownSignal(_))
    ));
    // lookups are exact: case and whitespace matter
    assert!(sim.read("Q").is_err());
    assert!(sim.read("q ").is_err());
    assert!(sim.read(" q").is_err());
}

#[test]
fn cwe20_unknown_flop_names_leave_the_state_untouched() {
    let mut sim = build(&counter()).unwrap();
    for _ in 0..3 {
        sim.tick("clk").unwrap();
    }
    let before = sim.state();
    // one good name followed by one bad: all-or-nothing
    let err = sim
        .load_state_named(&[("ff0", false), ("ghost", true)])
        .unwrap_err();
    assert!(matches!(err, HnlError::UnknownSignal(_)), "{err}");
    assert_eq!(sim.state(), before, "a failed load must not half-apply");
    // flop names are not signal names and vice versa
    assert!(sim.load_state_named(&[("q", true)]).is_err());
    assert!(sim.read("ff0").is_err());
}

#[test]
fn cwe20_direction_misuse_is_a_clean_error() {
    let mut sim = build(&counter()).unwrap();
    // an output port is not an input
    assert!(matches!(
        sim.set_input("q", 1),
        Err(HnlError::NotAnInput(_))
    ));
    assert!(matches!(
        sim.set_input_lanes("q", &[false; 4]),
        Err(HnlError::NotAnInput(_))
    ));
    // an internal net is neither an input nor a port
    assert!(matches!(
        sim.set_input("d", 1),
        Err(HnlError::UnknownPort(_))
    ));
    assert!(matches!(
        sim.set_input_lanes("c1", &[false]),
        Err(HnlError::UnknownPort(_))
    ));
    // nets can be read, though (debug visibility)
    assert!(sim.read("d").is_ok());
}

// ---------------------------------------------------------------------------
// Widths and values
// ---------------------------------------------------------------------------

#[test]
fn cwe20_values_that_do_not_fit_are_rejected_before_any_effect() {
    let mut sim = build(&counter()).unwrap();
    for _ in 0..5 {
        sim.tick("clk").unwrap();
    }
    let before = (sim.state(), sim.read("q").unwrap());
    for v in [2u64, 3, 255, u64::MAX, 1 << 63] {
        let err = sim.set_input("clk", v).unwrap_err();
        assert!(matches!(err, HnlError::ValueOverflow { .. }), "{err}");
    }
    assert_eq!((sim.state(), sim.read("q").unwrap()), before);
}

#[test]
fn cwe20_wrong_lane_vector_lengths_are_rejected() {
    let mut sim = HnlSimulator::new(&counter()).unwrap();
    for bad in [0usize, 2, 3, 5, 1000] {
        let v = vec![false; bad];
        assert!(
            matches!(sim.set_input_lanes("clk", &v), Err(HnlError::BadLane(_))),
            "{bad}"
        );
    }
    let mut sim = HnlSimulator64::new(&counter()).unwrap();
    assert!(sim.set_input_lanes("clk", &[]).is_err());
    assert!(sim.set_input_lanes("clk", &[0, 0]).is_err());
}

#[test]
fn cwe20_state_vectors_of_the_wrong_length_are_rejected() {
    let mut sim = build(&counter()).unwrap();
    for n in [0usize, 1, 3, 5, 100] {
        let v = vec![true; n];
        assert!(
            matches!(sim.load_state(&v), Err(HnlError::BadLane(_))),
            "len {n}"
        );
    }
    assert!(sim.load_state(&[true; 4]).is_ok());
    assert_eq!(sim.read("q").unwrap(), 0b1111);
}

#[test]
fn cwe20_wide_ports_cannot_be_used_as_u64() {
    let top = module(
        "wide",
        vec![input("a", 65), output("y", 65)],
        vec![],
        (0..65)
            .map(|i| g(&format!("b{i}"), "BUF", &[("A", "a", i), ("Y", "y", i)]))
            .collect(),
    );
    let mut sim = build(&netlist(top)).unwrap();
    assert!(matches!(
        sim.set_input("a", 1),
        Err(HnlError::WidthTooLarge { width: 65, .. })
    ));
    assert!(matches!(
        sim.read("y"),
        Err(HnlError::WidthTooLarge { width: 65, .. })
    ));
    assert!(matches!(
        sim.read_lane("y", 0),
        Err(HnlError::WidthTooLarge { .. })
    ));
    // ...but the lane-word interface handles any width.
    let mut lanes = vec![false; 65];
    lanes[64] = true;
    sim.set_input_lanes("a", &lanes).unwrap();
    assert_eq!(sim.read_lanes("y").unwrap(), lanes);
}

#[test]
fn cwe20_tick_requires_a_one_bit_input() {
    let top = module(
        "m",
        vec![input("clk", 1), input("bus", 2), output("o", 1)],
        vec![],
        vec![g(
            "f",
            "DFF",
            &[("D", "bus", 0), ("CLK", "clk", 0), ("Q", "o", 0)],
        )],
    );
    let mut sim = build(&netlist(top)).unwrap();
    assert!(
        matches!(sim.tick("bus"), Err(HnlError::BadClock(_))),
        "2-bit input"
    );
    assert!(
        matches!(sim.tick("o"), Err(HnlError::BadClock(_))),
        "output"
    );
    assert!(sim.tick("clk").is_ok());
}

// ---------------------------------------------------------------------------
// Clocks that are not top-level inputs
// ---------------------------------------------------------------------------

#[test]
fn cwe20_clock_from_a_gate_or_a_flop_is_rejected() {
    // gated clock: CLK = AND2(clk, en)
    let gated = module(
        "m",
        vec![
            input("clk", 1),
            input("en", 1),
            input("d", 1),
            output("q", 1),
        ],
        vec![Net::new("gclk", 1)],
        vec![
            g(
                "ga",
                "AND2",
                &[("A", "clk", 0), ("B", "en", 0), ("Y", "gclk", 0)],
            ),
            g(
                "f",
                "DFF",
                &[("D", "d", 0), ("CLK", "gclk", 0), ("Q", "q", 0)],
            ),
        ],
    );
    match build(&netlist(gated)) {
        Err(HnlError::DerivedClock { instance }) => assert_eq!(instance, "f"),
        other => panic!("{other:?}"),
    }
    // divided clock: CLK = Q of another flop
    let divided = module(
        "m",
        vec![input("clk", 1), input("d", 1), output("q", 1)],
        vec![Net::new("div", 1)],
        vec![
            g(
                "f0",
                "DFF",
                &[("D", "div", 0), ("CLK", "clk", 0), ("Q", "div", 0)],
            ),
            g(
                "f1",
                "DFF",
                &[("D", "d", 0), ("CLK", "div", 0), ("Q", "q", 0)],
            ),
        ],
    );
    assert!(matches!(
        build(&netlist(divided)),
        Err(HnlError::DerivedClock { .. })
    ));
    // clock tied to a constant
    let tied = module(
        "m",
        vec![input("d", 1), output("q", 1)],
        vec![Net::new("one", 1)],
        vec![
            g("c", "CONST_1", &[("Y", "one", 0)]),
            g(
                "f",
                "DFF",
                &[("D", "d", 0), ("CLK", "one", 0), ("Q", "q", 0)],
            ),
        ],
    );
    assert!(matches!(
        build(&netlist(tied)),
        Err(HnlError::DerivedClock { .. })
    ));
}

#[test]
fn cwe20_clock_wired_to_an_output_port_is_rejected() {
    let top = module(
        "m",
        vec![input("d", 1), output("oclk", 1), output("q", 1)],
        vec![Net::new("one", 1)],
        vec![
            g("c", "CONST_1", &[("Y", "oclk", 0)]),
            g(
                "f",
                "DFF",
                &[("D", "d", 0), ("CLK", "oclk", 0), ("Q", "q", 0)],
            ),
        ],
    );
    assert!(matches!(
        build(&netlist(top)),
        Err(HnlError::DerivedClock { .. })
    ));
}

#[test]
fn cwe20_several_clock_ports_and_a_clock_bit_of_a_bus_work() {
    let top = module(
        "m",
        vec![
            input("clks", 2),
            input("d", 1),
            output("a", 1),
            output("b", 1),
        ],
        vec![],
        vec![
            g(
                "fa",
                "DFF",
                &[("D", "d", 0), ("CLK", "clks", 0), ("Q", "a", 0)],
            ),
            g(
                "fb",
                "DFF",
                &[("D", "d", 0), ("CLK", "clks", 1), ("Q", "b", 0)],
            ),
        ],
    );
    let mut sim = build(&netlist(top)).unwrap();
    sim.set_input("d", 1).unwrap();
    sim.set_input("clks", 0b01).unwrap(); // rising edge on bit 0 only
    assert_eq!((sim.read("a").unwrap(), sim.read("b").unwrap()), (1, 0));
    sim.set_input("clks", 0b11).unwrap(); // bit 1 rises, bit 0 already high
    assert_eq!((sim.read("a").unwrap(), sim.read("b").unwrap()), (1, 1));
}

// ---------------------------------------------------------------------------
// Unsupported cells and ports
// ---------------------------------------------------------------------------

#[test]
fn cwe20_dlatch_tbuf_and_inout_are_unsupported_not_panics() {
    let latch = module(
        "m",
        vec![input("d", 1), input("e", 1), output("q", 1)],
        vec![],
        vec![g(
            "l",
            "DLATCH",
            &[("D", "d", 0), ("EN", "e", 0), ("Q", "q", 0)],
        )],
    );
    assert!(matches!(
        build(&netlist(latch)),
        Err(HnlError::Unsupported(_) | HnlError::Invalid(_))
    ));
    let tbuf = module(
        "m",
        vec![input("a", 1), input("en", 1), output("y", 1)],
        vec![],
        vec![g(
            "t",
            "TBUF",
            &[("A", "a", 0), ("OE", "en", 0), ("Y", "y", 0)],
        )],
    );
    assert!(matches!(
        build(&netlist(tbuf)),
        Err(HnlError::Unsupported(_) | HnlError::Invalid(_))
    ));
    let inout = module(
        "m",
        vec![Port::new("pad", Direction::Inout, 1), output("y", 1)],
        vec![],
        vec![g("b", "BUF", &[("A", "pad", 0), ("Y", "y", 0)])],
    );
    assert!(matches!(
        build(&netlist(inout)),
        Err(HnlError::Unsupported(_) | HnlError::Invalid(_))
    ));
}

#[test]
fn cwe20_dlatch_and_tbuf_are_unsupported_by_the_simulator_itself() {
    // These netlists are structurally VALID (flatten + validate accept them),
    // so the refusal must come from the simulator, naming the cell type.
    let latch = netlist(module(
        "m",
        vec![input("d", 1), input("en", 1), output("q", 1)],
        vec![],
        vec![g(
            "l",
            "DLATCH",
            &[("D", "d", 0), ("EN", "en", 0), ("Q", "q", 0)],
        )],
    ));
    assert!(latch.flatten().unwrap().validate().ok());
    match build(&latch) {
        Err(HnlError::Unsupported(m)) => assert!(m.contains("DLATCH"), "{m}"),
        other => panic!("{other:?}"),
    }
    let tbuf = netlist(module(
        "m",
        vec![input("a", 1), input("oe", 1), output("y", 1)],
        vec![],
        vec![g(
            "t",
            "TBUF",
            &[("A", "a", 0), ("OE", "oe", 0), ("Y", "y", 0)],
        )],
    ));
    assert!(tbuf.flatten().unwrap().validate().ok());
    match build(&tbuf) {
        Err(HnlError::Unsupported(m)) => assert!(m.contains("TBUF"), "{m}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn cwe20_unknown_cell_types_are_rejected() {
    let top = module(
        "m",
        vec![input("a", 1), output("y", 1)],
        vec![],
        vec![g("u", "FANCY_CELL_9000", &[("A", "a", 0), ("Y", "y", 0)])],
    );
    assert!(build(&netlist(top)).is_err());
}

// ---------------------------------------------------------------------------
// Combinational loops and structural lies
// ---------------------------------------------------------------------------

#[test]
fn cwe20_combinational_loops_are_rejected() {
    // self loop through one gate
    let selfloop = module(
        "m",
        vec![output("y", 1)],
        vec![],
        vec![g("n", "NOT", &[("A", "y", 0), ("Y", "y", 0)])],
    );
    assert!(build(&netlist(selfloop)).is_err());
    // two-gate ring
    let ring = module(
        "m",
        vec![output("y", 1)],
        vec![Net::new("w", 1)],
        vec![
            g("n1", "NOT", &[("A", "w", 0), ("Y", "y", 0)]),
            g("n2", "NOT", &[("A", "y", 0), ("Y", "w", 0)]),
        ],
    );
    assert!(build(&netlist(ring)).is_err());
    // a loop broken by a flop is NOT a combinational loop
    let ok = module(
        "m",
        vec![input("clk", 1), output("q", 1)],
        vec![Net::new("d", 1)],
        vec![
            g("n", "NOT", &[("A", "q", 0), ("Y", "d", 0)]),
            g(
                "f",
                "DFF",
                &[("D", "d", 0), ("CLK", "clk", 0), ("Q", "q", 0)],
            ),
        ],
    );
    let mut sim = build(&netlist(ok)).unwrap();
    for i in 1..=4u64 {
        sim.tick("clk").unwrap();
        assert_eq!(sim.read("q").unwrap(), i % 2);
    }
}

#[test]
fn cwe20_multiple_drivers_and_undriven_inputs_are_rejected() {
    let two = module(
        "m",
        vec![input("a", 1), input("b", 1), output("y", 1)],
        vec![],
        vec![
            g("u1", "BUF", &[("A", "a", 0), ("Y", "y", 0)]),
            g("u2", "BUF", &[("A", "b", 0), ("Y", "y", 0)]),
        ],
    );
    assert!(matches!(build(&netlist(two)), Err(HnlError::Invalid(_))));
    let undriven = module(
        "m",
        vec![output("y", 1)],
        vec![Net::new("floating", 1)],
        vec![g("u", "BUF", &[("A", "floating", 0), ("Y", "y", 0)])],
    );
    assert!(matches!(
        build(&netlist(undriven)),
        Err(HnlError::Invalid(_))
    ));
}

#[test]
fn cwe20_missing_pins_and_dangling_nets_are_clean_errors() {
    let missing_pin = module(
        "m",
        vec![input("a", 1), output("y", 1)],
        vec![],
        vec![g("u", "AND2", &[("A", "a", 0), ("Y", "y", 0)])], // no B
    );
    assert!(build(&netlist(missing_pin)).is_err());
    let unknown_net = module(
        "m",
        vec![input("a", 1), output("y", 1)],
        vec![],
        vec![g("u", "BUF", &[("A", "ghost", 0), ("Y", "y", 0)])],
    );
    assert!(build(&netlist(unknown_net)).is_err());
    let no_flop_clock = module(
        "m",
        vec![input("d", 1), output("q", 1)],
        vec![],
        vec![g("f", "DFF", &[("D", "d", 0), ("Q", "q", 0)])], // no CLK
    );
    assert!(build(&netlist(no_flop_clock)).is_err());
}

#[test]
fn cwe20_bit_indices_past_the_end_of_a_net_never_alias_or_panic() {
    // The simulator indexes `vals` with `net offset + bit`; a bit past the
    // net's width would silently read the NEXT signal.  Validation must stop
    // it (or the simulator must): either way the result is an `Err`.
    for bad_bit in [1u32, 2, 63, 1_000, u32::MAX] {
        let top = module(
            "m",
            vec![input("a", 1), input("b", 1), output("y", 1)],
            vec![],
            vec![g("u", "BUF", &[("A", "a", bad_bit), ("Y", "y", 0)])],
        );
        assert!(build(&netlist(top)).is_err(), "bit {bad_bit}");
        let out_of_range_out = module(
            "m",
            vec![input("a", 1), output("y", 1), output("z", 1)],
            vec![],
            vec![g("u", "BUF", &[("A", "a", 0), ("Y", "y", bad_bit)])],
        );
        assert!(
            build(&netlist(out_of_range_out)).is_err(),
            "out bit {bad_bit}"
        );
    }
}

#[test]
fn cwe20_empty_and_extra_bit_lists_are_handled() {
    // an empty bit list on a pin
    let mut inst = g("u", "BUF", &[("Y", "y", 0)]);
    inst = inst.connect(
        "A",
        NetSlice {
            net: "a".into(),
            bits: vec![],
        },
    );
    let top = module("m", vec![input("a", 1), output("y", 1)], vec![], vec![inst]);
    assert!(build(&netlist(top)).is_err());
    // two bits on a 1-bit pin (width mismatch: R5)
    let mut inst = g("u", "BUF", &[("Y", "y", 0)]);
    inst = inst.connect(
        "A",
        NetSlice {
            net: "a".into(),
            bits: vec![0, 1],
        },
    );
    let top = module("m", vec![input("a", 2), output("y", 1)], vec![], vec![inst]);
    assert!(build(&netlist(top)).is_err());
}

#[test]
fn cwe20_empty_designs_are_fine() {
    let nl = netlist(module("empty", vec![], vec![], vec![]));
    let mut sim = build(&nl).unwrap();
    assert_eq!((sim.cell_count(), sim.flop_count()), (0, 0));
    assert!(sim.flop_names().is_empty() && sim.state().is_empty());
    sim.load_state(&[]).unwrap();
    sim.load_state_named(&[]).unwrap();
    assert!(sim.read("x").is_err());
}

#[test]
fn cwe20_unknown_top_and_empty_names_are_errors_not_panics() {
    let mut nl = Netlist::new("ghost");
    nl.modules
        .insert("real".into(), module("real", vec![], vec![], vec![]));
    assert!(matches!(build(&nl), Err(HnlError::Netlist(_))));
    // the empty string is a legal (if silly) name and stays inert
    let top = module(
        "",
        vec![input("", 1), output("y", 1)],
        vec![],
        vec![g("", "BUF", &[("A", "", 0), ("Y", "y", 0)])],
    );
    if let Ok(mut sim) = build(&netlist(top)) {
        sim.set_input("", 1).unwrap();
        assert_eq!(sim.read("y").unwrap(), 1);
    }
}

// ---------------------------------------------------------------------------
// Asynchronous feedback that never settles
// ---------------------------------------------------------------------------

/// Two flops whose R/S pins make each a transparent latch of the other with
/// an odd number of inversions: A follows NOT B, B follows A.  A ring
/// oscillator made of asynchronous pins.
fn async_oscillator() -> Netlist {
    netlist(module(
        "osc",
        vec![input("clk", 1), output("qa", 1), output("qb", 1)],
        vec![Net::new("nb", 1), Net::new("na", 1)],
        vec![
            g("inv_b", "NOT", &[("A", "qb", 0), ("Y", "nb", 0)]),
            g("inv_a", "NOT", &[("A", "qa", 0), ("Y", "na", 0)]),
            // A: R = qb, S = NOT qb  =>  A follows NOT qb
            g(
                "fa",
                "DFF_RS",
                &[
                    ("D", "qa", 0),
                    ("CLK", "clk", 0),
                    ("R", "qb", 0),
                    ("S", "nb", 0),
                    ("Q", "qa", 0),
                ],
            ),
            // B: R = NOT qa, S = qa  =>  B follows qa
            g(
                "fb",
                "DFF_RS",
                &[
                    ("D", "qb", 0),
                    ("CLK", "clk", 0),
                    ("R", "na", 0),
                    ("S", "qa", 0),
                    ("Q", "qb", 0),
                ],
            ),
        ],
    ))
}

#[test]
fn cwe20_async_feedback_through_flop_state_is_rejected_at_construction() {
    // R/S that depend on a flop output are the source of order-dependent,
    // glitch-latching behaviour (and, before, of oscillation); the
    // state-independent-controls rule rejects them up front.
    match build(&async_oscillator()) {
        Err(HnlError::Unsupported(m)) => {
            assert!(m.contains("depends on flop state"), "{m}");
            assert!(m.contains("HNLF"), "{m}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_rejected_argument_never_changes_the_simulator() {
    // Every argument error is detected before anything is written, so a
    // failed call leaves inputs, nets and flops exactly as they were (this
    // replaces the old "after Unstable the input stays applied" observation:
    // there is no half-applied failure left to observe).
    let mut sim = build(&counter()).unwrap();
    for _ in 0..5 {
        sim.tick("clk").unwrap();
    }
    let before = (
        sim.state(),
        sim.read("q").unwrap(),
        sim.read("rst").unwrap(),
    );
    assert!(sim.set_input("rst", 2).is_err()); // overflow
    assert!(sim.set_input("q", 0).is_err()); // output port
    assert!(sim.set_input("nope", 0).is_err()); // unknown
    assert!(sim.set_input_lanes("rst", &[]).is_err()); // wrong lane count
    assert!(sim.tick("q").is_err()); // not a clock
    assert!(sim.load_state(&[true]).is_err()); // wrong length
    assert!(sim.load_state_named(&[("zz", true)]).is_err()); // unknown flop
    let after = (
        sim.state(),
        sim.read("q").unwrap(),
        sim.read("rst").unwrap(),
    );
    assert_eq!(before, after);
}

// ---------------------------------------------------------------------------
// Several independent clocks
// ---------------------------------------------------------------------------

#[test]
fn cwe20_an_edge_on_one_clock_port_never_clocks_flops_on_another() {
    let top = module(
        "m",
        vec![
            input("ck1", 1),
            input("ck2", 1),
            input("d", 1),
            output("a", 1),
            output("b", 1),
        ],
        vec![],
        vec![
            g(
                "fa",
                "DFF",
                &[("D", "d", 0), ("CLK", "ck1", 0), ("Q", "a", 0)],
            ),
            g(
                "fb",
                "DFF",
                &[("D", "d", 0), ("CLK", "ck2", 0), ("Q", "b", 0)],
            ),
        ],
    );
    let mut sim = build(&netlist(top)).unwrap();
    sim.set_input("d", 1).unwrap();
    sim.tick("ck1").unwrap();
    assert_eq!((sim.read("a").unwrap(), sim.read("b").unwrap()), (1, 0));
    sim.set_input("d", 0).unwrap();
    sim.tick("ck2").unwrap();
    assert_eq!((sim.read("a").unwrap(), sim.read("b").unwrap()), (1, 0));
}

#[test]
fn cwe20_cwe400_a_long_async_chain_is_rejected_not_iterated() {
    // 7,100 flops each set by the previous flop's Q: state-dependent
    // controls, rejected in one linear pass at construction (it used to cost
    // 7,100 settle passes).
    match build(&async_chain(7_100)) {
        Err(HnlError::Unsupported(m)) => assert!(m.contains("flip-flop"), "{m}"),
        other => panic!("{other:?}"),
    }
}
