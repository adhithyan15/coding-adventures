package starlarkcompiler

// The compiler emits code for what it is given or returns an error; it never
// drops a construct (issue #24128).

import (
	"strings"
	"testing"
)

func TestComprehensionsEmitLoops(t *testing.T) {
	for source, want := range map[string]string{
		"x = [v for v in y]\n":    "LIST_APPEND",
		"x = {v: 1 for v in y}\n": "DICT_SET",
	} {
		code, err := CompileStarlark(source)
		if err != nil {
			t.Fatal(err)
		}
		if got := Disassemble(code); !strings.Contains(got, "FOR_ITER") || !strings.Contains(got, want) {
			t.Errorf("%q compiled without a loop:\n%s", source, got)
		}
	}
}

func TestUnsupportedConstructsAreErrors(t *testing.T) {
	for _, source := range []string{
		"x = (v for v in y)\n", "return 1\n", "break\n", "x.a = 1\n", "f() = 1\n", "a < b < c\n",
	} {
		if code, err := CompileStarlark(source); err == nil {
			t.Errorf("%q compiled:\n%s", source, Disassemble(code))
		}
	}
}

func TestAssignmentTargetsStore(t *testing.T) {
	for source, want := range map[string]string{
		"a, b = c\n":    "UNPACK_SEQUENCE",
		"a[0] = 1\n":    "STORE_SUBSCRIPT",
		"a[0] += 1\n":   "STORE_SUBSCRIPT",
		"f(1, a = 2)\n": "CALL_FUNCTION_KW",
	} {
		code, err := CompileStarlark(source)
		if err != nil {
			t.Fatal(err)
		}
		if got := Disassemble(code); !strings.Contains(got, want) {
			t.Errorf("%q: no %s in\n%s", source, want, got)
		}
	}
}
