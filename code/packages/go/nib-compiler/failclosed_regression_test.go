package nibcompiler

// End-to-end regressions: expression temporaries and fail-closed code generation.
//
// Two classes of silent miscompilation remained after the carry / compare / AND
// fixes (see codegen_regression_test.go):
//
//  1. Scratch-register reuse. Every literal and operator result lands in v1, so
//     `2 +% 3` loaded both literals into v1 and computed 3 + 3 = 6. The same
//     clobbering hit `(a +% 1) +% 2` and `~(a +% 1)`. Parenthesised
//     sub-expressions were also dropped entirely (the `(` token was compiled as
//     a leaf).
//  2. Fail-open back end. `!=`, `>` and AND_IMM with an unhandled mask became
//     assembly comments; `<=` / `>=` were lowered to the strict comparison.
//
// Every expected value is derived by hand from the source semantics, never read
// back from the simulator. v0 is zero, v1 is scratch, and each `let` takes the
// next register (first variable R2).

import (
	"fmt"
	"strings"
	"testing"

	ir "github.com/adhithyan15/coding-adventures/code/packages/go/compiler-ir"
	intel4004assembler "github.com/adhithyan15/coding-adventures/code/packages/go/intel-4004-assembler"
	intel4004simulator "github.com/adhithyan15/coding-adventures/code/packages/go/intel4004-simulator"
	irtointel4004compiler "github.com/adhithyan15/coding-adventures/code/packages/go/ir-to-intel-4004-compiler"
)

func TestTwoScratchResidentOperands(t *testing.T) {
	cases := []struct {
		expr string
		want int
	}{
		{"2 +% 3", 5},
		{"7 +% 8", 15},
		{"9 +% 9", 2},
		{"1 +% 2 +% 3", 6},
		{"(1 +% 2) +% (3 +% 4)", 10},
		{"5 - 2", 3},
		{"9 - 4 - 2", 3},
		{"(6 +% 5) - (1 +% 1)", 9},
	}
	for _, tc := range cases {
		regs := runNib(t, fmt.Sprintf("fn main() { let r: u4 = %s; }", tc.expr))
		if regs[2] != tc.want {
			t.Errorf("%s = %d, want %d", tc.expr, regs[2], tc.want)
		}
	}
}

func TestNestedExpressionsMixVariablesAndLiterals(t *testing.T) {
	regs := runNib(t, `
fn main() {
    let a: u4 = 4;
    let r: u4 = (a +% 1) +% 2;
    let s: u4 = (a +% 1) +% (a +% 2);
}`)
	if regs[3] != 7 || regs[4] != 11 {
		t.Errorf("got r=%d s=%d, want 7 and 11", regs[3], regs[4])
	}
}

func TestComplementOfScratchResultDoesNotClobberOperand(t *testing.T) {
	regs := runNib(t, "fn main() { let a: u4 = 4; let r: u4 = ~(a +% 1); }")
	if regs[3] != 10 {
		t.Errorf("~(a +%% 1) = %d, want 10", regs[3])
	}
}

func TestLiteralComparisonsAndLogic(t *testing.T) {
	regs := runNib(t, `
fn main() {
    let a: bool = 1 < 2;
    let b: bool = 2 < 1;
    let c: bool = (1 < 2) && (3 > 2);
    let d: bool = (2 < 1) || (3 > 2);
}`)
	want := []int{1, 0, 1, 1}
	for i, w := range want {
		if regs[2+i] != w {
			t.Errorf("register R%d = %d, want %d", 2+i, regs[2+i], w)
		}
	}
}

func TestComparisonsOverAllU4Pairs(t *testing.T) {
	oracle := map[string]func(x, y int) bool{
		"!=": func(x, y int) bool { return x != y },
		">":  func(x, y int) bool { return x > y },
		"<=": func(x, y int) bool { return x <= y },
		">=": func(x, y int) bool { return x >= y },
	}
	for op, expected := range oracle {
		for x := 0; x < 16; x++ {
			for y := 0; y < 16; y++ {
				regs := runNib(t, fmt.Sprintf(`
fn main() {
    let x: u4 = %d;
    let y: u4 = %d;
    let r: u4 = 0;
    if x %s y {
        r = 1;
    } else {
        r = 2;
    }
}`, x, y, op))
				want := 2
				if expected(x, y) {
					want = 1
				}
				if regs[4] != want {
					t.Fatalf("%d %s %d: r = %d, want %d", x, op, y, regs[4], want)
				}
			}
		}
	}
}

func TestAndImmArbitraryMaskMatchesGo(t *testing.T) {
	for _, mask := range []int{0, 1, 6, 9, 15, 0x1B, 255} {
		for value := 0; value < 16; value++ {
			program := ir.NewIrProgram("_start")
			program.Instructions = []ir.IrInstruction{
				{Opcode: ir.OpLoadImm, Operands: []ir.IrOperand{ir.IrRegister{Index: 2}, ir.IrImmediate{Value: value}}, ID: 1},
				{Opcode: ir.OpAndImm, Operands: []ir.IrOperand{ir.IrRegister{Index: 3}, ir.IrRegister{Index: 2}, ir.IrImmediate{Value: mask}}, ID: 2},
				{Opcode: ir.OpHalt, ID: 3},
			}
			assembly, err := irtointel4004compiler.NewIrToIntel4004Compiler().Compile(program)
			if err != nil {
				t.Fatal(err)
			}
			binary, err := intel4004assembler.Assemble(assembly)
			if err != nil {
				t.Fatal(err)
			}
			sim := intel4004simulator.NewIntel4004Simulator(4096)
			sim.Run(binary, 5000)
			if got, want := int(sim.Registers[3]), value&mask&0xF; got != want {
				t.Fatalf("%d & %d = %d, want %d", value, mask, got, want)
			}
		}
	}
}

func TestSaturatingAddIsACompileError(t *testing.T) {
	_, err := CompileSource("fn main() { let a: u4 = 15; let r: u4 = a +? 1; }")
	if err == nil || !strings.Contains(err.Error(), "saturating") {
		t.Fatalf("expected a saturating-add compile error, got %v", err)
	}
}
