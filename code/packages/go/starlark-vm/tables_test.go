// Walks of the builtin and method tables and of the grammar's rules.  A name
// or rule added without a test here fails, which is how "nothing returns a
// silent default" stays true as the tables grow.
package starlarkvm

import (
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
	starlarkparser "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-parser"
)

// sample: expression and the repr it must produce.
var builtinSamples = map[string][][2]string{
	"abs":       {{`(abs(-2), abs(2), abs(-2.5))`, `(2, 2, 2.5)`}},
	"all":       {{`(all([1, True]), all([1, 0]), all([]))`, `(True, False, True)`}},
	"any":       {{`(any([0, 1]), any([0]), any([]))`, `(True, False, False)`}},
	"bool":      {{`(bool(), bool(""), bool("a"), bool(None), bool(0.0), bool(len), bool((1,)), bool({}))`, `(False, False, True, False, False, True, True, False)`}},
	"dict":      {{`(dict(), dict([("a", 1)], b = 2), dict({"c": 3}))`, `({}, {"a": 1, "b": 2}, {"c": 3})`}},
	"enumerate": {{`enumerate(["a", "b"], 1)`, `[(1, "a"), (2, "b")]`}},
	"fail":      nil, // TestErrors
	"float":     {{`(float(), float(2), float(True), float(False), float("2.5"), float(1.5))`, `(0.0, 2.0, 1.0, 0.0, 2.5, 1.5)`}},
	"getattr":   {{`(getattr("a", "upper")(), getattr("a", "nope", 1))`, `("A", 1)`}},
	"hasattr":   {{`(hasattr([], "append"), hasattr([], "nope"), hasattr(1, "x"), hasattr({}, "update"), hasattr("", "format"))`, `(True, False, False, True, True)`}},
	"hash":      {{`(hash(""), hash("a"))`, `(0, 97)`}},
	"int": {
		{`(int(), int(3), int(True), int(False), int(-2.9), int("-12"), int("+7"), int("ff", 16), int("0xff", 16))`, `(0, 3, 1, 0, -2, -12, 7, 255, 255)`},
		{`(int("0b11", 0), int("0o7", 0), int("10", 0), int("0", 0), int("00", 0), int("012"))`, `(3, 7, 10, 0, 0, 12)`},
	},
	"len":      {{`(len("é"), len((1,)), len([1, 2]), len({1: 2}))`, `(2, 1, 2, 1)`}},
	"list":     {{`(list(), list((1,)), list({"k": 1}))`, `([], [1], ["k"])`}},
	"max":      {{`(max(1, 3, 2), max([1]), max(["a", "bbb"], key = len))`, `(3, 1, "bbb")`}},
	"min":      {{`(min(3, 1, 2), min("b", "a"), min([(2, 0), (1, 9)], key = lambda p: p[0]))`, `(1, "a", (1, 9))`}},
	"print":    nil, // TestPrint
	"range":    {{`(range(3), range(1, 3), range(5, 0, -2), range(3, 3), range(0, -1))`, `([0, 1, 2], [1, 2], [5, 3, 1], [], [])`}},
	"repr":     {{`repr("a\n")`, `"\"a\\n\""`}},
	"reversed": {{`reversed([1, 2])`, `[2, 1]`}},
	"sorted": {
		{`(sorted([3, 1, 2]), sorted([1, 2], reverse = True), sorted({"b": 1, "a": 2}))`, `([1, 2, 3], [2, 1], ["a", "b"])`},
		{`sorted(["bb", "a", "cc"], key = len, reverse = True)`, `["bb", "cc", "a"]`},
	},
	"str":   {{`(str(), str("a"), str((1,)))`, `("", "a", "(1,)")`}},
	"tuple": {{`(tuple(), tuple([1]))`, `((), (1,))`}},
	"type": {{`[type(v) for v in [None, True, 1, 1.0, "", (), [], {}, len, lambda: 1]]`,
		`["NoneType", "bool", "int", "float", "string", "tuple", "list", "dict", "builtin_function_or_method", "function"]`}},
	"zip": {{`(zip(), zip([1, 2], ["a"]), zip([1]))`, `([], [(1, "a")], [(1,)])`}},
}

var listSamples = map[string][2]string{
	"append": {`l.append(4)`, `(None, [1, 2, 3, 4])`},
	"clear":  {`l.clear()`, `(None, [])`},
	"extend": {`l.extend((4, 5))`, `(None, [1, 2, 3, 4, 5])`},
	"index":  {`(l.index(2), l.index(3, -1), l.index(1, 0, 2))`, `((1, 2, 0), [1, 2, 3])`},
	"insert": {`(l.insert(0, 0), l.insert(-1, 9), l.insert(99, 7))`, `((None, None, None), [0, 1, 2, 9, 3, 7])`},
	"pop":    {`(l.pop(), l.pop(0))`, `((3, 1), [2])`},
	"remove": {`l.remove(2)`, `(None, [1, 3])`},
}

var dictSamples = map[string][2]string{
	"clear":      {`d.clear()`, `(None, {})`},
	"get":        {`(d.get("a"), d.get("z"), d.get("z", 9))`, `((1, None, 9), {"a": 1, "b": 2, "c": 3})`},
	"items":      {`d.items()`, `([("a", 1), ("b", 2), ("c", 3)], {"a": 1, "b": 2, "c": 3})`},
	"keys":       {`d.keys()`, `(["a", "b", "c"], {"a": 1, "b": 2, "c": 3})`},
	"pop":        {`(d.pop("a"), d.pop("z", 0), d["c"])`, `((1, 0, 3), {"b": 2, "c": 3})`},
	"popitem":    {`(d.popitem(), d["c"])`, `((("a", 1), 3), {"b": 2, "c": 3})`},
	"setdefault": {`(d.setdefault("a"), d.setdefault("z", 4), d.setdefault("y"))`, `((1, 4, None), {"a": 1, "b": 2, "c": 3, "z": 4, "y": None})`},
	"update":     {`(d.update([("a", 0)], z = 1), d.update({"b": 0}))`, `((None, None), {"a": 0, "b": 0, "c": 3, "z": 1})`},
	"values":     {`d.values()`, `([1, 2, 3], {"a": 1, "b": 2, "c": 3})`},
}

// receiver is "aXbXc" for every string sample.
var stringSamples = map[string][2]string{
	"capitalize":   {`(s.capitalize(), "".capitalize(), "éA".capitalize())`, `("Axbxc", "", "Éa")`},
	"count":        {`(s.count("X"), s.count("X", 2))`, `(2, 1)`},
	"elems":        {`"ab".elems()`, `["a", "b"]`},
	"endswith":     {`(s.endswith("c"), s.endswith(("z", "Xc")), s.endswith("a", 0, 1))`, `(True, True, True)`},
	"find":         {`(s.find("X"), s.find("z"), s.find("X", 2), s.find("X", 0, 1), s.find("X", -2))`, `(1, -1, 3, -1, 3)`},
	"format":       {`"{}".format(s)`, `"aXbXc"`},
	"index":        {`s.index("b")`, `2`},
	"isalnum":      {`(s.isalnum(), "a1".isalnum(), "a-".isalnum(), "".isalnum())`, `(True, True, False, False)`},
	"isalpha":      {`(s.isalpha(), "a1".isalpha())`, `(True, False)`},
	"isdigit":      {`("12".isdigit(), s.isdigit())`, `(True, False)`},
	"islower":      {`("a1".islower(), s.islower(), "1".islower())`, `(True, False, False)`},
	"isspace":      {`(" \t".isspace(), s.isspace())`, `(True, False)`},
	"istitle":      {`("Ab Cd".istitle(), s.istitle(), "1".istitle())`, `(True, False, False)`},
	"isupper":      {`("A1".isupper(), s.isupper())`, `(True, False)`},
	"join":         {`(", ".join(["a", "b"]), "".join([]))`, `("a, b", "")`},
	"lower":        {`s.lower()`, `"axbxc"`},
	"lstrip":       {`("  a ".lstrip(), s.lstrip("a"), "  a".lstrip(None))`, `("a ", "XbXc", "a")`},
	"partition":    {`(s.partition("X"), s.partition("z"))`, `(("a", "X", "bXc"), ("aXbXc", "", ""))`},
	"removeprefix": {`(s.removeprefix("aX"), s.removeprefix("z"))`, `("bXc", "aXbXc")`},
	"removesuffix": {`s.removesuffix("Xc")`, `"aXb"`},
	"replace":      {`(s.replace("X", "-"), s.replace("X", "--", 1), s.replace("X", "", 0))`, `("a-b-c", "a--bXc", "aXbXc")`},
	"rfind":        {`(s.rfind("X"), s.rfind("z"))`, `(3, -1)`},
	"rindex":       {`s.rindex("X")`, `3`},
	"rpartition":   {`(s.rpartition("X"), s.rpartition("z"))`, `(("aXb", "X", "c"), ("", "", "aXbXc"))`},
	"rsplit":       {`(s.rsplit("X", 1), " a b c ".rsplit(None, 1), " a  b ".rsplit(), s.rsplit("X"))`, `(["aXb", "c"], [" a b", "c"], ["a", "b"], ["a", "b", "c"])`},
	"rstrip":       {`(" a  ".rstrip(), s.rstrip("Xc"))`, `(" a", "aXb")`},
	"split":        {`(s.split("X"), s.split("X", 1), " a b c ".split(None, 1), " a  b ".split(), "a b".split(" ", 0))`, `(["a", "b", "c"], ["a", "bXc"], ["a", "b c "], ["a", "b"], ["a b"])`},
	"splitlines":   {`("a\nb\r\nc".splitlines(), "a\n".splitlines(True), "".splitlines())`, `(["a", "b", "c"], ["a\n"], [])`},
	"startswith":   {`(s.startswith("aX"), s.startswith("z"), s.startswith("X", 1))`, `(True, False, True)`},
	"strip":        {`(" a ".strip(), "xxaxx".strip("x"))`, `("a", "a")`},
	"title":        {`"hello wORLD-x".title()`, `"Hello World-X"`},
	"upper":        {`s.upper()`, `"AXBXC"`},
}

func TestBuiltinTable(t *testing.T) {
	for name := range universe {
		if _, ok := builtinSamples[name]; !ok {
			t.Errorf("builtin %s has no sample", name)
		}
	}
	for name, samples := range builtinSamples {
		if universe[name] == nil {
			t.Errorf("sample for unknown builtin %s", name)
		}
		for _, c := range samples {
			if got := evalRepr(t, "", c[0]); got != c[1] {
				t.Errorf("%s: %s = %s, want %s", name, c[0], got, c[1])
			}
		}
		// Every builtin refuses a keyword it does not know.  dict is the one
		// that takes any keyword, as an entry.
		if name != "dict" {
			wantError(t, Config{}, nil, name+"(1, no_such_keyword = 1)\n", RuntimeError, "")
		}
	}
	for name := range unsupportedBuiltins {
		if universe[name] != nil {
			t.Errorf("%s is both supported and unsupported", name)
		}
		wantError(t, Config{}, nil, "x = "+name+"\n", RuntimeError, "unsupported builtin "+name)
	}
}

func checkMethods(t *testing.T, kind string, table []string, samples map[string][2]string, prelude, wrap string) {
	t.Helper()
	for _, name := range table {
		if _, ok := samples[name]; !ok {
			t.Errorf("%s.%s has no sample", kind, name)
		}
	}
	for name, c := range samples {
		if got := evalRepr(t, prelude, strings.ReplaceAll(wrap, "$", c[0])); got != c[1] {
			t.Errorf("%s.%s: %s = %s, want %s", kind, name, c[0], got, c[1])
		}
		source := prelude + "\n" + kind + "." + name + "(1, 2, 3, 4, 5)\n"
		// format takes any number of positionals; it fails on a bad field.
		if name == "format" {
			source = "\"{9}\".format()\n"
		}
		wantError(t, Config{}, nil, source, RuntimeError, "")
	}
}

func keys[V any](m map[string]V) []string {
	var out []string
	for k := range m {
		out = append(out, k)
	}
	return out
}

func TestMethodTables(t *testing.T) {
	checkMethods(t, "l", keys(listMethods), listSamples, "l = None\ndef run():\n    l = [1, 2, 3]\n    return l\nl = [x for x in run()]", "($, l)")
	checkMethods(t, "d", append(keys(dictMethods), "update"), dictSamples, "d = dict(a = 1, b = 2, c = 3)", "($, d)")
	checkMethods(t, "s", append(keys(stringMethods), "format"), stringSamples, "s = \"aXbXc\"", "$")

	for _, c := range [][2]string{
		{`[].pop()`, "out of range"},
		{`[].remove(1)`, "not found"},
		{`[].index(1)`, "not found"},
		{`{}.pop("a")`, "not found"},
		{`{}.popitem()`, "empty"},
		{`{}.update(1, 2)`, "at most one"},
		{`dict([(1,)])`, "needs pairs"},
		{`"a".index("z")`, "substring not found"},
		{`"a".rindex("z")`, "substring not found"},
		{`"a".split("")`, "empty separator"},
		{`"a".partition("")`, "empty separator"},
		{`"a".join([1])`, "needs a string"},
		{`"a".find(1)`, "needs a string"},
		{`"a".replace("a", "b", "c")`, "needs an int"},
		{`[].insert("a", 1)`, "needs an int"},
		{`len(1)`, "no len"},
		{`abs("a")`, "needs a number"},
		{`int("a")`, "invalid"},
		{`int("")`, "invalid"},
		{`int("-+1")`, "invalid"},
		{`int("012", 0)`, "invalid"},
		{`int("99999999999999999999")`, "range"},
		{`int(1, 2)`, "only with a string"},
		{`int("1", 1)`, "base must be"},
		{`int([])`, "cannot convert"},
		{`int(1e300)`, "does not fit"},
		{`float("x")`, "invalid float"},
		{`float("0x1p2")`, "invalid float"},
		{`float([])`, "cannot convert"},
		{`range(1, 2, 0)`, "must not be zero"},
		{`range("a")`, "needs an int"},
		{`min([])`, "empty"},
		{`min()`, "empty"},
		{`sorted([1, "a"])`, "cannot order"},
		{`sorted([], reverse = 1)`, "needs a bool"},
		{`getattr(1, "x")`, "no field or method"},
		{`hash(1)`, "needs a string"},
		{`len()`, "missing required"},
		{`len(1, x = 2)`, "two values"},
	} {
		wantError(t, Config{}, nil, "x = "+c[0]+"\n", RuntimeError, c[1])
	}
}

// grammarSamples has one program per grammar rule.
var grammarSamples = map[string]string{
	"file": "x = 1\n", "statement": "x = 1\n", "simple_stmt": "x = 1\n", "small_stmt": "x = 1\n",
	"return_stmt": "def f():\n    return 1\nx = f()\n", "break_stmt": "for i in [1]:\n    break\n",
	"continue_stmt": "for i in [1]:\n    continue\n", "pass_stmt": "pass\n",
	"load_stmt": "load(\"m\", \"v\", w = \"v\")\n", "load_arg": "load(\"m\", \"v\")\n",
	"assign_stmt": "x = 1\n", "assign_op": "x = 1\n", "augmented_assign_op": "x = 1\nx += 1\n",
	"compound_stmt": "if 1:\n    pass\n", "if_stmt": "if 1:\n    pass\n", "for_stmt": "for i in []:\n    pass\n",
	"loop_vars": "for i, j in []:\n    pass\n", "def_stmt": "def f():\n    pass\n", "suite": "if 1: pass\n",
	"parameters": "def f(a, *b, **c,):\n    pass\n", "parameter": "def f(a = 1):\n    pass\n",
	"expression_list": "x = 1, 2\n", "expression": "x = 1 if 0 else 2\n", "lambda_expr": "x = lambda: 1\n",
	"lambda_params": "x = lambda a: a\n", "lambda_param": "x = lambda a = 1: a\n",
	"or_expr": "x = 0 or 1\n", "and_expr": "x = 0 and 1\n", "not_expr": "x = not 1\n",
	"comparison": "x = 1 == 1\n", "comp_op": "x = 1 not in []\n", "bitwise_or": "x = 1 | 2\n",
	"bitwise_xor": "x = 1 ^ 2\n", "bitwise_and": "x = 1 & 2\n", "shift": "x = 1 << 2 >> 1\n",
	"arith": "x = 1 + 2 - 3\n", "term": "x = 6 * 2 / 3 // 2 % 2\n", "factor": "x = -+~1\n",
	"power": "x = 2 ** 3 ** 2\n", "primary": "x = len(\"a\")\n", "suffix": "x = \"a\".upper()[0]\n",
	"subscript": "x = [1][:]\n", "atom": "x = None\n", "list_expr": "x = []\n", "list_body": "x = [1, 2,]\n",
	"dict_expr": "x = {}\n", "dict_body": "x = {1: 2,}\n", "dict_entry": "x = {1: 2}\n",
	"paren_expr": "x = ()\n", "paren_body": "x = (1, 2)\n", "comp_clause": "x = [i for i in [] if i]\n",
	"comp_for": "x = {i: i for i in []}\n", "comp_if": "x = [i for i in [] if i]\n",
	"arguments": "x = max(1, 2,)\n", "argument": "x = dict(a = 1)\n",
}

func containsRule(n *parser.ASTNode, rule string) bool {
	if n.RuleName == rule {
		return true
	}
	for _, child := range n.Children {
		if c, ok := child.(*parser.ASTNode); ok && containsRule(c, rule) {
			return true
		}
	}
	return false
}

func TestEveryGrammarRuleIsEvaluated(t *testing.T) {
	files := map[string]string{"m": "v = 1\n"}
	for _, rule := range starlarkparser.ParserGrammarData.Rules {
		source, ok := grammarSamples[rule.Name]
		if !ok {
			t.Errorf("grammar rule %s has no sample: handle it in the compiler", rule.Name)
			continue
		}
		tree, err := starlarkparser.ParseStarlark(source)
		if err != nil || !containsRule(tree, rule.Name) {
			t.Errorf("sample for %s does not produce it: %q", rule.Name, source)
		}
		if _, err := interpretWith(Config{}, source, files); err != nil {
			t.Errorf("%s: %q: %v", rule.Name, source, err)
		}
	}
	if len(grammarSamples) != len(starlarkparser.ParserGrammarData.Rules) {
		t.Errorf("%d samples for %d rules", len(grammarSamples), len(starlarkparser.ParserGrammarData.Rules))
	}
}
