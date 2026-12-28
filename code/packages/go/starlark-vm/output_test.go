package starlarkvm

import (
	"fmt"
	"runtime"
	"strconv"
	"strings"
	"testing"

	starlarkcompiler "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-ast-to-bytecode-compiler"
)

// nested prints lines at the bottom of depth sorted(key=) calls.
func nested(depth, lines int) string {
	var b strings.Builder
	fmt.Fprintf(&b, "def f0(x):\n    for i in range(%d):\n        print(i)\n    return x\n", lines)
	for i := 1; i <= depth; i++ {
		fmt.Fprintf(&b, "def f%d(x):\n    sorted([1], key = f%d)\n    print(\"level\", %d)\n    return x\n", i, i-1, i)
	}
	fmt.Fprintf(&b, "r = min([1], key = f%d)\nprint(\"end\")\n", depth)
	return b.String()
}

// Every line appears once, in order, in the result and in the VM's output,
// however many builtins were running when it was printed.
func TestEachPrintedLineAppearsExactlyOnce(t *testing.T) {
	var want []string
	for i := range 3 {
		want = append(want, strconv.Itoa(i))
	}
	for i := 1; i <= 20; i++ {
		want = append(want, "level "+strconv.Itoa(i))
	}
	want = append(want, "end")

	result, err := interpret(nested(20, 3))
	if err != nil {
		t.Fatal(err)
	}
	code, err := starlarkcompiler.CompileStarlark(nested(20, 3))
	if err != nil {
		t.Fatal(err)
	}
	machine := CreateStarlarkVM()
	machine.RunUntraced(code)
	for name, got := range map[string][]string{"result": result.Output, "vm": machine.Output} {
		if strings.Join(got, "|") != strings.Join(want, "|") {
			t.Errorf("%s: %d lines: %.300q", name, len(got), got)
		}
	}
}

// Printing under nested builtins costs memory in proportion to the lines, not
// to lines times depth.
func TestNestedOutputMemoryIsBounded(t *testing.T) {
	allocated := func(depth int) uint64 {
		source := nested(depth, 20_000)
		var before, after runtime.MemStats
		runtime.ReadMemStats(&before)
		if _, err := interpret(source); err != nil {
			t.Fatal(err)
		}
		runtime.ReadMemStats(&after)
		return after.TotalAlloc - before.TotalAlloc
	}
	if flat, deep := allocated(1), allocated(150); deep > flat*3/2 {
		t.Errorf("20000 lines: %d bytes under 1 builtin, %d under 150", flat, deep)
	}
}

// Output is charged: a line costs something even when it is empty.
func TestOutputIsChargedAgainstAllocation(t *testing.T) {
	config := Config{Limits: Limits{MaxAllocBytes: 200_000}}
	for _, source := range []string{
		nested(10, 5000),
		"def f(x):\n    for i in range(5000):\n        print()\n    return x\nr = sorted([1], key = f)\n",
	} {
		wantError(t, config, nil, source, LimitError, "allocated")
	}
}
