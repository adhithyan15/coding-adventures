//! The directed check of the "as built" rules against the netlist.
//!
//! `tests/netlist.rs` runs random ROMs, which leave most undefined first bytes unexecuted. This
//! file is exhaustive where that one is statistical. For **every one of the 256 first bytes**,
//! at W = 8 and W = 12, from five non-trivial reached states, at three places in the address
//! space (one of them the last byte, so the second byte wraps), with several second bytes and
//! the `TEST` pin driven independently at the two clocks, the netlist (`TopCpu`) and the model
//! are compared on:
//!
//! * the whole architectural state after the instruction;
//! * the clock count (`Step::clocks`, VER18 section 12.4: a halted machine ticks one, not 0);
//! * the fetch address at each clock (`Isa::fetch_addresses`, VER18 section 5.6);
//! * whether the second clock happens at all (`phase` after clock 1 = `!done_1`).
//!
//! Then the machine is halted and clocked with **all 256 `rom_data` values** (it must hold,
//! tick one idle clock and keep fetching `PC`), and the whole `JCN` table (16 conditions x acc
//! zero/non-zero x cy x `TEST` at each clock) is run at every place.
//!
//! The test of the test: the four defects the oracles cannot see (an undefined byte that is
//! two bytes, `0xFB` acting as `TCS`, the `0xE_` row acting as `LDM`, `CMA` not gated by
//! `halted`) each make this sweep fail.

mod common;
use common::arch;
use cpu_lockstep::ArchState;
use ingot4_isa::concrete::{fetch_addresses_scalar, step_one, Case};
use ingot4_isa::opcodes::decode;
use ingot4_isa::{Defect, Isa};
use ingot4_netlist::TopCpu;
use std::collections::BTreeSet;

/// Where the instruction under test sits.
#[derive(Clone, Copy, Debug)]
enum Place {
    /// `0x20`: in the middle of page 0.
    Low,
    /// `size - 2`: a two-byte instruction ends exactly at the top of the address space.
    TopMinus2,
    /// `size - 1`: the second byte wraps to `ROM[0]`.
    Top,
}
const PLACES: [Place; 3] = [Place::Low, Place::TopMinus2, Place::Top];

/// The five prologue tails: acc / cy / stack depth after them.
///
/// ```text
///   V0  JMS; CMC; LDM 6                acc 6   cy 1  sp 1
///   V1  CLB                            acc 0   cy 0  sp 0
///   V2  JMS; JMS; LDM 15; CMC          acc 15  cy 1  sp 2
///   V3  JMS; JMS; JMS; CLC; LDM 9      acc 9   cy 0  sp 0 (wrapped)
///   V4  CMC; LDM 0                     acc 0   cy 1  sp 0
/// ```
const VARIANTS: usize = 5;

/// The common prefix: three registers written by XCH, six by FIM (R2..R3, R6..R7, R14..R15).
const PREFIX: [u8; 10] = [0xD5, 0xB3, 0xD9, 0xBC, 0x22, 0x3C, 0x26, 0xA5, 0x2E, 0x7E];

fn address_of(place: Place, size: usize) -> usize {
    match place {
        Place::Low => 0x20,
        Place::TopMinus2 => size - 2,
        Place::Top => size - 1,
    }
}

/// The ROM that reaches `place` in state `variant`: prefix, a tail, then `JUN place`.
fn prologue(size: usize, variant: usize, at: usize) -> Vec<u8> {
    let mut rom = vec![0u8; size];
    rom[..PREFIX.len()].copy_from_slice(&PREFIX);
    let jun = [0x40 | (at >> 8) as u8, at as u8];
    let tail: Vec<u8> = match variant {
        0 => vec![0x50, 0x0C, 0xF3, 0xD6],
        1 => vec![0xF0],
        2 => vec![0x50, 0x0C, 0x50, 0x0E, 0xDF, 0xF3],
        3 => vec![0x50, 0x0C, 0x50, 0x0E, 0x50, 0x10, 0xF1, 0xD9],
        _ => vec![0xF3, 0xD0],
    };
    // The JMS targets above are the addresses of the next instruction.
    for (at_rom, &b) in (PREFIX.len()..).zip(tail.iter().chain(jun.iter())) {
        rom[at_rom] = b;
    }
    rom
}

/// Reset, run the prologue, and return the ROM with the test bytes planted at the place.
fn reach(
    cpu: &mut TopCpu,
    size: usize,
    variant: usize,
    place: Place,
    b0: u8,
    b1: u8,
) -> Result<Vec<u8>, String> {
    let at = address_of(place, size);
    let mut rom = prologue(size, variant, at);
    cpu.reset().map_err(|e| e.to_string())?;
    for _ in 0..40 {
        if usize::from(cpu.state().pc) == at {
            break;
        }
        cpu.retire(&rom).map_err(|e| e.to_string())?;
    }
    if usize::from(cpu.state().pc) != at || cpu.state().halted {
        return Err(format!("the prologue did not reach {at:#x}"));
    }
    rom[at] = b0;
    if at + 1 < size {
        rom[at + 1] = b1;
    }
    // At the very top the second byte is ROM[0]: the prologue's first byte, left alone.
    Ok(rom)
}

/// What a sweep saw.
#[derive(Default, Debug)]
struct Seen {
    cases: u64,
    bytes: BTreeSet<u8>,
    undefined_bytes: BTreeSet<u8>,
    two_clock: u64,
    halted_bytes: BTreeSet<u8>,
    halted_clocks_one: u64,
    jcn: u64,
    toggled_test: u64,
}

/// Compare one instruction, clock by clock. `Err` describes the first disagreement.
fn one_case(
    cpu: &mut TopCpu,
    isa: &Isa,
    rom: &[u8],
    tests: (bool, bool),
    defect: Option<Defect>,
    seen: &mut Seen,
) -> Result<(), String> {
    let size = rom.len();
    let before = arch(cpu);
    let pc = usize::from(before.pc);
    let (b0, b1) = (rom[pc], rom[(pc + 1) & (size - 1)]);
    let at =
        |m: &str| format!("{m}: byte0={b0:#04x} byte1={b1:#04x} tests={tests:?} before={before:?}");
    // `TEST` is read at the executing clock: the last byte's.
    let one = step_one(
        isa,
        &Case {
            state: before,
            byte0: b0,
            byte1: b1,
            test: tests.0,
        },
        defect,
    )
    .map_err(|e| e.to_string())?;
    let out = if one.clocks == 2 {
        step_one(
            isa,
            &Case {
                state: before,
                byte0: b0,
                byte1: b1,
                test: tests.1,
            },
            defect,
        )
        .map_err(|e| e.to_string())?
    } else {
        one
    };
    let (a1, a2) = fetch_addresses_scalar(isa, &before).map_err(|e| e.to_string())?;

    // Clock 1.
    if cpu.rom_addr().map_err(|e| e.to_string())? != u64::from(a1) {
        return Err(at("clock-1 fetch address"));
    }
    cpu.set_test(tests.0).map_err(|e| e.to_string())?;
    cpu.clock(rom).map_err(|e| e.to_string())?;
    let phase = cpu.phase().map_err(|e| e.to_string())?;
    let mut ticked = 1u8;
    if phase != (out.clocks == 2) {
        return Err(at(&format!(
            "phase after clock 1 is {phase}, clocks {}",
            out.clocks
        )));
    }
    if phase {
        // Clock 2: the netlist's own address, and the TEST pin may now differ.
        if cpu.rom_addr().map_err(|e| e.to_string())? != u64::from(a2) {
            return Err(at("clock-2 fetch address"));
        }
        cpu.set_test(tests.1).map_err(|e| e.to_string())?;
        cpu.clock(rom).map_err(|e| e.to_string())?;
        ticked = 2;
        seen.two_clock += 1;
    } else if before.halted && cpu.rom_addr().map_err(|e| e.to_string())? != u64::from(a2) {
        return Err(at("halted: the fetch address moved"));
    }
    if ticked != out.clocks {
        return Err(at(&format!(
            "ticked {ticked} clocks, model says {}",
            out.clocks
        )));
    }
    if cpu.phase().map_err(|e| e.to_string())? {
        return Err(at("still between bytes after the instruction"));
    }
    let after = arch(cpu);
    if after != out.next {
        return Err(at(&format!(
            "after: netlist {after:?} model {:?}",
            out.next
        )));
    }
    if before.halted {
        if out.consumed != 0 || out.clocks != 1 {
            return Err(at("a halted step is 0 bytes and 1 clock"));
        }
        seen.halted_clocks_one += 1;
    }
    seen.cases += 1;
    Ok(())
}

/// The main sweep: every first byte from every reached state at every place.
fn sweep(w: usize, defect: Option<Defect>, seen: &mut Seen) -> Result<(), String> {
    let isa = Isa::new(w).map_err(|e| e.to_string())?;
    let size = 1usize << w;
    let mut cpu = TopCpu::build(w).map_err(|e| e.to_string())?;
    let mut counter = 0u64;
    for b0 in 0..=255u8 {
        // Second bytes: enough to move every target nibble; JCN gets the full TEST matrix.
        let b1s: &[u8] = match b0 >> 4 {
            1 => &[0x00, 0xA5],
            2 | 4 | 5 => &[0x00, 0xA5, 0xFF],
            _ => &[0x00],
        };
        for variant in 0..VARIANTS {
            for place in PLACES {
                for &b1 in b1s {
                    let combos: Vec<(bool, bool)> = if b0 >> 4 == 1 {
                        vec![(false, false), (false, true), (true, false), (true, true)]
                    } else {
                        counter += 1;
                        vec![(counter & 1 == 1, counter & 2 == 2)]
                    };
                    for tests in combos {
                        let rom = reach(&mut cpu, size, variant, place, b0, b1)?;
                        one_case(&mut cpu, &isa, &rom, tests, defect, seen)
                            .map_err(|e| format!("W={w} variant {variant} {place:?}: {e}"))?;
                        seen.bytes.insert(b0);
                        if decode(b0).is_none() {
                            seen.undefined_bytes.insert(b0);
                        }
                        if b0 >> 4 == 1 {
                            seen.jcn += 1;
                            seen.toggled_test += u64::from(tests.0 != tests.1);
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// A halted machine fed every `rom_data` value, from every reached state.
fn halted_sweep(w: usize, defect: Option<Defect>, seen: &mut Seen) -> Result<(), String> {
    let isa = Isa::new(w).map_err(|e| e.to_string())?;
    let size = 1usize << w;
    let mut cpu = TopCpu::build(w).map_err(|e| e.to_string())?;
    for variant in 0..VARIANTS {
        for place in [Place::Low, Place::Top] {
            let mut rom = reach(&mut cpu, size, variant, place, 0x01, 0x00)?;
            cpu.retire(&rom).map_err(|e| e.to_string())?; // HLT
            if !cpu.state().halted {
                return Err("HLT did not halt".into());
            }
            for b0 in 0..=255u8 {
                for b1 in [0x00u8, 0xFF] {
                    let pc = usize::from(cpu.state().pc);
                    rom[pc] = b0;
                    rom[(pc + 1) & (size - 1)] = b1;
                    let tests = (b0 & 1 == 1, b0 & 2 == 2);
                    one_case(&mut cpu, &isa, &rom, tests, defect, seen)
                        .map_err(|e| format!("W={w} halted variant {variant} {place:?}: {e}"))?;
                    seen.halted_bytes.insert(b0);
                }
            }
        }
    }
    Ok(())
}

fn healthy(w: usize) {
    let mut seen = Seen::default();
    sweep(w, None, &mut seen).unwrap_or_else(|e| panic!("{e}"));
    halted_sweep(w, None, &mut seen).unwrap_or_else(|e| panic!("{e}"));
    eprintln!(
        "W={w}: {} cases, {} first bytes ({} undefined), {} two-clock, {} halted bytes, {} JCN ({} with TEST toggled)",
        seen.cases,
        seen.bytes.len(),
        seen.undefined_bytes.len(),
        seen.two_clock,
        seen.halted_bytes.len(),
        seen.jcn,
        seen.toggled_test
    );
    assert_eq!(seen.bytes.len(), 256, "every first byte was executed");
    assert_eq!(
        seen.undefined_bytes.len(),
        256 - 163,
        "all 93 undefined bytes"
    );
    assert_eq!(
        seen.halted_bytes.len(),
        256,
        "every byte was fed to a halted machine"
    );
    assert!(seen.halted_clocks_one > 2000, "{seen:?}");
    assert!(seen.two_clock > 2000, "{seen:?}");
    assert!(seen.toggled_test > 100, "{seen:?}");
}

#[test]
fn netlist_equals_model_on_all_256_bytes_at_w8() {
    healthy(8);
}

#[test]
fn netlist_equals_model_on_all_256_bytes_at_w12() {
    healthy(12);
}

/// The full `JCN` table, at every place: 16 conditions x (acc zero / non-zero) x cy x `TEST`
/// at clock 1 x `TEST` at clock 2. The variants give the four (acc zero, cy) combinations.
#[test]
fn the_whole_jcn_table_matches_the_netlist_at_both_widths() {
    for w in [8usize, 12] {
        let isa = Isa::new(w).unwrap();
        let size = 1usize << w;
        let mut cpu = TopCpu::build(w).unwrap();
        let mut seen = Seen::default();
        let mut combos = BTreeSet::new();
        let (mut taken, mut not_taken) = (0u32, 0u32);
        for cond in 0..16u8 {
            for variant in 0..VARIANTS {
                for place in PLACES {
                    for t1 in [false, true] {
                        for t2 in [false, true] {
                            let rom =
                                reach(&mut cpu, size, variant, place, 0x10 | cond, 0x7C).unwrap();
                            let before = arch(&cpu);
                            combos.insert((before.acc == 0, before.carry));
                            one_case(&mut cpu, &isa, &rom, (t1, t2), None, &mut seen)
                                .unwrap_or_else(|e| panic!("{e}"));
                            let fall = (before.pc + 2) & ((size - 1) as u16);
                            if arch(&cpu).pc == fall {
                                not_taken += 1;
                            } else {
                                taken += 1;
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(combos.len(), 4, "acc zero/non-zero x cy both seen");
        assert!(taken > 100 && not_taken > 100, "{taken} {not_taken}");
    }
}

/// The test of the test: each defect only the netlist can see makes a sweep fail.
#[test]
fn the_netlist_sweep_kills_every_defect_the_oracles_cannot_see() {
    let netlist_only: Vec<Defect> = Defect::ALL
        .into_iter()
        .filter(|d| !d.visible_to_the_oracles())
        .collect();
    assert_eq!(netlist_only.len(), 4);
    for d in netlist_only {
        let mut seen = Seen::default();
        let verdict = if d == Defect::HaltedNotGated {
            halted_sweep(8, Some(d), &mut seen)
        } else {
            sweep(8, Some(d), &mut seen)
        };
        let err = verdict.expect_err(&format!("{} survived the netlist sweep", d.label()));
        eprintln!(
            "{:<40} killed: {}",
            d.label(),
            err.lines().next().unwrap_or("")
        );
    }
}

/// Clock counts: one per byte, and exactly one idle clock when halted (not zero).
#[test]
fn a_halted_machine_ticks_exactly_one_clock_and_fetches_pc() {
    let isa = Isa::new(8).unwrap();
    let mut cpu = TopCpu::build(8).unwrap();
    cpu.reset().unwrap();
    let rom = [0x01u8, 0xD7, 0xD7, 0xD7];
    cpu.retire(&rom).unwrap();
    let st: ArchState = arch(&cpu);
    assert!(st.halted);
    let r = cpu.retire(&rom).unwrap();
    assert_eq!(r.clocks, 1);
    let o = step_one(
        &isa,
        &Case {
            state: st,
            byte0: 0xD7,
            byte1: 0xD7,
            test: false,
        },
        None,
    )
    .unwrap();
    assert_eq!((o.consumed, o.clocks, o.next), (0, 1, st));
    assert_eq!(cpu.rom_addr().unwrap(), u64::from(st.pc));
}
