pub mod codegen;

use compiler_ir::{IrInstruction, IrOp, IrOperand, IrProgram};
use intel_4004_ir_validator::{IrValidator, ValidationDiagnostic};

pub struct IrToIntel4004Compiler {
    validator: IrValidator,
}

impl Default for IrToIntel4004Compiler {
    fn default() -> Self {
        Self {
            validator: IrValidator,
        }
    }
}

impl IrToIntel4004Compiler {
    pub fn compile(&self, program: &IrProgram) -> Result<String, Vec<ValidationDiagnostic>> {
        let errors = self.validator.validate(program);
        if !errors.is_empty() {
            return Err(errors);
        }

        let mut lines = vec!["    ORG 0x000".to_string()];
        for instruction in &program.instructions {
            lines.extend(emit_instruction(instruction));
        }
        Ok(lines.join("\n") + "\n")
    }
}

fn emit_instruction(instruction: &IrInstruction) -> Vec<String> {
    match instruction.opcode {
        IrOp::Label => match &instruction.operands[0] {
            IrOperand::Label(label) => vec![format!("{label}:")],
            _ => vec!["    ; invalid label".to_string()],
        },
        IrOp::LoadImm => {
            let dest = register_index(&instruction.operands[0]).unwrap_or(2);
            let value = immediate_value(&instruction.operands[1]).unwrap_or(0);
            if value <= 15 {
                vec![format!("    LDM {value}"), format!("    XCH R{dest}")]
            } else {
                vec![format!("    FIM P{}, {value}", dest / 2)]
            }
        }
        IrOp::AddImm => {
            let dest = register_index(&instruction.operands[0]).unwrap_or(2);
            let src = register_index(&instruction.operands[1]).unwrap_or(dest);
            let imm = immediate_value(&instruction.operands[2]).unwrap_or(0);
            if imm == 0 {
                vec![format!("    LD R{src}"), format!("    XCH R{dest}")]
            } else {
                let scratch = if src == 1 { 14 } else { 1 };
                vec![
                    format!("    LDM {imm}"),
                    format!("    XCH R{scratch}"),
                    // ADD adds the carry flag too; start from a clean carry.
                    "    CLC".to_string(),
                    format!("    LD R{src}"),
                    format!("    ADD R{scratch}"),
                    format!("    XCH R{dest}"),
                ]
            }
        }
        // The 4004 computes ACC + Rn + carry, so a plain a + b needs carry = 0
        // going in.  Without CLC an overflow in one statement (15 + 1) silently
        // adds an extra 1 to the next, unrelated addition.
        IrOp::Add => {
            let dest = register_index(&instruction.operands[0]).unwrap_or(2);
            let left = register_index(&instruction.operands[1]).unwrap_or(dest);
            let right = register_index(&instruction.operands[2]).unwrap_or(dest);
            vec![
                "    CLC".to_string(),
                format!("    LD R{left}"),
                format!("    ADD R{right}"),
                format!("    XCH R{dest}"),
            ]
        }
        IrOp::Jump => match &instruction.operands[0] {
            IrOperand::Label(label) => vec![format!("    JUN {label}")],
            _ => vec!["    ; invalid jump".to_string()],
        },
        IrOp::Call => match &instruction.operands[0] {
            IrOperand::Label(label) => vec![format!("    JMS {label}")],
            _ => vec!["    ; invalid call".to_string()],
        },
        IrOp::Ret => vec!["    BBL 0".to_string()],
        IrOp::Halt => vec!["    HLT".to_string()],
        _ => vec![format!("    ; unsupported opcode {:?}", instruction.opcode)],
    }
}

fn register_index(operand: &IrOperand) -> Option<usize> {
    match operand {
        IrOperand::Register(index) => Some(*index),
        _ => None,
    }
}

fn immediate_value(operand: &IrOperand) -> Option<i64> {
    match operand {
        IrOperand::Immediate(value) => Some(*value),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compile_load_imm_program() {
        let mut program = IrProgram::new("_start");
        program.add_instruction(IrInstruction::new(
            IrOp::LoadImm,
            vec![IrOperand::Register(2), IrOperand::Immediate(5)],
            0,
        ));
        let asm = IrToIntel4004Compiler::default().compile(&program).unwrap();
        assert!(asm.contains("LDM 5"));
    }

    fn compile_lines(instructions: Vec<IrInstruction>) -> Vec<String> {
        let mut program = IrProgram::new("_start");
        for instruction in instructions {
            program.add_instruction(instruction);
        }
        IrToIntel4004Compiler::default()
            .compile(&program)
            .unwrap()
            .lines()
            .map(|line| line.trim().to_string())
            .filter(|line| !line.is_empty())
            .collect()
    }

    #[test]
    fn add_clears_carry_first() {
        let lines = compile_lines(vec![IrInstruction::new(
            IrOp::Add,
            vec![
                IrOperand::Register(4),
                IrOperand::Register(2),
                IrOperand::Register(3),
            ],
            0,
        )]);
        assert_eq!(&lines[1..5], ["CLC", "LD R2", "ADD R3", "XCH R4"]);
    }

    #[test]
    fn add_imm_clears_carry_before_adding() {
        let lines = compile_lines(vec![IrInstruction::new(
            IrOp::AddImm,
            vec![
                IrOperand::Register(4),
                IrOperand::Register(2),
                IrOperand::Immediate(3),
            ],
            0,
        )]);
        let clc = lines.iter().position(|l| l == "CLC").expect("CLC emitted");
        let add = lines.iter().position(|l| l.starts_with("ADD")).unwrap();
        assert!(clc < add);
    }
}
