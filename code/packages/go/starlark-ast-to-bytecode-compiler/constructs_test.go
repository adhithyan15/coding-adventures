package starlarkcompiler

import (
	"errors"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/parser"
	starlarkparser "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-parser"
)

// Each program compiles to code containing the listed instructions.
func TestConstructs(t *testing.T) {
	for source, want := range map[string]string{
		"x = [a for a in y for b in a if b]\n":                    "STORE_LOCAL FOR_ITER LIST_APPEND",
		"x = {a: b for a, b in y}\n":                              "UNPACK_SEQUENCE DICT_SET",
		"x = +y\ny = ~x\nz = -x\n":                                "NEGATE BIT_NOT",
		"x = y[:1]\ny = x[::2]\nz = x[:]\n":                       "LOAD_SLICE",
		"x = a if b else c\n":                                     "JUMP_IF_FALSE",
		"x = a or b and not c\n":                                  "JUMP_IF_TRUE_OR_POP JUMP_IF_FALSE_OR_POP NOT",
		"x = f(a, *b, k = 1, **c).m\n":                            "CALL_FUNCTION_KW LOAD_ATTR",
		"x = (1, 2)\ny = (1,)\nz = ()\nw = (x)\n":                 "BUILD_TUPLE",
		"x = [1, 2]\ny = []\nz = {}\nw = {1: 2}\n":                "BUILD_LIST BUILD_DICT",
		"x = 1.5\ny = 0x10\ns = \"a\" \"b\"\n":                    "LOAD_CONST",
		"x = True\ny = False\nz = None\n":                         "LOAD_TRUE LOAD_FALSE LOAD_NONE",
		"if a:\n    pass\nelif b:\n    x = 1\nelse:\n    y = 2\n": "JUMP_IF_FALSE JUMP",
		"for i, j in y:\n    continue\n":                          "UNPACK_SEQUENCE CONTINUE",
		"x = lambda a, b = 1, *c, **d: a\n":                       "MAKE_FUNCTION",
		"a, [b, c] = d\n[e] = f\n":                                "UNPACK_SEQUENCE",
		"x[0] += 1\nx[1] += 2\n":                                  "LOAD_SUBSCRIPT STORE_SUBSCRIPT STORE_LOCAL",
		"x -= 1\nx *= 1\nx /= 1\nx //= 1\nx %= 1\n":               "SUB MUL DIV FLOOR_DIV MOD",
		"x **= 1\nx <<= 1\nx >>= 1\nx |= 1\nx &= 1\nx ^= 1\n":     "POWER LEFT_SHIFT RIGHT_SHIFT BIT_OR BIT_AND BIT_XOR",
		"load(\"m\", \"a\", b = \"c\")\n":                         "LOAD_MODULE IMPORT_FROM POP",
	} {
		code, err := CompileStarlark(source)
		if err != nil {
			t.Errorf("%q: %v", source, err)
			continue
		}
		listing := Disassemble(code)
		for _, name := range strings.Fields(want) {
			if !strings.Contains(listing, name) {
				t.Errorf("%q: no %s in\n%s", source, name, listing)
			}
		}
	}
}

// Closures refer to the enclosing function's slot; globals are by name.
func TestScopes(t *testing.T) {
	code, err := CompileStarlark("def f(p):\n    q = 1\n    for r in p:\n        s = r\n    def g():\n        return (p, q, s, h, [p for p in q])\n    if p:\n        t, u = p\n    return g\n")
	if err != nil {
		t.Fatal(err)
	}
	f := code.Constants[len(code.Constants)-1].(map[string]interface{})
	if got := strings.Join(f["locals"].([]string), " "); got != "p q r s g t u" {
		t.Errorf("locals = %s", got)
	}
}

func TestSyntaxErrors(t *testing.T) {
	for source, want := range map[string]string{
		"load(\"a\")\n":                      "names no symbols",
		"load(\"a\", \"_b\")\n":              "public",
		"load(\"a\", b = \"c d\", \"1\")\n":  "public",
		"def f():\n    load(\"a\", \"b\")\n": "top level",
		"if 1:\n    load(\"a\", \"b\")\n":    "top level",
		"continue\n":                         "outside a loop",
		"x = a < b < c\n":                    "chain",
		"x = 012\n":                          "leading zero",
		"x = 99999999999999999999\n":         "out of range",
		"x = 1e999\n":                        "out of range",
		"x = b\"\"\n":                        "bytes",
		"x = (a for a in b)\n":               "generator",
		"[x for x in y] = 1\n":               "comprehension",
		"a + b = 1\n":                        "cannot assign",
		"a[:1] = 1\n":                        "cannot assign",
		"a.b = 1\n":                          "cannot assign",
		"a, b += 1\n":                        "several targets",
		"def f(a, a):\n    pass\n":           "duplicate",
		"def f(a = 1, b):\n    pass\n":       "follows an optional",
		"def f(**a, b):\n    pass\n":         "follows **kwargs",
		"def f(*a, *b):\n    pass\n":         "more than one",
		"f(a = 1, a = 2)\n":                  "given twice",
		"f(a = 1, b)\n":                      "positional",
		"f(**a, *b)\n":                       "no argument may follow",
	} {
		_, err := CompileStarlark(source)
		var syntax *SyntaxError
		if !errors.As(err, &syntax) || !strings.Contains(syntax.Error(), want) {
			t.Errorf("%q: %v, want %q", source, err, want)
		}
	}
}

// A tree the compiler does not know is refused, never skipped.
func TestUnknownSyntaxIsRefused(t *testing.T) {
	node := func(rule string, children ...interface{}) *parser.ASTNode {
		return &parser.ASTNode{RuleName: rule, Children: children}
	}
	unknown := node("novel_rule")
	for name, tree := range map[string]*parser.ASTNode{
		"nil":        nil,
		"not a file": unknown,
		"statement":  node("file", unknown),
		"expression": node("file", node("assign_stmt", unknown)),
		"empty":      node("file", node("assign_stmt", node("atom"))),
		"primary":    node("file", node("assign_stmt", node("primary"))),
		"return":     node("file", node("statement")),
	} {
		var err error
		func() {
			defer func() {
				if r := recover(); r != nil {
					err = r.(error)
				}
			}()
			CompileAST(tree)
		}()
		if err == nil {
			t.Errorf("%s: compiled", name)
		}
	}
	tree, err := starlarkparser.ParseStarlark("x = 1\n")
	if err != nil || len(CompileAST(tree).Instructions) != 3 {
		t.Error("CompileAST of a valid tree")
	}
}

func TestParseErrorIsReturned(t *testing.T) {
	if _, err := CompileStarlark("x = (\n"); err == nil {
		t.Error("no error")
	}
}
