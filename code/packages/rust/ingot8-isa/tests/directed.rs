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
//!   MOV        every MOV byte x all 256 values (source holds v, destination holds !v)  vs simulator
//!   MVI        every MVI byte x all 256 immediates                                      vs simulator
//!   IN         every IN byte x all 256 pin values                                       vs simulator
//!   OUT        every OUT byte (aliases included) x all 256 `A`, output latches compared vs simulator
//!   M access   every byte that touches M x M in {0000, 00FF, 3F00, 3FFF} x 6 values    vs simulator
//!   (the gate-level model sees the boundary values of each of the above)
//!
//! "Exhaustive" here means exhaustive over those axes and no more: the flags before an ALU
//! instruction are the reset flags (the ALU overwrites all four), the registers not named are
//! fixed values, and the program counter is `0`.

use coding_adventures_intel8008_gatelevel::GateLevelCpu;
use coding_adventures_intel8008_simulator::Simulator;
use ingot8_isa::opcodes::info;
use ingot8_isa::{Class, Machine};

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
        assert!(!m.state.fault, "{}: no fault expected", $name);
        assert!(m.state.check().is_ok(), "{}: state is well formed", $name);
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
        self.step_n(n);
        self.compare(name);
    }

    /// Execute `n` instructions on every machine.
    fn step_n(&mut self, n: usize) {
        for _ in 0..n {
            self.m.step();
            self.sim.step().expect("simulator");
            if let Some(g) = self.gate.as_mut() {
                g.step().expect("gate-level");
            }
        }
    }

    fn compare(&self, name: &str) {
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

// ---------------------------------------------------------------------------------------------
// Value enumerations for the data-movement instructions.
// ---------------------------------------------------------------------------------------------

/// `MVI` of all seven registers (in slot order B C D E H L A), as a program prefix.
fn prelude(regs: [u8; 7]) -> Vec<u8> {
    let mut p = Vec::new();
    for (slot, code) in [0u8, 1, 2, 3, 4, 5, 7].into_iter().enumerate() {
        p.extend_from_slice(&[0x06 | code << 3, regs[slot]]);
    }
    p
}

fn slot_of(c: char) -> Option<usize> {
    "BCDEHLA".find(c)
}

impl Duo {
    fn set_pin(&mut self, port: usize, v: u8) {
        self.m.input[port] = v;
        self.sim.set_input_port(port, v).unwrap();
        if let Some(g) = self.gate.as_mut() {
            g.set_input_port(port, v).unwrap();
        }
    }

    fn assert_latches(&self, name: &str) {
        for p in 0..24 {
            assert_eq!(
                self.sim.get_output_port(p).unwrap(),
                self.m.output[p],
                "{name}: output latch {p}"
            );
            if let Some(g) = self.gate.as_ref() {
                assert_eq!(
                    g.get_output_port(p).unwrap(),
                    self.m.output[p],
                    "{name}: gate output latch {p}"
                );
            }
        }
    }

    /// Load `prelude(regs) ++ tail` at `0x1000` behind a `JMP 0x1000` at address 0, run the jump,
    /// **then** put `mem` at `M` (so every address, `0x0000` included, really receives it: the
    /// program is nowhere near), run the seven `MVI`s and the instruction, and compare registers,
    /// flags, memory at `M` and the output latches.
    fn one(&mut self, regs: [u8; 7], tail: &[u8], mem: Option<u8>, name: &str) {
        let mut p = prelude(regs);
        p.extend_from_slice(tail);
        for (i, &v) in [0x7Cu8, 0x00, 0x10].iter().enumerate() {
            self.poke(i as u16, v);
        }
        for (i, &v) in p.iter().enumerate() {
            self.poke(0x1000 + i as u16, v);
        }
        self.reset();
        self.step_n(1);
        let m_at = (u16::from(regs[4] & 0x3F) << 8) | u16::from(regs[5]);
        if let Some(v) = mem {
            self.poke(m_at, v);
        }
        self.step_n(8);
        self.compare(name);
        self.assert_memory_byte(m_at, name);
        self.assert_latches(name);
    }
}

const BASE: [u8; 7] = [0x11, 0x22, 0x33, 0x44, 0xC5, 0x34, 0x9C];

fn bytes_of(class: Class) -> Vec<u8> {
    (0..=255u8)
        .filter(|&b| info(b).defined && info(b).class == class)
        .collect()
}

/// Every `MOV`, `MVI`, `IN` and `OUT` over `values`, on `d`.
fn data_movement(d: &mut Duo, values: &[u8]) -> usize {
    let mut cases = 0;
    for b in bytes_of(Class::Mov) {
        let (dst, src) = (info(b).dst.unwrap(), info(b).src.unwrap());
        for &v in values {
            let mut regs = BASE;
            let mut mem = None;
            if let Some(i) = slot_of(dst) {
                regs[i] = !v;
            } else {
                mem = Some(!v);
            }
            if let Some(i) = slot_of(src) {
                regs[i] = v;
            } else {
                mem = Some(v);
            }
            d.one(regs, &[b], mem, &format!("MOV {b:#04x} v={v:#04x}"));
            cases += 1;
        }
    }
    for b in bytes_of(Class::Mvi) {
        let dst = info(b).dst.unwrap();
        for &v in values {
            let mut regs = BASE;
            let mut mem = None;
            match slot_of(dst) {
                Some(i) => regs[i] = !v,
                None => mem = Some(!v),
            }
            d.one(regs, &[b, v], mem, &format!("MVI {b:#04x} v={v:#04x}"));
            cases += 1;
        }
    }
    for b in bytes_of(Class::In) {
        let port = usize::from(info(b).port.unwrap());
        for &v in values {
            d.set_pin(port, v);
            d.one(BASE, &[b], None, &format!("IN {b:#04x} pin={v:#04x}"));
            cases += 1;
        }
    }
    for b in bytes_of(Class::Out) {
        for &v in values {
            let mut regs = BASE;
            regs[6] = v;
            d.one(regs, &[b], None, &format!("OUT {b:#04x} a={v:#04x}"));
            cases += 1;
        }
    }
    cases
}

#[test]
fn mov_mvi_in_out_every_value_against_the_simulator() {
    assert_eq!(bytes_of(Class::Mov).len(), 37);
    assert_eq!(bytes_of(Class::Mvi).len(), 8);
    assert_eq!(bytes_of(Class::In).len(), 8);
    let mut d = Duo::new(false);
    let cases = data_movement(&mut d, &all());
    let outs = bytes_of(Class::Out).len();
    assert_eq!(cases, (37 + 8 + 8 + outs) * 256);
}

#[test]
fn mov_mvi_in_out_boundary_values_against_the_gate_level_model() {
    let mut d = Duo::new(true);
    let cases = data_movement(&mut d, &[0x00, 0x01, 0x55, 0x7F, 0x80, 0xAA, 0xFE, 0xFF]);
    assert!(cases > 0);
}

/// Every instruction that touches `M`, with `M` at the corners of the address space (and with
/// `H[7:6]` both clear and set), over six memory values.
fn m_instructions(d: &mut Duo) -> usize {
    let mut cases = 0;
    let touching: Vec<u8> = (0..=255u8)
        .filter(|&b| info(b).defined && format!("{:?}", info(b).mem) != "None")
        .collect();
    assert_eq!(
        touching.len(),
        19,
        "bytes that touch M (the table, F8 holes excluded)"
    );
    for &b in &touching {
        for m_at in [0x0000u16, 0x00FF, 0x3F00, 0x3FFF] {
            for h_high in [0x00u8, 0xC0] {
                for mem in [0x00u8, 0x01, 0x7F, 0x80, 0xFF, 0xA5] {
                    let mut regs = BASE;
                    regs[4] = (m_at >> 8) as u8 | h_high;
                    regs[5] = m_at as u8;
                    // the operand byte is the same value, so MVI M and the immediate ALU forms
                    // see something other than zero
                    d.one(
                        regs,
                        &[b, mem ^ 0x5A],
                        Some(mem),
                        &format!("{b:#04x} M={m_at:#06x} H|={h_high:#04x} mem={mem:#04x}"),
                    );
                    cases += 1;
                }
            }
        }
    }
    cases
}

#[test]
fn every_instruction_that_touches_m_at_the_corners_against_the_simulator() {
    let mut d = Duo::new(false);
    assert!(m_instructions(&mut d) > 0);
}

#[test]
fn every_instruction_that_touches_m_at_the_corners_against_the_gate_level_model() {
    let mut d = Duo::new(true);
    assert!(m_instructions(&mut d) > 0);
}
