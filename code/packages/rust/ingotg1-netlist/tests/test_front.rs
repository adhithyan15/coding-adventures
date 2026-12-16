//! G1-05: the `ir` capture and the `done` flop (`ig1_front`), clocked, against the ISA model.
//!
//! 64 independent random sequences run side by side (the simulator's 64 bit-parallel lanes),
//! 400 clocks each, with a random asynchronous reset now and then. Every clock, before the edge:
//!
//! * `ir` equals the byte the ROM presented on the *previous* edge (0x00 after reset),
//! * `done_eff`, `go` and the decoded lines equal the reference for `(ir, done, start)`,
//! * after the edge `done` equals `ingotg1_isa::step::done_step(done, t, ir)`, evaluated
//!   by the ISA model itself (`array_step` on the concrete domain).

mod common;

use common::*;
use gate_netlist_format::Netlist;
use hardware_vm::hnl::HnlSimulator64;
use hnl_builder::NetlistBuilder;
use ingotg1_isa::concrete::step_cases;
use ingotg1_isa::opcodes::{decode as isa_decode, Instr, END_BYTE};
use ingotg1_isa::state::{ArrayScalar, Clock};
use ingotg1_netlist::{front, front_module, DECODER_SINGLE_PORTS};

fn front_nl(module: bool) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let rom = b.input("rom_data", 8);
    let start = b.input_bit("start");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    if module {
        let name = front_module(&mut b);
        let o = b.instance(
            "u_front",
            &name,
            &[
                ("rom_data", &rom),
                ("start", &vec![start]),
                ("clk", &vec![clk]),
                ("rst", &vec![rst]),
            ],
        );
        let ir = b.out_bus(&o, "ir");
        b.output_bus("ir", &ir);
        for p in ["done", "done_eff", "go"] {
            let s = b.out_sig(&o, p);
            b.output_sig(p, s);
        }
        let rd = b.out_bus(&o, "rd");
        b.output_bus("rd", &rd);
        for p in DECODER_SINGLE_PORTS {
            let s = b.out_sig(&o, p);
            b.output_sig(p, s);
        }
    } else {
        let f = front(&mut b, &rom, start, clk, rst);
        b.output_bus("ir", &f.ir);
        b.output_sig("done", f.done);
        b.output_sig("done_eff", f.done_eff);
        b.output_sig("go", f.go);
        b.output_bus("rd", &f.dec.rd);
        for (p, s) in DECODER_SINGLE_PORTS.iter().zip(f.dec.singles()) {
            b.output_sig(p, s);
        }
    }
    b.finish().expect("build")
}

/// The decoder reference: `[rd, h_mov .. end]` for `(byte, go)`, written from `Instr`.
fn expected_lines(byte: u8, go: bool) -> Vec<u64> {
    let i = isa_decode(byte);
    let u = |x: bool| u64::from(x);
    let g = |x: bool| u64::from(x && go);
    let rd = match i {
        Instr::Ldi { rd, .. } | Instr::Two { rd, .. } | Instr::One { rd, .. } => u64::from(rd),
        Instr::Rds { rd, .. } => u64::from(rd),
        _ => u64::from((byte >> 2) & 3),
    };
    use ingotg1_isa::opcodes::Op2::*;
    let two = |o| matches!(i, Instr::Two { op, .. } if op == o);
    vec![
        rd,
        u(two(Mov)),
        u(two(Add)),
        u(two(Sub)),
        u(two(And)),
        u(two(Or)),
        u(two(Xor)),
        u(matches!(i, Instr::Ldi { .. })),
        u(matches!(i, Instr::One { .. })),
        u(matches!(i, Instr::Rds { .. })),
        g(i.writes_reg().is_some()),
        g(matches!(i, Instr::Out { .. })),
        g(matches!(i, Instr::Two { op, .. } if op.is_compare())),
        g(matches!(i, Instr::Mset)),
        g(matches!(i, Instr::Mnot)),
        g(matches!(i, Instr::End)),
    ]
}

fn run(nl: &Netlist, cycles: usize, seed: u64) -> Result<usize, String> {
    let mut sim = HnlSimulator64::new(nl).map_err(|e| format!("simulator: {e:?}"))?;
    let mut rng = Rng::new(seed);
    // model state per simulator lane
    let mut ir = [0u8; 64];
    let mut done = [false; 64];
    let mut checks = 0;
    for cyc in 0..cycles {
        let mut rom = [0u8; 64];
        let mut start = [false; 64];
        let mut rst = [false; 64];
        for l in 0..64 {
            rom[l] = match rng.below(8) {
                0 => END_BYTE,
                1 => 0xE4,
                2 => 0xE5,
                _ => rng.next() as u8,
            };
            start[l] = rng.below(6) == 0;
            // reset in cycle 0 for everyone, then rarely
            rst[l] = cyc == 0 || rng.below(40) == 0;
        }
        let lanes_of = |f: &dyn Fn(usize) -> u64, w: u32| -> Vec<u64> {
            (0..w)
                .map(|bit| (0..64).fold(0u64, |a, l| a | (((f(l) >> bit) & 1) << l)))
                .collect()
        };
        sim.set_input_lanes("rom_data", &lanes_of(&|l| u64::from(rom[l]), 8))
            .map_err(|e| format!("{e:?}"))?;
        sim.set_input_lanes("start", &lanes_of(&|l| u64::from(start[l]), 1))
            .map_err(|e| format!("{e:?}"))?;
        sim.set_input_lanes("rst", &lanes_of(&|l| u64::from(rst[l]), 1))
            .map_err(|e| format!("{e:?}"))?;
        // an asynchronous reset acts at once
        for l in 0..64 {
            if rst[l] {
                ir[l] = 0;
                done[l] = false;
            }
        }
        for l in 0..64 {
            let done_eff = done[l] && !start[l];
            let go = !done_eff;
            let mut want = vec![u64::from(ir[l]), u64::from(done[l])];
            want.push(u64::from(done_eff));
            want.push(u64::from(go));
            want.extend(expected_lines(ir[l], go));
            let names: Vec<&str> = ["ir", "done", "done_eff", "go", "rd"]
                .into_iter()
                .chain(DECODER_SINGLE_PORTS)
                .collect();
            let mut got = Vec::new();
            for p in &names {
                got.push(sim.read_lane(p, l).map_err(|e| format!("{e:?}"))?);
            }
            if let Some(k) = (0..names.len()).find(|&k| got[k] != want[k]) {
                return Err(format!(
                    "mismatch: port {} cycle {cyc} lane {l}: got {:#x}, want {:#x} (rom {:#04x}, start {})",
                    names[k], got[k], want[k], rom[l], start[l]
                ));
            }
            checks += 1;
        }
        sim.tick("clk").map_err(|e| format!("{e:?}"))?;
        // the model's clock: done' from the ISA's own array_step, ir' = rom
        let cases: Vec<(ArrayScalar, Clock)> = (0..64)
            .map(|l| {
                let s = ArrayScalar {
                    done: done[l],
                    ..Default::default()
                };
                let c = Clock {
                    byte: ir[l],
                    t: if start[l] { 0 } else { 5 },
                    g: 0,
                    y: 0,
                    f: 0,
                };
                (s, c)
            })
            .collect();
        let next = step_cases(&cases).map_err(|e| format!("model: {e:?}"))?;
        for l in 0..64 {
            if !rst[l] {
                done[l] = next[l].done;
                ir[l] = rom[l];
            }
        }
    }
    Ok(checks)
}

#[test]
fn ir_and_done_follow_the_isa_model_clock_by_clock() {
    let nl = front_nl(false);
    assert_valid(&nl);
    let n = run(&nl, 400, 0xF107).expect("front matches the model");
    assert_eq!(n, 400 * 64);
}

#[test]
fn the_module_form_behaves_the_same() {
    let nl = front_nl(true);
    assert_valid(&nl);
    run(&nl, 150, 0xF108).expect("module form");
    assert_eq!(cell_count(&nl), cell_count(&front_nl(false)));
}

#[test]
fn state_is_nine_flops_all_with_reset() {
    let nl = front_nl(false);
    assert_eq!(count_kind(&nl, "DFF_R"), 9);
    assert_eq!(count_kind(&nl, "DFF"), 0);
    assert_eq!(cell_count(&nl), 39 + 9 + 4);
}

#[test]
fn end_freezes_and_slot_zero_forgets_it() {
    // END executes (it is in ir), done rises, the next non-slot-0 clocks are frozen, and
    // a slot-0 clock runs its instruction and drops done again.
    let nl = front_nl(false);
    let mut sim = HnlSimulator64::new(&nl).unwrap();
    let set = |sim: &mut HnlSimulator64, name: &str, v: u64, w: usize| {
        let lanes: Vec<u64> = (0..w)
            .map(|b| if (v >> b) & 1 == 1 { u64::MAX } else { 0 })
            .collect();
        sim.set_input_lanes(name, &lanes).unwrap();
    };
    let rd = |sim: &HnlSimulator64, p: &str| sim.read_lane(p, 0).unwrap();
    set(&mut sim, "rst", 1, 1);
    set(&mut sim, "start", 0, 1);
    set(&mut sim, "rom_data", u64::from(END_BYTE), 8);
    sim.tick("clk").unwrap();
    set(&mut sim, "rst", 0, 1);
    // ir = 0 after reset, rom = END: this clock executes a no-op, END is captured
    assert_eq!((rd(&sim, "ir"), rd(&sim, "done")), (0, 0));
    sim.tick("clk").unwrap();
    // END is in ir and executing: `end` is high, done not yet
    assert_eq!(
        (rd(&sim, "ir"), rd(&sim, "end"), rd(&sim, "done")),
        (0xFF, 1, 0)
    );
    set(&mut sim, "rom_data", 0x85, 8); // LDI r0,5
    sim.tick("clk").unwrap();
    // done is set; ir = LDI but frozen: `we` is low although LDI writes a register
    assert_eq!(
        (rd(&sim, "ir"), rd(&sim, "done"), rd(&sim, "go")),
        (0x85, 1, 0)
    );
    assert_eq!((rd(&sim, "we"), rd(&sim, "h_ldi")), (0, 1));
    // the same clock at slot 0 forgets END: the LDI runs
    set(&mut sim, "start", 1, 1);
    assert_eq!(
        (rd(&sim, "done_eff"), rd(&sim, "go"), rd(&sim, "we")),
        (0, 1, 1)
    );
    sim.tick("clk").unwrap();
    assert_eq!(rd(&sim, "done"), 0);
}

#[test]
fn sabotage_ir0_without_reset_is_caught() {
    // the first `ir` flop loses its reset: the run (which resets mid-sequence) must notice
    let nl = front_nl(false);
    let mut bad = nl.flatten().unwrap();
    let top = bad.top.clone();
    let m = bad.modules.get_mut(&top).unwrap();
    let inst = m
        .instances
        .iter_mut()
        .find(|i| i.cell_type == "DFF_R")
        .unwrap();
    inst.cell_type = "DFF".to_string();
    inst.connections.remove("R");
    let e = run(&bad, 400, 0xF107).expect_err("must be caught");
    assert!(is_mismatch(&e), "{e}");
}

#[test]
fn sabotage_done_not_set_by_end_is_caught() {
    // Find the OR2 whose output is the D input of the `done` flop (the flop whose D is not a
    // `rom_data` bit) and turn it into an AND: END can no longer set `done`.
    let nl = front_nl(false);
    let flat = nl.flatten().unwrap();
    let top = flat.top.clone();
    let m = &flat.modules[&top];
    let done_flop = m
        .instances
        .iter()
        .find(|i| i.cell_type == "DFF_R" && i.connections["D"].net != "rom_data")
        .expect("the done flop");
    let d_net = done_flop.connections["D"].clone();
    let k = m
        .instances
        .iter()
        .position(|i| i.cell_type == "OR2" && i.connections["Y"] == d_net)
        .expect("the OR2 driving done");
    let mut bad = flat.clone();
    bad.modules.get_mut(&top).unwrap().instances[k].cell_type = "AND2".to_string();
    let e = run(&bad, 400, 0xF107).expect_err("must be caught");
    assert!(e.starts_with("mismatch: port done "), "{e}");
}

#[test]
fn every_single_cell_mutation_of_the_front_end_is_caught() {
    let nl = front_nl(false);
    let check = |n: &Netlist| run(n, 400, 0xF107);
    let (total, alive) = survivors(&nl, &check);
    println!(
        "ig1_front: swept {total} single-cell mutants, {} survived",
        alive.len()
    );
    assert!(total >= 40, "swept {total} mutants");
    assert!(alive.is_empty(), "front mutants that survived: {alive:?}");
}
