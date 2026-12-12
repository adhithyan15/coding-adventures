//! Hostile ROMs for the top-level harness (PF46d section 10.4).
//!
//! The ROM is attacker-controlled: any bytes, any length.  Required:
//!
//! 1. the harness never panics,
//! 2. a bounded run always terminates within its clock budget,
//! 3. wherever `intel4004-simulator` defines the behaviour (an in-subset
//!    instruction at an in-range address) the netlist agrees with it at every
//!    instruction boundary, and
//! 4. the machine's own invariants hold whatever it executed.
//!
//! Seeds are fixed, so a failure reproduces: the message carries the seed, the
//! width and the ROM bytes.

mod common;

use common::lockstep::*;
use common::Rng;
use ingot4_netlist::*;

const WIDTHS: [usize; 2] = [8, 12];

fn rom_text(rom: &[u8]) -> String {
    rom.iter()
        .take(64)
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
        + if rom.len() > 64 { "..." } else { "" }
}

/// Invariants any reachable state satisfies, whatever the ROM was.
fn check_invariants(s: &CpuState, w: usize, ctx: &str) {
    assert!(
        s.stack_ptr < 3,
        "{ctx}: stack pointer {} out of range",
        s.stack_ptr
    );
    assert!(u64::from(s.pc) < 1 << w, "{ctx}: pc {} wider than W", s.pc);
    assert!(
        s.acc < 16 && s.regs.iter().all(|&r| r < 16),
        "{ctx}: nibble overflow"
    );
    assert!(
        s.stack.iter().all(|&e| u64::from(e) < 1 << w),
        "{ctx}: stack entry wider than W"
    );
}

/// Bounded run of `rom`; the budget is an upper bound on the clocks ticked.
fn bounded(cpu: &mut TopCpu, rom: &[u8], budget: u64, ctx: &str) -> RunSummary {
    cpu.reset().unwrap();
    let r = cpu
        .run(rom, budget)
        .unwrap_or_else(|e| panic!("{ctx}: {e}"));
    assert!(
        r.clocks <= budget,
        "{ctx}: ran {} clocks of {budget}",
        r.clocks
    );
    assert!(r.retired <= r.clocks, "{ctx}");
    match r.end {
        RunEnd::Halted => assert!(cpu.state().halted, "{ctx}"),
        RunEnd::ClockLimit => assert_eq!(r.clocks, budget, "{ctx}: stopped early without halting"),
    }
    check_invariants(&cpu.state(), cpu.width(), ctx);
    r
}

#[test]
fn every_single_byte_rom_terminates_and_agrees_where_defined() {
    for w in WIDTHS {
        let mut cpu = TopCpu::build(w).unwrap();
        for byte in 0..=255u8 {
            let rom = [byte];
            let ctx = format!("W={w} rom={byte:#04x}");
            bounded(&mut cpu, &rom, 40, &ctx);
            lockstep(&mut cpu, &rom, 40, true).unwrap_or_else(|e| panic!("{ctx}: {e}"));
        }
    }
}

#[test]
fn every_two_byte_rom_with_a_two_byte_opcode_terminates() {
    // A two-byte instruction whose operand is every possible byte, and the
    // truncated case (the second byte missing: the ROM reads 0x00 there).
    for w in WIDTHS {
        let mut cpu = TopCpu::build(w).unwrap();
        for first in [0x10u8, 0x1C, 0x20, 0x22, 0x4F, 0x40, 0x5F, 0x50] {
            for second in 0..=255u8 {
                let rom = [first, second];
                let ctx = format!("W={w} rom={first:#04x} {second:#04x}");
                bounded(&mut cpu, &rom, 30, &ctx);
                lockstep(&mut cpu, &rom, 30, true).unwrap_or_else(|e| panic!("{ctx}: {e}"));
            }
            bounded(
                &mut cpu,
                &[first],
                30,
                &format!("W={w} truncated {first:#04x}"),
            );
        }
    }
}

#[test]
fn degenerate_roms_terminate() {
    for w in WIDTHS {
        let mut cpu = TopCpu::build(w).unwrap();
        // Empty ROM: NOPs forever; the budget ends the run.
        let r = bounded(&mut cpu, &[], 500, "empty");
        assert_eq!(r.end, RunEnd::ClockLimit);
        // A tight self-loop and a zero-length budget.
        let r = bounded(&mut cpu, &[0x40, 0x00], 300, "JUN 0 loop");
        assert_eq!((r.end, r.clocks), (RunEnd::ClockLimit, 300));
        let r = cpu.run(&[0x01], 0).unwrap();
        assert_eq!((r.end, r.clocks, r.retired), (RunEnd::ClockLimit, 0, 0));
        // HLT executed on the very last clock of the budget still reports Halted.
        let r = bounded(&mut cpu, &[0x01], 1, "HLT on the last clock");
        assert_eq!((r.end, r.clocks, r.retired), (RunEnd::Halted, 1, 1));
        // HLT first: halts in one clock; running again is a no-op.
        let r = bounded(&mut cpu, &[0x01], 10, "HLT");
        assert_eq!((r.end, r.clocks, r.retired), (RunEnd::Halted, 1, 1));
        let r = cpu.run(&[0x01], 10).unwrap();
        assert_eq!((r.end, r.clocks), (RunEnd::Halted, 0));
        // Every opcode out of the subset, back to back (all NOPs here).
        let junk: Vec<u8> = (0..=255u8).filter(|b| !in_subset(*b)).collect();
        bounded(&mut cpu, &junk, 1000, "out-of-subset opcodes");
        // A ROM far larger than the address space and than the oracle's memory:
        // only the first 2^W bytes are reachable.  The 0xFF fill is not a
        // subset opcode, so the machine NOPs through it.
        let big = vec![0xFFu8; 1 << 20];
        bounded(&mut cpu, &big, 2000, "1 MiB of 0xFF");
        let big_rng: Vec<u8> = {
            let mut rng = Rng::new(77);
            (0..1 << 20).map(|_| rng.next() as u8).collect()
        };
        bounded(&mut cpu, &big_rng, 3000, "1 MiB of noise");
    }
}

#[test]
fn seeded_random_roms_never_panic_terminate_and_agree_where_defined() {
    let mut tally = (0usize, 0usize, 0usize); // roms, lockstep instructions, halted
    for w in WIDTHS {
        let mut cpu = TopCpu::build(w).unwrap();
        let mut rng = Rng::new(0xDEC0DE + w as u64);
        for n in 0..150 {
            let len = rng.below(if w == 8 { 257 } else { 600 }) as usize;
            let rom: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
            let ctx = format!("seed={:#x} W={w} #{n} rom={}", 0xDEC0DE + w, rom_text(&rom));
            let r = bounded(&mut cpu, &rom, 1500, &ctx);
            if r.end == RunEnd::Halted {
                tally.2 += 1;
            }
            let rep = lockstep(&mut cpu, &rom, 400, true).unwrap_or_else(|e| panic!("{ctx}: {e}"));
            tally.0 += 1;
            tally.1 += rep.retired;
        }
    }
    println!(
        "random ROMs: {} runs, {} instructions in lock-step, {} halted",
        tally.0, tally.1, tally.2
    );
    assert!(
        tally.1 > 1000,
        "the fuzz must actually execute instructions: {tally:?}"
    );
}

/// A random program made only of in-subset opcodes (so lock-step is not cut
/// short by out-of-subset bytes), with jump targets inside the code.
fn subset_program(rng: &mut Rng, w: usize) -> Vec<u8> {
    let limit: usize = if w == 8 { 0xE0 } else { 0x300 };
    let mut rom = vec![0u8; limit + 8];
    let mut at = 0;
    while at < limit {
        let reg = rng.below(16) as u8;
        let tgt = rng.below(limit as u64) as usize;
        let bytes: Vec<u8> = match rng.below(20) {
            0 => vec![0x00],
            1 => vec![0xD0 | reg],
            2 | 3 => vec![0xA0 | reg],
            4 | 5 => vec![0xB0 | reg],
            6 | 7 => vec![0x80 | reg],
            8 | 9 => vec![0x90 | reg],
            10 => vec![0xF0 + rng.below(8) as u8],
            11 => vec![0xF9],
            12 => vec![0x20 | (reg & 0xE), rng.next() as u8],
            13 | 14 => vec![0x10 | reg, (tgt & 0xFF) as u8],
            15 => vec![0x40 | (tgt >> 8) as u8, (tgt & 0xFF) as u8],
            16 | 17 => vec![0x50 | (tgt >> 8) as u8, (tgt & 0xFF) as u8],
            18 => vec![0xC0 | reg],
            _ => vec![0x01],
        };
        for (k, b) in bytes.iter().enumerate() {
            if at + k < rom.len() {
                rom[at + k] = *b;
            }
        }
        at += bytes.len();
    }
    rom
}

#[test]
fn seeded_subset_programs_run_long_in_lockstep() {
    let mut retired = 0usize;
    let mut depth = 0usize;
    let mut stops = std::collections::BTreeMap::<String, usize>::new();
    for w in WIDTHS {
        let mut cpu = TopCpu::build(w).unwrap();
        let mut rng = Rng::new(0xFEED + w as u64);
        for n in 0..120 {
            let rom = subset_program(&mut rng, w);
            let ctx = format!("seed={:#x} W={w} #{n} rom={}", 0xFEED + w, rom_text(&rom));
            let rep = lockstep(&mut cpu, &rom, 600, true).unwrap_or_else(|e| panic!("{ctx}: {e}"));
            retired += rep.retired;
            depth = depth.max(rep.max_depth);
            *stops
                .entry(format!("{:?}", rep.stop).chars().take(12).collect())
                .or_default() += 1;
            check_invariants(&cpu.state(), w, &ctx);
        }
    }
    println!("subset programs: {retired} instructions in lock-step; stops {stops:?}; max call depth {depth}");
    assert!(retired > 20_000, "retired only {retired}");
    assert!(
        depth >= 4,
        "no program nested calls deep enough to wrap the stack: {depth}"
    );
}

#[test]
fn whatever_the_test_pin_value_runs_terminate_and_keep_their_invariants() {
    // With TEST asserted the netlist may legitimately differ from the oracle
    // (which hard-wires TEST = 0); it must still terminate and stay in range.
    let mut rng = Rng::new(5);
    for w in WIDTHS {
        let mut cpu = TopCpu::build(w).unwrap();
        for n in 0..60 {
            let rom = subset_program(&mut rng, w);
            cpu.reset().unwrap();
            cpu.set_test(true).unwrap();
            let r = cpu.run(&rom, 800).unwrap();
            assert!(r.clocks <= 800);
            check_invariants(&cpu.state(), w, &format!("test pin W={w} #{n}"));
        }
    }
}

/// Security review (MEDIUM): `top()` once indexed buses that a failed
/// builder returns empty, and panicked.  Every way of failing the builder
/// part-way through must end in an `Err` from `finish()`, never a panic:
/// calling `top` twice, a port name the caller already used, and resource
/// limits so tight that the builder gives up at a different point each time.
#[test]
fn a_builder_that_fails_part_way_through_top_reports_an_error_not_a_panic() {
    use hnl_builder::{Limits, NetlistBuilder};
    for w in [8usize, 12] {
        let mut b = NetlistBuilder::new("t");
        top(&mut b, w);
        top(&mut b, w);
        assert!(b.finish().is_err(), "w={w}: top twice");
        for taken in ["clk", "rst", "rom_data", "test"] {
            let mut b = NetlistBuilder::new("t");
            b.input_bit(taken);
            top(&mut b, w);
            assert!(b.finish().is_err(), "w={w}: {taken} declared first");
        }
    }
    // Sweep the storage budget from far too small to just short of enough,
    // so the builder runs out inside a different block on each pass.
    let need = {
        let mut b = NetlistBuilder::new("t");
        top(&mut b, 12);
        let u = b.usage();
        assert!(b.is_ok());
        u.stored_bytes as usize
    };
    let mut refused = 0;
    for step in 1..=64 {
        let mut limits = Limits::DEFAULT;
        limits.max_stored_bytes = need * step / 65;
        let mut b = NetlistBuilder::with_limits("t", limits);
        top(&mut b, 12);
        if b.finish().is_err() {
            refused += 1;
        }
    }
    assert_eq!(refused, 64, "every budget below the need is refused");
}
