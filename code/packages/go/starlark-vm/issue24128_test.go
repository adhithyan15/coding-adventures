package starlarkvm

// Each program of issue #24128 must either give the right value or fail.

import (
	"fmt"
	"testing"
)

// run executes source and prints x, turning a panic into a failure.
func run(t *testing.T, source string) (got string, err error) {
	t.Helper()
	defer func() {
		if r := recover(); r != nil {
			err = fmt.Errorf("panic: %v", r)
		}
	}()
	result, err := ExecuteStarlark(source)
	if err != nil {
		return "", err
	}
	return fmt.Sprintf("%v", result.Variables["x"]), nil
}

func TestIssue24128Values(t *testing.T) {
	for source, want := range map[string]string{
		"x = [v * 2 for v in [1, 2, 3]]\n":                                     "[2 4 6]",
		"x = {k: 1 for k in [\"a\"]}\n":                                         "map[a:1]",
		"x = []\nx.append(1)\n":                                                 "[1]",
		"x = [1]\nx.extend([2, 3])\n":                                           "[1 2 3]",
		"def f(r):\n    r.append(9)\nx = []\nf(x)\n":                            "[9]",
		"g = \"linux\"\ndef f():\n    return g == \"linux\"\nx = f()\n":         "true",
		"x = \"{}-{}\".format(1, \"a\")\n":                                      "1-a",
		"x = {\"a\": 1}.get(\"b\", 5)\n":                                        "5",
		"def f(a, b = 2):\n    return (a, b)\nx = f(1, b = 3)\n":                "[1 3]",
		"y = \"b\"\nx = \"not\" + y\n":                                          "notb",
		"x = (1\n)\n-5\n":                                                       "1",
		"def f():\n    r = []\n    for v in [1, 2]:\n        r.append(v)\n    return r\nx = f()\n": "[1 2]",
	} {
		if got, err := run(t, source); err != nil || got != want {
			t.Errorf("%q: x = %s (%v), want %s", source, got, err, want)
		}
	}
}

func TestIssue24128Errors(t *testing.T) {
	for _, source := range []string{
		"def f(a):\n    return a\nx = f(1, 2)\n",
		"def f(a):\n    return a\nx = f(1, b = 2)\n",
		"x = len([1], nope = 1)\n",
		"x = select({})\n",
		"x = \"a\".nope()\n",
		"load(\"m\", \"v\")\n",
	} {
		if got, err := run(t, source); err == nil {
			t.Errorf("%q: no error, x = %s", source, got)
		}
	}
}
