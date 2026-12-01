package irtointel4004compiler

import (
	"strings"
	"testing"

	ir "github.com/adhithyan15/coding-adventures/code/packages/go/compiler-ir"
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
