//! Oracle adapters over `intel4004-gatelevel`.
#![allow(dead_code)]

use super::{comb_check, Vectors};
use gate_netlist_format::Netlist;
use intel4004_gatelevel::{GateState, Intel4004GateLevel};

/// The ALU op codes (mirrors `ingot4_netlist::alu_op`) and the one-byte
/// instruction that exercises each on the oracle CPU.  `PASS_B` uses `LD R3`
/// (`0xA3`) so operand `b` is register 3; `HOLD` is `NOP`.
pub fn alu_instruction(op: u8) -> Option<u8> {
    Some(match op {
        0 => 0x00,        // HOLD  -> NOP
        1 => 0xA3,        // PASS_B-> LD R3
        2 => 0x83,        // ADD   -> ADD R3
        3 => 0x93,        // SUB   -> SUB R3
        4 => 0xF2,        // IAC
        5 => 0xF4,        // CMA
        6 => 0xF1,        // CLC
        7 => 0xF3,        // CMC
        8 => 0xF7,        // TCC
        9 => 0xF0,        // CLB
        10 => 0xF5,       // RAL
        11 => 0xF6,       // RAR
        12 => 0xF9,       // TCS
        _ => return None, // reserved
    })
}

/// A reusable oracle CPU: restore a state, run one instruction, read back.
pub struct AluOracle {
    cpu: Intel4004GateLevel,
    base: GateState,
}

impl AluOracle {
    pub fn new() -> Self {
        let cpu = Intel4004GateLevel::new();
        let base = cpu.snapshot();
        AluOracle { cpu, base }
    }

    /// Run `op` on `(a, b, cy)` and return `(acc, cy)`; `None` for a reserved op.
    pub fn run(&mut self, op: u8, a: u8, b: u8, cy: bool) -> Option<(u8, bool)> {
        let byte = alu_instruction(op)?;
        let mut s = self.base.clone();
        s.accumulator = a;
        s.registers[3] = b;
        s.carry = cy;
        s.rom[0] = byte;
        s.pc = 0;
        s.halted = false;
        self.cpu.restore(&s).expect("restore");
        self.cpu.step().expect("step");
        Some((self.cpu.accumulator(), self.cpu.carry()))
    }
}

/// Expected `(result, cy_out)` for every vector: the oracle CPU for the 13
/// defined ops, and the documented rule (reserved ops = HOLD) for 13..=15.
pub fn expected_table() -> &'static [(u8, bool)] {
    static T: std::sync::OnceLock<Vec<(u8, bool)>> = std::sync::OnceLock::new();
    T.get_or_init(compute_table)
}

fn compute_table() -> Vec<(u8, bool)> {
    let mut oracle = AluOracle::new();
    let mut t = Vec::with_capacity(8192);
    for idx in 0..8192usize {
        let (op, a, b, cy) = (
            (idx & 15) as u8,
            ((idx >> 4) & 15) as u8,
            ((idx >> 8) & 15) as u8,
            (idx >> 12) & 1 == 1,
        );
        t.push(oracle.run(op, a, b, cy).unwrap_or((a, cy)));
    }
    t
}

pub fn alu_check(nl: &Netlist, table: &[(u8, bool)]) -> Result<(), String> {
    comb_check(
        nl,
        &[("op", 4), ("a", 4), ("b", 4), ("cy", 1)],
        &[("result", 4), ("cy_out", 1)],
        Vectors::Exhaustive,
        &|v| {
            let idx = (v[0] | (v[1] << 4) | (v[2] << 8) | (v[3] << 12)) as usize;
            let (r, c) = table[idx];
            vec![u64::from(r), u64::from(c)]
        },
    )
}
