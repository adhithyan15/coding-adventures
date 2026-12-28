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
//! | `cycles`, `bus` | built from the observed length, the observed M read and write, and the oracle's own `IN`/`OUT` mnemonic (no oracle counts cycles) |
//! | `class` | compared with the class of the oracle's mnemonic head word |
//!
//! "Matches the oracle" is **exhaustive over the 256 first bytes** for the probe states used
//! (six flag/register setups plus register and memory perturbations; the gate-level model gets
//! the same columns with fewer perturbations); it is a check, not a proof.

mod common;

use coding_adventures_intel8008_simulator::Intel8008Error;
use common::*;
use ingot8_isa_table_check::{committed, parse, MemAccess, Row, TABLE_TSV};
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

/// The class an oracle mnemonic belongs to, read from its head word (so the table's `class`
/// column is compared with what the oracle *calls* the instruction, not with itself).
fn class_of(mnemonic: &str) -> &'static str {
    let head = mnemonic.split([' ', ',']).next().unwrap();
    let b: Vec<char> = head.chars().collect();
    if let Some(c) = [
        "MOV", "MVI", "INR", "DCR", "IN", "OUT", "JMP", "CAL", "RET", "RST", "HLT",
    ]
    .iter()
    .find(|c| **c == head)
    {
        return c;
    }
    match head {
        "ADD" | "ADC" | "SUB" | "SBB" | "ANA" | "XRA" | "ORA" | "CMP" => "ALU",
        "ADI" | "ACI" | "SUI" | "SBI" | "ANI" | "XRI" | "ORI" | "CPI" => "ALUI",
        "RLC" | "RRC" | "RAL" | "RAR" => "ROT",
        _ if b.len() == 3 && "FT".contains(b[1]) && "CZSP".contains(b[2]) => match b[0] {
            'J' => "JCC",
            'C' => "CCC",
            'R' => "RCC",
            _ => "?",
        },
        _ => "?",
    }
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
        "INR" | "DCR" | "ROT" => operand(row.src, &mut s),
        "ALU" => {
            s.insert(SLOT_A);
            operand(row.src, &mut s);
            if row.src == Some('A')
                && matches!(row.mnemonic.as_str(), "SUB A" | "SBB A" | "XRA A" | "CMP A")
            {
                s.remove(&SLOT_A);
            }
        }
        "ALUI" => {
            s.insert(SLOT_A);
        }
        "OUT" if row.port.unwrap() < 24 => operand(row.src, &mut s),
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
    // Observed by the oracle: M touched (trace), a port instruction (trace head), the length.
    let (mut touched, mut io, mut len_seen) = (false, false, 0usize);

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
        if class_of(&t.mnemonic) != row.class {
            fail(format!(
                "class: oracle calls it {:?} ({}), table {}",
                t.mnemonic,
                class_of(&t.mnemonic),
                row.class
            ));
        }
        touched |= t.mem_address.is_some();
        io |= matches!(class_of(&t.mnemonic), "IN" | "OUT");
        len_seen = t.raw.len();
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
                if row.mnemonic != format!("IN {p}") {
                    fail("port column and mnemonic disagree".into());
                }
                if o.post.registers[SLOT_A] != s.ports[p] {
                    fail(format!(
                        "IN {p}: A = {:#x}, port holds {:#x}",
                        o.post.registers[SLOT_A], s.ports[p]
                    ));
                }
            }
            "OUT" => {
                let p = row.port.unwrap() as usize;
                if row.mnemonic != format!("OUT {p}") {
                    fail("port column and mnemonic disagree".into());
                }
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

    // M read: change the byte at M and see whether the outcome moves. Run whenever the table
    // says the instruction touches M *or the oracle's trace does*, so a missing `mem` shows up.
    let mut dependent = false;
    if row.mem != MemAccess::None || touched {
        let s = &base[0];
        let r = run(cpu, row.byte, s);
        let at = s.m_addr();
        let image_byte = r.pre.memory[at];
        let candidates = [image_byte ^ 0xFF, image_byte ^ 0x01, image_byte ^ 0x80];
        for &x in &candidates[..if full { 3 } else { 2 }] {
            let mut p = s.clone();
            p.mem_at_m = Some(x);
            let a = run(cpu, row.byte, &p);
            let skip = if row.mem.writes() { None } else { Some(at) };
            if effect(&a, skip) != effect(&r, skip) {
                dependent = true;
            }
        }
        if dependent != row.mem.reads() {
            fail(format!("memory read {dependent}, table mem {:?}", row.mem));
        }
        // Bits 7:6 of H never reach the address (3.5, "Register file").
        // (`MOV M,H` writes the *value* of H, so its outcome legitimately depends on H[7:6].)
        if row.src != Some('H') {
            let mut p = s.clone();
            p.regs[4] ^= 0xC0;
            let a = run(cpu, row.byte, &p);
            if moved(&a, &r, SLOT_H, None) {
                fail("H[7:6] changed the outcome".into());
            }
        }
    }
    if touched != (row.mem != MemAccess::None) {
        fail(format!(
            "trace touches M: {touched}, table mem {:?}",
            row.mem
        ));
    }

    // Bus cycles, built from what was OBSERVED and nothing the table says: one fetch per byte the
    // oracle consumed, a data read if the outcome depends on M, a data write if M changed, an
    // I/O cycle if the oracle's own mnemonic is IN or OUT.
    let mut bus: Vec<&str> = vec!["IF"; len_seen];
    if dependent {
        bus.push("MR");
    }
    if mem_written {
        bus.push("MW");
    }
    if io {
        bus.push("IO");
    }
    if bus != row.bus.iter().map(String::as_str).collect::<Vec<_>>() || row.cycles != bus.len() {
        fail(format!(
            "bus cycles: observed {bus:?}, table {:?} ({})",
            row.bus, row.cycles
        ));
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

fn defined_rows_match(cpu: &mut Cpu, full: bool, bytes: std::ops::Range<usize>) {
    let table = committed();
    let mut all: Vec<String> = Vec::new();
    for row in table
        .defined()
        .filter(|r| bytes.contains(&(r.byte as usize)))
    {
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
    defined_rows_match(&mut Cpu::sim(), true, 0..256);
}

/// The gate-level model is slow, so its row check is cut into four byte ranges that the test
/// harness runs in parallel; together they cover all 256 first bytes.
#[test]
fn gatelevel_matches_defined_rows_00_to_3f() {
    defined_rows_match(&mut Cpu::gate(), false, 0x00..0x40);
}

#[test]
fn gatelevel_matches_defined_rows_40_to_7f() {
    defined_rows_match(&mut Cpu::gate(), false, 0x40..0x80);
}

#[test]
fn gatelevel_matches_defined_rows_80_to_bf() {
    defined_rows_match(&mut Cpu::gate(), false, 0x80..0xC0);
}

#[test]
fn gatelevel_matches_defined_rows_c0_to_ff() {
    defined_rows_match(&mut Cpu::gate(), false, 0xC0..0x100);
}

/// The two oracles, side by side, on every first byte and every base setup: the same result
/// (trace or error), the same state before and after. The gate-level row check above uses the
/// **same columns** as the simulator's but **fewer perturbations** (it is slow): two setups and
/// three masks instead of three and five, and two memory candidates instead of three. The
/// perturbation probes it skips are *not* run side by side; only the six base setups are.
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

/// ## The single-column mutation sweep
///
/// Take every defined row, replace **one** of `length`, `class`, `dst`, `src`, `cond`, `sense`,
/// `port`, `mem` or `bus` by every other value the column allows, and require that the mutant is
/// caught: `parse` refuses the text, or the parsed row disagrees with the simulator. A mutant that
/// slips past both is a column that nothing pins, so the test fails and names it.
///
/// Returns every mutant tried as `(byte, column, value, caught_by)`, with `caught_by` either
/// `"parse"` or `"oracle"`, so the named cases below can be asserted by name.
fn mutation_sweep() -> Vec<(u8, &'static str, String, &'static str)> {
    const REG: [&str; 9] = ["-", "B", "C", "D", "E", "H", "L", "M", "A"];
    const CLASSES: [&str; 17] = [
        "MOV", "MVI", "INR", "DCR", "ALU", "ALUI", "ROT", "IN", "OUT", "JMP", "JCC", "CAL", "CCC",
        "RET", "RCC", "RST", "HLT",
    ];
    let ports: Vec<String> = std::iter::once("-".to_string())
        .chain((0..32).map(|p| p.to_string()))
        .collect();
    let mut buses: Vec<String> = Vec::new();
    for n in 1..=3 {
        let kinds = ["IF", "MR", "MW", "IO"];
        let count = 4usize.pow(n);
        for k in 0..count {
            let parts: Vec<&str> = (0..n).map(|i| kinds[(k / 4usize.pow(i)) % 4]).collect();
            buses.push(parts.join(","));
        }
    }
    let columns: Vec<(&'static str, usize, Vec<String>)> = vec![
        ("length", 2, ["1", "2", "3"].map(String::from).to_vec()),
        ("class", 4, CLASSES.map(String::from).to_vec()),
        ("dst", 5, REG.map(String::from).to_vec()),
        ("src", 6, REG.map(String::from).to_vec()),
        (
            "cond",
            7,
            ["-", "C", "Z", "S", "P"].map(String::from).to_vec(),
        ),
        ("sense", 8, ["-", "T", "F"].map(String::from).to_vec()),
        ("port", 9, ports),
        ("mem", 10, ["-", "R", "W", "RW"].map(String::from).to_vec()),
        ("bus", 12, buses),
    ];
    let mut sim = Cpu::sim();
    let mut tried = Vec::new();
    let mut slipped = Vec::new();
    let table = committed();
    for row in table.defined() {
        let prefix = format!("0x{:02X}\t", row.byte);
        let original = TABLE_TSV
            .lines()
            .find(|l| l.starts_with(&prefix))
            .expect("row")
            .to_string();
        let cols: Vec<&str> = original.split('\t').collect();
        for (name, index, values) in &columns {
            for value in values {
                if cols[*index] == value {
                    continue;
                }
                let mut mutated = cols.clone();
                mutated[*index] = value;
                let text = TABLE_TSV.replace(&original, &mutated.join("\t"));
                let caught_by = match parse(&text) {
                    Err(_) => "parse",
                    Ok(t) => {
                        if check_row(&mut sim, &t.rows()[row.byte as usize], false).is_empty() {
                            slipped.push(format!("{:#04x} {name}={value}", row.byte));
                            "none"
                        } else {
                            "oracle"
                        }
                    }
                };
                tried.push((row.byte, *name, value.clone(), caught_by));
            }
        }
    }
    assert!(
        slipped.is_empty(),
        "{} single-column mutants slipped past parse and the oracle check:\n{}",
        slipped.len(),
        slipped.join("\n")
    );
    tried
}

#[test]
fn every_single_column_mutant_of_a_defined_row_is_caught() {
    let tried = mutation_sweep();
    assert!(tried.len() > 10_000, "{} mutants", tried.len());
    let caught = |byte: u8, column: &str, value: &str| {
        tried
            .iter()
            .find(|(b, c, v, _)| *b == byte && *c == column && v == value)
            .unwrap_or_else(|| panic!("{byte:#04x} {column}={value} was not tried"))
            .3
            != "none"
    };
    // The 27 mutants that slipped past review round 1: ANA A and ORA A with any other dst
    // (14: seven letters and `-`, twice), OUT 25 and OUT 29 with any other src (12: six letters
    // and `-`... see the loop), and the self-moves and `MOV M,L`.
    for byte in [0xA7u8, 0xB7] {
        for dst in ["-", "B", "C", "D", "E", "H", "L", "M"] {
            assert!(caught(byte, "dst", dst), "{byte:#04x} dst={dst}");
        }
    }
    for byte in [0x32u8, 0x3A] {
        for src in ["-", "B", "C", "D", "E", "H", "L", "M"] {
            assert!(caught(byte, "src", src), "{byte:#04x} src={src}");
        }
    }
    for (byte, column, value) in [
        (0x5Bu8, "dst", "D"),
        (0x5B, "src", "D"),
        (0x64, "dst", "L"),
        (0x6D, "src", "H"),
        (0x7F, "dst", "B"),
        (0x75, "src", "H"),
    ] {
        assert!(caught(byte, column, value), "{byte:#04x} {column}={value}");
    }
}
