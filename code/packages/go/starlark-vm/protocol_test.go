package starlarkvm

import (
	"fmt"
	"strings"
	"testing"

	starlarkcompiler "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-ast-to-bytecode-compiler"
)

// The same property as charge_property_test.go, for the ways of calling: what
// * and ** unpack is paid for, keyword names by their length, whoever is
// called.
func TestUnpackingCallsAreChargedForWhatTheyRead(t *testing.T) {
	const size = 1 << 14
	predeclared := func() map[string]interface{} {
		items := make([]interface{}, size)
		for i := range items {
			items[i] = 1
		}
		many := map[string]interface{}{}
		for i := range size {
			many[fmt.Sprintf("k%d", i)] = 1
		}
		return map[string]interface{}{
			"items": items, "many": many,
			"long": map[string]interface{}{strings.Repeat("a", size*64): 1},
		}
	}
	// spent runs prelude and then line, and returns the steps line added.
	spent := func(line string) (steps, allocated int) {
		th := NewThread(Config{Predeclared: predeclared()})
		run := func(source string) (int, int) {
			code, err := starlarkcompiler.CompileStarlark(source)
			if err != nil {
				t.Fatal(err)
			}
			if _, err := th.Run(code); err != nil {
				t.Fatalf("%q: %v", line, err)
			}
			return th.state.steps, th.state.allocated
		}
		prelude := "def f(*a, **k):\n    pass\ndef g(**k):\n    pass\n"
		baseSteps, baseAllocated := run(prelude)
		allSteps, allAllocated := run(prelude + line)
		return allSteps - 2*baseSteps, allAllocated - 2*baseAllocated
	}
	for line, read := range map[string]int{
		"x = f(*items)\n":           size,
		"x = f(**many)\n":           size,
		"x = max(*items)\n":         size,
		"x = zip(*[items])\n":       size,
		"x = dict(**many)\n":        size,
		"x = \"\".format(**many)\n": size,
	} {
		if steps, _ := spent(line); steps < read {
			t.Errorf("%q cost %d steps for %d items", line, steps, read)
		}
	}
	// A long name is hashed at the call: size*64 bytes are size steps.
	for _, line := range []string{
		"x = g(**long)\n", "x = dict(**long)\n", "x = \"\".format(**long)\n", "x = f(**long)\n",
	} {
		if steps, _ := spent(line); steps < size {
			t.Errorf("%q cost %d steps for a %d byte name", line, steps, size*64)
		}
	}
	// format builds its own table of names the first time it needs one.
	// format builds its own table of names, called here without the protocol.
	th := &thread{limits: DefaultLimits()}
	name := strings.Repeat("a", size*64)
	if err := guard(func() { th.format("{x}", nil, []kwarg{{name, 1}, {"x", 2}}) }); err != nil {
		t.Fatal(err)
	}
	if th.steps < size {
		t.Errorf("format hashed a %d byte name for %d steps", size*64, th.steps)
	}
}

// A method taken as a value is an object of its own.
func TestBoundMethodValuesAreCharged(t *testing.T) {
	config := Config{Limits: Limits{MaxAllocBytes: 60_000}}
	for _, source := range []string{
		"l = []\nx = [l.append for i in range(1000)]\n",
		"x = [\"a\".format for i in range(1000)]\n",
		"d = {}\nx = [getattr(d, \"update\") for i in range(1000)]\n",
	} {
		wantError(t, config, nil, source, LimitError, "allocated")
	}
}
