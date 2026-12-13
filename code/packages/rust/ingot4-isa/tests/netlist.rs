//! The "as built" rules, checked against the Ingot-4 netlist itself (`ingot4-netlist`'s
//! `TopCpu`, the whole CPU on the HNL simulator).
//!
//! The 4004 oracles cannot vote on `TEST = 1`, undefined opcodes, `HLT` followed by more bytes,
//! `PC` wrap at `W < 12`, a `JUN`/`JMS` target wider than `W`: the model's rules there are "as
//! built" (PF46 section 6.4, PF46d sections 5, 10.2 and D6) and this is where they are checked.
//! Random ROMs, uniform bytes mixed with defined opcodes, with `TEST` toggled at random, run
//! in lock step: after every retired instruction the model and the netlist hold the same state.

mod common;
use common::Rng;
use cpu_lockstep::ArchState;
use ingot4_isa::concrete::{step_scalar, Case};
use ingot4_isa::opcodes::decode;
use ingot4_isa::Isa;
use ingot4_netlist::TopCpu;

fn arch(cpu: &TopCpu) -> ArchState {
    let s = cpu.state();
    ArchState {
        acc: s.acc,
        carry: s.carry,
        regs: s.regs,
        pc: s.pc,
        stack: s.oracle_stack(),
        stack_ptr: s.stack_ptr,
        halted: s.halted,
    }
}

/// What the random runs managed to exercise (each must be non-zero over a whole run).
#[derive(Default, Debug)]
struct Seen {
    instructions: u64,
    undefined: u64,
    test_taken: u64,
    jump_truncated: u64,
    pc_wrapped: u64,
    halted_held: u64,
    deep_calls: u64,
    two_byte: u64,
}

/// Make a random ROM visit the end of the address space, fall off it and wrap:
///
/// ```text
///   0: CMC              cy 0 -> 1 (first pass), 1 -> 0 (second pass)
///   1: JCN 0xA,5        taken when cy == 0: the second pass skips the jump below
///   3: JUN end          the first pass jumps to the end of the address space
///   5: JCN 1,9         the TEST pin decides (every fourth seed: NOP; HLT, to clock a halted machine)
///   end: NOP NOP NOP    fall through the last byte, PC wraps to 0
///        (odd seeds: the last byte is FIM, whose operand is ROM[0] at the wrapped address)
/// ```
fn plant_prologue(rom: &mut [u8], seed: u64) {
    let size = rom.len();
    let end = if seed.is_multiple_of(2) {
        size - 3
    } else {
        size - 1
    };
    rom[..5].copy_from_slice(&[0xF3, 0x1A, 0x05, 0x40 | (end >> 8) as u8, end as u8]);
    for b in &mut rom[size - 3..] {
        *b = 0x00;
    }
    if seed % 2 == 1 {
        rom[size - 1] = 0x20; // FIM P0: two bytes, the second wraps to ROM[0]
    }
    if seed.is_multiple_of(4) {
        rom[5] = 0x00;
        rom[6] = 0x01;
    } else {
        rom[5..7].copy_from_slice(&[0x11, 0x09]); // JCN 1,9: taken when the TEST pin is asserted
    }
}

fn run(w: usize, seeds: std::ops::Range<u64>, steps: u64) -> Seen {
    let isa = Isa::new(w).unwrap();
    let size = 1usize << w;
    let mut cpu = TopCpu::build(w).unwrap();
    let defined: Vec<u8> = (0..=255u8).filter(|&b| decode(b).is_some()).collect();
    let mut seen = Seen::default();
    for seed in seeds {
        let mut rng = Rng(0xC0DE + seed * 31 + w as u64);
        let rom: Vec<u8> = (0..size)
            .map(|_| {
                if rng.below(10) < 6 {
                    defined[rng.below(defined.len() as u64) as usize]
                } else {
                    rng.next() as u8
                }
            })
            .collect();
        let mut rom = rom;
        plant_prologue(&mut rom, seed);
        cpu.reset().unwrap();
        let mut halted_for = 0;
        for _ in 0..steps {
            let before = arch(&cpu);
            let test = rng.bit();
            cpu.set_test(test).unwrap();
            let pc = usize::from(before.pc);
            let (b0, b1) = (rom[pc], rom[(pc + 1) & (size - 1)]);
            let (want, used) = step_scalar(
                &isa,
                &Case {
                    state: before,
                    byte0: b0,
                    byte1: b1,
                    test,
                },
                None,
            )
            .unwrap();
            let r = cpu.retire(&rom).unwrap();
            let got = arch(&cpu);
            assert_eq!(
                got, want,
                "W={w} seed {seed}: byte0={b0:#04x} byte1={b1:#04x} test={test}\n before {before:?}"
            );
            if before.halted {
                assert_eq!(used, 0, "a halted machine consumes nothing");
                assert_eq!(r.clocks, 1, "but ticks one idle clock (VER18 12.4: c = 1)");
                seen.halted_held += 1;
                halted_for += 1;
                if halted_for > 12 {
                    break;
                }
                continue;
            }
            // One clock per byte (PF46 section 6.1).
            assert_eq!(u64::from(used), u64::from(r.clocks), "consumed = clocks");
            seen.instructions += 1;
            seen.two_byte += u64::from(used == 2);
            seen.undefined += u64::from(decode(b0).is_none());
            seen.test_taken += u64::from(
                b0 >> 4 == 1
                    && b0 & 1 == 1
                    && test
                    && got.pc != (before.pc + 2) & ((size - 1) as u16),
            );
            seen.jump_truncated += u64::from(
                matches!(b0 >> 4, 4 | 5) && (usize::from(b0 & 0xF) << 8) >= size && w < 12,
            );
            seen.pc_wrapped +=
                u64::from(!matches!(b0 >> 4, 4 | 5 | 0xC) && pc + usize::from(used) >= size);
            seen.deep_calls += u64::from(b0 >> 4 == 5 && before.stack_ptr == 2);
        }
    }
    seen
}

fn check(w: usize, seeds: std::ops::Range<u64>, steps: u64) {
    let seen = run(w, seeds, steps);
    eprintln!("W={w}: {seen:?}");
    assert!(seen.instructions > 1000, "{seen:?}");
    assert!(
        seen.undefined > 50,
        "undefined opcodes were executed: {seen:?}"
    );
    assert!(
        seen.test_taken > 3,
        "JCN on the TEST pin was exercised: {seen:?}"
    );
    assert!(
        seen.halted_held > 10,
        "halted machines were clocked: {seen:?}"
    );
    assert!(seen.deep_calls > 5, "the stack wrapped: {seen:?}");
    assert!(seen.two_byte > 100, "{seen:?}");
}

#[test]
fn model_equals_netlist_at_w8() {
    check(8, 0..30, 600);
}

#[test]
fn model_equals_netlist_at_w12() {
    check(12, 0..14, 600);
}

#[test]
fn model_equals_netlist_at_w10() {
    check(10, 0..10, 600);
}

#[test]
fn the_rules_the_oracles_cannot_vote_on_are_exercised_at_w8() {
    // At W = 8 the address space is small, so falls off the end and wide jump targets happen.
    let seen = run(8, 0..30, 600);
    assert!(seen.pc_wrapped > 0, "{seen:?}");
    assert!(seen.jump_truncated > 5, "{seen:?}");
}

/// PF46d section 5: after `HLT` at `a`, `PC = a + 1`, then frozen whatever the ROM does.
#[test]
fn halt_freezes_everything_in_the_netlist_and_the_model() {
    let isa = Isa::new(8).unwrap();
    let mut cpu = TopCpu::build(8).unwrap();
    cpu.reset().unwrap();
    // LDM 9; XCH R5; HLT, then writers of every kind.
    let rom: Vec<u8> = vec![0xD9, 0xB5, 0x01, 0xDF, 0xBF, 0xF3, 0x50, 0x00];
    let mut model = ArchState::default();
    for _ in 0..3 {
        let pc = usize::from(model.pc);
        let case = Case {
            state: model,
            byte0: rom[pc],
            byte1: rom[pc + 1],
            test: false,
        };
        model = step_scalar(&isa, &case, None).unwrap().0;
        cpu.retire(&rom).unwrap();
        assert_eq!(arch(&cpu), model);
    }
    assert!(model.halted);
    assert_eq!(model.pc, 3, "PC is one past the HLT byte");
    assert_eq!(model.regs[5], 9);
    for pc in 3..7 {
        let case = Case {
            state: model,
            byte0: rom[pc],
            byte1: rom[pc + 1],
            test: true,
        };
        let (next, used) = step_scalar(&isa, &case, None).unwrap();
        assert_eq!((next, used), (model, 0));
        cpu.retire(&rom).unwrap();
        assert_eq!(arch(&cpu), model);
    }
}
