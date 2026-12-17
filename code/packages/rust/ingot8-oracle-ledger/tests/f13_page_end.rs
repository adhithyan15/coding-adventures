//! # F13 — an instruction that crosses `0x3FFF` is an error in both oracles
//!
//! **Spec text pinned** (ING07 section 3.4, F13): "An instruction that crosses `0x3FFF` is an
//! error in both oracles (`TruncatedInstruction`); a 14-bit program counter wraps."
//!
//! **Bytes and state.**  The program counter is moved to the page end with a `JMP`:
//! `7C lo hi` at address 0.  The instruction under test is then placed at `0x3FFC..0x3FFF`.  The
//! error must leave state unchanged (the spec's section 3.5 undefined-byte row says the same for
//! unknown opcodes; for this error the oracles' doc comment says "detected before the instruction
//! mutates architectural state"; the tests check it).
//!
//! **What each oracle does.**  Identical; each test runs on both.

use ingot8_oracle_ledger::{boot, for_each_oracle, step_n, Intel8008Error, Oracle};

/// Boot `JMP target`, execute it, and plant `bytes` at `target`.
fn at(o: &mut dyn Oracle, target: u16, bytes: &[u8]) {
    boot(o, &[0x7C, target as u8, (target >> 8) as u8]);
    o.load_program(bytes, target as usize).unwrap();
    step_n(o, 1);
    assert_eq!(o.pc(), target, "{}", o.label());
}

/// OBSERVED: a 3-byte instruction at `0x3FFE` (2 bytes left) and at `0x3FFF` (1 byte left), and a
/// 2-byte instruction at `0x3FFF`, are `TruncatedInstruction` with the exact counts, and the
/// state is unchanged.  A 3-byte instruction at `0x3FFD` still fits.
#[test]
fn observed_f13_instruction_crossing_0x3fff_is_truncated_instruction() {
    for_each_oracle(|o| {
        for (addr, bytes, expected, available) in [
            (0x3FFEu16, vec![0x7Cu8, 0x00], 3usize, 2usize), // JMP
            (0x3FFF, vec![0x7E], 3, 1),                      // CAL
            (0x3FFF, vec![0x3E], 2, 1),                      // MVI A,imm
            (0x3FFF, vec![0xC4], 2, 1),                      // ADI imm
        ] {
            at(o, addr, &bytes);
            let before = o.snapshot();
            let err = o.step().unwrap_err();
            assert_eq!(
                err,
                Intel8008Error::TruncatedInstruction {
                    address: addr,
                    expected,
                    available
                },
                "{}: {bytes:02X?} at {addr:#06X}",
                o.label()
            );
            assert_eq!(before, o.snapshot(), "{}: state unchanged", o.label());
        }

        // Boundary: a 3-byte JMP at 0x3FFD has exactly 3 bytes available and executes; its
        // target is the 14-bit address 0x0123.
        at(o, 0x3FFD, &[0x7C, 0x23, 0x01]);
        o.step().unwrap();
        assert_eq!(o.pc(), 0x0123, "{}", o.label());
    });
}

/// OBSERVED: a one-byte instruction at `0x3FFF` is fine, and the 14-bit program counter wraps
/// to `0x0000` rather than reaching `0x4000`.
#[test]
fn observed_f13_program_counter_is_14_bits_and_wraps_after_0x3fff() {
    for_each_oracle(|o| {
        at(o, 0x3FFF, &[0x00]); // INR B
        step_n(o, 1);
        assert_eq!(o.b(), 1, "{}", o.label());
        assert_eq!(o.pc(), 0x0000, "{}: wraps, never 0x4000", o.label());
        assert_eq!(o.snapshot().stack[0], 0x0000, "{}", o.label());
    });
}

/// OBSERVED: jump targets are 14 bits: the high byte's top two bits are ignored (`7C 00 FF` goes
/// to `0x3F00`, not `0xFF00`).
#[test]
fn observed_f13_jump_target_high_bits_are_masked_to_14_bits() {
    for_each_oracle(|o| {
        boot(o, &[0x7C, 0x00, 0xFF]);
        step_n(o, 1);
        assert_eq!(o.pc(), 0x3F00, "{}", o.label());
    });
}
