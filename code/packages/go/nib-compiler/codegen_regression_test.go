package nibcompiler

// End-to-end regression tests for four Nib -> Intel 4004 code generation bugs.
//
// Two simulators agreeing with each other proves nothing about the compiler, so
// every expected value below is derived by hand from the *source* semantics of
// the Nib program (3 == 3 is true, so the then-arm runs), never read back from
// the simulator.
//
// The four bugs, all in ir-to-intel-4004-compiler:
//
//  1. ADD ran without clearing carry. The 4004 computes ACC + Rn + carry, so a
//     carry left by an earlier overflow leaked into the next addition. SUB
//     computes ACC + ~Rn + (1 - carry), so it needs carry clear as well.
//  2. `for` loops never ended: `i < n` used TCS, which yields 9 or 10, never 0.
//  3. `==` was inverted: 0 when the operands were equal.
//  4. `&` emitted an `AND` mnemonic the 4004 does not have.
//
// Results are read from registers: v0 is the constant zero, v1 is scratch and
// each `let` takes the next register, so the first variable is R2.
//
// Operands are named variables on purpose: two *literals* in one expression
// (`2 +% 3`) hit a separate front-end issue (both land in the same scratch
// register) that is out of scope here.

import (
	"fmt"
	"testing"

	intel4004packager "github.com/adhithyan15/coding-adventures/code/packages/go/intel-4004-packager"
	intel4004simulator "github.com/adhithyan15/coding-adventures/code/packages/go/intel4004-simulator"
)

func runNib(t *testing.T, source string) [16]int {
	t.Helper()
	result, err := CompileSource(source)
	if err != nil {
		t.Fatalf("compile failed: %v\n%s", err, source)
	}
	decoded, err := intel4004packager.DecodeHex(result.HexText)
	if err != nil {
		t.Fatalf("decode failed: %v", err)
	}
	sim := intel4004simulator.NewIntel4004Simulator(4096)
	sim.Run(decoded.Binary, 5000)
	if !sim.Halted {
		t.Fatalf("program did not halt (infinite loop?)\n%s", result.Assembly)
	}
	var regs [16]int
	for i := range regs {
		regs[i] = int(sim.Registers[i])
	}
	return regs
}

func TestWrappingAddIgnoresStaleCarry(t *testing.T) {
	regs := runNib(t, `
fn main() {
    let x: u4 = 15;
    let y: u4 = 1;
    let a: u4 = x +% y;
    let p: u4 = 2;
    let q: u4 = 3;
    let b: u4 = p +% q;
}`)
	if regs[4] != 0 {
		t.Errorf("15 +%% 1 = %d, want 0", regs[4])
	}
	if regs[7] != 5 {
		t.Errorf("2 +%% 3 after an overflow = %d, want 5 (not 6)", regs[7])
	}
}

func TestSubtractionIgnoresStaleCarry(t *testing.T) {
	regs := runNib(t, `
fn main() {
    let p: u4 = 5;
    let q: u4 = 3;
    let a: u4 = p - q;
    let x: u4 = 15;
    let y: u4 = 1;
    let b: u4 = x +% y;
    let r: u4 = p - q;
}`)
	if regs[4] != 2 || regs[8] != 2 {
		t.Errorf("5 - 3 = %d then %d after an overflow, want 2 and 2", regs[4], regs[8])
	}
}

func TestForLoopRunsExactlyNTimesAndHalts(t *testing.T) {
	regs := runNib(t, `
fn main() {
    let n: u4 = 0;
    for i: u4 in 0..5 {
        n = n +% 1;
    }
}`)
	if regs[2] != 5 {
		t.Errorf("loop ran %d times, want 5", regs[2])
	}
}

func TestForLoopEmptyRangeSkipsBody(t *testing.T) {
	regs := runNib(t, `
fn main() {
    let n: u4 = 0;
    for i: u4 in 3..3 {
        n = n +% 1;
    }
}`)
	if regs[2] != 0 {
		t.Errorf("empty range ran the body %d times, want 0", regs[2])
	}
}

func TestEqualityTakesThenArmOnlyWhenEqual(t *testing.T) {
	cases := []struct{ x, y, want int }{
		{3, 3, 1}, {3, 4, 2}, {0, 0, 1}, {0, 15, 2}, {15, 15, 1}, {7, 0, 2},
	}
	for _, c := range cases {
		regs := runNib(t, fmt.Sprintf(`
fn main() {
    let x: u4 = %d;
    let y: u4 = %d;
    let r: u4 = 0;
    if x == y {
        r = 1;
    } else {
        r = 2;
    }
}`, c.x, c.y))
		if regs[4] != c.want {
			t.Errorf("%d == %d took arm %d, want %d", c.x, c.y, regs[4], c.want)
		}
	}
}

func TestBitwiseAndMatchesHostForEveryNibblePair(t *testing.T) {
	for x := 0; x < 16; x++ {
		for y := 0; y < 16; y++ {
			regs := runNib(t, fmt.Sprintf(`
fn main() {
    let x: u4 = %d;
    let y: u4 = %d;
    let r: u4 = x & y;
}`, x, y))
			if regs[4] != x&y {
				t.Errorf("%d & %d = %d, want %d", x, y, regs[4], x&y)
			}
		}
	}
}
