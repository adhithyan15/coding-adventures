// Reproductions for issue #24128: constructs that silently produced wrong
// values (or raised where Starlark does not).  Each case checks the value, so
// an evaluator that returned a default would fail it.
package starlarkinterpreter

import (
	"reflect"
	"testing"
)

type list = []interface{}

func TestIssue24128(t *testing.T) {
	cases := []struct {
		name, source string
		want         interface{}
	}{
		{"comprehension", "x = [v * 2 for v in [1, 2, 3]]\n", list{2, 4, 6}},
		{"comprehension with if", "x = [v for v in range(6) if v % 2 == 0]\n", list{0, 2, 4}},
		{"nested comprehension", "x = [a * 10 + b for a in [1, 2] for b in [3, 4]]\n", list{13, 14, 23, 24}},
		{"comprehension of comprehension", "x = [[b for b in range(a)] for a in [1, 2]]\n", list{list{0}, list{0, 1}}},
		{"comprehension in function", "def f(xs):\n    return [v + 1 for v in xs]\nx = f([1])\n", list{2}},
		{"dict comprehension", "x = {k: len(k) for k in [\"a\", \"bb\"]}\n", map[string]interface{}{"a": 1, "bb": 2}},
		{"global append", "x = []\nx.append(1)\nx.append(2)\n", list{1, 2}},
		{"local append", "def f():\n    r = []\n    for v in [1, 2]:\n        r.append(v)\n    return r\nx = f()\n", list{1, 2}},
		{"append through argument", "def f(r):\n    r.append(9)\nx = []\nf(x)\n", list{9}},
		{"extend", "x = [1]\nx.extend([2, 3])\n", list{1, 2, 3}},
		{"format positional", "x = \"{}-{}\".format(1, \"a\")\n", "1-a"},
		{"format indexed", "x = \"{1}{0}\".format(\"a\", \"b\")\n", "ba"},
		{"format named", "x = \"{name}={v}\".format(name = \"n\", v = 2)\n", "n=2"},
		{"dict get hit", "x = {\"a\": 1}.get(\"a\")\n", 1},
		{"dict get miss", "x = {\"a\": 1}.get(\"b\")\n", nil},
		{"dict get default", "x = {\"a\": 1}.get(\"b\", 5)\n", 5},
		{"function reads global", "g = \"linux\"\ndef f():\n    return g != \"windows\"\nx = f()\n", true},
		{"function compares global", "g = \"linux\"\ndef f():\n    return g == \"linux\"\nx = f()\n", true},
		{"string spelling a keyword", "y = \"b\"\nx = \"not\" + y\n", "notb"},
		{"newline after bracket", "x = (1\n)\n-5\n", 1},
		{"statement after multi-line list", "a = [\n    1,\n]\nx = a\n", list{1}},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			defer func() {
				if r := recover(); r != nil {
					t.Fatalf("panicked: %v", r)
				}
			}()
			result, err := Interpret(c.source)
			if err != nil {
				t.Fatal(err)
			}
			if got := result.Variables["x"]; !reflect.DeepEqual(got, c.want) {
				t.Fatalf("x = %#v, want %#v", got, c.want)
			}
		})
	}
}
