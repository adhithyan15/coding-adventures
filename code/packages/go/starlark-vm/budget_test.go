package starlarkvm

import (
	"errors"
	"fmt"
	"runtime"
	"strings"
	"testing"

	starlarkcompiler "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-ast-to-bytecode-compiler"
)

const big = 1 << 20

// bigValues are predeclared, so that making them costs a program next to
// nothing and the budget measures only what is done with them.
func bigValues() map[string]interface{} {
	keys := map[string]interface{}{}
	for i := range 2000 {
		keys[fmt.Sprintf("k%d", i)] = i
	}
	list := make([]interface{}, 5000)
	for i := range list {
		list[i] = i
	}
	return map[string]interface{}{
		"s": strings.Repeat("a", big), "digits": strings.Repeat("1", big),
		"d": keys, "l": list,
	}
}

// Work proportional to the size of a value is paid for in steps.
func TestCPUWorkIsChargedSteps(t *testing.T) {
	// Run alone, not Variables, which would walk the values a second time.
	run := func(limits Limits, source string) (int, error) {
		code, err := starlarkcompiler.CompileStarlark(source)
		if err != nil {
			t.Fatal(err)
		}
		th := NewThread(Config{Limits: limits, Predeclared: bigValues()})
		_, err = th.Run(code)
		return th.state.steps, err
	}
	setup, err := run(Limits{}, "x = 1\n")
	if err != nil {
		t.Fatal(err)
	}
	// Room for the values and a little more; every operation below needs more.
	limits := Limits{MaxSteps: setup + 1000}
	if _, err := run(limits, "x = 1\n"); err != nil {
		t.Fatalf("the values alone must fit: %v", err)
	}
	for name, source := range map[string]string{
		"format":        "x = s.format()\n",
		"format fields": "x = (\"{x}\" * 5000).format(x = \"\")\n",
		"percent":       "x = s % ()\n",
		"double star":   "x = len(**d)\n",
		"int":           "x = int(digits)\n",
		"float":         "x = float(digits)\n",
		"getattr":       "x = getattr([], s, None)\n",
		"hasattr":       "x = hasattr([], s)\n",
	} {
		t.Run(name, func(t *testing.T) {
			_, err := run(limits, source)
			var e *EvalError
			if !errors.As(err, &e) || e.Kind != LimitError || !strings.Contains(e.Msg, "steps") {
				t.Errorf("got %v, want a step limit", err)
			}
		})
	}
}

// Removing the first element moves every other one.
func TestRemoveChargesTheShift(t *testing.T) {
	list := make([]interface{}, 5000)
	th := NewThread(Config{Predeclared: map[string]interface{}{"l": list}})
	before := stepsOf(t, th, "x = 1\n")
	if got := stepsOf(t, th, "m = list(l)\n") - before; got < 5000 {
		t.Fatalf("copy cost %d", got)
	}
	copyCost := stepsOf(t, th, "m = list(l)\n")
	removeCost := stepsOf(t, th, "m = list(l)\nm.remove(None)\n")
	if removeCost-copyCost < 4999 {
		t.Errorf("remove cost %d steps", removeCost-copyCost)
	}
}

// stepsOf runs source and reports the steps it added to the thread.
func stepsOf(t *testing.T, th *Thread, source string) int {
	t.Helper()
	code, err := starlarkcompiler.CompileStarlark(source)
	if err != nil {
		t.Fatal(err)
	}
	before := th.state.steps
	if _, err := th.Run(code); err != nil {
		t.Fatal(err)
	}
	return th.state.steps - before
}

// The budget is checked before the parts are made, not after.
func TestSplitChargesBeforeItAllocates(t *testing.T) {
	config := Config{
		Limits:      Limits{MaxAllocBytes: 4 << 20},
		Predeclared: map[string]interface{}{"c": strings.Repeat(",", big), "w": strings.Repeat("a ", big/2), "n": strings.Repeat("\n", big)},
	}
	for _, source := range []string{
		"x = c.split(\",\")\n", "x = c.rsplit(\",\")\n", "x = c.split(\",\", 900000)\n", "x = c.rsplit(\",\", 900000)\n",
		"x = w.split()\n", "x = w.rsplit()\n", "x = w.split(None, 400000)\n", "x = n.splitlines()\n",
	} {
		var before, after runtime.MemStats
		runtime.ReadMemStats(&before)
		_, err := interpretWith(config, source, nil)
		runtime.ReadMemStats(&after)
		var e *EvalError
		if !errors.As(err, &e) || e.Kind != LimitError {
			t.Errorf("%q: %v", source, err)
		}
		// Converting the three predeclared strings costs a few MiB.
		if grew := after.TotalAlloc - before.TotalAlloc; grew > 8<<20 {
			t.Errorf("%q allocated %d bytes before refusing", source, grew)
		}
	}
}

// Empty containers and closures are not free.
func TestEmptyValuesAreCharged(t *testing.T) {
	config := Config{Limits: Limits{MaxAllocBytes: 60_000}}
	for name, item := range map[string]string{
		"dict": "{}", "dict builtin": "dict()", "list": "[]", "closure": "lambda: 1",
	} {
		t.Run(name, func(t *testing.T) {
			wantError(t, config, nil, "x = ["+item+" for i in range(1000)]\n", LimitError, "allocated")
		})
	}
}
