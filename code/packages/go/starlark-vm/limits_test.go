// Resource bounds, freezing, load() and injected globals.
package starlarkvm

import (
	"errors"
	"fmt"
	"strings"
	"testing"
)

// Each program would exhaust time, memory or the Go stack without a bound.
func TestResourceLimits(t *testing.T) {
	// doubling builds x = <open>x, x<close> n times: a small value with 2^n paths.
	doubling := func(open, close string) string {
		return "x = 0\nfor i in range(60):\n    x = " + open + "x, x" + close + "\n"
	}
	for _, source := range []string{
		"x = range(1000000000000)\n",
		"x = range(-9223372036854775807, 9223372036854775807)\n",
		"x = [0] * 1000000000\n",
		"x = [0, 1] * 9223372036854775807\n",
		"x = \"a\" * 1000000000\n",
		"x = \"ab\" * 9223372036854775807\n",
		"x = (\"a\" * 1000000).replace(\"a\", \"a\" * 1000000)\n",
		"x = \"a\"\nfor i in range(60):\n    x = x + x\n",
		"x = [1]\nfor i in range(60):\n    x += x\n",
		"for i in range(10000):\n    for j in range(10000):\n        pass\n",
		"x = [1 for a in range(10000) for b in range(10000)]\n",
		"x = []\nfor i in range(1000):\n    x = [x]\n    y = str(x)\n",
		"x = []\nfor i in range(1000):\n    x = [x]\n",
		"x = []\nx.append(x)\ny = str(x)\n",
		"x = []\nx.append(x)\ny = x == x\n",
		"x = []\nx.append(x)\ny = x < x\n",
		"x = []\nx.append(x)\n",
		"x = {}\nx[1] = x\ny = str(x)\n",
		"x = ()\nfor i in range(1000):\n    x = (x,)\ny = {x: 1}\n",
		doubling("[", "]") + "y = str(x)\n",
		doubling("[", "]") + "y = x == " + "x\n",
		doubling("(", ")") + "y = {x: 1}\n",
		doubling("(", ")"),
		"x = " + strings.Repeat("[", 5000) + strings.Repeat("]", 5000) + "\n",
		"x = " + strings.Repeat("-", 100000) + "1\n",
	} {
		wantError(t, Config{}, nil, source, LimitError, "")
	}
}

// wide is a tuple with 2^n paths through n distinct values.
func wide(n int) Value {
	var x Value = Tuple{1}
	for range n {
		x = Tuple{x, x}
	}
	return x
}

// Deep but legal shapes must neither overflow the stack nor be refused.
func TestDeepButBoundedPrograms(t *testing.T) {
	// A tuple shared 2^60 ways can be returned but not converted for Go.
	source := "def f():\n    x = (1,)\n    for i in range(60):\n        x = (x, x)\n    return x\ny = f()\n"
	wantError(t, Config{}, nil, source, LimitError, "")
	// Freezing a list that holds one walks it once, not 2^60 times.
	freeze([]Value{&List{elems: []Value{wide(60)}}})
	inFunction := "def g():\n    x = (1,)\n    for i in range(60):\n        x = (x, x)\n    return len(x)\ny = g()\n"
	if _, err := interpret(inFunction); err != nil {
		t.Fatal(err)
	}
	if _, err := interpret("x = " + strings.Repeat("1+", 20000) + "1\n"); err != nil {
		t.Fatal(err)
	}
}

func TestLimitsAreConfigurable(t *testing.T) {
	steps := Config{Limits: Limits{MaxSteps: 10}}
	wantError(t, steps, nil, "x = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]\n", LimitError, "steps")
	deep := Config{Limits: Limits{MaxCallDepth: 2}}
	wantError(t, deep, nil, "def a():\n    pass\ndef b():\n    a()\ndef c():\n    b()\nc()\n", LimitError, "call depth")
	flat := Config{Limits: Limits{MaxValueDepth: 2}}
	wantError(t, flat, nil, "x = [[[1]]]\n", LimitError, "nested")
}

func TestLoadedModulesAreFrozen(t *testing.T) {
	lib := `
items = [1]
table = {"a": [1]}
nested = ([1],)
def _hidden():
    hidden = []
    return (hidden.append, lambda: hidden)
method, peek = _hidden()
def closure():
    state = []
    def add(v):
        state.append(v)
    return add
add = closure()
def default(v = []):
    v.append(1)
_private = 1
`
	files := map[string]string{"lib": lib, "again": "load(\"lib\", \"items\")\n"}
	for _, use := range []string{
		"items.append(2)", "items += [2]", "items[0] = 2", "items.clear()", "items.extend([1])",
		"items.insert(0, 1)", "items.pop()", "items.remove(1)",
		"table[\"b\"] = 1", "table[\"a\"].append(2)", "table.pop(\"a\")", "table.clear()",
		"table.update(a = 1)", "table.setdefault(\"z\", 1)", "table |= {}", "table.popitem()",
		"nested[0].append(2)", "method(1)", "peek().append(1)", "add(1)", "default()",
	} {
		source := "load(\"lib\", \"items\", \"table\", \"nested\", \"method\", \"peek\", \"add\", \"default\")\ndef f():\n    " +
			use + "\n"
		// Augmented assignment would make the name local; do it at top level.
		if strings.Contains(use, "=") && !strings.Contains(use, "(") {
			source = "load(\"lib\", \"items\", \"table\")\n" + use + "\n"
		} else {
			source += "f()\n"
		}
		wantError(t, Config{}, files, source, RuntimeError, "frozen")
	}
	wantError(t, Config{}, files, "load(\"lib\", \"nope\")\n", RuntimeError, "no symbol")
	wantError(t, Config{}, files, "load(\"again\", \"items\")\n", RuntimeError, "no symbol")
}

func TestPredeclaredNames(t *testing.T) {
	config := Config{Predeclared: map[string]interface{}{
		"_ctx": map[string]interface{}{"os": "linux", "tags": []string{"a"}, "n": []interface{}{1, 2.5, true, nil}},
		"_t":   Tuple{1}, "_len": universe["len"],
	}}
	result, err := interpretWith(config, "x = [_ctx[\"os\"], _ctx[\"tags\"], _ctx[\"n\"], _len(_t)]\n", nil)
	if err != nil {
		t.Fatal(err)
	}
	if got := fmt.Sprint(result.Variables["x"]); got != "[linux [a] [1 2.5 true <nil>] 1]" {
		t.Errorf("x = %s", got)
	}
	for _, use := range []string{"_ctx[\"os\"] = \"x\"", "_ctx[\"tags\"].append(1)", "_ctx[\"n\"].clear()"} {
		wantError(t, config, nil, use+"\n", RuntimeError, "frozen")
	}
	bad := Config{Predeclared: map[string]interface{}{"g": struct{}{}}}
	wantError(t, bad, nil, "pass\n", RuntimeError, "unsupported global")
}

func TestExportedDictKeys(t *testing.T) {
	result, err := interpret("x = {1: 2, \"1\": 3, (1,): 4}\n")
	if err != nil {
		t.Fatal(err)
	}
	if got := fmt.Sprint(result.Variables["x"]); got != `map["1":3 (1,):4 1:2]` {
		t.Errorf("x = %s", got)
	}
}

// A Go panic that is not an EvalError is a bug here, and is reported as one.
func TestEvaluatorBugsSurfaceAsInternalErrors(t *testing.T) {
	var e *EvalError
	for _, run := range []func(){
		func() { var m map[string]int; m["x"] = 1 },
		func() { panic("text") },
	} {
		if err := guard(run); !errors.As(err, &e) || e.Kind != InternalError {
			t.Errorf("got %v", err)
		}
	}
	th := &thread{limits: DefaultLimits()}
	for _, run := range []func(){
		func() { typeName(struct{}{}) },
		func() { th.repr(struct{}{}) },
		func() { th.intOp("?", 1, 1) },
		func() { floatOp("?", 1, 1) },
	} {
		if err := guard(run); !errors.As(err, &e) || e.Kind != RuntimeError {
			t.Errorf("got %v", err)
		}
	}
}
