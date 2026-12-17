//! # Enumerated differentials against the oracles
//!
//! The randomised campaigns of `tests/oracles.rs` reach many states but cover each operand pair
//! only by chance. These tests *enumerate*: the model is run beside `intel8008-simulator`
//! (and, on boundary values, `intel8008-gatelevel`) over every combination of the axes named in
//! each test, and the two are compared after every case (registers, flags, program counter,
//! stack depth, halted; plus the byte at `M` and the output latches where the instruction can
//! change them).
//!
//! ```text
//!   ALU        8 operations x every `A` x every second operand x CY in {0,1}
//!              x 9 source forms (immediate, B C D E H L A, and M with H[7:6] set)   vs simulator
//!              boundary values {00 01 7F 80 FE FF}, same forms                       vs gate-level
//!   INR / DCR  8 destinations (M included) x all 256 values x 5 flag sources x CY    vs simulator
//!              boundary values                                                       vs gate-level
//!   rotates    4 x all 256 `A` x CY in {0,1}                                         vs both
//! ```
//!
//! "Exhaustive" here means exhaustive over those axes and no more: the flags before an ALU
//! instruction are the reset flags (the ALU overwrites all four), the registers not named are
//! fixed values, and the program counter is `0`.

use coding_adventures_intel8008_gatelevel::GateLevelCpu;
use coding_adventures_intel8008_simulator::Simulator;
use ingot8_isa::Machine;

mod common;
use common::flag_program;

/// The model, the simulator and (optionally) the gate-level model, loaded alike.
struct Duo {
    m: Machine,
    sim: Simulator,
    gate: Option<Box<GateLevelCpu>>,
}

/// Compare the model with an oracle through the accessors both oracles share.
macro_rules! light {
    ($m:expr, $o:expr, $name:expr) => {{
        let (m, o) = (&$m, &$o);
        let regs = [o.b(), o.c(), o.d(), o.e(), o.h(), o.l(), o.a()];
        let f = o.flags();
        assert_eq!(*m.state.regs(), regs, "{}: registers", $name);
        assert_eq!(
            (
                m.state.flags.cy,
                m.state.flags.z,
                m.state.flags.s,
                m.state.flags.p
            ),
            (f.carry, f.zero, f.sign, f.parity),
            "{}: flags",
            $name
        );
        assert_eq!(m.state.pc(), o.pc(), "{}: pc", $name);
        assert_eq!(
            usize::from(m.state.depth),
            o.stack_depth(),
            "{}: depth",
            $name
        );
        assert_eq!(m.state.halted, o.halted(), "{}: halted", $name);
    }};
}

impl Duo {
    fn new(with_gate: bool) -> Duo {
        Duo {
            m: Machine::new(),
            sim: Simulator::new(),
            gate: with_gate.then(|| Box::new(GateLevelCpu::new())),
        }
    }

    fn poke(&mut self, at: u16, v: u8) {
        self.m.poke(at, v);
        self.sim.load_program(&[v], at as usize).unwrap();
        if let Some(g) = self.gate.as_mut() {
            g.load_program(&[v], at as usize).unwrap();
        }
    }

    fn load(&mut self, bytes: &[u8]) {
        for (i, &v) in bytes.iter().enumerate() {
            self.poke(i as u16, v);
        }
    }

    fn reset(&mut self) {
        self.m.reset();
        self.sim.reset();
        if let Some(g) = self.gate.as_mut() {
            g.reset();
        }
    }

    /// Run `n` instructions from reset and compare.
    fn run_from_reset(&mut self, n: usize, name: &str) {
        self.reset();
        for _ in 0..n {
            self.m.step();
            self.sim.step().expect("simulator");
            if let Some(g) = self.gate.as_mut() {
                g.step().expect("gate-level");
            }
        }
        light!(self.m, self.sim, format!("{name} (simulator)"));
        if let Some(g) = self.gate.as_ref() {
            light!(self.m, **g, format!("{name} (gate-level)"));
        }
    }

    /// The byte at an address in every machine must agree.
    fn assert_memory_byte(&self, at: u16, name: &str) {
        assert_eq!(
            self.sim.snapshot().memory[at as usize],
            self.m.peek(at),
            "{name}: memory"
        );
        if let Some(g) = self.gate.as_ref() {
            assert_eq!(
                g.snapshot().memory[at as usize],
                self.m.peek(at),
                "{name}: gate memory"
            );
        }
    }
}

const BOUNDARY: [u8; 6] = [0x00, 0x01, 0x7F, 0x80, 0xFE, 0xFF];

/// `A`/`b` pairs for one ALU operation over the source forms: 0..=5 = B..L, 6 = `M`, 7 = `A`,
/// 8 = immediate.
fn alu_op(d: &mut Duo, op: u8, forms: &[u8], avals: &[u8], bvals: &[u8]) {
    for &form in forms {
        for cy in [false, true] {
            // [MVI A,0x80 ; RLC]  (sets CY)  then the setup of the source, A, and the operation.
            let mut p: Vec<u8> = if cy { vec![0x3E, 0x80, 0x02] } else { vec![] };
            let mut steps = if cy { 2 } else { 0 };
            let (src_at, a_at);
            match form {
                8 => {
                    a_at = p.len() + 1;
                    p.extend_from_slice(&[0x3E, 0, 0xC4 | op << 3, 0]);
                    src_at = a_at + 3;
                    steps += 2;
                }
                7 => {
                    a_at = p.len() + 1;
                    p.extend_from_slice(&[0x3E, 0, 0x80 | op << 3 | 7]);
                    src_at = a_at;
                    steps += 2;
                }
                6 => {
                    // MVI H,0xC5 ; MVI L,0x34 ; MVI A,a ; op M   (M = 0x0534; H[7:6] set)
                    p.extend_from_slice(&[0x26, 0xC5, 0x2E, 0x34]);
                    a_at = p.len() + 1;
                    p.extend_from_slice(&[0x3E, 0, 0x80 | op << 3 | 6]);
                    src_at = 0x0534; // the byte in memory
                    steps += 4;
                }
                r => {
                    src_at = p.len() + 1;
                    p.extend_from_slice(&[0x06 | r << 3, 0]);
                    a_at = p.len() + 1;
                    p.extend_from_slice(&[0x3E, 0, 0x80 | op << 3 | r]);
                    steps += 3;
                }
            }
            d.load(&p);
            for &a in avals {
                d.poke(a_at as u16, a);
                for &b in bvals {
                    if form == 7 && b != a {
                        continue; // the source is A itself
                    }
                    if form != 7 {
                        d.poke(src_at as u16, b);
                    }
                    let name = format!("op {op} form {form} a={a:#04x} b={b:#04x} cy={cy}");
                    d.run_from_reset(steps, &name);
                }
            }
        }
    }
}

fn all() -> Vec<u8> {
    (0..=255).collect()
}

#[test]
fn alu_every_operation_form_operand_and_carry_against_the_simulator() {
    let forms: Vec<u8> = (0..=8).collect();
    let vals = all();
    std::thread::scope(|s| {
        for op in 0..8u8 {
            let (forms, vals) = (&forms, &vals);
            s.spawn(move || {
                let mut d = Duo::new(false);
                alu_op(&mut d, op, forms, vals, vals);
            });
        }
    });
}

#[test]
fn alu_boundary_values_against_the_gate_level_model() {
    std::thread::scope(|s| {
        for op in 0..8u8 {
            s.spawn(move || {
                let mut d = Duo::new(true);
                // immediate, a register, M, and A as the source
                alu_op(&mut d, op, &[8, 1, 6, 7], &BOUNDARY, &BOUNDARY);
            });
        }
    });
}

/// `INR`/`DCR` of every destination.
fn inr_dcr(d: &mut Duo, dests: &[u8], values: &[u8], flag_sources: &[usize]) {
    for &dest in dests {
        for dec in [false, true] {
            for &fi in flag_sources {
                // flags (CY included), then M = 0x0534 via H = 0xC5, L = 0x34, then the value.
                let mut p = flag_program(fi);
                let mut steps = if fi >= 5 { 4 } else { 2 };
                p.extend_from_slice(&[0x26, 0xC5, 0x2E, 0x34]);
                steps += 2;
                let v_at;
                if dest == 6 {
                    v_at = 0x0534usize;
                } else {
                    v_at = p.len() + 1;
                    p.extend_from_slice(&[0x06 | dest << 3, 0]);
                    steps += 1;
                }
                p.push(dest << 3 | u8::from(dec));
                steps += 1;
                d.load(&p);
                for &v in values {
                    d.poke(v_at as u16, v);
                    let name = format!(
                        "{} dest {dest} v={v:#04x} flags {fi}",
                        ["INR", "DCR"][usize::from(dec)]
                    );
                    d.run_from_reset(steps, &name);
                    if dest == 6 {
                        d.assert_memory_byte(0x0534, &name);
                    }
                }
            }
        }
    }
}

#[test]
fn inr_dcr_every_destination_value_and_flags_against_the_simulator() {
    let mut d = Duo::new(false);
    inr_dcr(
        &mut d,
        &(0..8).collect::<Vec<u8>>(),
        &all(),
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
    );
}

#[test]
fn inr_dcr_boundary_values_against_the_gate_level_model() {
    let mut d = Duo::new(true);
    inr_dcr(&mut d, &(0..8).collect::<Vec<u8>>(), &BOUNDARY, &[0, 7]);
}

#[test]
fn rotates_every_accumulator_and_carry_against_both_oracles() {
    let mut d = Duo::new(true);
    for rot in 0..4u8 {
        for cy in [false, true] {
            let mut p: Vec<u8> = if cy { vec![0x3E, 0x80, 0x02] } else { vec![] };
            let steps = if cy { 4 } else { 2 };
            let a_at = p.len() + 1;
            p.extend_from_slice(&[0x3E, 0, rot << 3 | 0x02]);
            d.load(&p);
            for a in 0..=255u8 {
                d.poke(a_at as u16, a);
                d.run_from_reset(steps, &format!("rot {rot} a={a:#04x} cy={cy}"));
            }
        }
    }
}
