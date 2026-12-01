package irtointel4004compiler

import (
	"fmt"
	"strconv"
	"strings"

	ir "github.com/adhithyan15/coding-adventures/code/packages/go/compiler-ir"
	validator "github.com/adhithyan15/coding-adventures/code/packages/go/intel-4004-ir-validator"
)

type IrToIntel4004Compiler struct {
	Validator validator.IrValidator
}

func NewIrToIntel4004Compiler() *IrToIntel4004Compiler {
	return &IrToIntel4004Compiler{Validator: validator.IrValidator{}}
}

func (c *IrToIntel4004Compiler) Compile(program *ir.IrProgram) (string, error) {
	errors := c.Validator.Validate(program)
	if len(errors) > 0 {
		lines := make([]string, len(errors))
		for index, err := range errors {
			lines[index] = err.String()
		}
		return "", validator.IrValidationError{Rule: errors[0].Rule, Message: strings.Join(lines, "\n")}
	}
	return generate(program)
}

// Fail closed: a backend must never turn semantics into a comment.
//
// An earlier version answered "I cannot lower this IR op" by emitting an
// assembly comment ("; unsupported compare opcode on 4004"). Assemblers accept
// comments, so the program compiled, ran, and silently computed the wrong
// answer. Every IR op now either lowers to real instructions or returns an
// IrValidationError. Comments are emitted only for the IR COMMENT op and for
// lowerings that are provably empty (masking a 4-bit register with 0xF).

// lowerable lists every IR op this backend can lower. Anything else is an
// "unsupported_op" error.
var lowerable = map[ir.IrOp]bool{
	ir.OpLoadImm: true, ir.OpLoadAddr: true, ir.OpLoadByte: true, ir.OpStoreByte: true,
	ir.OpAdd: true, ir.OpAddImm: true, ir.OpSub: true, ir.OpAnd: true, ir.OpAndImm: true,
	ir.OpCmpEq: true, ir.OpCmpNe: true, ir.OpCmpLt: true, ir.OpCmpGt: true,
	ir.OpLabel: true, ir.OpJump: true, ir.OpBranchZ: true, ir.OpBranchNz: true,
	ir.OpCall: true, ir.OpRet: true, ir.OpHalt: true, ir.OpNop: true, ir.OpComment: true,
}

func generate(program *ir.IrProgram) (string, error) {
	lines := []string{"    ORG 0x000"}
	for _, instruction := range program.Instructions {
		emitted, err := emitInstruction(instruction)
		if err != nil {
			return "", err
		}
		lines = append(lines, emitted...)
	}
	return strings.Join(lines, "\n") + "\n", nil
}

// emitInstruction lowers one instruction or reports why it cannot.
func emitInstruction(instruction ir.IrInstruction) (lines []string, err error) {
	if !lowerable[instruction.Opcode] {
		return nil, validator.IrValidationError{
			Rule:    "unsupported_op",
			Message: instruction.Opcode.String() + ": no Intel 4004 lowering for this IR opcode",
		}
	}
	// A short operand list indexes out of range below; that is a malformed
	// instruction, not a reason to crash the compiler.
	defer func() {
		if recover() != nil {
			lines, err = nil, malformed(instruction.Opcode)
		}
	}()
	lines = lowerInstruction(instruction)
	if lines == nil {
		return nil, malformed(instruction.Opcode)
	}
	return lines, nil
}

func malformed(op ir.IrOp) error {
	return validator.IrValidationError{
		Rule:    "malformed_instruction",
		Message: fmt.Sprintf("%s: invalid operands", op),
	}
}

// lowerInstruction returns the assembly for one instruction, or nil when the
// operands do not fit the opcode.
func lowerInstruction(instruction ir.IrInstruction) []string {
	switch instruction.Opcode {
	case ir.OpLabel:
		if label, ok := instruction.Operands[0].(ir.IrLabel); ok {
			return []string{label.Name + ":"}
		}
	case ir.OpLoadImm:
		if len(instruction.Operands) >= 2 {
			if register, ok := instruction.Operands[0].(ir.IrRegister); ok {
				if immediate, ok := instruction.Operands[1].(ir.IrImmediate); ok {
					if immediate.Value <= 15 {
						return []string{"    LDM " + strconv.Itoa(immediate.Value), "    XCH " + preg(register.Index)}
					}
					return []string{"    FIM " + pair(register.Index) + ", " + strconv.Itoa(immediate.Value)}
				}
			}
		}
	case ir.OpLoadAddr:
		if len(instruction.Operands) >= 2 {
			if register, ok := instruction.Operands[0].(ir.IrRegister); ok {
				if label, ok := instruction.Operands[1].(ir.IrLabel); ok {
					return []string{"    FIM " + pair(register.Index) + ", " + label.Name}
				}
			}
		}
	case ir.OpLoadByte:
		if len(instruction.Operands) >= 2 {
			if dest, ok := instruction.Operands[0].(ir.IrRegister); ok {
				if base, ok := instruction.Operands[1].(ir.IrRegister); ok {
					return []string{"    SRC " + pair(base.Index), "    RDM", "    XCH " + preg(dest.Index)}
				}
			}
		}
	case ir.OpStoreByte:
		if len(instruction.Operands) >= 2 {
			if src, ok := instruction.Operands[0].(ir.IrRegister); ok {
				if base, ok := instruction.Operands[1].(ir.IrRegister); ok {
					return []string{"    LD " + preg(src.Index), "    SRC " + pair(base.Index), "    WRM"}
				}
			}
		}
	case ir.OpAdd:
		return emitThreeRegister("ADD", instruction.Operands)
	case ir.OpSub:
		return emitThreeRegister("SUB", instruction.Operands)
	case ir.OpAnd:
		return emitAnd(instruction.Operands)
	case ir.OpAddImm:
		if len(instruction.Operands) == 3 {
			if dest, ok := instruction.Operands[0].(ir.IrRegister); ok {
				if src, ok := instruction.Operands[1].(ir.IrRegister); ok {
					if immediate, ok := instruction.Operands[2].(ir.IrImmediate); ok {
						if immediate.Value == 0 {
							return []string{"    LD " + preg(src.Index), "    XCH " + preg(dest.Index)}
						}
						if immediate.Value <= 15 {
							scratch := "R1"
							if src.Index == 1 {
								scratch = "R14"
							}
							return []string{
								"    LDM " + strconv.Itoa(immediate.Value),
								"    XCH " + scratch,
								"    CLC", // ADD adds the carry flag too; start clean
								"    LD " + preg(src.Index),
								"    ADD " + scratch,
								"    XCH " + preg(dest.Index),
							}
						}
						return []string{
							"    FIM P7, " + strconv.Itoa(immediate.Value),
							"    CLC", // ADD adds the carry flag too; start clean
							"    LD " + preg(src.Index),
							"    ADD R14",
							"    XCH " + preg(dest.Index),
						}
					}
				}
			}
		}
	case ir.OpAndImm:
		// Every virtual register is one nibble, so the effective mask is
		// mask & 0xF. 0xF (this covers the 15 and 255 Nib emits for wrapping
		// adds) means the value is already in range: nothing to compute, only a
		// copy when dst and src differ. Any other mask runs the bit-serial AND
		// with the mask loaded into R15. (It used to emit a comment.)
		if len(instruction.Operands) == 3 {
			dest, destOK := instruction.Operands[0].(ir.IrRegister)
			src, srcOK := instruction.Operands[1].(ir.IrRegister)
			immediate, immOK := instruction.Operands[2].(ir.IrImmediate)
			if destOK && srcOK && immOK {
				effective := immediate.Value & 0xF
				if effective == 0xF {
					if dest.Index == src.Index {
						return []string{"    ; AND_IMM " + strconv.Itoa(immediate.Value) + " on a 4-bit register: no-op"}
					}
					return []string{"    LD " + preg(src.Index), "    XCH " + preg(dest.Index)}
				}
				return andSequence(preg(dest.Index),
					[]string{"LD " + preg(src.Index), "XCH R14"},
					[]string{"LDM " + strconv.Itoa(effective), "XCH R15"})
			}
		}
	case ir.OpCmpEq:
		if len(instruction.Operands) == 3 {
			if left, ok := instruction.Operands[1].(ir.IrRegister); ok {
				if right, ok := instruction.Operands[2].(ir.IrRegister); ok {
					if dest, ok := instruction.Operands[0].(ir.IrRegister); ok {
						// Result is 1 if A == B else 0. d = (A - B) mod 16 is 0
						// exactly when equal; CMA gives 15 - d and IAC sets carry
						// only if ACC was 15, so carry = 1 exactly when d == 0.
						// TCC reads that carry out as 0/1. (The old lowering
						// returned 0 for equal - inverted.)
						return []string{
							"    CLC",
							"    LD " + preg(left.Index),
							"    SUB " + preg(right.Index),
							"    CMA",
							"    IAC",
							"    TCC",
							"    XCH " + preg(dest.Index),
						}
					}
				}
			}
		}
	case ir.OpCmpLt:
		if len(instruction.Operands) == 3 {
			if left, ok := instruction.Operands[1].(ir.IrRegister); ok {
				if right, ok := instruction.Operands[2].(ir.IrRegister); ok {
					if dest, ok := instruction.Operands[0].(ir.IrRegister); ok {
						// Result is 1 if A < B else 0. SUB leaves carry = 1 when
						// there was no borrow (A >= B); CMC flips that and TCC
						// copies carry into ACC as 0/1. (TCS, used before, yields
						// 9 or 10 - never 0 - so `for` loops never exited.)
						return []string{
							"    CLC",
							"    LD " + preg(left.Index),
							"    SUB " + preg(right.Index),
							"    CMC",
							"    TCC",
							"    XCH " + preg(dest.Index),
						}
					}
				}
			}
		}
	case ir.OpCmpNe:
		// CMP_NE is CMP_EQ with the carry negated: CMC before TCC.
		if dest, left, right, ok := threeRegisters(instruction.Operands); ok {
			return []string{
				"    CLC",
				"    LD " + preg(left.Index),
				"    SUB " + preg(right.Index),
				"    CMA",
				"    IAC", // carry = 1 iff equal
				"    CMC", // carry = 1 iff not equal
				"    TCC",
				"    XCH " + preg(dest.Index),
			}
		}
	case ir.OpCmpGt:
		// CMP_GT a, b is CMP_LT b, a: "A > B" is "B < A", so swap the operands.
		if dest, left, right, ok := threeRegisters(instruction.Operands); ok {
			return []string{
				"    CLC",
				"    LD " + preg(right.Index),
				"    SUB " + preg(left.Index),
				"    CMC",
				"    TCC",
				"    XCH " + preg(dest.Index),
			}
		}
	case ir.OpJump:
		if label, ok := instruction.Operands[0].(ir.IrLabel); ok {
			return []string{"    JUN " + label.Name}
		}
	case ir.OpBranchZ:
		return emitBranch("0x4", instruction.Operands)
	case ir.OpBranchNz:
		return emitBranch("0xC", instruction.Operands)
	case ir.OpCall:
		if label, ok := instruction.Operands[0].(ir.IrLabel); ok {
			return []string{"    JMS " + label.Name}
		}
	case ir.OpRet:
		return []string{"    BBL 0"}
	case ir.OpHalt:
		return []string{"    HLT"}
	case ir.OpNop:
		return []string{"    NOP"}
	case ir.OpComment:
		if label, ok := instruction.Operands[0].(ir.IrLabel); ok {
			return []string{"    ; " + label.Name}
		}
		return []string{"    ;"}
	}
	return nil
}

// threeRegisters unpacks `dst, a, b` register operands.
func threeRegisters(operands []ir.IrOperand) (dest, left, right ir.IrRegister, ok bool) {
	if len(operands) != 3 {
		return
	}
	var destOK, leftOK, rightOK bool
	dest, destOK = operands[0].(ir.IrRegister)
	left, leftOK = operands[1].(ir.IrRegister)
	right, rightOK = operands[2].(ir.IrRegister)
	ok = destOK && leftOK && rightOK
	return
}

func emitThreeRegister(mnemonic string, operands []ir.IrOperand) []string {
	if len(operands) != 3 {
		return nil
	}
	dest, destOK := operands[0].(ir.IrRegister)
	left, leftOK := operands[1].(ir.IrRegister)
	right, rightOK := operands[2].(ir.IrRegister)
	if !destOK || !leftOK || !rightOK {
		return nil
	}
	// ADD computes ACC + Rn + carry and SUB computes ACC + ~Rn + (1 - carry), so
	// a plain a + b / a - b needs carry = 0 going in. Without CLC, an overflow in
	// one statement (15 + 1) silently adds an extra 1 to the next one.
	return []string{"    CLC", "    LD " + preg(left.Index), "    " + mnemonic + " " + preg(right.Index), "    XCH " + preg(dest.Index)}
}

// emitAnd lowers AND. The 4004 has NO AND instruction (an earlier version
// emitted one and the assembler rejected it), so build it from rotate,
// transfer-carry and add.
//
// Walk the four bits from most significant to least. With carry cleared, RAL
// shifts the accumulator left and drops the old bit 3 into carry; TCC then
// copies carry into ACC as 0 or 1. Do that for both operands, add the two bits
// (0, 1 or 2) and RAR once: 2 becomes 1, 0 and 1 become 0 - exactly
// bitA AND bitB. Shift it into the result (double, then add). Branch-free, so
// no labels are needed.
//
// Scratch: R14 = copy of A, R15 = copy of B, R13 = A's current bit, R1 = the
// result being built. Operands are copied first because either may itself be
// R1 (v1 is the expression temporary); the destination is written last.
func emitAnd(operands []ir.IrOperand) []string {
	if len(operands) != 3 {
		return nil
	}
	dest, destOK := operands[0].(ir.IrRegister)
	left, leftOK := operands[1].(ir.IrRegister)
	right, rightOK := operands[2].(ir.IrRegister)
	if !destOK || !leftOK || !rightOK {
		return nil
	}
	return andSequence(preg(dest.Index),
		[]string{"LD " + preg(left.Index), "XCH R14"},
		[]string{"LD " + preg(right.Index), "XCH R15"})
}

// andSequence is the shared bit-serial AND: R14 & R15 -> dest. loadA/loadB are
// the instructions that put the operands into R14 and R15.
func andSequence(dest string, loadA, loadB []string) []string {
	body := append(append([]string{}, loadA...), loadB...)
	body = append(body,
		"CLB", "XCH R1", // R1 = 0, the result so far
	)
	for round := 0; round < 4; round++ {
		body = append(body,
			// result <<= 1
			"CLC", "LD R1", "ADD R1", "XCH R1",
			// ACC = top bit of A (0/1), parked in R13
			"CLC", "LD R14", "RAL", "XCH R14", "TCC", "XCH R13",
			// ACC = top bit of B (0/1)
			"CLC", "LD R15", "RAL", "XCH R15", "TCC",
			// bitA + bitB, then RAR: 2 -> 1, otherwise 0
			"ADD R13", "RAR",
			// result += (bitA AND bitB)
			"CLC", "ADD R1", "XCH R1",
		)
	}
	body = append(body, "LD R1", "XCH "+dest)
	lines := make([]string, len(body))
	for index, line := range body {
		lines[index] = "    " + line
	}
	return lines
}

func emitBranch(condition string, operands []ir.IrOperand) []string {
	if len(operands) != 2 {
		return nil
	}
	register, registerOK := operands[0].(ir.IrRegister)
	label, labelOK := operands[1].(ir.IrLabel)
	if !registerOK || !labelOK {
		return nil
	}
	return []string{"    LD " + preg(register.Index), "    JCN " + condition + ", " + label.Name}
}

func preg(index int) string {
	return "R" + strconv.Itoa(index)
}

func pair(index int) string {
	return "P" + strconv.Itoa(index/2)
}
