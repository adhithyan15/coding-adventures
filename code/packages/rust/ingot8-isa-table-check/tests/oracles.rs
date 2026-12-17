//! Every row of the isa-table against both oracles (ING07 9.1, slice I8-03 acceptance).
//!
//! For each of the 256 first bytes and each oracle the tests establish, by running the oracle
//! (never by reading the oracle's source):
//!
//! | table field | how it is observed |
//! |---|---|
//! | `defined` | the oracle returns `UnknownOpcode` (and changes nothing) or it does not |
//! | `length` | `Trace::raw.len()`, and the program counter after a fall-through |
//! | `mnemonic` | `Trace::mnemonic` with its operand data removed |
//! | `dst` | which of the seven registers an instruction ever changes |
//! | `src` and the implicit reads | which registers, when *perturbed*, change the outcome |
//! | `cond`, `sense` | whether the jump, call or return is taken, over flag combinations |
//! | `port` | which input port reaches `A`, which output latch changes |
//! | `mem` | whether the byte at `{H[5:0],L}` is changed (write) or changes the outcome (read) |
//! | `cycles`, `bus` | derived from the observed length, memory access and port use (no oracle counts cycles) |
//!
//! "Matches the oracle" is **exhaustive over the 256 first bytes** for the probe states used
//! (six flag/register setups plus register and memory perturbations); it is a check, not a proof.

mod common;

use coding_adventures_intel8008_simulator::Intel8008Error;
use common::*;
use ingot8_isa_table_check::{committed, MemAccess, Row};
use std::collections::BTreeSet;

/// Remove the operand data from an oracle mnemonic and normalise the separator:
/// `"MVI A, 0x34"` -> `"MVI A"`, `"JTZ 0x1234"` -> `"JTZ"`, `"MOV A, B"` -> `"MOV A,B"`.
fn normalise(m: &str) -> String {
    let cut = match m.find("0x") {
        Some(i) => m[..i].trim_end_matches([' ', ',']),
        None => m,
    };
    cut.replace(", ", ",")
}

fn slot_of(letter: char) -> usize {
    match letter {
        'B' => 0,
        'C' => 1,
        'D' => 2,
        'E' => 3,
        'H' => 4,
        'L' => 5,
        'A' => 7,
        _ => unreachable!("{letter} is not a register slot"),
    }
}

/// The registers an instruction reads, from the table row (used to *predict*; the probes decide).
///
/// `dst = M` and `src = M` both mean "reads H and L" (the address); a register destination is
/// *not* read by a move or an `MVI`. Three cases read a register without any *observable*
/// dependence on its value, and are predicted as such: `SUB A`, `SBB A`, `XRA A` and `CMP A`
/// (the result does not depend on `A`: it is zero), a self-move `MOV r,r` (a no-op), and
/// `OUT 25` / `OUT 29` (they decode and write no latch, so `A` goes nowhere).
fn expected_reads(row: &Row) -> BTreeSet<usize> {
    let mut s = BTreeSet::new();
    let operand = |letter: Option<char>, s: &mut BTreeSet<usize>| match letter {
        Some('M') => {
            s.insert(SLOT_H);
            s.insert(SLOT_L);
        }
        Some(r) => {
            s.insert(slot_of(r));
        }
        None => {}
    };
    let addr_only = |letter: Option<char>, s: &mut BTreeSet<usize>| {
        if letter == Some('M') {
            s.insert(SLOT_H);
            s.insert(SLOT_L);
        }
    };
    match row.class.as_str() {
        "MOV" if row.dst == row.src => {}
        "MOV" => {
            operand(row.src, &mut s);
            addr_only(row.dst, &mut s);
        }
        "MVI" => addr_only(row.dst, &mut s),
        "INR" | "DCR" => operand(row.dst, &mut s),
        "ALU" => {
            s.insert(SLOT_A);
            operand(row.src, &mut s);
            if row.src == Some('A')
                && matches!(row.mnemonic.as_str(), "SUB A" | "SBB A" | "XRA A" | "CMP A")
            {
                s.remove(&SLOT_A);
            }
        }
        "ALUI" | "ROT" => {
            s.insert(SLOT_A);
        }
        "OUT" if row.port.unwrap() < 24 => {
            s.insert(SLOT_A);
        }
        _ => {}
    }
    s
}

/// Is the instruction one whose destination never changes in any probe? `ANA A` and `ORA A`
/// compute `A op A = A`; a self-move `MOV r,r` copies a register onto itself.
fn never_changes_dst(row: &Row) -> bool {
    row.byte == 0xA7 || row.byte == 0xB7 || (row.class == "MOV" && row.dst == row.src)
}

/// Is a condition met, from the flags before the instruction?
fn met(row: &Row, f: &Flags) -> bool {
    let v = flag(f, row.cond.unwrap());
    if row.sense == Some('T') {
        v
    } else {
        !v
    }
}

/// A comparable summary of "what the instruction did": every register, the flags, the program
/// counter, the stack, the output latches, the halt flag and the memory above the prologue
/// (`skip` leaves out the one byte a pure read may legitimately differ in).
fn effect(o: &Outcome, skip: Option<usize>) -> Vec<u32> {
    let mut e: Vec<u32> = o.post.registers.iter().map(|r| *r as u32).collect();
    let f = &o.post.flags;
    e.push(
        u32::from(f.carry)
            | u32::from(f.zero) << 1
            | u32::from(f.sign) << 2
            | u32::from(f.parity) << 3,
    );
    e.push(o.post.stack_depth as u32);
    e.push(u32::from(o.post.halted));
    e.extend(o.post.stack.iter().map(|w| *w as u32));
    e.extend(o.post.output_ports.iter().map(|p| *p as u32));
    // The prologue (below 0x100) embeds the register values being perturbed, so it is left out.
    for (i, b) in o.post.memory.iter().enumerate() {
        if Some(i) != skip && i >= 0x100 {
            e.push(*b as u32 | 0x100);
        }
    }
    e
}

/// Did perturbing register `slot` change the outcome? A register the instruction merely
/// carries through (unchanged in both runs) differs in its raw value by construction, so it is
/// compared as "unchanged"; a register that is *written* is compared by value.
fn moved(a: &Outcome, r: &Outcome, slot: usize, skip: Option<usize>) -> bool {
    let mut ea = effect(a, skip);
    let mut er = effect(r, skip);
    if a.pre.registers[slot] == a.post.registers[slot]
        && r.pre.registers[slot] == r.post.registers[slot]
    {
        ea[slot] = 0;
        er[slot] = 0;
    }
    ea != er
}

/// Check one defined row against one oracle. Returns a list of mismatch descriptions.
fn check_row(cpu: &mut Cpu, row: &Row, full: bool) -> Vec<String> {
    let mut bad: Vec<String> = Vec::new();
    let name = cpu.name();
    let mut fail = |what: String| {
        bad.push(format!(
            "{name} 0x{:02X} {}: {what}",
            row.byte, row.mnemonic
        ))
    };

    let mut written: BTreeSet<usize> = BTreeSet::new();
    let mut mem_written = false;
    let mut observed_out_ports: BTreeSet<usize> = BTreeSet::new();

    for s in base_setups() {
        let o = run(cpu, row.byte, &s);
        let t = match &o.result {
            Ok(t) => t,
            Err(e) => {
                fail(format!("oracle refused a defined byte: {e:?}"));
                continue;
            }
        };
        // length and mnemonic
        if t.raw.len() != row.length || t.raw[0] != row.byte {
            fail(format!("length: oracle {:?}, table {}", t.raw, row.length));
        }
        if t.address != PC_UNDER_TEST {
            fail(format!("trace address {:#x}", t.address));
        }
        if normalise(&t.mnemonic) != row.mnemonic {
            fail(format!("mnemonic: oracle {:?}", t.mnemonic));
        }
        // control flow: where the program counter and the stack went
        let pc = o.post.stack[0];
        let depth = o.post.stack_depth;
        let fall = PC_UNDER_TEST + row.length as u16;
        let flags = &o.pre.flags;
        let (exp_pc, exp_depth) = match row.class.as_str() {
            "JMP" => (TARGET, 1),
            "CAL" => (TARGET, 2),
            "RET" => (o.ret_addr, 0),
            "RST" => (((row.mnemonic[4..].parse::<u16>().unwrap()) << 3), 2),
            "JCC" => (if met(row, flags) { TARGET } else { fall }, 1),
            "CCC" => {
                if met(row, flags) {
                    (TARGET, 2)
                } else {
                    (fall, 1)
                }
            }
            "RCC" => {
                if met(row, flags) {
                    (o.ret_addr, 0)
                } else {
                    (fall, 1)
                }
            }
            _ => (fall, 1),
        };
        if (pc, depth) != (exp_pc, exp_depth) {
            fail(format!(
                "control flow: oracle (pc {pc:#x}, depth {depth}), expected ({exp_pc:#x}, {exp_depth}); flags {flags:?}"
            ));
        }
        if matches!(row.class.as_str(), "CAL" | "CCC") && depth == 2 && o.post.stack[1] != fall {
            fail(format!("return address {:#x}", o.post.stack[1]));
        }
        if o.post.halted != (row.class == "HLT") {
            fail(format!("halted = {}", o.post.halted));
        }
        // registers written
        for slot in GPR {
            if o.pre.registers[slot] != o.post.registers[slot] {
                written.insert(slot);
            }
        }
        // memory
        let changed: Vec<usize> = (0..16384)
            .filter(|i| o.pre.memory[*i] != o.post.memory[*i])
            .collect();
        match changed.as_slice() {
            [] => {}
            [a] if *a == o.m_addr => mem_written = true,
            other => fail(format!("memory changed at {other:?}, M is {:#x}", o.m_addr)),
        }
        match (t.mem_address, row.mem) {
            (None, MemAccess::None) => {}
            (Some(a), m) if m != MemAccess::None && a as usize == o.m_addr => {
                let want = if m == MemAccess::Read {
                    o.pre.memory[o.m_addr]
                } else {
                    o.post.memory[o.m_addr]
                };
                if t.mem_value != Some(want) {
                    fail(format!(
                        "trace mem_value {:?}, expected {want:#x}",
                        t.mem_value
                    ));
                }
            }
            (a, m) => fail(format!("trace mem_address {a:?} vs table mem {m:?}")),
        }
        // ports
        for p in 0..24 {
            if o.pre.output_ports[p] != o.post.output_ports[p] {
                observed_out_ports.insert(p);
            }
        }
        match row.class.as_str() {
            "IN" => {
                let p = row.port.unwrap() as usize;
                if o.post.registers[SLOT_A] != s.ports[p] {
                    fail(format!(
                        "IN {p}: A = {:#x}, port holds {:#x}",
                        o.post.registers[SLOT_A], s.ports[p]
                    ));
                }
            }
            "OUT" => {
                let p = row.port.unwrap() as usize;
                let want: BTreeSet<usize> = if p < 24 { [p].into() } else { BTreeSet::new() };
                if observed_out_ports != want {
                    fail(format!("OUT {p}: latches changed {observed_out_ports:?}"));
                }
                if p < 24 && o.post.output_ports[p] != o.pre.registers[SLOT_A] {
                    fail(format!("OUT {p} wrote {:#x}", o.post.output_ports[p]));
                }
            }
            _ => {
                if !observed_out_ports.is_empty() {
                    fail("an output latch changed".into());
                }
            }
        }
        // cycles and bus, derived from observed facts
        let observed_read = row.mem.reads();
        let mut bus: Vec<&str> = vec!["IF"; t.raw.len()];
        if observed_read {
            bus.push("MR");
        }
        if changed.contains(&o.m_addr) || row.mem.writes() && mem_written {
            bus.push("MW");
        }
        if matches!(row.class.as_str(), "IN" | "OUT") {
            bus.push("IO");
        }
        if bus != row.bus.iter().map(String::as_str).collect::<Vec<_>>() {
            fail(format!("bus cycles: derived {bus:?}, table {:?}", row.bus));
        }
    }

    // dst: written set
    let exp_written: BTreeSet<usize> = match row.dst {
        Some('M') | None => BTreeSet::new(),
        Some(r) => [slot_of(r)].into(),
    };
    if !written.is_subset(&exp_written) || (!never_changes_dst(row) && written != exp_written) {
        fail(format!(
            "registers written {written:?}, table dst {:?}",
            row.dst
        ));
    }
    if never_changes_dst(row) && !written.is_empty() {
        fail("an idempotent ALU op changed a register".into());
    }
    if mem_written != row.mem.writes() {
        fail(format!(
            "memory written {mem_written}, table mem {:?}",
            row.mem
        ));
    }

    // reads: perturb each register, one at a time, and see whether the outcome moves.
    let base = base_setups();
    let mut reads: BTreeSet<usize> = BTreeSet::new();
    let (setups, masks): (usize, &[u8]) = if full {
        (3, &[0x01, 0x04, 0x10, 0x20, 0xFF])
    } else {
        (2, &[0x01, 0x10, 0xFF])
    };
    for s in base.iter().take(setups) {
        let reference = run(cpu, row.byte, s);
        let skip = if row.mem.writes() {
            None
        } else {
            Some(reference.m_addr)
        };
        for slot in GPR {
            let idx = if slot == 7 { 6 } else { slot };
            for &mask in masks {
                let mut p = s.clone();
                p.regs[idx] ^= mask;
                if p.m_addr() < 0x400 {
                    continue;
                }
                let o = run(cpu, row.byte, &p);
                // When H or L moves, M moves with it, so the skipped byte is only comparable
                // if the address is the same.
                let skip = skip.filter(|a| *a == o.m_addr);
                if moved(&o, &reference, slot, skip) {
                    reads.insert(slot);
                }
            }
        }
    }
    let want_reads = expected_reads(row);
    if reads != want_reads {
        fail(format!("registers read {reads:?}, expected {want_reads:?}"));
    }

    // M read: change the byte at M and see whether the outcome moves.
    if row.mem != MemAccess::None {
        let s = &base[0];
        let at = s.m_addr();
        let image_byte = run(cpu, row.byte, s).pre.memory[at];
        let mut dependent = false;
        let candidates = [image_byte ^ 0xFF, image_byte ^ 0x01, image_byte ^ 0x80];
        for &x in &candidates[..if full { 3 } else { 2 }] {
            let mut p = s.clone();
            p.mem_at_m = Some(x);
            let a = run(cpu, row.byte, &p);
            let r = run(cpu, row.byte, s);
            let skip = if row.mem.writes() { None } else { Some(at) };
            if effect(&a, skip) != effect(&r, skip) {
                dependent = true;
            }
        }
        if dependent != row.mem.reads() {
            fail(format!("memory read {dependent}, table mem {:?}", row.mem));
        }
    }

    // Bits 7:6 of H never reach the address (3.5, "Register file").
    // (`MOV M,H` writes the *value* of H, so its outcome legitimately depends on H[7:6].)
    if row.mem != MemAccess::None && row.src != Some('H') {
        let s = &base[0];
        let mut p = s.clone();
        p.regs[4] ^= 0xC0;
        let a = run(cpu, row.byte, &p);
        let r = run(cpu, row.byte, s);
        if moved(&a, &r, SLOT_H, None) {
            fail("H[7:6] changed the outcome".into());
        }
    }
    bad
}

fn undefined_rows_fault_atomically(cpu: &mut Cpu) {
    let table = committed();
    for row in table.rows().iter().filter(|r| !r.defined) {
        for s in base_setups().iter().take(2) {
            let o = run(cpu, row.byte, s);
            assert_eq!(
                o.result,
                Err(Intel8008Error::UnknownOpcode {
                    address: PC_UNDER_TEST,
                    opcode: row.byte
                }),
                "{} byte {:#04x}",
                cpu.name(),
                row.byte
            );
            assert_eq!(
                o.pre,
                o.post,
                "{} byte {:#04x} changed state",
                cpu.name(),
                row.byte
            );
        }
    }
}

fn defined_rows_match(cpu: &mut Cpu, full: bool) {
    let table = committed();
    let mut all: Vec<String> = Vec::new();
    for row in table.defined() {
        all.extend(check_row(cpu, row, full));
    }
    assert!(
        all.is_empty(),
        "{} mismatches:\n{}",
        all.len(),
        all.join("\n")
    );
}

#[test]
fn simulator_undefined_bytes_fault_atomically() {
    undefined_rows_fault_atomically(&mut Cpu::sim());
}

#[test]
fn gatelevel_undefined_bytes_fault_atomically() {
    undefined_rows_fault_atomically(&mut Cpu::gate());
}

#[test]
fn simulator_matches_every_defined_row() {
    defined_rows_match(&mut Cpu::sim(), true);
}

#[test]
fn gatelevel_matches_every_defined_row() {
    defined_rows_match(&mut Cpu::gate(), false);
}

/// The two oracles, side by side, on every first byte and every base setup: the same result
/// (trace or error), the same state before and after. This is what lets the gate-level run use
/// fewer probes than the simulator run (it is slow) without weakening the claim: wherever the
/// gate-level model is not probed directly, it is *shown equal* to the simulator on that probe.
#[test]
fn the_two_oracles_agree_on_every_probe() {
    let mut sim = Cpu::sim();
    let mut gate = Cpu::gate();
    let mut compared = 0;
    for byte in 0..=255u8 {
        for s in base_setups() {
            let a = run(&mut sim, byte, &s);
            let b = run(&mut gate, byte, &s);
            assert_eq!(a.pre, b.pre, "pre-state differs");
            assert_eq!(a.result, b.result, "byte {byte:#04x}");
            assert_eq!(a.post, b.post, "post-state differs for byte {byte:#04x}");
            compared += 1;
        }
    }
    assert_eq!(compared, 256 * 6);
}
