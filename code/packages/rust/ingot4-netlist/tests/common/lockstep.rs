//! The top-level lock-step harness: the Ingot-4 netlist (`TopCpu`) against the
//! behavioural `intel4004-simulator`, compared at **every instruction
//! boundary** under the PF46d section 10.1 normalisation.
//!
//! ```text
//!   rom ──► TopCpu.retire()  ──► CpuState ─┐
//!    │                                      ├─ compare (pc mod 2^W, acc, cy, R0..R15,
//!    └────► oracle.step()  ───► registers ──┘            stack ptr + slots, halted)
//! ```
#![allow(dead_code)]

use std::collections::BTreeMap;

use ingot4_netlist::{CpuState, TopCpu};
use intel4004_simulator::Intel4004Simulator;

/// Why a lock-step run stopped without a divergence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// Both machines halted and agreed.
    Halted,
    /// The step bound was reached.
    StepLimit,
    /// The oracle refused to step (unknown opcode, address out of range, ...):
    /// the oracle does not define the behaviour, so comparison ends here.
    OracleError(String),
    /// The next instruction is outside the Ingot-4 subset; the oracle
    /// implements it differently (PF46d section 10.2).
    OutOfSubset { byte: u8, address: usize },
    /// The oracle left the `W`-bit address space (it does not wrap).
    AddressEdge,
}

/// What a lock-step run covered.
#[derive(Debug)]
pub struct Report {
    pub retired: usize,
    pub stop: Stop,
    /// mnemonic (first word) -> times executed
    pub hist: BTreeMap<String, usize>,
    /// deepest JMS nesting reached
    pub max_depth: usize,
    /// netlist clocks consumed
    pub clocks: u64,
}

/// Is `b` one of the 21 opcodes the netlist implements (as an instruction
/// *start*)?  Everything else is a one-byte NOP in the netlist.
pub fn in_subset(b: u8) -> bool {
    match b >> 4 {
        0x0 => b <= 0x01,
        0x1 | 0x4 | 0x5 | 0x8..=0xD => true,
        0x2 => b & 1 == 0,
        0xF => matches!(b & 0xF, 0..=7 | 9),
        _ => false,
    }
}

/// Compare the netlist state with the oracle; `Err` is a readable first
/// divergence (every field, both sides).
pub fn compare(s: &CpuState, o: &Intel4004Simulator, w: usize) -> Result<(), String> {
    let mask = (1u64 << w) - 1;
    let mut bad: Vec<String> = Vec::new();
    let mut chk = |what: String, got: u64, want: u64| {
        if got != want {
            bad.push(format!("{what}: netlist {got:#x}, oracle {want:#x}"));
        }
    };
    chk("pc".into(), u64::from(s.pc), o.pc as u64 & mask);
    chk("acc".into(), u64::from(s.acc), u64::from(o.accumulator));
    chk("carry".into(), u64::from(s.carry), u64::from(o.carry));
    for (r, (&got, &want)) in s.regs.iter().zip(&o.registers).enumerate() {
        chk(format!("R{r}"), u64::from(got), u64::from(want));
    }
    chk(
        "stack_ptr".into(),
        u64::from(s.stack_ptr),
        o.stack_pointer as u64,
    );
    for (k, (&got, &want)) in s.oracle_stack().iter().zip(&o.hw_stack).enumerate() {
        chk(
            format!("stack[{k}]"),
            u64::from(got),
            u64::from(want) & mask,
        );
    }
    chk("halted".into(), u64::from(s.halted), u64::from(o.halted));
    if bad.is_empty() {
        Ok(())
    } else {
        Err(bad.join("; "))
    }
}

/// Run `rom` on a freshly reset netlist and a fresh oracle, comparing at every
/// instruction boundary (and once before the first).  With `subset_only`, a run
/// stops (does not fail) when the oracle is about to execute an opcode outside
/// the Ingot-4 subset.  `Err` carries the first divergence, rendered.
pub fn lockstep(
    cpu: &mut TopCpu,
    rom: &[u8],
    max_steps: usize,
    subset_only: bool,
) -> Result<Report, String> {
    let w = cpu.width();
    let mut rep = Report {
        retired: 0,
        stop: Stop::StepLimit,
        hist: BTreeMap::new(),
        max_depth: 0,
        clocks: 0,
    };
    cpu.reset().map_err(|e| format!("reset: {e}"))?;
    let mut oracle = Intel4004Simulator::new(4096);
    oracle
        .load_program(rom)
        .map_err(|e| format!("load: {e:?}"))?;
    compare(&cpu.state(), &oracle, w).map_err(|e| format!("at reset: {e}"))?;
    let mut depth = 0usize;
    while rep.retired < max_steps {
        if oracle.halted {
            rep.stop = Stop::Halted;
            break;
        }
        if oracle.pc >= 1 << w {
            rep.stop = Stop::AddressEdge;
            break;
        }
        let next = oracle.memory.get(oracle.pc).copied().unwrap_or(0);
        if subset_only && !in_subset(next) {
            rep.stop = Stop::OutOfSubset {
                byte: next,
                address: oracle.pc,
            };
            break;
        }
        let trace = match oracle.step() {
            Ok(t) => t,
            Err(e) => {
                rep.stop = Stop::OracleError(format!("{e:?}"));
                break;
            }
        };
        let r = cpu.retire(rom).map_err(|e| format!("netlist: {e}"))?;
        rep.clocks += u64::from(r.clocks);
        rep.retired += 1;
        let name = trace
            .mnemonic
            .split_whitespace()
            .next()
            .unwrap_or("?")
            .to_string();
        match name.as_str() {
            "JMS" => depth += 1,
            "BBL" => depth = depth.saturating_sub(1),
            _ => {}
        }
        rep.max_depth = rep.max_depth.max(depth);
        *rep.hist.entry(name).or_insert(0) += 1;
        if r.address != trace.address as u64 & ((1u64 << w) - 1) {
            return Err(format!(
                "first divergence after #{} {} @{:#05x}: the netlist retired the instruction at {:#05x}",
                rep.retired, trace.mnemonic, trace.address, r.address
            ));
        }
        compare(&cpu.state(), &oracle, w).map_err(|e| {
            format!(
                "first divergence after #{} {} @{:#05x} (bytes {:#04x} {:?}): {e}",
                rep.retired, trace.mnemonic, trace.address, trace.raw, trace.raw2
            )
        })?;
    }
    Ok(rep)
}

/// Parse Intel HEX data records (type 00) into a byte image, verifying each
/// record's length and checksum.  Test-only and strict.
pub fn parse_hex(text: &str) -> Result<Vec<u8>, String> {
    let mut image: Vec<u8> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let body = line.strip_prefix(':').ok_or("missing ':'")?;
        let bytes: Vec<u8> = (0..body.len() / 2)
            .map(|i| u8::from_str_radix(&body[2 * i..2 * i + 2], 16).map_err(|e| e.to_string()))
            .collect::<Result<_, _>>()?;
        if bytes.len() < 5 || bytes.len() != 5 + bytes[0] as usize {
            return Err(format!("bad record length in {line}"));
        }
        if bytes.iter().fold(0u8, |a, &b| a.wrapping_add(b)) != 0 {
            return Err(format!("bad checksum in {line}"));
        }
        if bytes[3] == 0 {
            let at = (usize::from(bytes[1]) << 8) | usize::from(bytes[2]);
            let data = &bytes[4..bytes.len() - 1];
            if image.len() < at + data.len() {
                image.resize(at + data.len(), 0);
            }
            image[at..at + data.len()].copy_from_slice(data);
        }
    }
    Ok(image)
}
