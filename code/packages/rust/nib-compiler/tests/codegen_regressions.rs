//! End-to-end regression test for the stale-carry bug in the Rust 4004 back end.
//!
//! The 4004 computes `ACC + Rn + carry` for `ADD`, so the carry left behind by
//! an earlier overflow leaked into the next, unrelated addition (15 + 1
//! overflows; a later 2 + 3 then came out as 6).  The back end must clear
//! carry (`CLC`) before every `ADD`.
//!
//! Two simulators agreeing with each other proves nothing about a compiler, so
//! the expected values are worked out by hand from the *IR* semantics
//! (`ADD` means plain a + b), not read back from a simulator.
//!
//! These tests start from IR so the stale-carry case is isolated from the
//! front end.  The same bug is also covered from Nib source in
//! `wrapping_add.rs` and `expressions.rs`.

use compiler_ir::{IrInstruction, IrOp, IrOperand, IrProgram};
use intel4004_simulator::Intel4004Simulator;
use intel_4004_assembler::assemble;
use ir_to_intel_4004_compiler::IrToIntel4004Compiler;

fn instruction(opcode: IrOp, operands: Vec<IrOperand>, id: i64) -> IrInstruction {
    IrInstruction::new(opcode, operands, id)
}

fn load(reg: usize, value: i64, id: i64) -> IrInstruction {
    instruction(
        IrOp::LoadImm,
        vec![IrOperand::Register(reg), IrOperand::Immediate(value)],
        id,
    )
}

fn add(dest: usize, left: usize, right: usize, id: i64) -> IrInstruction {
    instruction(
        IrOp::Add,
        vec![
            IrOperand::Register(dest),
            IrOperand::Register(left),
            IrOperand::Register(right),
        ],
        id,
    )
}

fn run(instructions: Vec<IrInstruction>) -> Vec<u8> {
    let mut program = IrProgram::new("_start");
    program.add_instruction(instruction(
        IrOp::Label,
        vec![IrOperand::Label("_start".into())],
        -1,
    ));
    for item in instructions {
        program.add_instruction(item);
    }
    program.add_instruction(instruction(IrOp::Halt, vec![], 99));
    let assembly = IrToIntel4004Compiler::default().compile(&program).unwrap();
    let binary = assemble(&assembly).unwrap();
    let mut sim = Intel4004Simulator::new(4096);
    sim.run(&binary, 1000).unwrap();
    assert!(sim.halted, "did not halt\n{assembly}");
    sim.registers.clone()
}

#[test]
fn add_ignores_carry_left_by_an_earlier_overflow() {
    let regs = run(vec![
        load(2, 15, 0),
        load(3, 1, 1),
        add(4, 2, 3, 2), // 15 + 1 overflows: result 0, carry out set
        load(5, 2, 3),
        load(6, 3, 4),
        add(7, 5, 6, 5), // 2 + 3 must be 5, not 6
    ]);
    assert_eq!(regs[4], 0, "15 + 1 overflows to 0");
    assert_eq!(regs[7], 5, "2 + 3 after an overflow must be 5, not 6");
}

#[test]
fn add_imm_ignores_carry_left_by_an_earlier_overflow() {
    let regs = run(vec![
        load(2, 15, 0),
        load(3, 1, 1),
        add(4, 2, 3, 2), // sets carry
        load(5, 2, 3),
        instruction(
            IrOp::AddImm,
            vec![
                IrOperand::Register(6),
                IrOperand::Register(5),
                IrOperand::Immediate(3),
            ],
            4,
        ), // 2 + 3
    ]);
    assert_eq!(regs[6], 5);
}

#[test]
fn and_imm_with_any_mask_is_a_real_bitwise_and() {
    // All 256 (value, mask) pairs.  The expected value is `value & mask`.
    for value in 0..16i64 {
        for mask in 0..16i64 {
            let regs = run(vec![
                load(2, value, 0),
                instruction(
                    IrOp::AndImm,
                    vec![
                        IrOperand::Register(3),
                        IrOperand::Register(2),
                        IrOperand::Immediate(mask),
                    ],
                    1,
                ),
            ]);
            assert_eq!(regs[3] as i64, value & mask, "{value} & {mask}");
            assert_eq!(regs[2] as i64, value, "source must survive");
        }
    }
}
