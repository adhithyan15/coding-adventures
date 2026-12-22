//! The Ingot-4 top level (PF46d) against the behavioural oracle.
//!
//! ```text
//!   G1..G7, G5e, U1 (bytes from code/specs/data/ingot4/golden)
//!        │
//!        ▼
//!   TopCpu (build_top(W) on hardware-vm::hnl) ──► CpuState ─┐ compared after
//!   intel4004-simulator                       ──► state    ─┘ EVERY instruction
//! ```
//!
//! G1 is the hard requirement; every other program is reported the same way.
//! A divergence is rendered as "first divergence after #N MNEMONIC @addr: field:
//! netlist X, oracle Y" and fails the test; nothing is excluded.

mod common;

use std::path::PathBuf;

use coding_adventures_bounded_json::{parse, JsonValue};
use common::lockstep::*;
use common::*;
use gate_netlist_format::Netlist;
use ingot4_netlist::*;

const GOLDEN: [&str; 9] = ["G1", "G2", "G3", "G4", "G5", "G5e", "G6", "G7", "U1"];
const WIDTHS: [usize; 2] = [8, 12];

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../specs/data/ingot4/golden")
}

/// The golden record: ROM image, expected final state, expected step count.
struct Golden {
    image: Vec<u8>,
    expect: JsonValue,
}

fn golden(name: &str) -> Golden {
    let dir = golden_dir();
    let text = std::fs::read_to_string(dir.join(format!("{name}.expect.json")))
        .unwrap_or_else(|e| panic!("{name}.expect.json: {e}"));
    let expect = parse(&text).unwrap();
    let image_hex = expect
        .get("image")
        .and_then(JsonValue::as_str)
        .expect("image")
        .to_string();
    let image: Vec<u8> = (0..image_hex.len() / 2)
        .map(|i| u8::from_str_radix(&image_hex[2 * i..2 * i + 2], 16).unwrap())
        .collect();
    // The committed .hex file must carry the very same bytes.
    let hex = std::fs::read_to_string(dir.join(format!("{name}.hex"))).unwrap();
    assert_eq!(parse_hex(&hex).unwrap(), image, "{name}: hex != image");
    Golden { image, expect }
}

fn cpu(w: usize) -> TopCpu {
    TopCpu::build(w).unwrap_or_else(|e| panic!("W={w}: {e}"))
}

// ---------------------------------------------------------------- structure

#[test]
fn the_top_level_validates_flattens_and_has_the_pf46_flop_budget() {
    for (w, flops) in [(8usize, 113), (12, 129)] {
        let nl = build_top(w).unwrap();
        assert_eq!(nl.top, format!("ingot4_top_w{w}"));
        let v = nl.validate();
        assert!(v.ok(), "{:?}", v.errors);
        assert!(v.warnings.is_empty(), "{:?}", v.warnings);
        let flat = nl.flatten().expect("flatten");
        let fv = flat.validate();
        assert!(fv.ok(), "{:?}", fv.errors);
        assert_eq!(flat.modules.len(), 1, "flat form has one module");
        assert_eq!(flop_count(&nl), flops, "W={w}: PF46 section 5 budget");
        // The documented ports.
        let top = &nl.modules[&nl.top];
        let ports: Vec<(&str, u32)> = top
            .ports
            .iter()
            .map(|p| (p.name.as_str(), p.width))
            .collect();
        for (name, width) in [
            ("clk", 1),
            ("rst", 1),
            ("rom_data", 8),
            ("test", 1),
            ("rom_addr", w as u32),
            ("dbg", 4),
            ("cy", 1),
            ("halted", 1),
            ("phase", 1),
        ] {
            assert!(
                ports.contains(&(name, width)),
                "W={w}: port {name}[{width}] in {ports:?}"
            );
        }
        assert_eq!(ports.len(), 9);
        // Hierarchy: every block is an instance of its module.
        for n in [
            inst::DECODER,
            inst::ALU,
            inst::ACC,
            inst::REGS,
            inst::PC,
            inst::STACK,
            inst::JCN,
        ] {
            assert!(top.instances.iter().any(|i| i.name.starts_with(n)), "{n}");
        }
    }
}

#[test]
fn widths_outside_the_pc_range_are_errors_not_panics() {
    assert!(build_top(0).is_err());
    assert!(build_top(MAX_PC_WIDTH + 1).is_err());
    assert!(build_top(usize::MAX).is_err());
    assert!(block_counts(0).is_none());
    assert!(TopCpu::build(0).is_err());
    // Every width in range builds and simulates (a reset flop budget check).
    for w in 1..=MAX_PC_WIDTH {
        let c = TopCpu::build(w).unwrap_or_else(|e| panic!("w={w}: {e}"));
        assert_eq!(c.width(), w);
        assert_eq!(c.state().pc, 0);
    }
}

#[test]
fn the_top_level_json_round_trips_and_is_deterministic() {
    for w in WIDTHS {
        let (a, b) = (build_top(w).unwrap(), build_top(w).unwrap());
        assert_eq!(
            a.to_json().unwrap(),
            b.to_json().unwrap(),
            "building twice is byte-stable"
        );
        let back = Netlist::from_json(&a.to_json().unwrap()).unwrap();
        assert_eq!(back, a);
        let mut c = TopCpu::new(&back).unwrap();
        let g1 = golden("G1");
        let r = c.run(&g1.image, 100).unwrap();
        assert_eq!(r.end, RunEnd::Halted);
    }
}

// ------------------------------------------------------------ golden corpus

// The check that each `Gn.nib` compiles to the committed image lives in
// `nib-compiler/tests/ingot4_golden.rs`: `nib-compiler` is on the LANG106
// frozen Route A, so this crate reads the committed bytes and leaves vouching
// for them to the compiler (no Route-A dev-dependency here).

#[test]
fn g1_matches_the_oracle_at_every_instruction_boundary() {
    // The hard requirement: PC, ACC, carry, R0..R15, stack pointer and slots,
    // halted, after each of G1's 11 instructions, at both widths.
    let g = golden("G1");
    assert_eq!(g.image, hex_bytes("500301d5b2d7b3f1a283b4c0"));
    for w in WIDTHS {
        let mut c = cpu(w);
        let rep = lockstep(&mut c, &g.image, 1000, false).unwrap_or_else(|e| panic!("W={w}: {e}"));
        assert_eq!(rep.stop, Stop::Halted);
        assert_eq!(rep.retired, 11, "W={w}");
        // JMS, JMS-return, ... 12 bytes, one two-byte instruction: 12 + 0 bytes
        // but only 11 instructions; clocks = bytes fetched (12) -> 12 clocks.
        assert_eq!(rep.clocks, 12, "W={w}: one clock per byte");
        let s = c.state();
        assert_eq!(&s.regs[..5], &[0, 0, 5, 7, 12], "W={w}");
        assert!(s.halted && s.acc == 0 && !s.carry && s.pc == 3);
    }
}

fn hex_bytes(h: &str) -> Vec<u8> {
    (0..h.len() / 2)
        .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

#[test]
fn every_golden_program_matches_the_oracle_and_its_recorded_final_state() {
    println!(
        "{:<4} {:>2} {:>6} {:>7} {:>6}  final registers",
        "id", "W", "steps", "clocks", "depth"
    );
    for name in GOLDEN {
        let g = golden(name);
        let steps = g.expect.get("steps").and_then(JsonValue::as_u64).unwrap() as usize;
        for w in WIDTHS {
            let mut c = cpu(w);
            let rep = lockstep(&mut c, &g.image, 10_000, true)
                .unwrap_or_else(|e| panic!("{name} W={w}: {e}"));
            assert_eq!(rep.stop, Stop::Halted, "{name} W={w}");
            assert_eq!(rep.retired, steps, "{name} W={w}: instruction count");
            let s = c.state();
            let regs: Vec<u64> = g
                .expect
                .get("registers")
                .and_then(JsonValue::as_array)
                .unwrap()
                .iter()
                .map(|v| v.as_u64().unwrap())
                .collect();
            let got: Vec<u64> = s.regs.iter().map(|&r| u64::from(r)).collect();
            assert_eq!(got, regs, "{name} W={w}: registers vs expect.json");
            assert_eq!(
                u64::from(s.acc),
                g.expect.get("acc").and_then(JsonValue::as_u64).unwrap()
            );
            assert_eq!(
                u64::from(s.carry),
                g.expect.get("carry").and_then(JsonValue::as_u64).unwrap()
            );
            assert_eq!(
                u64::from(s.pc),
                g.expect.get("pc").and_then(JsonValue::as_u64).unwrap()
            );
            assert!(s.halted);
            println!(
                "{name:<4} {w:>2} {:>6} {:>7} {:>6}  {got:?}",
                rep.retired, rep.clocks, rep.max_depth
            );
        }
    }
}

#[test]
fn hierarchical_and_flattened_tops_simulate_identically_clock_by_clock() {
    for w in WIDTHS {
        let nl = build_top(w).unwrap();
        let flat = nl.flatten().unwrap();
        for name in GOLDEN {
            let g = golden(name);
            let (mut h, mut f) = (TopCpu::new(&nl).unwrap(), TopCpu::new(&flat).unwrap());
            for clock in 0..400 {
                assert_eq!(h.state(), f.state(), "{name} W={w} clock {clock}");
                assert_eq!(h.rom_addr().unwrap(), f.rom_addr().unwrap());
                assert_eq!(h.dbg_pins().unwrap(), f.dbg_pins().unwrap());
                if h.halted().unwrap() {
                    break;
                }
                h.clock(&g.image).unwrap();
                f.clock(&g.image).unwrap();
            }
            assert!(h.halted().unwrap() && f.halted().unwrap(), "{name} W={w}");
        }
    }
}

// ----------------------------------------------------------------- call depth

/// `_start: JMS f1; HLT` and a chain f1 -> f2 -> f3 -> f4, each `BBL n` after
/// its call.  With `depth` nested calls, the 4-deep version overwrites the
/// oldest return address (PF46 section 5).
fn call_chain(depth: usize) -> Vec<u8> {
    let mut rom = vec![0u8; 0x100];
    let at = [0x00usize, 0x10, 0x20, 0x30, 0x40];
    // frame k (k = 0 is _start) calls frame k+1 while k < depth.
    for k in 0..=depth {
        let a = at[k];
        let code: Vec<u8> = if k == 0 {
            vec![0x50, at[1] as u8, 0x01]
        } else if k < depth {
            vec![0x50, at[k + 1] as u8, 0xC0 | k as u8]
        } else {
            vec![0xD9, 0xC0 | k as u8]
        };
        rom[a..a + code.len()].copy_from_slice(&code);
    }
    rom
}

#[test]
fn a_three_deep_call_returns_cleanly_and_halts() {
    let rom = call_chain(3);
    for w in WIDTHS {
        let mut c = cpu(w);
        let rep = lockstep(&mut c, &rom, 500, true).unwrap_or_else(|e| panic!("W={w}: {e}"));
        assert_eq!(rep.stop, Stop::Halted, "W={w}");
        assert_eq!(rep.max_depth, 3);
        assert_eq!(c.state().stack_ptr, 0, "pushes and pops balance");
    }
}

#[test]
fn a_four_deep_call_wraps_the_three_deep_stack_exactly_like_the_oracle() {
    let rom = call_chain(4);
    for w in WIDTHS {
        let mut c = cpu(w);
        let rep = lockstep(&mut c, &rom, 60, true).unwrap_or_else(|e| panic!("W={w}: {e}"));
        assert_eq!(rep.max_depth, 4, "four nested JMS");
        // The fourth JMS overwrote the oldest return address (0x002, the one
        // `HLT` needed), so the unwinding BBL chain never reaches HLT: the
        // machine is still running after 60 instructions, in lock-step with
        // the oracle the whole way.
        assert_eq!(rep.stop, Stop::StepLimit, "W={w}");
        assert!(
            !c.state().halted,
            "W={w}: a wrapped stack never returns to HLT"
        );
        assert_eq!(rep.retired, 60);
        // Directed: after exactly four JMS the entries are {0x12, 0x22, 0x32}:
        // the oldest return address (0x02, the address of HLT) is gone.
        let mut d = cpu(w);
        for _ in 0..4 {
            d.retire(&rom).unwrap();
        }
        let mut held = d.state().stack;
        held.sort_unstable();
        assert_eq!(held, [0x12, 0x22, 0x32], "W={w}");
    }
}

// ----------------------------------------------------- halted, reset, peek

#[test]
fn halted_freezes_everything_whatever_the_rom_pins_do_and_reset_releases_it() {
    let rom = [0xD5, 0xB3, 0xD9, 0x01]; // LDM 5; XCH R3; LDM 9; HLT
    for w in WIDTHS {
        let mut c = cpu(w);
        let r = c.run(&rom, 100).unwrap();
        assert_eq!(r.end, RunEnd::Halted);
        assert_eq!((r.clocks, r.retired), (4, 4));
        let frozen = c.state();
        assert!(frozen.halted && frozen.pc == 4 && frozen.acc == 9 && frozen.regs[3] == 5);
        // Hammer the machine with every possible byte *on the ROM pins*: the
        // byte sits at the frozen PC, which is what rom_addr shows, and each
        // is clocked twice.  (While halted the phase stays 0, so the second
        // clock repeats the first: the phase-1-only enables, FIM and push,
        // are covered by the gated next_phase, not by this loop.  A short
        // ROM would put 0x00 on the pins whatever the byte.)
        let at = usize::from(frozen.pc);
        for byte in 0..=255u8 {
            let mut pins = vec![0u8; at + 1];
            pins[at] = byte;
            for _ in 0..2 {
                c.clock(&pins).unwrap();
                assert_eq!(
                    c.state(),
                    frozen,
                    "byte {byte:#04x} changed a halted machine"
                );
            }
        }
        // retire() on a halted machine is one idle clock, LDM 1 on the pins.
        let mut pins = vec![0u8; at + 1];
        pins[at] = 0xD1;
        assert_eq!(c.retire(&pins).unwrap().clocks, 1);
        assert_eq!(c.state(), frozen);
        // The peek reads every register without changing anything.
        for reg in 0..16u8 {
            assert_eq!(
                c.peek(reg).unwrap(),
                frozen.regs[usize::from(reg)],
                "R{reg}"
            );
        }
        assert_eq!(c.state(), frozen);
        // rst releases HALTED and clears all 64 register flops.
        c.reset().unwrap();
        let s = c.state();
        assert!(!s.halted && s.pc == 0 && s.acc == 0 && s.regs == [0; 16] && s.stack == [0; 3]);
        assert_eq!(s.stack_ptr, 0);
        assert_eq!(c.run(&rom, 100).unwrap().end, RunEnd::Halted, "runs again");
    }
}

#[test]
fn the_peek_is_refused_while_running_and_dbg_shows_acc() {
    let mut c = cpu(8);
    assert!(matches!(c.peek(0), Err(TopError::NotHalted)));
    c.clock(&[0xD7]).unwrap(); // LDM 7
    assert_eq!(c.dbg_pins().unwrap(), 7, "running: dbg = ACC");
    assert_eq!(c.state().acc, 7);
}

#[test]
fn the_reset_flops_include_all_64_register_bits() {
    // Dirty every register with FIM, then reset: all 16 read back 0.
    let mut rom = Vec::new();
    for p in 0..8u8 {
        rom.extend_from_slice(&[0x20 | (p << 1), 0xFF]);
    }
    rom.push(0x01);
    for w in WIDTHS {
        let mut c = cpu(w);
        c.run(&rom, 100).unwrap();
        assert_eq!(c.state().regs, [0xF; 16]);
        c.reset().unwrap();
        assert_eq!(c.state().regs, [0; 16]);
    }
}

#[test]
fn asynchronous_reset_dominates_mid_instruction() {
    // Reset between the two bytes of a JUN: phase and IR are cleared too.
    for w in WIDTHS {
        let mut c = cpu(w);
        c.clock(&[0x41, 0x23]).unwrap(); // first byte of JUN 0x123
        assert!(c.state().phase && c.state().ir == 0x41 && c.state().pc == 1);
        c.reset().unwrap();
        let s = c.state();
        assert!(!s.phase && s.ir == 0 && s.pc == 0);
    }
}

// --------------------------------------------------- targets and the TEST pin

#[test]
fn jump_targets_by_width() {
    // JUN 0x123 at address 0: W = 12 goes to 0x123, W = 8 drops the page.
    let mut rom = vec![0u8; 0x200];
    rom[0] = 0x41;
    rom[1] = 0x23;
    let (mut c8, mut c12) = (cpu(8), cpu(12));
    c8.retire(&rom).unwrap();
    c12.retire(&rom).unwrap();
    assert_eq!(c8.state().pc, 0x23);
    assert_eq!(c12.state().pc, 0x123);
}

#[test]
fn jcn_page_is_the_page_of_the_next_instruction() {
    // JCN 0xC (ACC != 0) at 0x0FE (second byte 0x0FF; next instruction 0x100):
    // the target page is 0x100's page, not 0x000's (PF46 section 6.1).  Only
    // meaningful at W = 12; at W = 8 the target stays in-page.
    let mut rom = vec![0u8; 0x200];
    rom[0] = 0xD1; // LDM 1 (ACC != 0)
    rom[1] = 0x40; // JUN 0x0FE
    rom[2] = 0xFE;
    rom[0xFE] = 0x1C;
    rom[0xFF] = 0x20; // -> 0x120 (page 1), not 0x020
    let mut c = cpu(12);
    let rep = lockstep(&mut c, &rom, 3, true).unwrap();
    assert_eq!(rep.retired, 3);
    assert_eq!(c.state().pc, 0x120);
    let mut c8 = cpu(8);
    for _ in 0..3 {
        c8.retire(&rom).unwrap();
    }
    assert_eq!(c8.state().pc, 0x20, "W = 8: in-page by construction");
}

#[test]
fn the_test_pin_drives_jcn_bit_zero() {
    // JCN 1,0x08 : jump when TEST is asserted.
    let mut rom = vec![0u8; 16];
    rom[0] = 0x11;
    rom[1] = 0x08;
    for (test, want_pc) in [(false, 2u16), (true, 8)] {
        let mut c = cpu(8);
        c.set_test(test).unwrap();
        c.retire(&rom).unwrap();
        assert_eq!(c.state().pc, want_pc, "test={test}");
    }
    // JCN 9 (inverted TEST): taken when TEST is low.
    rom[0] = 0x19;
    let mut c = cpu(8);
    c.retire(&rom).unwrap();
    assert_eq!(c.state().pc, 8);
}

#[test]
fn the_rom_reads_zero_beyond_its_end_and_the_pc_wraps_at_2_to_the_w() {
    // A one-byte ROM: LDM 5, then NOPs forever; the PC wraps and re-executes
    // LDM 5 every 2^W clocks.
    for w in WIDTHS {
        let mut c = cpu(w);
        let n = (1u64 << w) + 3;
        let r = c.run(&[0xD5], n).unwrap();
        assert_eq!(r.end, RunEnd::ClockLimit);
        assert_eq!((r.clocks, r.retired), (n, n));
        assert_eq!(u64::from(c.state().pc), n & ((1 << w) - 1));
        assert_eq!(c.state().acc, 5);
    }
}

// ------------------------------------------------------------ harness errors

#[test]
fn harness_errors_are_typed_and_printable() {
    use hnl_builder::NetlistBuilder;
    // 1. Ports missing -> the simulator's UnknownSignal, wrapped.
    let mut b = NetlistBuilder::new("not_a_cpu");
    let a = b.input_bit("a");
    let n = b.not(a);
    b.output_sig("y", n);
    let e = TopCpu::new(&b.finish().unwrap())
        .err()
        .expect("no rom_addr port");
    assert!(matches!(e, TopError::Sim(_)), "{e}");
    assert!(e.to_string().starts_with("simulator: "));
    // 2. All ports, no flops -> MissingState naming the first absent flop.
    let mut b = NetlistBuilder::new("no_flops");
    let (_clk, _rst, _d, _t) = (
        b.input_bit("clk"),
        b.input_bit("rst"),
        b.input("rom_data", 8),
        b.input_bit("test"),
    );
    let z = b.konst(false);
    b.output_bus("rom_addr", &vec![z; 8]);
    b.output_bus("dbg", &vec![z; 4]);
    b.output_sig("cy", z);
    b.output_sig("halted", z);
    b.output_sig("phase", z);
    let e = TopCpu::new(&b.finish().unwrap()).err().expect("no flops");
    assert!(
        matches!(&e, TopError::MissingState(n) if n == "u_pc_u_pc_q_0"),
        "{e}"
    );
    assert!(e.to_string().contains("u_pc_u_pc_q_0"));
    // 3. Display of the remaining variants.
    assert!(TopError::NotHalted.to_string().contains("halted"));
    let be = TopCpu::build(0).err().unwrap();
    assert!(matches!(be, TopError::Build(_)));
    assert!(be.to_string().starts_with("build: "));
    // std::error::Error is implemented.
    let _: &dyn std::error::Error = &be;
}

// -------------------------------------------------------------------- counts

#[test]
fn counts_are_consistent_and_match_the_documented_blocks() {
    for (w, flops) in [(8usize, 113usize), (12, 129)] {
        let c = block_counts(w).expect("counts");
        assert_eq!(c.width, w);
        let get = |n: &str| c.blocks.iter().find(|(k, _)| *k == n).unwrap().1;
        // The six blocks (and jcn) have their documented, width-dependent sizes.
        assert_eq!(
            get(inst::DECODER),
            Count {
                cells: 78,
                flops: 0
            }
        );
        assert_eq!(
            get(inst::ALU),
            Count {
                cells: 109,
                flops: 0
            }
        );
        assert_eq!(
            get(inst::ACC),
            Count {
                cells: 10,
                flops: 5
            }
        );
        assert_eq!(
            get(inst::REGS),
            Count {
                cells: 340,
                flops: 64
            }
        );
        assert_eq!(
            get(inst::PC),
            Count {
                cells: 4 * w - 1,
                flops: w
            }
        );
        assert_eq!(get(inst::STACK).flops, 3 * w + 2);
        assert_eq!(get(inst::JCN), Count { cells: 5, flops: 0 });
        // total = blocks + the top module's own cells.
        let block_cells: usize = c.blocks.iter().map(|(_, x)| x.cells).sum();
        let block_flops: usize = c.blocks.iter().map(|(_, x)| x.flops).sum();
        assert_eq!(c.total.cells, block_cells + c.top_logic.cells);
        assert_eq!(c.total.flops, block_flops + c.top_logic.flops);
        assert_eq!(c.total.flops, flops, "PF46 section 5");
        assert_eq!(c.top_logic.flops, 10, "phase + 8 IR + HALTED");
        // The top module's logic without the BUF glue is the control wiring only.
        let wiring = c.top_logic.cells - c.bufs;
        assert!(wiring < 100, "W={w}: {wiring} non-BUF top cells");
        assert!(
            c.bufs > 0 && c.bufs * 5 < c.total.cells,
            "glue is a small share: {c:?}"
        );
        // The numbers agree with the measured netlist.
        assert_eq!(c.total.cells, cell_count(&build_top(w).unwrap()));
        assert_eq!(c.total.flops, flop_count(&build_top(w).unwrap()));
    }
    // Wider PC costs exactly what the width-dependent blocks cost.
    let (a, b) = (block_counts(8).unwrap(), block_counts(12).unwrap());
    assert!(b.total.cells > a.total.cells);
    assert_eq!(PROFILE_WIDTHS, [8, 12]);
}

#[test]
fn a_netlist_whose_rom_addr_is_not_an_ingot4_pc_width_is_refused() {
    // TopCpu packs the PC into a u16 and shifts by bit position: a crafted
    // netlist with a 17- or 70-bit rom_addr is refused before any flop is
    // looked up (security review, LOW).
    use hnl_builder::NetlistBuilder;
    for width in [17usize, 70] {
        let mut b = NetlistBuilder::new("t");
        let a = b.input("a", width);
        b.output_bus("rom_addr", &a);
        let nl = b.finish().unwrap();
        let Err(e) = TopCpu::new(&nl) else {
            panic!("{width}: a {width}-bit rom_addr was accepted");
        };
        assert!(
            matches!(e, TopError::BadWidth(w) if w == width),
            "{width}: {e}"
        );
        assert_eq!(
            e.to_string(),
            format!("rom_addr is {width} bits; an Ingot-4 PC is 1..=16 bits")
        );
    }
}
