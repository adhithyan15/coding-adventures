// Semantics tables.  Each case states the repr of a value, or a piece of the
// error it must raise, so nothing passes by returning a default.
package starlarkvm

import (
	"errors"
	"strings"
	"testing"
)

// evalRepr runs prelude, then returns repr(expression).
func evalRepr(t *testing.T, prelude, expression string) string {
	t.Helper()
	result, err := interpret(prelude + "\nout_ = repr(" + expression + ")\n")
	if err != nil {
		t.Errorf("%s | %s: %v", prelude, expression, err)
		return ""
	}
	return result.Variables["out_"].(string)
}

func TestExpressions(t *testing.T) {
	prelude := `
def f(a, b = 2, *rest, c = 3, **kw):
    return (a, b, rest, c, kw)
def pairs():
    return [(1, "a"), (2, "b")]
def add(n):
    return lambda v: v + n
xs = [1, 2, 3, 4, 5]
d = {"b": 2, "a": 1}
`
	cases := [][2]string{
		// literals and operators
		{`(1 + 2 * 3 - 4, 7 // -2, -7 % 3, 7 % -3, 2 ** 10, -2 ** 2)`, `(3, -4, 2, -2, 1024, -4)`},
		{`(1 / 2, 7.5 // 2, -7.5 % 2, 2.0 * 3, 1 + 0.5, 2 - 0.5, 2 ** -1.0, 1e3)`, `(0.5, 3.0, 0.5, 6.0, 1.5, 1.5, 0.5, 1000.0)`},
		{`(6 & 3, 6 | 3, 6 ^ 3, ~6, +6, 1 << 4, 256 >> 4, -(-3), -1.5, +1.5)`, `(2, 7, 5, -7, 6, 16, 16, 3, -1.5, 1.5)`},
		{`(0x10, 0o17, 0, 9223372036854775807, 1 >> 200, 0 << 200)`, `(16, 15, 0, 9223372036854775807, 0, 0)`},
		{`("a" + "b", "ab" * 2, 2 * "ab", "ab" * -1, "" * 5, "a" "b")`, `("ab", "abab", "abab", "", "", "ab")`},
		{`([1] + [2], [1] * 2, 2 * [1], (1,) + (2,), (1,) * 2, 2 * (1,), [] * 9)`, `([1, 2], [1, 1], [1, 1], (1, 2), (1, 1), (1, 1), [])`},
		{`({"a": 1} | {"b": 2}, (), (1,), [], {})`, `({"a": 1, "b": 2}, (), (1,), [], {})`},
		// comparison and boolean
		{`(1 == 1.0, 1 != 2, True == 1, None == None, "a" < "b", 2 <= 2, 3 > 2.5, 2.5 >= 3, False < True)`, `(True, True, False, True, True, True, True, False, True)`},
		{`([1, 2] == [1, 2], (1,) == [1], {"a": [1]} == {"a": [1]}, {"a": 1} == {"b": 1}, [1, 2] < [1, 3], (1,) < (1, 0))`, `(True, False, True, False, True, True)`},
		{`(1 == "1", 1.5 == "x", [1] == [2], [1] == [1, 1], len == len, f == f, f == len, len == f)`, `(False, False, False, False, True, True, False, False)`},
		{`(2 in xs, 9 not in xs, "a" in d, "bc" in "abcd", 1 in (1,), 1.0 in [1])`, `(True, True, True, True, True, True)`},
		{`(0 or "d", 1 and 2, 0 and fail("no"), 1 or fail("no"), not [], not 1)`, `("d", 2, 0, 1, True, False)`},
		{`(1 if xs else 2, 1 if [] else 2)`, `(1, 2)`},
		// indexing and slicing
		{`(xs[0], xs[-1], (1, 2)[1], "abc"[-1], d["a"])`, `(1, 5, 2, "c", 1)`},
		{`(xs[:2], xs[:], xs[::2], xs[::-1], xs[:-3], "abc"[::-1], (1, 2, 3)[:2])`, `([1, 2], [1, 2, 3, 4, 5], [1, 3, 5], [5, 4, 3, 2, 1], [1, 2], "cba", (1, 2))`},
		{`(xs[:100], xs[:-100], xs[:2:-1], xs[::100], xs[::-100])`, `([1, 2, 3, 4, 5], [], [5, 4], [1], [5])`},
		// comprehensions and closures
		{`[a * 10 for a in xs if a > 1 if a < 4]`, `[20, 30]`},
		{`[(n, s) for n, s in pairs()]`, `[(1, "a"), (2, "b")]`},
		{`{s: n for n, s in pairs() for _ in range(1)}`, `{"a": 1, "b": 2}`},
		{`[x for x in [[1, 2], [3]] for x in x]`, `[1, 2, 3]`},
		{`add(10)(5)`, `15`},
		{`[g(1) for g in [add(i) for i in range(3)]]`, `[1, 2, 3]`},
		{`(lambda a, b = 1, *r, **k: (a, b, r, k))(0, 2, 3, z = 4)`, `(0, 2, (3,), {"z": 4})`},
		// calls
		{`f(1)`, `(1, 2, (), 3, {})`},
		{`f(1, 4, 5, 6, c = 7, z = 8)`, `(1, 4, (5, 6), 7, {"z": 8})`},
		{`f(*[1, 2, 3], **{"c": 4})`, `(1, 2, (3,), 4, {})`},
		{`f(b = 1, a = 0)`, `(0, 1, (), 3, {})`},
		// ordering of dicts is insertion order
		{`([k for k in d], d.keys(), d.values(), d.items())`, `(["b", "a"], ["b", "a"], [2, 1], [("b", 2), ("a", 1)])`},
		{`{1: "i", "1": "s", True: "t", (1, "a"): "u", None: "n", 2.5: "f"}[1.0]`, `"i"`},
		// printing
		{`(str("a"), str(1), str(True), str(None), str(2.0), str([1, "a"]), str(f), str(len))`, `("a", "1", "True", "None", "2.0", "[1, \"a\"]", "<function f>", "<built-in function len>")`},
		{`(1e300 * 1e300, -1e300 * 1e300, (1e300 * 1e300) - (1e300 * 1e300), False, 1.5e100)`, `(+inf, -inf, nan, False, 1.5e+100)`},
		// percent formatting
		{`"%s=%d %r %i %x %X %o %%" % ("a", 2, "q", 3.0, 255, 255, 8)`, `"a=2 \"q\" 3 ff FF 10 %"`},
		{`"%f|%g|%s" % (1, 2.5, [1])`, `"1.000000|2.5|[1]"`},
		{`("%s" % [1, 2], "%(a)s-%(b)d" % {"a": "x", "b": 3}, "%s" % {"k": 1}, "none" % {})`, `("[1, 2]", "x-3", "{\"k\": 1}", "none")`},
		// str.format
		{`"{{}} {!r} {!s}".format("a", "b")`, `"{} \"a\" b"`},
		{`"{x} {} {}".format(1, 2, x = 0)`, `"0 1 2"`},
	}
	for _, c := range cases {
		if got := evalRepr(t, prelude, c[0]); got != c[1] {
			t.Errorf("%s = %s, want %s", c[0], got, c[1])
		}
	}
}

func TestStatements(t *testing.T) {
	cases := []struct{ source, want string }{
		{"x = 0\nfor i in range(10):\n    if i == 2:\n        continue\n    elif i == 5:\n        break\n    else:\n        pass\n    x += i\n", "8"},
		{"def f():\n    for i in [1, 2]:\n        for j in [3]:\n            return i + j\n    return 0\nx = f()\n", "4"},
		{"def f():\n    return\nx = f()\n", "None"},
		{"def f():\n    pass\nx = f()\n", "None"},
		{"a, (b) = 1, 2\n[c, d] = [3, 4]\nx = [a, b, c, d]\n", "[1, 2, 3, 4]"},
		{"[a] = [1]\nb, = [2]\n[] = []\nx = [a, b]\n", "[1, 2]"},
		{"x = [(a, b) for a, b in {(1, 2): 0}]\n", "[(1, 2)]"},
		{"x = [1, 2]\nx[0] = 9\nx[-1] += 1\n", "[9, 3]"},
		{"x = {}\nx[\"a\"] = 1\nx[\"a\"] += 1\nx[\"b\"] = 0\nx[\"a\"] = 5\n", "{\"a\": 5, \"b\": 0}"},
		{"a = [1]\nx = a\nx += [2]\nx = [a, x]\n", "[[1, 2], [1, 2]]"},
		{"a = (1,)\nx = a\nx += (2,)\nx = [a, x]\n", "[(1,), (1, 2)]"},
		{"a = {\"p\": 1}\nx = a\nx |= {\"q\": 2}\nx = a\n", "{\"p\": 1, \"q\": 2}"},
		{"x = 7\nx -= 1\nx *= 3\nx //= 2\nx %= 5\nx **= 3\nx <<= 2\nx >>= 1\nx |= 1\nx &= 7\nx ^= 2\n", "3"},
		{"x = 9\nx /= 2\n", "4.5"},
		{"x = 1; y = 2\nx = x + y\n", "3"},
		{"def outer():\n    seen = []\n    def inner(v):\n        seen.append(v)\n    inner(1)\n    inner(2)\n    return seen\nx = outer()\n", "[1, 2]"},
		{"def f(v = []):\n    v.append(1)\n    return len(v)\nx = [f(), f()]\n", "[1, 2]"},
		{"def f():\n    return g()\ndef g():\n    return 1\nx = f()\n", "1"},
		{"len = 3\nx = len\n", "3"},
		{"def f(): return 1\nif f(): x = 2\nelse: x = 3\n", "2"},
		{"m = [1].append\nx = type(m)\n", "\"builtin_function_or_method\""},
		{"x = \"a\\tb\\x41\\101\\u00e9\\U0001F600\\a\\b\\f\\v\\r\\0\\'\\\\\"\n", "\"a\\tbAAé😀\\a\\b\\f\\v\\r\\x00'\\\\\""},
		{"x = r\"\\d\" + R'\\n' + '''a\nb'''\n", "\"\\\\d\\\\na\\nb\""},
		{"# comment\nx = [  # c\n    1,  # [\n    \"#]\",\n    '''\n)''',\n]\n", "[1, \"#]\", \"\\n)\"]"},
		{"x = (1 +\r\n     2)\r\n", "3"},
		{"x = \"\" + \"if\" + \"else\" + \"for\" + \"in\" + \"return\"\n", "\"ifelseforinreturn\""},
		{"\"return\"\nx = [\"not\" for _ in [1]]\n", "[\"not\"]"},
		{"x = \"é\"[:1]\n", "\"\\xc3\""},
		{"x = 1", "1"},
	}
	for _, c := range cases {
		if got := evalRepr(t, c.source, "x"); got != c.want {
			t.Errorf("%q: x = %s, want %s", c.source, got, c.want)
		}
	}
}

// Every construct that cannot be evaluated raises a typed error of the right
// kind.  The kind matters: the build tool stops on a runtime or limit error.
func TestErrors(t *testing.T) {
	syntax := [][2]string{
		{"def\n", "Parse error"},
		{"x = \"abc\n", "Unexpected character"},
		{"\tx = 1\n", "Tab"},
		{"class = 1\n", "Reserved"},
		{"x = 1 < 2 < 3\n", "do not chain"},
		{"x = (a for a in [])\n", "generator"},
		{"x = b\"a\"\n", "bytes"},
		{"x = rb'a'\n", "bytes"},
		{"x = \"\\q\"\n", "escape"},
		{"x = \"\\x4\"\n", "escape"},
		{"x = \"\\400\"\n", "escape"},
		{"x = \"\\ud800\"\n", "escape"},
		{"x = \"\"\" say \"hi\" now \"\"\"\n", "triple-quoted"},
		{"x = \"\\\n\"\n", "Unexpected character"},
		{"x = \"\"\" \"+\" \"\"\"\n", "triple-quoted"},
		{"x = 012\n", "leading zero"},
		{"x = \"a\nb\"\n", "newline in a single-quoted"},
		{"\"\n\"\n", "newline in a single-quoted"},
		{"x = 9223372036854775808\n", "range"},
		{"x = 1e999\n", "range"},
		{"return 1\n", "outside a function"},
		{"break\n", "outside a loop"},
		{"def f():\n    continue\n", "outside a loop"},
		{"for a in []:\n    def f():\n        break\n", "outside a loop"},
		{"def f():\n    load(\"a\", \"b\")\n", "top level"},
		{"for a in []:\n    load(\"a\", \"b\")\n", "top level"},
		{"load(\"a\", \"_b\")\n", "public"},
		{"load(\"a\")\n", "no symbols"},
		{"f() = 1\n", "cannot assign"},
		{"[a] += [1]\n", "several targets"},
		{"(a, b) += 1\n", "several targets"},
		{"a.b = 1\n", "cannot assign"},
		{"[a[:1]] = [1]\n", "cannot assign"},
		{"def f(a, a):\n    pass\n", "duplicate parameter"},
		{"def f(a = 1, b):\n    pass\n", "follows an optional"},
		{"def f(**k, b):\n    pass\n", "follows **kwargs"},
		{"def f(*a, *b):\n    pass\n", "more than one"},
		{"f(a = 1, a = 2)\n", "given twice"},
		{"f(a = 1, 2)\n", "positional argument follows"},
		{"f(**a, b = 1)\n", "no argument may follow"},
		{"x = a[1:]\n", "Parse error"},
	}
	runtime := [][2]string{
		{"x = y\n", "not defined"},
		{"def f():\n    y = y + 1\nf()\n", "before assignment"},
		{"x = [a for a in [1] for b in c for c in [1]]\n", "before assignment"},
		{"x = [a for a in [1]]\ny = a\n", "not defined"},
		{"x = 1 // 0\n", "division by zero"},
		{"x = 1 % 0\n", "division by zero"},
		{"x = 1.0 / 0\n", "division by zero"},
		{"x = 9223372036854775807 + 1\n", "overflow"},
		{"x = -9223372036854775807 - 2\n", "overflow"},
		{"x = 3000000000000 * 4000000000000\n", "overflow"},
		{"x = 2 ** 64\n", "overflow"},
		{"x = 1 << 64\n", "overflow"},
		{"x = 1 << -1\n", "overflow"},
		{"x = 1 >> -1\n", "negative shift"},
		{"x = 2 ** -1\n", "negative integer exponent"},
		{"x = -(-9223372036854775807 - 1)\n", "overflow"},
		{"x = (-9223372036854775807 - 1) // -1\n", "overflow"},
		{"x = 1 + \"a\"\n", "unsupported operand"},
		{"x = True + 1\n", "unsupported operand"},
		{"x = 1.5 & 1\n", "unsupported operator"},
		{"x = -\"a\"\n", "unary"},
		{"x = ~1.5\n", "unary"},
		{"x = 1 < \"a\"\n", "cannot order"},
		{"x = 1.5 < \"a\"\n", "cannot order"},
		{"x = None < None\n", "cannot order"},
		{"x = 1 in 2\n", "does not support 'in'"},
		{"x = 1 in \"a\"\n", "needs a string"},
		{"x = [1][1]\n", "out of range"},
		{"x = [1][\"a\"]\n", "must be an integer"},
		{"x = {}[\"a\"]\n", "not found"},
		{"x = {[1]: 2}\n", "unhashable"},
		{"x = {\"a\": 1, \"a\": 2}\n", "duplicate key"},
		{"x = 1[0]\n", "not subscriptable"},
		{"x = 1[:0]\n", "cannot be sliced"},
		{"x = [1][::0]\n", "step cannot be zero"},
		{"x = [1][:\"a\"]\n", "slice index"},
		{"x = (1,)\nx[0] = 2\n", "item assignment"},
		{"x = 1\nx.foo()\n", "no field or method"},
		{"x = {\"a\": 1}.a\n", "no field or method"},
		{"x = 1()\n", "not callable"},
		{"for c in \"abc\":\n    pass\n", "not iterable"},
		{"x = [c for c in 1]\n", "not iterable"},
		{"a, b = [1]\n", "cannot unpack"},
		{"x = [1]\nfor v in x:\n    x.append(v)\n", "iterating"},
		{"x = {1: 2}\nfor k in x:\n    x[3] = 4\n", "iterating"},
		{"x = [1]\ny = [x.append(2) for v in x]\n", "iterating"},
		{"x = [1]\nfor v in x:\n    x += [1]\n", "iterating"},
		{"def f():\n    f()\nf()\n", "recursion"},
		{"def f(g):\n    g(g)\nf(f)\n", "recursion"},
		{"def f(a):\n    pass\nf()\n", "missing required"},
		{"def f(a):\n    pass\nf(1, 2)\n", "positional arguments"},
		{"def f(a):\n    pass\nf(1, b = 2)\n", "unexpected keyword"},
		{"def f(a):\n    pass\nf(1, a = 2)\n", "two values"},
		{"def f(**k):\n    pass\nf(a = 1, **{\"a\": 2})\n", "given twice"},
		{"len(**1)\n", "needs a dict"},
		{"len(**{1: 2})\n", "keys must be strings"},
		{"fail(\"boom\", 2)\n", "fail: boom 2"},
		{"fail(msg = \"m\", sep = \"\")\n", "fail: m"},
		{"x = \"%s %s\" % 1\n", "not enough"},
		{"x = \"%s\" % (1, 2)\n", "not all arguments"},
		{"x = \"x\" % 1\n", "not all arguments"},
		{"x = \"%d\" % \"a\"\n", "needs an integer"},
		{"x = \"%x\" % 1.5\n", "needs an integer"},
		{"x = \"%q\" % 1\n", "unsupported format verb"},
		{"x = \"%\" % 1\n", "incomplete"},
		{"x = \"%(a)s\" % 1\n", "dict argument"},
		{"x = \"%(a)s\" % {}\n", "no key"},
		{"x = \"{\".format()\n", "unmatched"},
		{"x = \"}\".format()\n", "unmatched"},
		{"x = \"{0\".format(1)\n", "unmatched"},
		{"x = \"{}\".format()\n", "missing argument"},
		{"x = \"{a}\".format()\n", "missing argument"},
		{"x = \"{-1}\".format(1)\n", "missing argument"},
		{"x = \"{}{0}\".format(1)\n", "cannot mix"},
		{"x = \"{0}{}\".format(1)\n", "cannot mix"},
		{"x = \"{!q}\".format(1)\n", "conversion"},
		{"x = \"{a.b}\".format()\n", "unsupported format field"},
		{"x = \"{:>5}\".format(1)\n", "unsupported format field"},
	}
	check := func(cases [][2]string, kind ErrorKind) {
		for _, c := range cases {
			result, err := interpret(c[0])
			var e *EvalError
			switch {
			case !errors.As(err, &e):
				t.Errorf("%q: want error %q, got %v (%v)", c[0], c[1], err, result)
			case !strings.Contains(e.Error(), c[1]) || e.Kind != kind:
				t.Errorf("%q: got %v (kind %v), want %q (kind %v)", c[0], e, e.Kind, c[1], kind)
			}
		}
	}
	check(syntax, SyntaxError)
	check(runtime, RuntimeError)
}

func TestErrorPositionsAndClipping(t *testing.T) {
	// Joining bracketed lines must not move the reported position.
	_, err := interpret("x = [\n    1 1,\n]\n")
	var e *EvalError
	if !errors.As(err, &e) || e.Line != 2 || e.Column != 7 {
		t.Errorf("syntax error position: %#v", e)
	}
	_, err = interpret("x = 1\nx.a = 2\n")
	if !errors.As(err, &e) || e.Line != 2 {
		t.Errorf("compile error position: %#v", e)
	}
	_, err = interpret("fail(\"é\" * 1000)\n")
	if !errors.As(err, &e) || len(e.Msg) > maxMessage+3 {
		t.Errorf("message not clipped: %d", len(e.Msg))
	}
}

func TestPrint(t *testing.T) {
	result, err := interpret("print(\"a\", 1, [\"b\"])\nprint(1, 2, sep = \"-\")\nprint()\n")
	if err != nil {
		t.Fatal(err)
	}
	if got := strings.Join(result.Output, "|"); got != `a 1 ["b"]|1-2|` {
		t.Errorf("output %q", got)
	}
}
