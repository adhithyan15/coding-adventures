//! # F11 — reset state
//!
//! **Spec text pinned** (ING07 section 3.4, F11): "`reset()` zeroes registers, the stack, depth,
//! flags (so `parity = false` although the parity of zero is even) and the output latches; it
//! keeps memory and input latches. `run()` clears memory first."
//!
//! **Bytes and state.**  A "dirty" machine is made by this program (address 0), after input
//! latch 3 is set to `0x99`:
//!
//! ```text
//! 06 11   MVI B,0x11      3E FF   MVI A,0xFF     3E 77   MVI A,0x77
//! 0E 22   MVI C,0x22      C4 01   ADI 0x01       77      MOV M,A   (writes memory[0x0102])
//! 16 33   MVI D,0x33                             22      OUT 17    (latch 17 = 0x77)
//! 1E 44   MVI E,0x44                             7E 40 00  CAL 0x0040 (depth 1)
//! 26 01   MVI H,0x01      (at 0x0040)  FF  HLT
//! 2E 02   MVI L,0x02
//! ```
//!
//! `ADI 0x01` on `0xFF` sets CY, Z and P (and clears S); the later `MVI A` does not touch flags.
//!
//! **What each oracle does.**  Identical; each test runs on both.

use ingot8_oracle_ledger::{for_each_oracle, step_n, Flags, Oracle};

/// The dirtying program, split into its two memory regions.
fn dirty(o: &mut dyn Oracle) {
    o.set_input_port(3, 0x99).unwrap();
    o.load_program(
        &[
            0x06, 0x11, 0x0E, 0x22, 0x16, 0x33, 0x1E, 0x44, 0x26, 0x01, 0x2E,
            0x02, // MVI B..L
            0x3E, 0xFF, 0xC4, 0x01, 0x3E, 0x77, 0x77, 0x22, 0x7E, 0x40, 0x00,
        ],
        0,
    )
    .unwrap();
    o.load_program(&[0xFF], 0x40).unwrap();
    step_n(o, 13);
}

const ALL_CLEAR: Flags = Flags {
    carry: false,
    zero: false,
    sign: false,
    parity: false,
};

/// OBSERVED: before the reset the machine is visibly dirty; after `reset()` the registers, the
/// stack words, the depth, the flags (`parity` is **false**) the halt bit and the output latches
/// are zero, while every memory byte and every input latch is exactly as it was.
#[test]
fn observed_f11_reset_zeroes_cpu_state_and_keeps_memory_and_input_latches() {
    for_each_oracle(|o| {
        dirty(o);
        let before = o.snapshot();
        assert_eq!(
            before.registers[0..6],
            [0x11, 0x22, 0x33, 0x44, 0x01, 0x02],
            "{}",
            o.label()
        );
        assert_eq!(before.registers[7], 0x77, "{}: A", o.label());
        assert!(before.halted);
        assert_eq!(before.stack_depth, 1);
        assert_eq!(
            before.stack[0],
            0x41,
            "{}: PC just past the HLT at 0x40",
            o.label()
        );
        assert_eq!(
            before.stack[1],
            0x17,
            "{}: return address after the CAL",
            o.label()
        );
        assert_eq!(before.output_ports[17], 0x77);
        assert_eq!(
            before.memory[0x0102],
            0x77,
            "{}: MOV M,A wrote memory",
            o.label()
        );
        assert_eq!(
            before.flags,
            Flags {
                carry: true,
                zero: true,
                sign: false,
                parity: true
            },
            "{}",
            o.label()
        );

        o.reset();
        let after = o.snapshot();
        assert_eq!(after.registers, [0; 8], "{}", o.label());
        assert_eq!(after.stack, [0; 8], "{}", o.label());
        assert_eq!(after.stack_depth, 0, "{}", o.label());
        assert_eq!(
            after.flags,
            ALL_CLEAR,
            "{}: parity is false after reset",
            o.label()
        );
        assert!(!after.halted, "{}", o.label());
        assert_eq!(after.output_ports, [0; 24], "{}", o.label());
        // Kept:
        assert_eq!(
            after.memory,
            before.memory,
            "{}: memory is not cleared",
            o.label()
        );
        assert_eq!(after.memory[0x0102], 0x77);
        assert_eq!(after.input_ports, before.input_ports, "{}", o.label());
        assert_eq!(after.input_ports[3], 0x99);
    });
}

/// OBSERVED: the reset parity (`false`) is *not* the parity of zero: `XRA A` produces zero and
/// sets parity true (even parity), so the two disagree until the first flag-setting instruction.
#[test]
fn observed_f11_reset_parity_false_differs_from_the_parity_of_zero() {
    for_each_oracle(|o| {
        o.reset();
        assert!(!o.flags().parity, "{}: reset parity", o.label());
        o.load_program(&[0xAF], 0).unwrap(); // XRA A
        step_n(o, 1);
        assert_eq!(o.a(), 0);
        assert_eq!(
            o.flags(),
            Flags {
                carry: false,
                zero: true,
                sign: false,
                parity: true
            },
            "{}: parity of zero is even",
            o.label()
        );
    });
}

/// OBSERVED: `run()` starts from a *fresh* machine: it clears memory (the byte at `0x0102` from
/// the dirty run is gone afterwards), clears the CPU state, but carries the input latches over.
#[test]
fn observed_f11_run_clears_memory_but_keeps_input_latches() {
    for_each_oracle(|o| {
        dirty(o);
        assert_eq!(o.snapshot().memory[0x0102], 0x77);
        let traces = o.run(&[0xFF], 10).unwrap();
        assert_eq!(traces.len(), 1, "{}", o.label());
        let s = o.snapshot();
        assert_eq!(s.memory[0x0102], 0, "{}: run() cleared memory", o.label());
        assert_eq!(s.memory[0], 0xFF, "{}: the program itself", o.label());
        assert_eq!(s.memory[0x40], 0, "{}: old HLT at 0x40 is gone", o.label());
        assert_eq!(s.registers, [0; 8], "{}", o.label());
        assert_eq!(s.output_ports, [0; 24], "{}", o.label());
        assert_eq!(
            s.input_ports[3],
            0x99,
            "{}: input latches survive run()",
            o.label()
        );
        assert!(s.halted);
    });
}
