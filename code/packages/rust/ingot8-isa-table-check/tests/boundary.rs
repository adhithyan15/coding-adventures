//! The `0x3FFF` address rule and the halt rule, observed on both oracles (ING07 F13, 4.1).
//!
//! The rule the contract (`ISA-ingot8-step-model.md` section 6) records:
//!
//! * the program counter is 14 bits and **wraps**: a one-byte instruction at `0x3FFF` leaves
//!   `PC = 0x0000`;
//! * the oracles **refuse** an instruction whose bytes would run past `0x3FFF`
//!   (`TruncatedInstruction { address, expected, available }`) *before changing any state*;
//! * an undefined first byte is `UnknownOpcode`, and that is checked first: an undefined byte at
//!   `0x3FFF` is `UnknownOpcode`, not `TruncatedInstruction`;
//! * the netlist and the model do not refuse; they wrap. That difference is recorded as an
//!   `OBSERVED:` finding by the lock-step runner, not hidden by this test.

mod common;

use coding_adventures_intel8008_simulator::Intel8008Error;
use common::*;
use ingot8_isa_table_check::committed;

/// Classes whose program counter after the step is `pos + length` (they never transfer control).
const FALL_THROUGH: [&str; 10] = [
    "MOV", "MVI", "INR", "DCR", "ALU", "ALUI", "ROT", "IN", "OUT", "HLT",
];

fn boundary(cpu: &mut Cpu) {
    let table = committed();
    let mut refused = 0;
    let mut executed = 0;
    for byte in 0..=255u8 {
        let row = table.row(byte);
        for pos in [0x3FFFu16, 0x3FFE] {
            cpu.reset();
            // JMP pos; then the byte under test at pos, and 0x55 after it where room allows.
            cpu.load(&[0x7C, (pos & 0xFF) as u8, (pos >> 8) as u8], 0);
            cpu.load(&[byte], pos as usize);
            if pos == 0x3FFE {
                cpu.load(&[0x55], 0x3FFF);
            }
            cpu.step().expect("JMP");
            let before = cpu.snapshot();
            assert_eq!(before.stack[0], pos);
            let result = cpu.step();
            let after = cpu.snapshot();
            let available = 0x4000 - pos as usize;
            if !row.defined {
                assert_eq!(
                    result,
                    Err(Intel8008Error::UnknownOpcode {
                        address: pos,
                        opcode: byte
                    }),
                    "{} {byte:#04x} at {pos:#x}",
                    cpu.name()
                );
                assert_eq!(before, after);
                refused += 1;
            } else if row.length > available {
                assert_eq!(
                    result,
                    Err(Intel8008Error::TruncatedInstruction {
                        address: pos,
                        expected: row.length,
                        available
                    }),
                    "{} {byte:#04x} at {pos:#x}",
                    cpu.name()
                );
                assert_eq!(before, after, "a refused instruction must not change state");
                refused += 1;
            } else {
                let trace = result
                    .unwrap_or_else(|e| panic!("{} {byte:#04x} at {pos:#x}: {e:?}", cpu.name()));
                assert_eq!(trace.raw.len(), row.length);
                if FALL_THROUGH.contains(&row.class.as_str()) {
                    assert_eq!(
                        after.stack[0],
                        (pos + row.length as u16) & 0x3FFF,
                        "{} {byte:#04x} at {pos:#x}: the program counter must wrap",
                        cpu.name()
                    );
                }
                executed += 1;
            }
        }
    }
    // 63 undefined bytes x 2 positions, plus the defined multi-byte instructions that do not fit:
    // at 0x3FFF every 2- and 3-byte instruction (8 MVI + 8 ALUI + 18 jumps/calls... see table),
    // at 0x3FFE every 3-byte one.
    let two = table.defined().filter(|r| r.length == 2).count();
    let three = table.defined().filter(|r| r.length == 3).count();
    assert_eq!((two, three), (16, 18));
    assert_eq!(refused, 63 * 2 + (two + three) + three);
    assert_eq!(executed, 193 * 2 - (two + three) - three);
}

#[test]
fn simulator_boundary_rule() {
    boundary(&mut Cpu::sim());
}

#[test]
fn gatelevel_boundary_rule() {
    boundary(&mut Cpu::gate());
}

/// `HLT` (both bytes) halts; a further step is `Halted` and changes nothing; reset clears it.
fn halt(cpu: &mut Cpu) {
    for byte in [0x76u8, 0xFF] {
        cpu.reset();
        cpu.load(&[byte, 0x00], 0);
        let t = cpu.step().expect("HLT");
        assert_eq!(t.mnemonic, "HLT");
        let halted = cpu.snapshot();
        assert!(halted.halted);
        assert_eq!(
            halted.stack[0], 1,
            "the program counter has moved past the HLT byte"
        );
        assert_eq!(cpu.step(), Err(Intel8008Error::Halted));
        assert_eq!(cpu.snapshot(), halted);
        cpu.reset();
        assert!(!cpu.snapshot().halted);
    }
}

#[test]
fn simulator_halt_rule() {
    halt(&mut Cpu::sim());
}

#[test]
fn gatelevel_halt_rule() {
    halt(&mut Cpu::gate());
}

/// The reset state of F11, observed on both oracles after a program has dirtied them: registers,
/// the stack, depth, flags (`parity` is false, although zero has even parity) and the output
/// latches are cleared; memory and the input latches are kept.
fn reset_state(cpu: &mut Cpu) {
    cpu.reset();
    cpu.load(&[0x3E, 0x81, 0xB7, 0x7E, 0x10, 0x00, 0x22], 0); // MVI A,0x81; ORA A; CAL 0x0010; OUT 17
    cpu.load(&[0x22], 0x10);
    cpu.set_input_port(3, 0x77);
    for _ in 0..4 {
        cpu.step().unwrap();
    }
    let dirty = cpu.snapshot();
    assert_eq!(dirty.output_ports[17], 0x81);
    assert!(dirty.stack_depth == 1 && dirty.flags.sign);
    cpu.reset();
    let s = cpu.snapshot();
    assert_eq!(s.registers, [0; 8]);
    assert_eq!(s.stack, [0; 8]);
    assert_eq!(s.stack_depth, 0);
    assert!(!s.flags.carry && !s.flags.zero && !s.flags.sign && !s.flags.parity);
    assert!(!s.halted);
    assert_eq!(s.output_ports, [0; 24]);
    assert_eq!(s.input_ports[3], 0x77, "reset keeps the input latches");
    assert_eq!(s.memory[0], 0x3E, "reset keeps memory");
}

#[test]
fn simulator_reset_state() {
    reset_state(&mut Cpu::sim());
}

#[test]
fn gatelevel_reset_state() {
    reset_state(&mut Cpu::gate());
}
