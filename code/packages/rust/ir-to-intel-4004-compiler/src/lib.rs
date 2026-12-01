pub mod codegen;

use compiler_ir::{IrInstruction, IrOp, IrOperand, IrProgram};
use intel_4004_ir_validator::{IrValidator, ValidationDiagnostic};

/// Highest virtual register that maps to a 4004 register (R12).
const MAX_VIRTUAL_REGISTER: usize = 12;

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

        // v0..v12 are R0..R12; R13-R15 are reserved as back-end scratch.  A
        // higher register would silently alias (or fail to assemble).
        for instruction in &program.instructions {
            for operand in &instruction.operands {
                if let IrOperand::Register(index) = operand {
                    if *index > MAX_VIRTUAL_REGISTER {
                        return Err(vec![ValidationDiagnostic {
                            rule: "register-range".to_string(),
                            message: format!(
                                "virtual register v{index} does not fit the 4004 (v0..v{MAX_VIRTUAL_REGISTER})"
                            ),
                        }]);
                    }
                }
            }
        }

        let mut lines = vec!["    ORG 0x000".to_string()];
        for instruction in &program.instructions {
            lines.extend(emit_instruction(instruction).map_err(|error| vec![error])?);
        }
        Ok(lines.join("\n") + "\n")
    }
}

fn emit_instruction(instruction: &IrInstruction) -> Result<Vec<String>, ValidationDiagnostic> {
    Ok(match instruction.opcode {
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
        // The 4004 subtracts by complement-add: ACC = ACC + ~Rn + (1 - carry).
        // The carry going in is a borrow-in in disguise: carry = 0 gives exactly
        // a - b, carry = 1 gives a - b - 1.  So a plain `a - b` needs CLC first.
        // Coming out, carry = 1 means "no borrow" (a >= b); the comparisons
        // below read it.
        IrOp::Sub => {
            let (dest, left, right) = three_registers(instruction)?;
            vec![
                "    CLC".to_string(),
                format!("    LD R{left}"),
                format!("    SUB R{right}"),
                format!("    XCH R{dest}"),
            ]
        }
        // a < b: SUB leaves carry = 1 iff a >= b, so CMC flips it to "a < b"
        // and TCC copies carry into ACC as a real 0 or 1.  (TCS would give 9 or
        // 10 and never 0, so a `for` loop testing it for zero never ended.)
        IrOp::CmpLt => {
            let (dest, left, right) = three_registers(instruction)?;
            vec![
                "    CLC".to_string(),
                format!("    LD R{left}"),
                format!("    SUB R{right}"),
                "    CMC".to_string(),
                "    TCC".to_string(),
                format!("    XCH R{dest}"),
            ]
        }
        // a > b is b < a: the same sequence with the operands swapped.
        IrOp::CmpGt => {
            let (dest, left, right) = three_registers(instruction)?;
            vec![
                "    CLC".to_string(),
                format!("    LD R{right}"),
                format!("    SUB R{left}"),
                "    CMC".to_string(),
                "    TCC".to_string(),
                format!("    XCH R{dest}"),
            ]
        }
        // Let d = (a - b) mod 16, zero exactly when a == b.  CMA gives 15 - d
        // (15 only when d == 0) and IAC adds one: it carries out only when its
        // input was 15, so carry = 1 iff a == b.  TCC reads that as 0/1.
        // `!=` is the same with the carry complemented.
        IrOp::CmpEq | IrOp::CmpNe => {
            let (dest, left, right) = three_registers(instruction)?;
            let mut lines = vec![
                "    CLC".to_string(),
                format!("    LD R{left}"),
                format!("    SUB R{right}"),
                "    CMA".to_string(),
                "    IAC".to_string(),
            ];
            if instruction.opcode == IrOp::CmpNe {
                lines.push("    CMC".to_string());
            }
            lines.push("    TCC".to_string());
            lines.push(format!("    XCH R{dest}"));
            lines
        }
        // The 4004 has NO `AND` instruction.  Build one from what it does have:
        // rotate-through-carry (RAL), transfer-carry (TCC) and add.
        //
        // Walk the four bits from the most significant down.  Per bit position
        // ask "are BOTH operand bits 1?" and shift the answer into a result:
        //
        //   CLC; LD Ra; RAL    ACC <<= 1, and the old bit 3 lands in carry
        //   TCC                ACC = carry (0 or 1), carry = 0
        //
        // So `CLC; LD R14; RAL; XCH R14; TCC` consumes A's top bit and leaves it
        // in ACC as 0 or 1.  Do the same for B, add the two bits (0, 1 or 2) and
        // RAR once (carry is 0 after the add):
        //
        //       bitA + bitB :  0    1    2
        //       RAR         :  0    0    1      <- 1 only when both bits were 1
        //
        // The result register is doubled and incremented by that bit; after four
        // rounds R1 holds A & B.  Branch-free, so no labels and constant time.
        //
        // Scratch: R14 = private copy of A, R15 = copy of B, R13 = A's current
        // bit, R1 = the result under construction.  The operands are copied
        // first because either may itself live in R1, and `dest` is only written
        // at the very end.  (R13-R15 are never allocated to a virtual register.)
        IrOp::And => {
            let (dest, left, right) = three_registers(instruction)?;
            and_sequence(
                dest,
                vec![format!("    LD R{left}"), "    XCH R14".to_string()],
                vec![format!("    LD R{right}"), "    XCH R15".to_string()],
            )
        }
        IrOp::AndImm => {
            let dest = register_index(&instruction.operands[0]).unwrap_or(2);
            let src = register_index(&instruction.operands[1]).unwrap_or(dest);
            let mask = immediate_value(&instruction.operands[2]).unwrap_or(0);
            // Every 4004 register is one nibble, so only the low four mask bits
            // can ever select anything.  The masks Nib emits for `+%` are 15
            // (u4) and 255 (u8/bcd); both have all four low bits set, so the
            // value is already inside the mask and the lowering is empty.  Any
            // other mask is a genuine bit-mask: run the same AND with the mask
            // loaded into R15.
            let effective = mask & 0xF;
            if effective == 0xF {
                if dest == src {
                    vec![format!("    ; AND_IMM {mask} on a 4-bit register: no-op")]
                } else {
                    vec![format!("    LD R{src}"), format!("    XCH R{dest}")]
                }
            } else {
                and_sequence(
                    dest,
                    vec![format!("    LD R{src}"), "    XCH R14".to_string()],
                    vec![format!("    LDM {effective}"), "    XCH R15".to_string()],
                )
            }
        }
        // BRANCH_Z: load the register and jump if the accumulator is zero.
        // JCN's condition nibble: 0x4 = "ACC == 0"; 0x8 inverts, so 0xC is
        // "ACC != 0".  JCN reaches only its own 256-byte page; the assembler
        // rejects a target outside it rather than jump somewhere else.
        IrOp::BranchZ | IrOp::BranchNz => {
            let (IrOperand::Register(reg), IrOperand::Label(label)) =
                (&instruction.operands[0], &instruction.operands[1])
            else {
                return Err(ValidationDiagnostic {
                    rule: "malformed-instruction".to_string(),
                    message: format!("{:?} expects a register and a label", instruction.opcode),
                });
            };
            let condition = if instruction.opcode == IrOp::BranchZ {
                "0x4"
            } else {
                "0xC"
            };
            vec![
                format!("    LD R{reg}"),
                format!("    JCN {condition}, {label}"),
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
        IrOp::Nop => vec!["    NOP".to_string()],
        IrOp::Comment => match instruction.operands.first() {
            Some(IrOperand::Label(text)) => vec![format!("    ; {text}")],
            _ => vec!["    ;".to_string()],
        },
        // Fail closed.  An earlier version answered "I cannot lower this" with
        // an assembly *comment*; the assembler accepts comments, so the program
        // assembled, ran, and quietly computed the wrong thing.  Every op either
        // lowers to real instructions or is an error.
        other => {
            return Err(ValidationDiagnostic {
                rule: "unsupported-opcode".to_string(),
                message: format!("opcode {other:?} has no Intel 4004 lowering"),
            })
        }
    })
}

/// `dst, a, b` as register numbers, or an error for a malformed instruction.
fn three_registers(
    instruction: &IrInstruction,
) -> Result<(usize, usize, usize), ValidationDiagnostic> {
    match instruction.operands.as_slice() {
        [IrOperand::Register(dest), IrOperand::Register(left), IrOperand::Register(right)] => {
            Ok((*dest, *left, *right))
        }
        _ => Err(ValidationDiagnostic {
            rule: "malformed-instruction".to_string(),
            message: format!("{:?} expects three register operands", instruction.opcode),
        }),
    }
}

/// The shared bit-serial AND: `R14 & R15 -> R{dest}` (see `IrOp::And` above).
/// `load_a` / `load_b` put the two operands into R14 and R15.
fn and_sequence(dest: usize, load_a: Vec<String>, load_b: Vec<String>) -> Vec<String> {
    let mut lines = load_a;
    lines.extend(load_b);
    lines.push("    CLB".to_string()); // ACC = 0, carry = 0
    lines.push("    XCH R1".to_string()); // R1 = 0: the result so far
    for _ in 0..4 {
        lines.extend(
            [
                // result <<= 1
                "CLC", "LD R1", "ADD R1", "XCH R1",
                // ACC = top bit of A (0/1); keep it in R13
                "CLC", "LD R14", "RAL", "XCH R14", "TCC", "XCH R13",
                // ACC = top bit of B (0/1)
                "CLC", "LD R15", "RAL", "XCH R15", "TCC",
                // bitA + bitB is 0..2 with carry 0; RAR turns 2 into 1, else 0
                "ADD R13", "RAR", // result += (bitA AND bitB)
                "CLC", "ADD R1", "XCH R1",
            ]
            .map(|line| format!("    {line}")),
        );
    }
    lines.push("    LD R1".to_string());
    lines.push(format!("    XCH R{dest}"));
    lines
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
    fn and_imm_with_a_full_nibble_mask_is_a_no_op_or_a_copy() {
        for mask in [15, 255] {
            let in_place = compile_lines(vec![IrInstruction::new(
                IrOp::AndImm,
                vec![
                    IrOperand::Register(4),
                    IrOperand::Register(4),
                    IrOperand::Immediate(mask),
                ],
                0,
            )]);
            assert_eq!(in_place.len(), 2, "ORG + comment only: {in_place:?}");
            let copy = compile_lines(vec![IrInstruction::new(
                IrOp::AndImm,
                vec![
                    IrOperand::Register(4),
                    IrOperand::Register(5),
                    IrOperand::Immediate(mask),
                ],
                0,
            )]);
            assert_eq!(&copy[1..], ["LD R5", "XCH R4"]);
        }
    }

    #[test]
    fn and_imm_with_a_narrower_mask_runs_the_bitwise_and() {
        let lines = compile_lines(vec![IrInstruction::new(
            IrOp::AndImm,
            vec![
                IrOperand::Register(4),
                IrOperand::Register(5),
                IrOperand::Immediate(3),
            ],
            0,
        )]);
        assert!(lines.contains(&"LDM 3".to_string()), "{lines:?}");
        assert!(lines.contains(&"RAL".to_string()), "{lines:?}");
    }

    #[test]
    fn branches_load_the_register_then_jcn() {
        for (op, condition) in [(IrOp::BranchZ, "0x4"), (IrOp::BranchNz, "0xC")] {
            let lines = compile_lines(vec![IrInstruction::new(
                op,
                vec![IrOperand::Register(4), IrOperand::Label("L".to_string())],
                0,
            )]);
            assert_eq!(
                &lines[1..],
                ["LD R4".to_string(), format!("JCN {condition}, L")]
            );
        }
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

    /// Every IR opcode either lowers to at least one real instruction or is a
    /// compile error; none may turn into a comment (a comment cannot be right).
    ///
    /// The `match` forces whoever adds an `IrOp` to say how it is exercised.
    #[test]
    fn every_ir_op_lowers_or_errors() {
        use IrOp::*;
        let all = [
            LoadImm, LoadAddr, LoadByte, StoreByte, LoadWord, StoreWord, Add, AddImm, Sub, Mul,
            Div, And, AndImm, Or, OrImm, Xor, XorImm, Not, CmpEq, CmpNe, CmpLt, CmpGt, Label, Jump,
            BranchZ, BranchNz, Call, Ret, Syscall, Halt, Nop, Comment,
        ];
        let r = |n| IrOperand::Register(n);
        let imm = IrOperand::Immediate(1);
        let lbl = || IrOperand::Label("L".to_string());
        for op in all {
            let operands = match op {
                LoadImm | LoadAddr | LoadByte | StoreByte | LoadWord | StoreWord | Not => {
                    vec![r(2), imm.clone()]
                }
                Add | Sub | Mul | Div | And | Or | Xor | CmpEq | CmpNe | CmpLt | CmpGt => {
                    vec![r(2), r(3), r(4)]
                }
                AddImm | AndImm | OrImm | XorImm => vec![r(2), r(3), imm.clone()],
                Label | Jump | Call => vec![lbl()],
                BranchZ | BranchNz => vec![r(2), lbl()],
                Syscall => vec![imm.clone()],
                Ret | Halt | Nop | Comment => vec![],
            };
            let mut program = IrProgram::new("_start");
            program.add_instruction(IrInstruction::new(op, operands, 0));
            if let Ok(text) = IrToIntel4004Compiler::default().compile(&program) {
                let real = text.lines().map(str::trim).any(|line| {
                    !line.is_empty() && !line.starts_with(';') && !line.starts_with("ORG")
                });
                assert!(
                    real || matches!(op, Comment),
                    "{op:?} compiled to no instruction:\n{text}"
                );
            }
        }
    }
}
