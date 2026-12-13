//! # Differential simulation: emitted Verilog against `hnl_flat::Machine`
//!
//! The emitted text is parsed, and the parsed module is run by the small
//! event-driven evaluator in `tests/common/mod.rs` ([`Interp`]). Its outputs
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
    all_flops, ingot4_top, net_from, parse_module, random_net, Dir, Expr, Interp, Item, Module,
    Rng, Stmt, V,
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
