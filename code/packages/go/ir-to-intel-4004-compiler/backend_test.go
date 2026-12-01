package irtointel4004compiler

import (
	"errors"
	"os"
	"regexp"
	"strings"
	"testing"

	ir "github.com/adhithyan15/coding-adventures/code/packages/go/compiler-ir"
	validator "github.com/adhithyan15/coding-adventures/code/packages/go/intel-4004-ir-validator"
)

func TestCompileProducesAssembly(t *testing.T) {
	program := ir.NewIrProgram("_start")
	program.Instructions = []ir.IrInstruction{
		{Opcode: ir.OpLabel, Operands: []ir.IrOperand{ir.IrLabel{Name: "_start"}}, ID: -1},
		{Opcode: ir.OpLoadImm, Operands: []ir.IrOperand{ir.IrRegister{Index: 2}, ir.IrImmediate{Value: 5}}, ID: 1},
		{Opcode: ir.OpHalt, Operands: nil, ID: 2},
	}
	assembly, err := NewIrToIntel4004Compiler().Compile(program)
	if err != nil {
		t.Fatalf("compile failed: %v", err)
	}
	if !strings.Contains(assembly, "HLT") {
		t.Fatalf("expected HLT in assembly, got %s", assembly)
	}
}

func lowered(t *testing.T, opcode ir.IrOp) []string {
	t.Helper()
	program := ir.NewIrProgram("_start")
	program.Instructions = []ir.IrInstruction{
		{Opcode: opcode, Operands: []ir.IrOperand{ir.IrRegister{Index: 4}, ir.IrRegister{Index: 2}, ir.IrRegister{Index: 3}}, ID: 1},
	}
	assembly, err := NewIrToIntel4004Compiler().Compile(program)
	if err != nil {
		t.Fatalf("compile failed: %v", err)
	}
	var lines []string
	for _, line := range strings.Split(assembly, "\n") {
		if trimmed := strings.TrimSpace(line); trimmed != "" {
			lines = append(lines, trimmed)
		}
	}
	return lines
}

func TestAddAndSubClearCarryFirst(t *testing.T) {
	for _, op := range []ir.IrOp{ir.OpAdd, ir.OpSub} {
		if lines := lowered(t, op); lines[1] != "CLC" || lines[2] != "LD R2" {
			t.Errorf("opcode %v lowered to %v, want CLC then LD R2", op, lines)
		}
	}
}

func TestCmpLtYieldsZeroOrOneNotTcs(t *testing.T) {
	joined := strings.Join(lowered(t, ir.OpCmpLt), " ")
	if strings.Contains(joined, "TCS") || !strings.Contains(joined, "CMC TCC") {
		t.Errorf("CMP_LT lowered to %q, want CMC;TCC and no TCS", joined)
	}
}

func TestCmpEqYieldsOneWhenEqual(t *testing.T) {
	joined := strings.Join(lowered(t, ir.OpCmpEq), " ")
	if !strings.Contains(joined, "CMA IAC TCC XCH R4") {
		t.Errorf("CMP_EQ lowered to %q", joined)
	}
}

func TestAndNeverEmitsAndMnemonic(t *testing.T) {
	lines := lowered(t, ir.OpAnd)
	for _, line := range lines {
		if strings.HasPrefix(line, "AND") {
			t.Fatalf("emitted non-existent AND instruction: %q", line)
		}
	}
	if lines[len(lines)-1] != "XCH R4" {
		t.Errorf("AND must write its destination last, got %q", lines[len(lines)-1])
	}
}

func TestCmpNeIsEqWithNegatedCarry(t *testing.T) {
	joined := strings.Join(lowered(t, ir.OpCmpNe)[1:], " ")
	if joined != "CLC LD R2 SUB R3 CMA IAC CMC TCC XCH R4" {
		t.Errorf("CMP_NE lowered to %q", joined)
	}
}

func TestCmpGtIsLtWithSwappedOperands(t *testing.T) {
	joined := strings.Join(lowered(t, ir.OpCmpGt)[1:], " ")
	if joined != "CLC LD R3 SUB R2 CMC TCC XCH R4" {
		t.Errorf("CMP_GT lowered to %q", joined)
	}
}

// Fail closed: every IR op either lowers to at least one real instruction or
// returns an IrValidationError -- never a comment standing in for semantics.

func reg(n int) ir.IrOperand      { return ir.IrRegister{Index: n} }
func immv(n int) ir.IrOperand     { return ir.IrImmediate{Value: n} }
func label(n string) ir.IrOperand { return ir.IrLabel{Name: n} }

var lowerableOperands = map[ir.IrOp][]ir.IrOperand{
	ir.OpLoadImm:   {reg(2), immv(5)},
	ir.OpLoadAddr:  {reg(2), label("tbl")},
	ir.OpLoadByte:  {reg(2), reg(3), reg(4)},
	ir.OpStoreByte: {reg(2), reg(3), reg(4)},
	ir.OpAdd:       {reg(4), reg(2), reg(3)},
	ir.OpAddImm:    {reg(2), reg(2), immv(1)},
	ir.OpSub:       {reg(4), reg(2), reg(3)},
	ir.OpAnd:       {reg(4), reg(2), reg(3)},
	ir.OpAndImm:    {reg(2), reg(2), immv(6)},
	ir.OpCmpEq:     {reg(4), reg(2), reg(3)},
	ir.OpCmpNe:     {reg(4), reg(2), reg(3)},
	ir.OpCmpLt:     {reg(4), reg(2), reg(3)},
	ir.OpCmpGt:     {reg(4), reg(2), reg(3)},
	ir.OpJump:      {label("l")},
	ir.OpBranchZ:   {reg(2), label("l")},
	ir.OpBranchNz:  {reg(2), label("l")},
	ir.OpCall:      {label("f")},
	ir.OpRet:       nil,
	ir.OpHalt:      nil,
}

func isInstruction(line string) bool {
	trimmed := strings.TrimSpace(line)
	return trimmed != "" && !strings.HasPrefix(trimmed, ";") && !strings.HasPrefix(trimmed, "ORG") && !strings.HasSuffix(trimmed, ":")
}

func TestEveryIrOpLowersToInstructionsOrFails(t *testing.T) {
	structural := map[ir.IrOp]bool{ir.OpLabel: true, ir.OpNop: true, ir.OpComment: true}
	for op := ir.OpLoadImm; op <= ir.OpComment; op++ {
		operands, isLowered := lowerableOperands[op]
		if structural[op] {
			continue
		}
		if !isLowered {
			_, err := generate(&ir.IrProgram{Instructions: []ir.IrInstruction{{Opcode: op, Operands: []ir.IrOperand{reg(2), reg(3), reg(4)}}}})
			var verr validator.IrValidationError
			if !errors.As(err, &verr) || verr.Rule != "unsupported_op" {
				t.Errorf("%v has no lowering but returned err=%v", op, err)
			}
			continue
		}
		out, err := generate(&ir.IrProgram{Instructions: []ir.IrInstruction{{Opcode: op, Operands: operands}}})
		if err != nil {
			t.Errorf("%v failed: %v", op, err)
			continue
		}
		found := false
		for _, line := range strings.Split(out, "\n") {
			if isInstruction(line) {
				found = true
			}
		}
		if !found {
			t.Errorf("%v emitted only comments:\n%s", op, out)
		}
		if len(operands) > 0 {
			if _, err := generate(&ir.IrProgram{Instructions: []ir.IrInstruction{{Opcode: op}}}); err == nil {
				t.Errorf("%v with no operands should fail", op)
			}
		}
	}
}

func TestSyscallIsAnError(t *testing.T) {
	program := ir.NewIrProgram("_start")
	program.Instructions = []ir.IrInstruction{{Opcode: ir.OpSyscall, Operands: []ir.IrOperand{immv(1)}}}
	if _, err := NewIrToIntel4004Compiler().Compile(program); err == nil {
		t.Fatal("SYSCALL must fail to compile on the 4004")
	}
}

func TestAndImmArbitraryMaskUsesBitSerialAnd(t *testing.T) {
	out, err := generate(&ir.IrProgram{Instructions: []ir.IrInstruction{{Opcode: ir.OpAndImm, Operands: []ir.IrOperand{reg(2), reg(2), immv(0x1b)}}}})
	if err != nil || !strings.Contains(out, "LDM 11") || !strings.Contains(out, "RAL") {
		t.Fatalf("got %q, %v", out, err)
	}
	out, _ = generate(&ir.IrProgram{Instructions: []ir.IrInstruction{{Opcode: ir.OpAndImm, Operands: []ir.IrOperand{reg(3), reg(2), immv(15)}}}})
	if !strings.Contains(out, "LD R2\n    XCH R3") {
		t.Errorf("AND_IMM 15 with dst != src must copy, got %q", out)
	}
}

func TestNoCommentOnlyFallbackInSource(t *testing.T) {
	source, err := os.ReadFile("backend.go")
	if err != nil {
		t.Fatal(err)
	}
	for _, hit := range regexp.MustCompile(`return \[\]string\{"    ;[^}]*\}`).FindAllString(string(source), -1) {
		if !strings.Contains(hit, "no-op") && !strings.Contains(hit, "label.Name") && hit != `return []string{"    ;"}` {
			t.Errorf("comment-only fallback path: %s", hit)
		}
	}
}
