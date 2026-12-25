//! `intel4004-simulator` `WRR` / `RDR` / `WMP` runs replayed against the netlists of the port
//! bricks (ING05 7.2 row B4).  The simulator is the historical oracle: written long before these
//! bricks, it knows nothing of them.
//!
//! ```text
//!   4004 program ──► simulator (step by step) ──► trace: mnemonic, ACC, rom_port, ram_output[4]
//!                                                   │
//!   port-latch netlist (ROM port)  ◄── WRR: we=1, d=ACC      ──► q == rom_port, rd == RDR's ACC
//!   four port-latch netlists (RAM) ◄── WMP to bank b         ──► q == ram_output[b]
//!   gpio netlist                   ◄── WRR / RDR through OUT ──► rdata == ACC after RDR
//! ```
//!
//! This is `tested` evidence on these programs only, not a claim.

use brick_proofs::bricks::{gpio, port_latch};
use brick_proofs::kit::BrickProof;
use hnl_flat::{FlatNetlist, Machine};
use intel4004_simulator::{
    encode_ldm, encode_rdr, encode_wmp, encode_wrr, Intel4004Simulator, Intel4004Trace,
};

/// DCL, "select RAM bank from the accumulator" (0xFD).
const DCL: u8 = 0xFD;

/// A program that writes every value to the ROM port, reads it back, and writes every value to
/// the output port of every RAM bank, interleaved so that a write to one bank must not disturb
/// the others.
fn program() -> Vec<u8> {
    let mut p = Vec::new();
    for v in 0..16u8 {
        p.extend([encode_ldm(v), encode_wrr(), encode_ldm(0), encode_rdr()]);
    }
    for v in 0..16u8 {
        for bank in 0..4u8 {
            p.extend([
                encode_ldm(bank),
                DCL,
                encode_ldm((v + 5 * bank) & 15),
                encode_wmp(),
            ]);
        }
        p.extend([encode_ldm(15 - v), encode_wrr()]);
    }
    p
}

/// A step of the run: the trace and what the simulator's ports hold afterwards.
struct Step {
    trace: Intel4004Trace,
    bank: usize,
    rom_port: u8,
    ram_output: [u8; 4],
}

fn run() -> Vec<Step> {
    let code = program();
    let mut sim = Intel4004Simulator::new(code.len());
    sim.load_program(&code).unwrap();
    (0..code.len())
        .map(|_| {
            let bank = sim.ram_bank;
            let trace = sim.step().unwrap();
            Step {
                trace,
                bank,
                rom_port: sim.rom_port,
                ram_output: sim.ram_output,
            }
        })
        .collect()
}

fn bits(v: u64, n: usize) -> Vec<bool> {
    (0..n).map(|k| (v >> k) & 1 == 1).collect()
}

fn word(b: &[bool]) -> u64 {
    b.iter().enumerate().map(|(k, &x)| u64::from(x) << k).sum()
}

/// One clock of a netlist: inputs by value in port order, outputs back by port.
fn clock(net: &FlatNetlist, m: &mut Machine<'_>, inputs: &[u64]) -> Vec<u64> {
    let u: Vec<bool> = net
        .inputs
        .iter()
        .zip(inputs)
        .flat_map(|(p, &v)| bits(v, p.width as usize))
        .collect();
    let out = m.step(&u).unwrap();
    let mut at = 0;
    net.outputs
        .iter()
        .map(|p| {
            let w = p.bits.len();
            at += w;
            word(&out[at - w..at])
        })
        .collect()
}

#[test]
fn the_run_exercises_the_three_instructions() {
    let steps = run();
    for m in ["WRR", "RDR", "WMP"] {
        assert!(
            steps.iter().filter(|s| s.trace.mnemonic == m).count() >= 16,
            "{m}"
        );
    }
    assert!((0..4).all(|b| steps
        .iter()
        .any(|s| s.bank == b && s.trace.mnemonic == "WMP")));
}

#[test]
fn port_latches_replay_wrr_rdr_and_wmp() {
    let net = port_latch::Brick.build("readback=1;width=4").unwrap();
    let mut rom = Machine::new(&net).unwrap();
    let mut ram: Vec<Machine<'_>> = (0..4).map(|_| Machine::new(&net).unwrap()).collect();
    // inputs: clk, rst, we, d
    for m in std::iter::once(&mut rom).chain(ram.iter_mut()) {
        clock(&net, m, &[0, 1, 0, 0]);
    }
    for s in run() {
        let acc = u64::from(s.trace.accumulator_before);
        let wrr = u64::from(s.trace.mnemonic == "WRR");
        let out = clock(&net, &mut rom, &[0, 0, wrr, acc]);
        if s.trace.mnemonic == "RDR" {
            assert_eq!(out[1], u64::from(s.trace.accumulator_after), "rd");
        }
        for (b, m) in ram.iter_mut().enumerate() {
            let we = u64::from(s.trace.mnemonic == "WMP" && s.bank == b);
            clock(&net, m, &[0, 0, we, acc]);
            // the next clock shows the value after the edge
            let shown = clock(&net, m, &[0, 0, 0, 0]);
            assert_eq!(shown[0], u64::from(s.ram_output[b]), "bank {b}");
        }
        let shown = clock(&net, &mut rom, &[0, 0, 0, 0]);
        assert_eq!(shown[0], u64::from(s.rom_port));
        assert_eq!(shown[1], u64::from(s.rom_port));
    }
}

#[test]
fn gpio_replays_wrr_and_rdr_through_its_out_register() {
    let net = gpio::Brick.build("dir=1;width=4").unwrap();
    let mut m = Machine::new(&net).unwrap();
    // inputs: clk, rst, sel, we, reg_addr, wdata, pin_in
    clock(&net, &mut m, &[0, 1, 0, 0, 0, 0, 0]);
    clock(&net, &mut m, &[0, 0, 1, 1, 1, 0xF, 0]); // every pin an output
    let mut pin = 0;
    for s in run() {
        let acc = u64::from(s.trace.accumulator_before);
        match s.trace.mnemonic.as_str() {
            "WRR" => {
                clock(&net, &mut m, &[0, 0, 1, 1, 0, acc, pin]);
            }
            "RDR" => {
                let out = clock(&net, &mut m, &[0, 0, 1, 0, 0, 0, pin]);
                assert_eq!(out[0], u64::from(s.trace.accumulator_after));
            }
            _ => {}
        }
        // outputs: rdata, pin_out, pin_oe; the pins loop back
        let out = clock(&net, &mut m, &[0, 0, 0, 0, 0, 0, pin]);
        assert_eq!(out[1], u64::from(s.rom_port));
        assert_eq!(out[2], 0xF);
        pin = out[1];
    }
    // the looped-back pin reaches IN two clocks later
    clock(&net, &mut m, &[0, 0, 0, 0, 2, 0, pin]);
    clock(&net, &mut m, &[0, 0, 0, 0, 2, 0, pin]);
    let out = clock(&net, &mut m, &[0, 0, 0, 0, 2, 0, pin]);
    assert_eq!(out[0], pin);
}
