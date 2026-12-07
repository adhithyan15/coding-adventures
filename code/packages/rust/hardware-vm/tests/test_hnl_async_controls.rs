//! Regression tests for the state-independent asynchronous-controls rule
//! (HNLF s1.4, VER18 s3.5) and the review findings that led to it.
//!
//! M1: a flop held in reset leaked `D` (at an edge) or a loaded value (in
//! `load_state`) into `Q`; another flop's sticky set/reset then latched the
//! transient, so the result depended on evaluation order.  The fix is the
//! rule "R and S are functions of constants and non-clock primary inputs",
//! checked in `new`, plus masking `R`/`S` wherever `Q` is written.

mod common;

use common::*;
use gate_netlist_format::Net;
use hardware_vm::hnl::{HnlError, HnlSimulator, HnlSimulator64, Lane};
use std::cell::Cell;
use std::ops::{BitAnd, BitOr, BitXor, Not};
use std::panic::{catch_unwind, AssertUnwindSafe};

fn unsupported(nl: &gate_netlist_format::Netlist, needle: &str) {
    match HnlSimulator::new(nl) {
        Err(HnlError::Unsupported(m)) => assert!(m.contains(needle), "{m}"),
        other => panic!("expected Unsupported({needle}), got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// M1 reproducers: every ordering is now rejected at construction
// ---------------------------------------------------------------------------

/// A: DFF_R, D = 1, R = rst.  B: DFF_S, D = 0, S = Q_A (directly or through
/// a BUF).  Previously `rst=1; tick` set qb in 3 of 4 orderings.
fn glitch(via_buf: bool, b_first: bool) -> gate_netlist_format::Netlist {
    let s_net = if via_buf { "n" } else { "qa" };
    let a = g(
        "A",
        "DFF_R",
        &[
            ("D", "one", 0),
            ("CLK", "clk", 0),
            ("R", "rst", 0),
            ("Q", "qa", 0),
        ],
    );
    let b = g(
        "B",
        "DFF_S",
        &[
            ("D", "zero", 0),
            ("CLK", "clk", 0),
            ("S", s_net, 0),
            ("Q", "qb", 0),
        ],
    );
    let mut inst = if b_first { vec![b, a] } else { vec![a, b] };
    inst.push(g("c1", "CONST_1", &[("Y", "one", 0)]));
    inst.push(g("c0", "CONST_0", &[("Y", "zero", 0)]));
    let mut nets = vec![Net::new("one", 1), Net::new("zero", 1)];
    if via_buf {
        nets.push(Net::new("n", 1));
        inst.push(g("bf", "BUF", &[("A", "qa", 0), ("Y", "n", 0)]));
    }
    netlist(module(
        "t",
        vec![
            input("clk", 1),
            input("rst", 1),
            output("qa", 1),
            output("qb", 1),
        ],
        nets,
        inst,
    ))
}

#[test]
fn m1_set_driven_by_another_flops_q_is_rejected_in_all_four_orderings() {
    for via_buf in [false, true] {
        for b_first in [false, true] {
            unsupported(&glitch(via_buf, b_first), "depends on flop state");
        }
    }
}

#[test]
fn m1_mirror_reset_driven_by_not_q_of_a_set_held_flop_is_rejected() {
    // A: DFF_S held set by input `hold`; B: DFF_R whose R = NOT(Q_A).
    for b_first in [false, true] {
        let a = g(
            "A",
            "DFF_S",
            &[
                ("D", "zero", 0),
                ("CLK", "clk", 0),
                ("S", "hold", 0),
                ("Q", "qa", 0),
            ],
        );
        let b = g(
            "B",
            "DFF_R",
            &[
                ("D", "one", 0),
                ("CLK", "clk", 0),
                ("R", "nqa", 0),
                ("Q", "qb", 0),
            ],
        );
        let mut inst = if b_first { vec![b, a] } else { vec![a, b] };
        inst.push(g("c1", "CONST_1", &[("Y", "one", 0)]));
        inst.push(g("c0", "CONST_0", &[("Y", "zero", 0)]));
        inst.push(g("inv", "NOT", &[("A", "qa", 0), ("Y", "nqa", 0)]));
        let nl = netlist(module(
            "t",
            vec![
                input("clk", 1),
                input("hold", 1),
                output("qa", 1),
                output("qb", 1),
            ],
            vec![Net::new("one", 1), Net::new("zero", 1), Net::new("nqa", 1)],
            inst,
        ));
        unsupported(&nl, "pin R depends on flop state");
    }
}

#[test]
fn cross_coupled_and_oscillating_controls_are_rejected_not_raced() {
    // settle.rs / osc.rs reproducers: results used to depend on instance
    // order or on a BUF; now no ordering is accepted.
    for (rev, buf) in [(false, false), (true, false), (false, true), (true, true)] {
        let (r1, r2) = if buf { ("b2", "b1") } else { ("q2", "q1") };
        let mut inst = vec![
            g(
                "f1",
                "DFF_RS",
                &[
                    ("D", "q1", 0),
                    ("CLK", "clk", 0),
                    ("S", "go", 0),
                    ("R", r1, 0),
                    ("Q", "q1", 0),
                ],
            ),
            g(
                "f2",
                "DFF_RS",
                &[
                    ("D", "q2", 0),
                    ("CLK", "clk", 0),
                    ("S", "go", 0),
                    ("R", r2, 0),
                    ("Q", "q2", 0),
                ],
            ),
        ];
        if rev {
            inst.reverse();
        }
        let mut nets = vec![];
        if buf {
            nets = vec![Net::new("b1", 1), Net::new("b2", 1)];
            inst.push(g("x1", "BUF", &[("A", "q1", 0), ("Y", "b1", 0)]));
            inst.push(g("x2", "BUF", &[("A", "q2", 0), ("Y", "b2", 0)]));
        }
        let nl = netlist(module(
            "t",
            vec![
                input("clk", 1),
                input("go", 1),
                output("q1", 1),
                output("q2", 1),
            ],
            nets,
            inst,
        ));
        unsupported(&nl, "depends on flop state");
    }
}

#[test]
fn controls_may_not_come_from_a_clock() {
    // R = clk (the clock bit itself), and R = a cell of the clock.
    let direct = netlist(module(
        "t",
        vec![input("clk", 1), input("d", 1), output("q", 1)],
        vec![],
        vec![g(
            "f",
            "DFF_R",
            &[
                ("D", "d", 0),
                ("CLK", "clk", 0),
                ("R", "clk", 0),
                ("Q", "q", 0),
            ],
        )],
    ));
    unsupported(&direct, "pin R depends");
    let via_cell = netlist(module(
        "t",
        vec![input("clk", 1), input("d", 1), output("q", 1)],
        vec![Net::new("n", 1)],
        vec![
            g("inv", "NOT", &[("A", "clk", 0), ("Y", "n", 0)]),
            g(
                "f",
                "DFF_S",
                &[
                    ("D", "d", 0),
                    ("CLK", "clk", 0),
                    ("S", "n", 0),
                    ("Q", "q", 0),
                ],
            ),
        ],
    ));
    unsupported(&via_cell, "pin S depends");
}

// ---------------------------------------------------------------------------
// Positive: state-independent controls are accepted, row by row (HNLF s1.5)
// ---------------------------------------------------------------------------

/// DFF_RS with R = NOT rst_n (a cell: allowed) and S = (set AND CONST_1)
/// through two cells.  Ports: clk, d, rst_n, set; output q.
fn rs_design() -> gate_netlist_format::Netlist {
    netlist(module(
        "t",
        vec![
            input("clk", 1),
            input("d", 1),
            input("rst_n", 1),
            input("set", 1),
            output("q", 1),
        ],
        vec![Net::new("r", 1), Net::new("one", 1), Net::new("s", 1)],
        vec![
            g("inv", "NOT", &[("A", "rst_n", 0), ("Y", "r", 0)]),
            g("c1", "CONST_1", &[("Y", "one", 0)]),
            g(
                "and",
                "AND2",
                &[("A", "set", 0), ("B", "one", 0), ("Y", "s", 0)],
            ),
            g(
                "f",
                "DFF_RS",
                &[
                    ("D", "d", 0),
                    ("CLK", "clk", 0),
                    ("R", "r", 0),
                    ("S", "s", 0),
                    ("Q", "q", 0),
                ],
            ),
        ],
    ))
}

#[test]
fn q_eff_table_row_by_row_with_r_through_a_cell() {
    let nl = rs_design();
    for q0 in 0..2u64 {
        for r in 0..2u64 {
            for s in 0..2u64 {
                let q_eff = if r == 1 {
                    0
                } else if s == 1 {
                    1
                } else {
                    q0
                };
                let mut sim = HnlSimulator::new(&nl).unwrap();
                // store q0 (controls inactive: rst_n = 1, set = 0)
                sim.set_input("rst_n", 1).unwrap();
                sim.set_input("d", q0).unwrap();
                sim.tick("clk").unwrap();
                assert_eq!(sim.state(), vec![q0 == 1]);
                // apply the controls: q becomes q_eff at once, no clock
                sim.set_input("rst_n", 1 - r).unwrap();
                sim.set_input("set", s).unwrap();
                assert_eq!(sim.read("q").unwrap(), q_eff, "q0={q0} r={r} s={s}");
                // "the stored state follows it, so the effect persists
                // after R and S fall"
                // (S is released first: with R and S both on, releasing R
                // first would legitimately let S set the flop.)
                sim.set_input("set", 0).unwrap();
                sim.set_input("rst_n", 1).unwrap();
                assert_eq!(
                    sim.read("q").unwrap(),
                    q_eff,
                    "persists q0={q0} r={r} s={s}"
                );
                // edge semantics: Q' = 0 if R, else 1 if S, else D
                for d in 0..2u64 {
                    let mut e = HnlSimulator::new(&nl).unwrap();
                    e.set_input("d", q0).unwrap();
                    e.tick("clk").unwrap();
                    e.set_input("d", d).unwrap();
                    e.set_input("rst_n", 1 - r).unwrap();
                    e.set_input("set", s).unwrap();
                    e.tick("clk").unwrap();
                    let want = if r == 1 {
                        0
                    } else if s == 1 {
                        1
                    } else {
                        d
                    };
                    assert_eq!(e.read("q").unwrap(), want, "edge d={d} r={r} s={s}");
                }
            }
        }
    }
}

#[test]
fn a_flop_held_in_reset_never_leaks_d_at_the_edge() {
    // The M1 circuit with an accepted shape: B's S comes from an input.
    // While R holds A at 0, D=1 must not appear on Q_A even transiently, so
    // a (hypothetical) observer sees (0, 0) after the tick.
    let nl = netlist(module(
        "t",
        vec![
            input("clk", 1),
            input("rst", 1),
            input("go", 1),
            output("qa", 1),
            output("qb", 1),
        ],
        vec![Net::new("one", 1), Net::new("zero", 1)],
        vec![
            g("c1", "CONST_1", &[("Y", "one", 0)]),
            g("c0", "CONST_0", &[("Y", "zero", 0)]),
            g(
                "A",
                "DFF_R",
                &[
                    ("D", "one", 0),
                    ("CLK", "clk", 0),
                    ("R", "rst", 0),
                    ("Q", "qa", 0),
                ],
            ),
            g(
                "B",
                "DFF_S",
                &[
                    ("D", "zero", 0),
                    ("CLK", "clk", 0),
                    ("S", "go", 0),
                    ("Q", "qb", 0),
                ],
            ),
        ],
    ));
    let mut sim = HnlSimulator::new(&nl).unwrap();
    sim.set_input("rst", 1).unwrap();
    sim.tick("clk").unwrap();
    assert_eq!((sim.read("qa").unwrap(), sim.read("qb").unwrap()), (0, 0));
    sim.set_input("rst", 0).unwrap();
    sim.tick("clk").unwrap();
    assert_eq!((sim.read("qa").unwrap(), sim.read("qb").unwrap()), (1, 0));
}

#[test]
fn load_state_stores_the_masked_value_in_both_lane_modes() {
    let mut sim = HnlSimulator::new(&rs_design()).unwrap();
    sim.set_input("rst_n", 0).unwrap(); // R = 1
    sim.load_state(&[true]).unwrap();
    assert_eq!(
        sim.state(),
        vec![false],
        "stored state is 0 with R asserted"
    );
    sim.set_input("rst_n", 1).unwrap();
    assert_eq!(sim.state(), vec![false], "and stays 0 after R falls");
    sim.set_input("set", 1).unwrap(); // S = 1
    sim.load_state(&[false]).unwrap();
    assert_eq!(sim.state(), vec![true]);
    sim.set_input("rst_n", 0).unwrap(); // R beats S
    sim.load_state(&[true]).unwrap();
    assert_eq!(sim.state(), vec![false]);

    // per lane: lane k has R asserted iff k is even, S asserted iff k % 3 == 0
    let mut wide = HnlSimulator64::new(&rs_design()).unwrap();
    let even: u64 = 0x5555_5555_5555_5555;
    let third: u64 = (0..64u64).filter(|k| k % 3 == 0).fold(0, |w, k| w | 1 << k);
    wide.set_input_lanes("rst_n", &[!even]).unwrap();
    wide.set_input_lanes("set", &[third]).unwrap();
    wide.load_state(&[!0]).unwrap();
    assert_eq!(
        wide.state(),
        vec![!even],
        "R lanes 0, everything else keeps 1"
    );
    wide.load_state(&[0]).unwrap();
    assert_eq!(wide.state(), vec![third & !even]);
}

// ---------------------------------------------------------------------------
// L2 / L3 / I2: structural rejections
// ---------------------------------------------------------------------------

#[test]
fn l2_duplicate_flop_names_are_rejected() {
    let nl = netlist(module(
        "t",
        vec![input("clk", 1), input("d", 1), output("q", 2)],
        vec![],
        vec![
            g(
                "r",
                "DFF",
                &[("D", "d", 0), ("CLK", "clk", 0), ("Q", "q", 0)],
            ),
            g(
                "r",
                "DFF",
                &[("D", "d", 0), ("CLK", "clk", 0), ("Q", "q", 1)],
            ),
        ],
    ));
    unsupported(&nl, "duplicate flip-flop instance name");
}

#[test]
fn l3_a_net_shadowing_a_port_is_rejected() {
    let nl = netlist(module(
        "t",
        vec![input("x", 1), output("y", 1)],
        vec![Net::new("x", 1)],
        vec![g("n", "NOT", &[("A", "x", 0), ("Y", "y", 0)])],
    ));
    // the clash is either caught by format validation or by `new` itself
    match HnlSimulator::new(&nl) {
        Err(HnlError::Unsupported(m)) => assert!(m.contains("clashes"), "{m}"),
        Err(HnlError::Invalid(_)) => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn i2_an_undriven_output_is_an_error_not_a_silent_zero() {
    let nl = netlist(module(
        "t",
        vec![input("a", 1), output("y", 1), output("z", 1)],
        vec![],
        vec![g("b", "BUF", &[("A", "a", 0), ("Y", "y", 0)])],
    ));
    match HnlSimulator::new(&nl) {
        Err(HnlError::Invalid(v)) => {
            assert!(v.iter().any(|m| m.contains("R13")), "{v:?}");
        }
        other => panic!("{other:?}"),
    }
}

// ---------------------------------------------------------------------------
// L6: poisoned state fails closed
// ---------------------------------------------------------------------------

thread_local! {
    /// Number of lane operations left before `Boom` panics (u64::MAX = never).
    static FUSE: Cell<u64> = const { Cell::new(u64::MAX) };
}

fn burn() {
    FUSE.with(|f| {
        let n = f.get();
        if n == 0 {
            f.set(u64::MAX);
            panic!("boom");
        }
        f.set(n - 1);
    });
}

/// A lane word that panics when the thread-local fuse runs out, to simulate
/// an operation unwinding half way through an update.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Boom(bool);

impl BitAnd for Boom {
    type Output = Boom;
    fn bitand(self, o: Boom) -> Boom {
        burn();
        Boom(self.0 & o.0)
    }
}
impl BitOr for Boom {
    type Output = Boom;
    fn bitor(self, o: Boom) -> Boom {
        burn();
        Boom(self.0 | o.0)
    }
}
impl BitXor for Boom {
    type Output = Boom;
    fn bitxor(self, o: Boom) -> Boom {
        burn();
        Boom(self.0 ^ o.0)
    }
}
impl Not for Boom {
    type Output = Boom;
    fn not(self) -> Boom {
        burn();
        Boom(!self.0)
    }
}
impl Lane for Boom {
    const ZERO: Self = Boom(false);
    const ONES: Self = Boom(true);
    const LANES: usize = 1;
    fn splat(b: bool) -> Self {
        Boom(b)
    }
    fn lane(self, _k: usize) -> bool {
        self.0
    }
}

#[test]
fn l6_an_interrupted_update_poisons_the_simulator_until_reset_or_load() {
    use hardware_vm::hnl::HnlSimulatorG;
    for fuse in [0u64, 3, 10] {
        let mut sim = HnlSimulatorG::<Boom>::new(&counter()).unwrap();
        sim.tick("clk").unwrap();
        FUSE.with(|f| f.set(fuse));
        let r = catch_unwind(AssertUnwindSafe(|| {
            let _ = sim.tick("clk");
        }));
        FUSE.with(|f| f.set(u64::MAX));
        assert!(r.is_err(), "fuse {fuse} must trip");
        // every operation now fails closed
        assert!(matches!(sim.set_input("rst", 0), Err(HnlError::Poisoned)));
        assert!(matches!(sim.tick("clk"), Err(HnlError::Poisoned)));
        assert!(matches!(sim.read_lane("q", 0), Err(HnlError::Poisoned)));
        assert!(matches!(sim.read_lanes("q"), Err(HnlError::Poisoned)));
        assert!(matches!(
            sim.set_input_lanes("rst", &[Boom(false)]),
            Err(HnlError::Poisoned)
        ));
        assert!(sim
            .set_input("rst", 0)
            .unwrap_err()
            .to_string()
            .contains("reset()"));
        // reset recovers (power-up state)...
        sim.reset();
        assert_eq!(sim.read_lane("q", 0).unwrap(), 0);
        sim.tick("clk").unwrap();
        assert_eq!(sim.read_lane("q", 0).unwrap(), 1);
    }
    // ...and so does a successful load_state, which rewrites every flop
    let mut sim = HnlSimulatorG::<Boom>::new(&counter()).unwrap();
    FUSE.with(|f| f.set(2));
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let _ = sim.tick("clk");
    }));
    FUSE.with(|f| f.set(u64::MAX));
    assert!(matches!(sim.tick("clk"), Err(HnlError::Poisoned)));
    sim.load_state(&[Boom(true), Boom(false), Boom(true), Boom(false)])
        .unwrap();
    assert_eq!(sim.read_lane("q", 0).unwrap(), 0b0101);
    sim.tick("clk").unwrap();
    assert_eq!(sim.read_lane("q", 0).unwrap(), 0b0110);
}

#[test]
fn l6_reset_returns_to_power_up_and_a_healthy_simulator_is_never_poisoned() {
    let mut sim = HnlSimulator::new(&counter()).unwrap();
    for _ in 0..5 {
        sim.tick("clk").unwrap();
    }
    sim.set_input("rst", 1).unwrap();
    sim.reset();
    assert_eq!(sim.read("q").unwrap(), 0);
    assert_eq!(sim.read("rst").unwrap(), 0, "inputs return to 0 too");
    // ordinary argument errors do not poison
    assert!(sim.set_input("nope", 0).is_err());
    assert!(sim.set_input("rst", 9).is_err());
    sim.tick("clk").unwrap();
    assert_eq!(sim.read("q").unwrap(), 1);
}

#[test]
fn l6_an_interrupted_reset_poisons_too() {
    // Review round 2, LOW-1: `reset` used to mutate without raising the flag,
    // so a panic inside its settle left a half-settled simulator that still
    // answered reads with `Ok`.
    use hardware_vm::hnl::HnlSimulatorG;
    for fuse in [0u64, 2] {
        let mut sim = HnlSimulatorG::<Boom>::new(&counter()).unwrap();
        sim.tick("clk").unwrap();
        FUSE.with(|f| f.set(fuse));
        let r = catch_unwind(AssertUnwindSafe(|| sim.reset()));
        FUSE.with(|f| f.set(u64::MAX));
        assert!(r.is_err(), "fuse {fuse} must trip");
        assert!(matches!(sim.read_lane("q", 0), Err(HnlError::Poisoned)));
        sim.reset();
        assert_eq!(sim.read_lane("q", 0).unwrap(), 0);
    }
}

/// One 2-bit input port `p`: bit 0 is the flop's clock, bit 1 its `R` (or
/// its `D`, with `d_on_port`).  A single `set_input` can then change a data
/// bit and raise the clock at once.
fn shared_port(d_on_port: bool) -> gate_netlist_format::Netlist {
    let kind = if d_on_port { "DFF" } else { "DFF_R" };
    let mut pins = vec![("CLK", "p", 0), ("Q", "q", 0)];
    if d_on_port {
        pins.push(("D", "p", 1));
    } else {
        pins.push(("D", "one", 0));
        pins.push(("R", "p", 1));
    }
    netlist(module(
        "t",
        vec![input("p", 2), output("q", 1)],
        vec![Net::new("one", 1)],
        vec![g("c1", "CONST_1", &[("Y", "one", 0)]), g("f", kind, &pins)],
    ))
}

#[test]
fn a_write_that_changes_data_and_raises_the_clock_samples_the_new_data() {
    // HNLF s1.5: a cycle applies the inputs `u`, then the edge samples
    // `R ? 0 : S ? 1 : D` under that same `u`.  So when one write releases R
    // (or changes D) and raises the clock, the flop takes the *new* value.
    // (Review round 2, INFO-1: the simulator used to sample the old R and D.)
    let reset = shared_port(false);
    let data = shared_port(true);
    let mut s = HnlSimulator::new(&reset).unwrap();
    s.set_input("p", 0b10).unwrap(); // R held, clock low
    assert_eq!(s.read("q").unwrap(), 0);
    s.set_input("p", 0b01).unwrap(); // R released and clock rises together
    assert_eq!(s.read("q").unwrap(), 1, "edge samples D = 1 under R = 0");
    s.set_input("p", 0b00).unwrap();
    s.set_input("p", 0b11).unwrap(); // R asserted and clock rises together
    assert_eq!(s.read("q").unwrap(), 0, "R wins at the edge as well");

    let mut d = HnlSimulator::new(&data).unwrap();
    d.set_input("p", 0b11).unwrap(); // D = 1 and clock rises together
    assert_eq!(d.read("q").unwrap(), 1);
    d.set_input("p", 0b10).unwrap(); // clock falls, D stays 1: no edge
    d.set_input("p", 0b01).unwrap(); // D = 0 and clock rises together
    assert_eq!(d.read("q").unwrap(), 0);

    // 64 lanes: lane k raises the clock only when k is odd; D = 1 in all.
    let mut w = HnlSimulator64::new(&data).unwrap();
    let odd = 0xAAAA_AAAA_AAAA_AAAAu64;
    w.set_input_lanes("p", &[odd, u64::MAX]).unwrap();
    assert_eq!(w.read_lanes("q").unwrap(), vec![odd]);
}
