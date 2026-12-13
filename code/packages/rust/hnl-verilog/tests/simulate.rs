//! # Differential simulation: emitted Verilog against `hnl_flat::Machine`
//!
//! The emitted text is parsed, and the parsed module is run by the small
//! settle-then-fire evaluator in `tests/common/mod.rs` ([`Interp`]): one
//! legal, glitch-free schedule of the IEEE 1364 event rules, not a model of
//! pulses (spec section 7). Its outputs
//! and flop state are compared, cycle by cycle, with `hnl_flat::Machine`,
//! the executable form of hnl-flat spec 1.5.
//!
//! The evaluator runs the **syntax tree**, not the importer's `FlatNetlist`,
//! so it does not share the importer's reading of the text. Both are
//! independent of the writer.
//!
//! ## One HNLF cycle, as Verilog events
//!
//! ```text
//!   clk = 0 -> set the new inputs -> run events       (asynchronous R/S act here)
//!           -> read outputs (compared with Machine::step's return value)
//!           -> clk = 1 -> run events                  (the rising edge)
//!           -> clk = 0 -> run events
//!           -> compare every flop with Machine::state()
//! ```
//!
//! ## Power-up
//!
//! The format defines no initial state and the writer emits none, so a
//! Verilog simulator starts every flop at `x`. `Machine` starts at 0 by its
//! own convention, so each run first **pokes** every `reg` to 0, like a
//! testbench. That is the test's choice, not the writer's.

mod common;

use common::{
    all_cells, all_flops, ingot4_top, net_from, parse_module, random_net, Dir, Expr, Interp, Item,
    Module, Rng, Stmt, V,
};
use hnl_flat::{FlatNetlist, Machine};
use hnl_verilog::write_verilog;

/// The Verilog signal that carries input bit `k` of input port `p`.
fn in_name(p: &str, width: u32, k: u32) -> String {
    if width == 1 {
        p.to_string()
    } else {
        format!("{p}[{k}]")
    }
}

/// A running Verilog model of `net`'s text, with the bookkeeping to drive
/// it with an HNLF input vector `u` (bit `i` is id `2 + i`).
struct Dut<'m> {
    net: &'m FlatNetlist,
    module: &'m Module,
    it: Interp<'m>,
    regs: Vec<String>,
    clock_name: Option<String>,
}

impl<'m> Dut<'m> {
    fn new(net: &'m FlatNetlist, module: &'m Module) -> Self {
        let mut it = Interp::new(module);
        let regs: Vec<String> = module
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Reg(n) => Some(n.clone()),
                _ => None,
            })
            .collect();
        for r in &regs {
            it.set(r, Some(false)); // the testbench poke
        }
        let clock_id = net.clock_id();
        let mut clock_name = None;
        let mut id = 2u32;
        for p in &net.inputs {
            for k in 0..p.width {
                if Some(id) == clock_id {
                    clock_name = Some(in_name(&p.name, p.width, k));
                }
                id += 1;
            }
        }
        Dut {
            net,
            module,
            it,
            regs,
            clock_name,
        }
    }

    /// An input change with **no clock edge**: drive `u`, run events, and
    /// return the outputs. The clock stays low (see [`Dut::drive`]).
    fn event(&mut self, u: &[bool]) -> Vec<V> {
        self.drive(u);
        self.it.run_events();
        self.outputs()
    }

    fn drive(&mut self, u: &[bool]) {
        let mut id = 0usize;
        for p in &self.net.inputs {
            for k in 0..p.width {
                let name = in_name(&p.name, p.width, k);
                // The clock is held low by the caller.
                if Some(&name) != self.clock_name.as_ref() {
                    self.it.set(&name, Some(u[id]));
                }
                id += 1;
            }
        }
    }

    fn outputs(&self) -> Vec<V> {
        let mut out = Vec::new();
        for port in self.module.ports.iter().filter(|p| p.dir == Dir::Out) {
            for k in 0..port.width {
                let name = if port.width == 1 {
                    port.name.clone()
                } else {
                    format!("{}[{k}]", port.name)
                };
                out.push(self.it.get(&name));
            }
        }
        out
    }

    /// Hold the clock low. Nothing else is driven: every input is still
    /// `x`, so the first [`Dut::cycle`] sees each asserted reset or set as a
    /// rising edge (`x -> 1`), exactly as `Machine`'s first step applies
    /// `q_eff`. Running events here, with inputs the machine never saw, would
    /// let a set or reset act before the comparison starts.
    fn start(&mut self) {
        if let Some(c) = self.clock_name.clone() {
            self.it.set(&c, Some(false));
        }
    }

    /// One HNLF cycle; returns the outputs seen before the edge.
    fn cycle(&mut self, u: &[bool]) -> Vec<V> {
        self.drive(u);
        self.it.run_events();
        let seen = self.outputs();
        if let Some(c) = self.clock_name.clone() {
            self.it.set(&c, Some(true));
            self.it.run_events();
            self.it.set(&c, Some(false));
            self.it.run_events();
        }
        seen
    }

    fn state(&self) -> Vec<V> {
        self.regs.iter().map(|r| self.it.get(r)).collect()
    }
}

/// Run `cycles` random cycles and compare the two models after each.
/// `p_one` biases the input bits (so resets and sets are both frequent and
/// rare in different runs).
fn compare(net: &FlatNetlist, text: &str, seed: u64, cycles: usize, p_one: (u64, u64)) {
    let module = parse_module(text).unwrap_or_else(|e| panic!("seed {seed}: {e}\n{text}"));
    let mut dut = Dut::new(net, &module);
    let mut mach = Machine::new(net).unwrap();
    let mut rng = Rng(seed.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1);
    dut.start();
    let ib = net.input_bits() as usize;
    for cyc in 0..cycles {
        let u: Vec<bool> = (0..ib).map(|_| rng.chance(p_one.0, p_one.1)).collect();
        let want: Vec<V> = mach.step(&u).unwrap().into_iter().map(Some).collect();
        let got = dut.cycle(&u);
        assert_eq!(
            got, want,
            "seed {seed} cycle {cyc}: outputs differ\nu = {u:?}\n{text}"
        );
        let want_state: Vec<V> = mach.state().iter().map(|&b| Some(b)).collect();
        assert_eq!(
            dut.state(),
            want_state,
            "seed {seed} cycle {cyc}: state differs\nu = {u:?}\n{text}"
        );
    }
}

#[test]
fn random_netlists_agree_with_the_machine() {
    for seed in 0..250u64 {
        let net = random_net(seed);
        let text = write_verilog(&net).unwrap();
        // Three input biases: balanced, rarely high, mostly high.
        let bias = [(1, 2), (1, 8), (7, 8)][(seed % 3) as usize];
        compare(&net, &text, seed, 40, bias);
    }
}

#[test]
fn every_flop_kind_agrees_with_the_machine() {
    let net = all_flops();
    let text = write_verilog(&net).unwrap();
    for seed in 0..40u64 {
        compare(
            &net,
            &text,
            seed,
            60,
            [(1, 2), (1, 6), (5, 6)][(seed % 3) as usize],
        );
    }
}

#[test]
fn the_ingot4_tops_agree_with_the_machine() {
    for w in [8usize, 12] {
        let net = ingot4_top(w);
        let text = write_verilog(&net).unwrap();
        // `rst` (input bit 1) is held high for the first cycles so the CPU
        // starts from a reset, then released; `compare`'s random inputs
        // would reset it half of the time, so run a biased mix too.
        compare(&net, &text, 7, 12, (1, 2));
        compare(&net, &text, 11, 12, (1, 4));
    }
}

/// The inputs `[clk, r, s, d]` of a single-flop netlist of the given kind.
fn single_flop(kind: &str) -> FlatNetlist {
    // Inputs: clk 2, r 3, s 4, d 5; one flop, id 6, output q.
    let pins = match kind {
        "DFF" => "5 2",
        "DFF_R" => "5 2 3",
        "DFF_S" => "5 2 4",
        _ => "5 2 3 4",
    };
    net_from(&format!(
        "hnlf 1 one 4 4 1 1 1 0 0\ni clk 1\ni r 1\ni s 1\ni d 1\no q 1 6\nf {kind} {pins}\nend\n"
    ))
}

#[test]
fn dff_rs_follows_set_when_reset_falls_with_set_still_high() {
    // The level-versus-edge case of spec 2.2: R falls while S stays high.
    // hnl-flat 1.5 makes q_eff jump to 1 at once; a block sensitive to
    // `posedge r or posedge s` would see no event and keep 0.
    let net = single_flop("DFF_RS");
    let text = write_verilog(&net).unwrap();
    let module = parse_module(&text).unwrap();
    let mut dut = Dut::new(&net, &module);
    let mut mach = Machine::new(&net).unwrap();
    dut.start();
    // u = [clk, r, s, d]
    let seq: [[bool; 4]; 6] = [
        [false, true, true, false],   // R and S high: reset wins, q = 0
        [false, false, true, false],  // R falls, S high: q_eff = 1 NOW
        [false, false, false, false], // S falls: q stays 1
        [false, true, false, true],   // R rises: q = 0
        [false, false, true, false],  // S rises with R low: q = 1
        [false, true, true, true],    // R rises under S: q = 0
    ];
    let mut seen_one = false;
    for (i, u) in seq.iter().enumerate() {
        let want: Vec<V> = mach.step(u).unwrap().into_iter().map(Some).collect();
        assert_eq!(dut.cycle(u), want, "step {i}");
        seen_one |= want == vec![Some(true)];
    }
    assert!(seen_one, "the sequence must reach q = 1 through the strobe");
}

#[test]
fn without_the_strobe_the_level_case_would_be_wrong() {
    // Mutation of the *text*: rewrite the DFF_RS block to the naive
    // `posedge r or posedge s` form and show that the evaluator then
    // disagrees with the machine. This is what the strobe is for.
    let net = single_flop("DFF_RS");
    let text = write_verilog(&net).unwrap();
    let mut module = parse_module(&text).unwrap();
    // Find the strobe wire's definition `h = s & ~r` and the block that uses it.
    let mut strobe = None;
    for it in &module.items {
        if let Item::Assign(common::Lhs::Name(n), Expr::Bin(_, ops)) = it {
            if n.ends_with('s') && n.starts_with('#') {
                if let Expr::Name(s) = &ops[0] {
                    strobe = Some((n.clone(), s.clone()));
                }
            }
        }
    }
    let (h, s) = strobe.expect("the strobe is defined");
    for it in &mut module.items {
        if let Item::Always(sens, body) = it {
            for x in sens.iter_mut().filter(|x| **x == h) {
                *x = s.clone();
            }
            fn rename(st: &mut Stmt, from: &str, to: &str) {
                if let Stmt::If(c, t, e) = st {
                    if *c == Expr::Name(from.to_string()) {
                        *c = Expr::Name(to.to_string());
                    }
                    rename(t, from, to);
                    if let Some(e) = e {
                        rename(e, from, to);
                    }
                }
            }
            rename(body, &h, &s);
        }
    }
    let mut dut = Dut::new(&net, &module);
    let mut mach = Machine::new(&net).unwrap();
    dut.start();
    let mut differed = false;
    for u in [[false, true, true, false], [false, false, true, false]] {
        let want: Vec<V> = mach.step(&u).unwrap().into_iter().map(Some).collect();
        differed |= dut.cycle(&u) != want;
    }
    assert!(differed, "the naive block must disagree with the machine");
}

#[test]
fn reset_and_set_are_asynchronous_and_active_high() {
    // No clock edge is needed: with clk held low, raising R clears q at once
    // and raising S sets it at once (and R wins when both are high).
    for (kind, r, s, expect) in [
        ("DFF_R", true, false, Some(false)),
        ("DFF_S", false, true, Some(true)),
        ("DFF_RS", true, true, Some(false)),
        ("DFF_RS", false, true, Some(true)),
    ] {
        let net = single_flop(kind);
        let text = write_verilog(&net).unwrap();
        let module = parse_module(&text).unwrap();
        let mut dut = Dut::new(&net, &module);
        dut.start();
        // Start from the opposite value of what the pin should force.
        let opposite = expect.map(|b| !b);
        dut.it.set(&dut.regs[0].clone(), opposite);
        // Same input vector as the machine, but never raise the clock.
        let mut mach = Machine::new(&net).unwrap();
        mach.set_state(&[!expect.unwrap()]).unwrap();
        let u = [false, r, s, false];
        dut.drive(&u);
        dut.it.run_events();
        assert_eq!(dut.outputs(), vec![expect], "{kind} r={r} s={s}");
        assert_eq!(mach.outputs(&u).unwrap(), vec![expect.unwrap()], "{kind}");
    }
}

#[test]
fn the_stored_value_survives_a_clock_edge_with_no_reset_or_set() {
    let net = single_flop("DFF_RS");
    let text = write_verilog(&net).unwrap();
    let module = parse_module(&text).unwrap();
    let mut dut = Dut::new(&net, &module);
    let mut mach = Machine::new(&net).unwrap();
    dut.start();
    // d = 1 loaded on an edge, then d = 0 with no edge keeps q = 1.
    for u in [[false, false, false, true], [false, false, false, false]] {
        let want: Vec<V> = mach.step(&u).unwrap().into_iter().map(Some).collect();
        assert_eq!(dut.cycle(&u), want);
    }
    assert_eq!(dut.state(), vec![Some(false)]); // second edge loaded d = 0
}

// ------------------------------------------------- directed async sequences
//
// `compare` always changes the inputs and then clocks, so an asynchronous
// pin is only ever seen *with* an edge. These sequences change R and S
// **between** edges, one pin at a time, and compare after every step.
//
// `Machine` has no "change the inputs without a clock" call. Its step 1 is
// the asynchronous update `Q := q_eff`, so an input change with no edge is
// modelled the way the spec defines it: read the outputs (which show
// `q_eff`) and store them as the new state. That is only valid when the
// netlist has one flop and its output is that flop, which `Seq::new` checks.

/// One step of a directed sequence; both carry `[clk, r, s, d]`.
#[derive(Clone, Copy)]
enum Step {
    /// Inputs change, no clock edge.
    Event([bool; 4]),
    /// Inputs held, then one clock pulse.
    Edge([bool; 4]),
}

/// Run `steps` on a single-flop netlist in both models; every step compares
/// the outputs and the stored state. Returns the machine's output after
/// each step, for the caller's own assertions.
fn run_steps(net: &FlatNetlist, steps: &[Step]) -> Vec<bool> {
    assert_eq!(net.flops.len(), 1, "directed sequences are single-flop");
    assert_eq!(net.outputs[0].bits, vec![net.first_flop_id() as u32]);
    let text = write_verilog(net).unwrap();
    let module = parse_module(&text).unwrap();
    let mut dut = Dut::new(net, &module);
    let mut mach = Machine::new(net).unwrap();
    dut.start();
    let mut trace = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let (want, got) = match *step {
            Step::Event(u) => {
                let q_eff = mach.outputs(&u).unwrap();
                mach.set_state(&q_eff).unwrap();
                (q_eff, dut.event(&u))
            }
            Step::Edge(u) => (mach.step(&u).unwrap(), dut.cycle(&u)),
        };
        let want_v: Vec<V> = want.iter().map(|&b| Some(b)).collect();
        assert_eq!(got, want_v, "step {i}: outputs differ\n{text}");
        let want_state: Vec<V> = mach.state().iter().map(|&b| Some(b)).collect();
        assert_eq!(dut.state(), want_state, "step {i}: state differs\n{text}");
        trace.push(want[0]);
    }
    trace
}

fn ev(r: bool, s: bool) -> Step {
    Step::Event([false, r, s, false])
}

#[test]
fn an_r_pulse_with_no_clock_resets_and_the_reset_persists() {
    let net = single_flop("DFF_R");
    let t = run_steps(
        &net,
        &[
            ev(false, false),
            Step::Edge([false, false, false, true]), // load q = 1
            ev(false, false),                        // q = 1 is visible
            ev(true, false),                         // R pulse, no edge: q = 0
            ev(false, false),                        // R released: still 0
            Step::Edge([false, false, false, true]), // R low, d = 1: sees 0, loads 1
            ev(false, false),                        // the load happened: q = 1
        ],
    );
    assert_eq!(t, vec![false, false, true, false, false, false, true]);
}

#[test]
fn an_s_pulse_with_no_clock_sets_and_the_set_persists() {
    let net = single_flop("DFF_S");
    let t = run_steps(
        &net,
        &[
            ev(false, false),
            Step::Edge([false, false, false, false]), // load q = 0
            ev(false, false),                         // q = 0 is visible
            ev(false, true),                          // S pulse, no edge: q = 1
            ev(false, false),                         // S released: still 1
            Step::Edge([false, false, false, false]), // S low, d = 0: sees 1, loads 0
            ev(false, false),                         // the load happened: q = 0
        ],
    );
    assert_eq!(t, vec![false, false, false, true, true, true, false]);
}

/// Every legal way through the `DFF_RS` pin states, one pin per event.
/// Releasing R and S in the **same** event is deliberately absent: it is a
/// race in Verilog and in silicon (spec 2.2). Whichever of the two the
/// simulator sees last decides, and `Machine`'s answer (S wins, `q = 1`)
/// holds only if the strobe is evaluated after R falls.
#[test]
fn dff_rs_async_orders_with_separate_events_agree_with_the_machine() {
    let net = single_flop("DFF_RS");
    let (lo, hi) = (false, true);
    // (name, [(r, s)] events)
    // (name, (r, s) events, the value the pins leave behind)
    type Order = (&'static str, Vec<(bool, bool)>, bool);
    let orders: [Order; 6] = [
        // S, then R; release R first (the strobe sets), then S.
        (
            "S R, rel R, rel S",
            vec![(lo, hi), (hi, hi), (lo, hi), (lo, lo)],
            true,
        ),
        // S, then R; release S first (R still wins), then R.
        (
            "S R, rel S, rel R",
            vec![(lo, hi), (hi, hi), (hi, lo), (lo, lo)],
            false,
        ),
        // R, then S; release R first (the strobe sets), then S.
        (
            "R S, rel R, rel S",
            vec![(hi, lo), (hi, hi), (lo, hi), (lo, lo)],
            true,
        ),
        // R, then S; release S first, then R.
        (
            "R S, rel S, rel R",
            vec![(hi, lo), (hi, hi), (hi, lo), (lo, lo)],
            false,
        ),
        ("S only", vec![(lo, hi), (lo, lo)], true),
        ("R only", vec![(hi, lo), (lo, lo)], false),
    ];
    for (name, evs, want) in orders {
        for start_q in [false, true] {
            let mut steps = vec![ev(lo, lo), Step::Edge([false, false, false, start_q])];
            steps.extend(evs.iter().map(|&(r, s)| ev(r, s)));
            // A later clock with R and S low sees the persisted value
            // before it loads D = !start_q.
            steps.push(Step::Edge([false, false, false, !start_q]));
            let t = run_steps(&net, &steps);
            assert_eq!(t[t.len() - 2], want, "{name}, start {start_q}");
            assert_eq!(t[t.len() - 1], want, "{name}, start {start_q}: persists");
        }
    }
}

#[test]
fn a_clock_that_is_one_bit_of_a_vector_input_port() {
    // `p` is a 3-bit input: p[0] = d (id 2), p[1] = clock (id 3), p[2] = r
    // (id 4). The sensitivity list therefore names the unpacked bit
    // `p@1`, not a port.
    let net = net_from("hnlf 1 vclk 1 3 1 1 1 0 0\ni p 3\no q 1 5\nf DFF_R 2 3 4\nend\n");
    let text = write_verilog(&net).unwrap();
    assert!(
        text.contains("always @(posedge \\p@1 or posedge \\p@2 )"),
        "{text}"
    );
    for seed in 0..20u64 {
        compare(
            &net,
            &text,
            seed,
            60,
            [(1, 2), (1, 6), (5, 6)][(seed % 3) as usize],
        );
    }
}

#[test]
fn every_input_combination_of_all_cells_agrees_with_the_machine() {
    // 6 input bits (clk, rst, x[0..4]): all 64 vectors, in Gray-code order
    // and then in plain order, so every cell sees every one of its input
    // patterns after an arbitrary previous value. There are no flops, so no
    // clock is driven and every input bit is an ordinary input.
    let net = all_cells();
    let text = write_verilog(&net).unwrap();
    let module = parse_module(&text).unwrap();
    let mut dut = Dut::new(&net, &module);
    let mut mach = Machine::new(&net).unwrap();
    dut.start();
    let ib = net.input_bits() as usize;
    assert_eq!(ib, 6);
    let orders = (0..64u32)
        .map(|n| n ^ (n >> 1))
        .chain(0..64)
        .collect::<Vec<_>>();
    for n in orders {
        let u: Vec<bool> = (0..ib).map(|b| n >> b & 1 == 1).collect();
        let want: Vec<V> = mach.step(&u).unwrap().into_iter().map(Some).collect();
        assert_eq!(dut.cycle(&u), want, "u = {u:?}");
    }
}
