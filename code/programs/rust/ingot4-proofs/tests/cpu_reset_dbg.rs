//! What the refinement does not say by itself, and the claims that say it.
//!
//! * **The reset of every flop** (`gate/ingot4/cpu-w{w}/reset-all`, first form). The second-form
//!   reset the refinement cites reaches `Boundary`, `Inv` and `Init_A`; none of them mentions the
//!   instruction register, so that claim does not see `IR`'s reset value (below, run: flipping
//!   the reset value of an `IR` flop leaves the second form, the invariant and the refinement
//!   all UNSAT). PF46d section 7 says `rst` clears every flop. The first form says it.
//! * **`dbg`** (`gate/ingot4/cpu-w{w}/dbg`, comb-equiv on the netlist with its state cut): the pin
//!   reads the same clock's ROM byte while halted, which an observation of the refinement may
//!   not do.
//! * **`phase`**: observed by the refinement itself (0 at clock 1, 1 at clock 2).
//! * **`Inv`** is decorative for this ISA model: a constant-true `Inv` leaves the refinement UNSAT.

use hnl_flat::{FlatNetlist, Machine};
use hw_proof::labels::forbidden_word_in;
use hw_proof::mutate::{apply, catalogue, Mutation};
use hw_proof::{
    prove, BvDomain, Claim, Concrete, Counterexample, Failure, Pred, Refinement, Report, SpecIo,
};
use ingot4_isa::concrete::{pack_states, reset_state, values_of};
use ingot4_isa::Isa;
use ingot4_proofs::cli::report;
use ingot4_proofs::cpu::{
    generate, inv_id, limits, refine_id, reset_all_claim, reset_all_id, reset_id, CpuSpecs, Cpus,
};
use ingot4_proofs::cpu_dbg::{dbg_claim, dbg_cut, dbg_id, DbgRule, DbgSpec, PORT_STATE};
use ingot4_proofs::cpu_spec::{
    abs_map, CpuParts, Ingot4Machine, InitRule, TopLayout, CPU_RST, MACHINE_SRC, ORACLE_FROM_KIT,
};
use std::sync::OnceLock;

fn cpus() -> &'static Cpus {
    static C: OnceLock<Cpus> = OnceLock::new();
    C.get_or_init(|| Cpus::build().expect("the CPU netlists build"))
}

fn specs() -> &'static CpuSpecs {
    static S: OnceLock<CpuSpecs> = OnceLock::new();
    S.get_or_init(|| CpuSpecs::new(cpus()).expect("the layouts resolve"))
}

fn at(w: usize) -> (&'static FlatNetlist, &'static CpuParts) {
    match w {
        8 => (&cpus().w8, &specs().w8),
        _ => (&cpus().w12, &specs().w12),
    }
}

fn sat(r: Result<Report, Failure>, what: &str) -> Counterexample {
    match r {
        Err(Failure::Counterexample(c)) => *c,
        other => panic!("{what}: expected a counterexample, got {other:?}"),
    }
}

fn refine(w: usize, net: &FlatNetlist, r: &Refinement<'_>) -> Result<Report, Failure> {
    prove(
        &Claim::refine(&refine_id(w), r, &inv_id(w), &reset_id(w)),
        net,
        &limits(),
    )
}

// ------------------------------------------------------------------ the reset of IR --

#[test]
fn reset_all_holds_and_flipping_the_reset_value_of_any_one_flop_is_caught() {
    for w in [8usize, 12] {
        let (net, _) = at(w);
        let claim = reset_all_claim(w, net.flops.len());
        assert_eq!(claim.id(), reset_all_id(w));
        prove(&claim, net, &limits()).expect("rst clears every flop");
        // Every flop, one at a time: the netlist whose flop `k` is set (not cleared) by reset.
        for k in 0..net.flops.len() {
            let m = apply(net, &Mutation::FlopSibling { flop: k }).expect("the edit applies");
            sat(prove(&claim, &m, &limits()), &format!("w{w} flop {k}"));
        }
    }
}

#[test]
fn the_second_form_reset_and_the_refinement_do_not_see_the_reset_value_of_ir() {
    // The text that said "the second-form reset zeroes IR" was wrong. This is the fact it
    // replaces: with IR[0] set by reset, the second form, the invariant and the refinement are
    // all still UNSAT, and only the first-form `reset-all` finds it.
    for w in [8usize, 12] {
        let (net, parts) = at(w);
        let r = parts.refinement();
        let m = apply(
            net,
            &Mutation::FlopSibling {
                flop: parts.layout.ir[0],
            },
        )
        .unwrap();
        prove(
            &Claim::reset_second_form_of(&reset_id(w), &r),
            &m,
            &limits(),
        )
        .expect("the second form does not see IR");
        refine(w, &m, &r).expect("IR is free on a boundary state, so its reset value is not read");
        sat(
            prove(&reset_all_claim(w, net.flops.len()), &m, &limits()),
            "reset-all on IR[0]",
        );
    }
    // All eight IR flops, at W = 8, for the second form (cheap).
    let (net, parts) = at(8);
    let r = parts.refinement();
    for &f in &parts.layout.ir {
        let m = apply(net, &Mutation::FlopSibling { flop: f }).unwrap();
        prove(
            &Claim::reset_second_form_of(&reset_id(8), &r),
            &m,
            &limits(),
        )
        .unwrap_or_else(|e| panic!("IR flop {f}: {e}"));
    }
}

/// The cells `cur = mux(phase; rom_data, IR)` of the top: one per bit, found by their pins
/// (the byte the decoder reads at the boundary is `rom_data`; in fetch phase 1 it is `IR`).
fn cur_muxes(net: &FlatNetlist, l: &TopLayout) -> Vec<usize> {
    let q0 = net.first_flop_id() as u32;
    let rom0 = 2 + 2; // clk, rst, then rom_data bit 0: ids 2 + 0, 2 + 1, 2 + 2
    let mut out = Vec::new();
    for (j, c) in net.cells.iter().enumerate() {
        if c.kind != hnl_flat::CellKind::Mux2 {
            continue;
        }
        let ids = &c.ins;
        let is_rom = |id: u32| (rom0..rom0 + 8).contains(&id);
        let is_ir = |id: u32| l.ir.iter().any(|&f| q0 + f as u32 == id);
        let is_phase = |id: u32| id == q0 + l.phase as u32;
        if ids.iter().any(|&i| is_rom(i))
            && ids.iter().any(|&i| is_ir(i))
            && ids.iter().any(|&i| is_phase(i))
        {
            out.push(j);
        }
    }
    out
}

#[test]
fn a_stale_ir_read_at_a_boundary_is_found_by_the_refinement() {
    // This is what justifies leaving IR out of the claim's state: it is free on boundary
    // states, so a netlist that READS it there (the byte mux swapped, so the decoder sees IR
    // while phase is 0) changes the result, and the refinement says SAT.
    for w in [8usize, 12] {
        let (net, parts) = at(w);
        let muxes = cur_muxes(net, &parts.layout);
        assert_eq!(muxes.len(), 8, "w{w}: one byte mux per bit of cur");
        let r = parts.refinement();
        for &cell in &muxes {
            let m = apply(net, &Mutation::MuxSwap { cell }).unwrap();
            sat(refine(w, &m, &r), &format!("w{w} stale IR via cell {cell}"));
        }
    }
}

// ------------------------------------------------------------------------ phase obs --

/// `net` with the `phase` pin tied to constant `value` (the flop is untouched).
fn phase_pin_tied(net: &FlatNetlist, value: bool) -> FlatNetlist {
    let mut m = net.clone();
    let p = m.outputs.iter_mut().find(|p| p.name == "phase").unwrap();
    p.bits = vec![u32::from(value)];
    m
}

#[test]
fn the_phase_pin_is_observed_zero_at_clock_one_and_one_at_clock_two() {
    for w in [8usize, 12] {
        let (net, parts) = at(w);
        let r = parts.refinement();
        refine(w, net, &r).expect("the real phase pin is 0 then 1");
        for value in [false, true] {
            let m = phase_pin_tied(net, value);
            let c = sat(refine(w, &m, &r), &format!("w{w} phase tied to {value}"));
            assert!(
                c.groups.iter().any(|g| g.contains("phase")),
                "{:?}",
                c.groups
            );
        }
    }
}

// ------------------------------------------------------------------------------ dbg --

fn input_bits(net: &FlatNetlist) -> usize {
    net.input_bits() as usize
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn bit(&mut self) -> bool {
        self.next() >> 33 & 1 == 1
    }
}

#[test]
fn the_cut_has_the_shape_the_module_says_and_the_same_dbg_as_the_whole_cpu() {
    for w in [8usize, 12] {
        let (net, parts) = at(w);
        let cut = dbg_cut(net).unwrap();
        cut.validate().unwrap();
        assert!(cut.flops.is_empty());
        assert_eq!(cut.cells, net.cells);
        let names: Vec<&str> = cut.inputs.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["clk", "rst", "rom_data", "test", "q"]);
        assert_eq!(names[PORT_STATE], "q");
        assert_eq!(cut.inputs[PORT_STATE].width as usize, net.flops.len());
        assert_eq!(cut.outputs.len(), 1);
        assert_eq!(cut.outputs[0].name, "dbg");
        assert_eq!(cut.outputs[0].bits, {
            net.outputs
                .iter()
                .find(|p| p.name == "dbg")
                .unwrap()
                .bits
                .clone()
        });
        // Flop k's id is bit k of q: the layout of the whole CPU indexes the cut's q.
        assert_eq!(cut.first_cell_id(), net.first_cell_id());
        // Same dbg, from random states and bytes (reachable or not).
        let dbg_at: usize = net
            .outputs
            .iter()
            .take_while(|p| p.name != "dbg")
            .map(|p| p.bits.len())
            .sum();
        let (mut full, cutm) = (Machine::new(net).unwrap(), Machine::new(&cut).unwrap());
        let mut rng = Rng(0x1234_5678 + w as u64);
        let mut halted_seen = 0;
        for _ in 0..3000 {
            let q: Vec<bool> = (0..net.flops.len()).map(|_| rng.bit()).collect();
            full.set_state(&q).unwrap();
            let rom = rng.next() as u8;
            let test = rng.bit();
            let mut ins = vec![false, false];
            ins.extend((0..8).map(|i| (rom >> i) & 1 == 1));
            ins.push(test);
            let mut cut_ins = ins.clone();
            cut_ins.extend(q.iter().copied());
            assert_eq!(cut_ins.len(), input_bits(&cut));
            let out_full = full.outputs(&ins).unwrap();
            let out_cut = cutm.outputs(&cut_ins).unwrap();
            assert_eq!(out_full[dbg_at..dbg_at + 4], out_cut[..], "w{w}");
            halted_seen += usize::from(q[parts.layout.halted]);
        }
        assert!(halted_seen > 1000, "both halves of the mux are exercised");
    }
}

#[test]
fn the_dbg_claim_holds_and_a_wrong_peek_is_sat() {
    for w in [8usize, 12] {
        let (net, parts) = at(w);
        let cut = dbg_cut(net).unwrap();
        let spec = DbgSpec::of(&parts.layout);
        assert_eq!(dbg_claim(w, &spec).id(), dbg_id(w));
        prove(&dbg_claim(w, &spec), &cut, &limits()).expect("dbg = halted ? R[rom[3:0]] : ACC");
        for rule in [DbgRule::Swapped, DbgRule::PeeksByIr] {
            let wrong = DbgSpec::of(&parts.layout).with_rule(rule);
            sat(
                prove(&dbg_claim(w, &wrong), &cut, &limits()),
                &format!("{rule:?}"),
            );
        }
    }
}

#[test]
fn swapping_the_dbg_mux_is_invisible_to_the_refinement_and_caught_by_the_dbg_claim() {
    // The mutant a reviewer tried: `mux_bus(&rdata, &acc, halted)` for `mux_bus(&acc, &rdata,
    // halted)` in top.rs, i.e. the final dbg mux with its data pins swapped.
    for w in [8usize, 12] {
        let (net, parts) = at(w);
        let r = parts.refinement();
        let c0 = net.first_cell_id() as u32;
        let dbg = net.outputs.iter().find(|p| p.name == "dbg").unwrap();
        for &bit in &dbg.bits {
            let cell = (bit - c0) as usize;
            assert_eq!(net.cells[cell].kind, hnl_flat::CellKind::Mux2);
            let m = apply(net, &Mutation::MuxSwap { cell }).unwrap();
            // The refinement ignores the pin by construction: it still holds.
            refine(w, &m, &r).expect("the refinement cannot see the dbg pin");
            // The dbg claim, on the cut of the mutant, does.
            let cut = dbg_cut(&m).unwrap();
            let spec = DbgSpec::of(&parts.layout);
            sat(
                prove(&dbg_claim(w, &spec), &cut, &limits()),
                "swapped dbg mux",
            );
        }
    }
}

#[test]
fn every_single_gate_edit_of_the_dbg_cone_is_caught_or_irrelevant_to_the_pin() {
    // A cell of the cone whose edit survives is one the pin does not depend on: `raddr` is the
    // ROM nibble while halted, the instruction's own nibble (`cur`) only while running, and
    // while running `dbg` is `ACC`. So the low four bits of the `cur` mux are in the cone and
    // are irrelevant. Each survivor is checked by simulation against the original cut.
    for w in [8usize, 12] {
        let (net, parts) = at(w);
        let cut = dbg_cut(net).unwrap();
        let spec = DbgSpec::of(&parts.layout);
        let cur: Vec<usize> = cur_muxes(net, &parts.layout);
        let edits = catalogue(&cut, 100_000);
        assert!(edits.len() > 200, "{}", edits.len());
        let (mut caught, mut survivors) = (0, Vec::new());
        for m in &edits {
            let mutant = apply(&cut, m).unwrap();
            match prove(&dbg_claim(w, &spec), &mutant, &limits()) {
                Err(Failure::Counterexample(_)) => caught += 1,
                Ok(_) => survivors.push(m.clone()),
                Err(e) => panic!("{m:?}: {e}"),
            }
        }
        assert_eq!(caught + survivors.len(), edits.len());
        assert!(survivors.len() <= 16, "w{w}: {survivors:?}");
        for m in &survivors {
            let cell = match m {
                Mutation::MuxSwap { cell }
                | Mutation::Invert { cell }
                | Mutation::Stuck { cell, .. }
                | Mutation::Sibling { cell, .. } => *cell,
                other => panic!("{other:?}"),
            };
            assert!(
                cur[..4].contains(&cell),
                "w{w}: survivor {m:?} is not a cur mux"
            );
            let mutant = apply(&cut, m).unwrap();
            let (a, b) = (Machine::new(&cut).unwrap(), Machine::new(&mutant).unwrap());
            let mut rng = Rng(99);
            for _ in 0..4000 {
                let ins: Vec<bool> = (0..input_bits(&cut)).map(|_| rng.bit()).collect();
                assert_eq!(a.outputs(&ins).unwrap(), b.outputs(&ins).unwrap(), "{m:?}");
            }
        }
        assert!(caught > edits.len() * 9 / 10);
    }
}

/// One way to move a scalar ISA state away from reset.
type Poke = Box<dyn Fn(&mut cpu_lockstep::ArchState)>;

// ------------------------------------------------------------------------ the report --

#[test]
fn the_printed_rung_of_a_refine_row_is_checked_not_tested() {
    let g = generate(cpus(), specs()).expect("the CPU claims hold");
    let lines = report(&g);
    let refine_lines: Vec<&String> = lines.iter().filter(|l| l.contains("/refine ")).collect();
    assert_eq!(refine_lines.len(), 2);
    for l in &lines {
        if l.starts_with("gate/") {
            assert!(l.contains(" rung checked "), "{l}");
            assert_eq!(forbidden_word_in(l), None, "{l}");
        }
    }
    // One line per row: six rows a width, then the evidence line of each report.
    assert_eq!(lines.iter().filter(|l| l.starts_with("gate/")).count(), 12);
}

// ----------------------------------------------------------------------- Inv, Init_A --

/// A constant-true `Inv`.
struct AlwaysTrue;
impl Pred for AlwaysTrue {
    fn eval<D: BvDomain>(&self, d: &mut D, _io: &SpecIo<D::V>) -> D::V {
        d.constant(1, 1)
    }
}

#[test]
fn the_stack_pointer_invariant_is_not_needed_by_this_isa_model() {
    // VER18 12.3's necessity control ("drop the invariant and the claim must fail") cannot be
    // shown here: the model gives the as-built behaviour at sp = 3 (it indexes like 2), so the
    // netlist agrees with it there too. The invariant is stated, and 1-inductive, but the
    // refinement holds without it.
    for w in [8usize, 12] {
        let (net, parts) = at(w);
        let t = AlwaysTrue;
        let r = Refinement::new(&parts.machine, MACHINE_SRC, 2)
            .abs(abs_map(&parts.layout, ORACLE_FROM_KIT))
            .boundary("phase0", &parts.phase0)
            .inv(&t)
            .rst(&CPU_RST)
            .observe_memory("rom_addr")
            .observe("cy")
            .observe("halted")
            .observe("phase")
            .ignore_output("dbg")
            .data_input("rom_data")
            .reset_input("rst")
            .control_input("test");
        refine(w, net, &r).expect("a constant-true Inv also holds");
    }
}

#[test]
fn init_a_is_the_isa_models_own_reset_state() {
    // `Init_A` is derived from `State::reset`; this ties it to the scalar reset state of the
    // ISA crate (`ArchState::default`) and shows that every one of the 24 fields matters.
    for w in [8usize, 12] {
        let isa = Isa::new(w).unwrap();
        let machine = Ingot4Machine::new(w).unwrap();
        let init_of = |m: &Ingot4Machine, s: &cpu_lockstep::ArchState| -> u64 {
            let packed = pack_states(&isa, std::slice::from_ref(s)).unwrap();
            let fields: Vec<_> = packed.fields().into_iter().cloned().collect();
            let mut d = Concrete::new();
            let ok = hw_proof::refine::Machine::init(m, &mut d, &fields).unwrap();
            values_of(&ok, 1).unwrap()[0]
        };
        assert_eq!(init_of(&machine, &reset_state()), 1);
        // Each field, one at a time, away from reset.
        let mut touched = 0;
        let mut poke: Vec<Poke> = vec![
            Box::new(|s| s.pc = 1),
            Box::new(|s| s.acc = 1),
            Box::new(|s| s.carry = true),
            Box::new(|s| s.stack_ptr = 1),
            Box::new(|s| s.halted = true),
        ];
        for r in 0..16 {
            poke.push(Box::new(move |s| s.regs[r] = 1));
        }
        for k in 0..3 {
            poke.push(Box::new(move |s| s.stack[k] = 1));
        }
        for f in &poke {
            let mut s = reset_state();
            f(&mut s);
            assert_eq!(init_of(&machine, &s), 0);
            touched += 1;
        }
        assert_eq!(touched, 24);
        // The deliberately weak rule only looks at PC.
        let weak = machine.with_init_rule(InitRule::PcZeroOnly);
        let mut s = reset_state();
        s.acc = 3;
        assert_eq!(init_of(&weak, &s), 1);
        s.pc = 1;
        assert_eq!(init_of(&weak, &s), 0);
    }
}
